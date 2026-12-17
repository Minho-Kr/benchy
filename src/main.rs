use anyhow::{bail, Context, Result};
use benchy::compare::{self, Thresholds};
use benchy::runner::{self, Exec, Measurement};
use benchy::{report, stats, BenchCase, BenchResult, Report};
use clap::Parser;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;

/// Benchmark shell commands: timing statistics, peak memory, regression checks and HTML reports.
#[derive(Parser, Debug)]
#[command(name = "benchy", version, about, max_term_width = 100)]
struct Cli {
    /// Commands to benchmark (quote each one). Use {name} placeholders with --param.
    #[arg(required = true)]
    commands: Vec<String>,

    /// Warmup runs before measuring (not recorded).
    #[arg(short, long, default_value_t = 0)]
    warmup: usize,

    /// Exact number of measured runs (default: automatic, see --min-runs/--time-budget).
    #[arg(short, long)]
    runs: Option<usize>,

    /// Minimum runs when the count is automatic.
    #[arg(short = 'm', long, default_value_t = 10)]
    min_runs: usize,

    /// Maximum runs when the count is automatic.
    #[arg(short = 'M', long, default_value_t = 1000)]
    max_runs: usize,

    /// Target seconds of measuring per command when the run count is automatic.
    #[arg(long, default_value_t = 3.0)]
    time_budget: f64,

    /// Command to run before every run (warmup included), e.g. to clear caches.
    #[arg(short, long)]
    prepare: Option<String>,

    /// Command to run after all runs of each benchmark.
    #[arg(short, long)]
    cleanup: Option<String>,

    /// Parameter sweep: NAME and comma list / range, e.g. --param threads 1,2,4 or --param n 1..8
    #[arg(short = 'P', long = "param", num_args = 2, value_names = ["NAME", "VALUES"])]
    params: Vec<String>,

    /// Display name for the matching command (repeat in the same order). Placeholders allowed.
    #[arg(short = 'n', long = "command-name")]
    names: Vec<String>,

    /// Shell used to run commands (default: sh, or cmd on Windows).
    #[arg(short = 'S', long)]
    shell: Option<String>,

    /// Run commands directly without a shell (split on whitespace, quotes respected).
    #[arg(short = 'N', long, conflicts_with = "shell")]
    no_shell: bool,

    /// Keep going if a command exits with a non-zero code.
    #[arg(short, long)]
    ignore_failure: bool,

    /// Show the output of the benchmarked commands.
    #[arg(long)]
    show_output: bool,

    /// Write results as JSON.
    #[arg(long, value_name = "FILE")]
    export_json: Option<PathBuf>,

    /// Write results as CSV.
    #[arg(long, value_name = "FILE")]
    export_csv: Option<PathBuf>,

    /// Write results as a Markdown table.
    #[arg(long, value_name = "FILE")]
    export_markdown: Option<PathBuf>,

    /// Write a self-contained HTML report with violin/box plots and histograms.
    #[arg(long, value_name = "FILE")]
    html: Option<PathBuf>,

    /// Save raw results as a baseline for later --compare.
    #[arg(long, value_name = "FILE")]
    save_baseline: Option<PathBuf>,

    /// Compare against a baseline saved with --save-baseline (or --export-json).
    #[arg(long, value_name = "FILE")]
    compare: Option<PathBuf>,

    /// With --compare: exit 1 if a command is significantly slower by more than this (e.g. 5%).
    #[arg(long, value_name = "PCT", requires = "compare")]
    fail_if_slower: Option<String>,

    /// With --compare: exit 1 if mean peak memory grows significantly by more than this (e.g. 10%).
    #[arg(long, value_name = "PCT", requires = "compare")]
    fail_if_more_memory: Option<String>,

    /// Significance level for the regression test.
    #[arg(long, default_value_t = 0.05)]
    alpha: f64,
}

struct Style {
    color: bool,
}

impl Style {
    fn paint(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
    fn bold(&self, s: &str) -> String {
        self.paint("1", s)
    }
    fn green(&self, s: &str) -> String {
        self.paint("32", s)
    }
    fn yellow(&self, s: &str) -> String {
        self.paint("33", s)
    }
    fn red(&self, s: &str) -> String {
        self.paint("31;1", s)
    }
    fn cyan(&self, s: &str) -> String {
        self.paint("36", s)
    }
}

fn main() {
    match real_main() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("benchy: error: {e:#}");
            std::process::exit(2);
        }
    }
}

fn parse_params(raw: &[String]) -> Result<Vec<(String, Vec<String>)>> {
    raw.chunks(2)
        .map(|c| {
            let name = c[0].trim().to_string();
            if name.is_empty() || name.contains(['{', '}']) {
                bail!("invalid parameter name {:?}", c[0]);
            }
            let vals = benchy::parse_param_values(&c[1]).map_err(anyhow::Error::msg)?;
            Ok((name, vals))
        })
        .collect()
}

fn real_main() -> Result<i32> {
    let cli = Cli::parse();
    let st = Style { color: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() };
    let params = parse_params(&cli.params)?;
    let cases = benchy::build_cases(
        &cli.commands,
        &cli.names,
        &params,
        cli.prepare.as_deref(),
        cli.cleanup.as_deref(),
    );
    let th = Thresholds {
        slower: cli.fail_if_slower.as_deref().map(stats::parse_percent).transpose().map_err(anyhow::Error::msg)?,
        memory: cli.fail_if_more_memory.as_deref().map(stats::parse_percent).transpose().map_err(anyhow::Error::msg)?,
        alpha: cli.alpha,
    };
    if !(cli.alpha > 0.0 && cli.alpha < 1.0) {
        bail!("--alpha must be between 0 and 1");
    }
    // Load the baseline early so a bad path fails before spending time measuring.
    let baseline: Option<Report> = match &cli.compare {
        Some(p) => {
            let txt = std::fs::read_to_string(p).with_context(|| format!("cannot read baseline {}", p.display()))?;
            Some(serde_json::from_str(&txt).with_context(|| format!("{} is not a benchy baseline", p.display()))?)
        }
        None => None,
    };

    let exec = if cli.no_shell {
        Exec::Direct
    } else {
        Exec::Shell(cli.shell.clone().unwrap_or_else(|| if cfg!(windows) { "cmd".into() } else { "sh".into() }))
    };
    let overhead = match &exec {
        Exec::Shell(_) => Some(measure_shell_overhead(&exec)?),
        Exec::Direct => None,
    };
    if !runner::memory_supported() {
        eprintln!("note: peak memory (RSS) measurement is not supported on this platform; shown as n/a");
    }

    let mut results = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        println!("{} {}: {}", st.bold("Benchmark"), i + 1, st.cyan(&case.name));
        let r = bench_case(&cli, &exec, case, overhead.as_ref())?;
        print_result(&st, &r, matches!(exec, Exec::Shell(_)));
        results.push(r);
        println!();
    }

    if results.len() > 1 {
        print_summary(&st, &results);
    }

    if let Some(p) = &cli.export_json {
        write_file(p, &report::to_json(&results))?;
    }
    if let Some(p) = &cli.save_baseline {
        write_file(p, &report::to_json(&results))?;
        println!("Baseline saved to {}", p.display());
    }
    if let Some(p) = &cli.export_csv {
        write_file(p, &report::to_csv(&results))?;
    }
    if let Some(p) = &cli.export_markdown {
        write_file(p, &report::to_markdown(&results))?;
    }
    if let Some(p) = &cli.html {
        write_file(p, &report::to_html(&results, "benchy report"))?;
        println!("HTML report written to {}", p.display());
    }

    if let Some(base) = baseline {
        let cmps = compare::compare(&base, &results, th);
        print!("{}", compare::render(&cmps, &results, th));
        if compare::has_failures(&cmps, th) {
            let slow = cmps.iter().filter(|c| c.verdict == compare::Verdict::Slower).count();
            let mem = cmps.iter().filter(|c| c.mem_regressed).count();
            let mut parts = Vec::new();
            if let (Some(limit), true) = (th.slower, slow > 0) {
                parts.push(format!(
                    "{slow} command(s) slower than baseline by more than {:.1}%",
                    limit * 100.0
                ));
            }
            if mem > 0 {
                parts.push(format!(
                    "{mem} command(s) use more than {:.1}% more memory",
                    th.memory.unwrap_or(0.0) * 100.0
                ));
            }
            eprintln!(
                "{}",
                st.red(&format!(
                    "benchy: performance regression: {} (statistically significant, α = {}).",
                    parts.join("; "),
                    th.alpha
                ))
            );
            return Ok(1);
        }
        println!("{}", st.green("No significant regression against the baseline."));
    }
    Ok(0)
}

fn write_file(p: &PathBuf, content: &str) -> Result<()> {
    std::fs::write(p, content).with_context(|| format!("cannot write {}", p.display()))
}

/// Median cost of starting the shell with an empty command; subtracted from every run.
fn measure_shell_overhead(exec: &Exec) -> Result<Measurement> {
    let empty = if cfg!(windows) { "rem" } else { "" };
    let mut ms = Vec::new();
    for _ in 0..3 {
        runner::run_once(exec, empty, false).context("cannot start the shell (try --no-shell)")?;
    }
    for _ in 0..20 {
        ms.push(runner::run_once(exec, empty, false)?);
    }
    let med = |f: &dyn Fn(&Measurement) -> Option<f64>| -> Option<f64> {
        let v: Vec<f64> = ms.iter().filter_map(f).collect();
        (!v.is_empty()).then(|| stats::percentile_sorted(&stats::sorted(&v), 0.5))
    };
    Ok(Measurement {
        wall: med(&|m| Some(m.wall)).unwrap_or(0.0),
        user: med(&|m| m.user),
        system: med(&|m| m.system),
        max_rss: None,
        exit_code: Some(0),
    })
}

fn bench_case(cli: &Cli, exec: &Exec, case: &BenchCase, overhead: Option<&Measurement>) -> Result<BenchResult> {
    let progress = std::io::stderr().is_terminal();
    let run_checked = |label: &str| -> Result<Measurement> {
        if let Some(p) = &case.prepare {
            runner::run_aux(exec, p, "prepare")?;
        }
        let m = runner::run_once(exec, &case.command, cli.show_output)?;
        if !m.success() && !cli.ignore_failure {
            bail!(
                "command {:?} failed during {label} with {} (use -i/--ignore-failure to continue)",
                case.command,
                m.exit_code.map(|c| format!("exit code {c}")).unwrap_or_else(|| "a signal".into())
            );
        }
        Ok(m)
    };
    for k in 0..cli.warmup {
        if progress {
            eprint!("\r  warmup {}/{} ", k + 1, cli.warmup);
        }
        run_checked("warmup")?;
    }
    let mut ms: Vec<Measurement> = Vec::new();
    let mut target = cli.runs.unwrap_or(1).max(1);
    while ms.len() < target {
        let m = run_checked("measurement")?;
        ms.push(m);
        if ms.len() == 1 && cli.runs.is_none() {
            let est = m.wall.max(1e-6);
            let n = (cli.time_budget / est).ceil() as usize;
            target = n.clamp(cli.min_runs.max(1), cli.max_runs.max(cli.min_runs).max(1));
        }
        if progress {
            let cur = stats::mean(&ms.iter().map(|m| m.wall).collect::<Vec<_>>());
            eprint!("\r  run {}/{}  current mean {}   ", ms.len(), target, benchy::fmt_time(cur));
            let _ = std::io::stderr().flush();
        }
    }
    if progress {
        eprint!("\r{}\r", " ".repeat(60));
    }
    if let Some(c) = &case.cleanup {
        runner::run_aux(exec, c, "cleanup")?;
    }
    let sub = |v: f64, o: Option<f64>| (v - o.unwrap_or(0.0)).max(0.0);
    let times = ms.iter().map(|m| sub(m.wall, overhead.map(|o| o.wall))).collect();
    let user = ms.iter().filter_map(|m| m.user.map(|u| sub(u, overhead.and_then(|o| o.user)))).collect();
    let system = ms.iter().filter_map(|m| m.system.map(|u| sub(u, overhead.and_then(|o| o.system)))).collect();
    let rss = ms.iter().filter_map(|m| m.max_rss).collect();
    let codes = ms.iter().map(|m| m.exit_code).collect();
    Ok(BenchResult::new(case, times, user, system, rss, codes))
}

fn print_result(st: &Style, r: &BenchResult, shell_mode: bool) {
    let s = &r.summary;
    let (div, unit) = benchy::time_unit(s.mean);
    let f = |v: f64| format!("{:.1} {unit}", v / div);
    let cpu = match (r.mean_user(), r.mean_system()) {
        (Some(u), Some(sy)) => format!("    [User: {}, System: {}]", benchy::fmt_time(u), benchy::fmt_time(sy)),
        _ => String::new(),
    };
    println!(
        "  Time ({} ± {}):     {} ± {}{cpu}",
        st.green(&st.bold("mean")),
        st.green("σ"),
        st.green(&st.bold(&f(s.mean))),
        st.green(&f(s.stddev))
    );
    println!("  Median:              {}", f(s.median));
    println!("  Range ({} … {}):   {} … {}    {} runs", st.cyan("min"), st.yellow("max"), st.cyan(&f(s.min)), st.yellow(&f(s.max)), s.n);
    match (r.mean_rss(), r.max_rss()) {
        (Some(m), Some(x)) => println!(
            "  Peak memory (RSS):   {} mean, {} max",
            st.bold(&benchy::fmt_bytes(m)),
            benchy::fmt_bytes(x as f64)
        ),
        _ => println!("  Peak memory (RSS):   n/a (not supported on this platform)"),
    }
    let failed = r.exit_codes.iter().filter(|c| **c != Some(0)).count();
    if failed > 0 {
        println!("  {}", st.yellow(&format!("Warning: {failed} run(s) exited with a non-zero code.")));
    }
    if s.outliers > 0 {
        let frac = s.outliers as f64 / s.n.max(1) as f64;
        let msg = format!("Outliers: {} of {} runs outside 1.5×IQR", s.outliers, s.n);
        if frac > 0.05 {
            println!(
                "  {}",
                st.yellow(&format!("Warning: {msg}. Background load or caching may affect results; try --warmup or a quieter system."))
            );
        } else {
            println!("  {msg}");
        }
    }
    if s.mean < 0.005 && shell_mode {
        println!("  Note: the command takes under 5 ms; shell start-up noise matters here, consider -N/--no-shell.");
    }
}

fn print_summary(st: &Style, results: &[BenchResult]) {
    let rel = report::relative(results);
    let Some(fi) = report::fastest_index(results) else { return };
    println!("{}", st.bold("Summary"));
    let w = results.iter().map(|r| r.command.chars().count()).max().unwrap_or(7).clamp(7, 40);
    println!("  {:<w$}  {:>22}  {:>18}  {:>16}", "Command", "Mean ± σ", "Relative", "Peak RSS (max)");
    for (i, (r, (ratio, err))) in results.iter().zip(rel).enumerate() {
        let name: String = r.command.chars().take(40).collect();
        let (div, unit) = benchy::time_unit(r.summary.mean);
        let mean = format!("{:.1} ± {:.1} {unit}", r.summary.mean / div, r.summary.stddev / div);
        let relstr = if i == fi { "1.00 (fastest)".to_string() } else { format!("{ratio:.2} ± {err:.2}") };
        let mem = r.max_rss().map(|b| benchy::fmt_bytes(b as f64)).unwrap_or_else(|| "n/a".into());
        let line = format!("  {name:<w$}  {mean:>22}  {relstr:>18}  {mem:>16}");
        println!("{}", if i == fi { st.green(&line) } else { line });
    }
    let fastest = &results[fi];
    for (i, r) in results.iter().enumerate() {
        if i != fi {
            println!(
                "  {} ran {:.2}× faster than {}",
                st.cyan(&fastest.command),
                r.summary.mean / fastest.summary.mean,
                st.yellow(&r.command)
            );
        }
    }
    println!();
}
