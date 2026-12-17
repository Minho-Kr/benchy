//! benchy library: benchmark planning, measurement, statistics and reporting.

pub mod compare;
pub mod report;
pub mod runner;
pub mod stats;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One concrete command to benchmark (after parameter substitution).
#[derive(Debug, Clone, PartialEq)]
pub struct BenchCase {
    pub name: String,
    pub command: String,
    pub prepare: Option<String>,
    pub cleanup: Option<String>,
    pub params: Vec<(String, String)>,
}

/// Measurements and statistics for one benchmarked command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchResult {
    pub command: String,
    pub command_line: String,
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
    /// Wall-clock times in seconds (shell start-up already subtracted when applicable).
    pub times: Vec<f64>,
    /// User CPU seconds per run (empty if unsupported on this platform).
    #[serde(default)]
    pub user: Vec<f64>,
    /// System CPU seconds per run (empty if unsupported on this platform).
    #[serde(default)]
    pub system: Vec<f64>,
    /// Peak resident set size per run in bytes (empty if unsupported on this platform).
    #[serde(default)]
    pub max_rss_bytes: Vec<u64>,
    #[serde(default)]
    pub exit_codes: Vec<Option<i32>>,
    pub summary: stats::Summary,
}

impl BenchResult {
    pub fn new(
        case: &BenchCase,
        times: Vec<f64>,
        user: Vec<f64>,
        system: Vec<f64>,
        rss: Vec<u64>,
        exit_codes: Vec<Option<i32>>,
    ) -> Self {
        let summary = stats::summarize(&times);
        BenchResult {
            command: case.name.clone(),
            command_line: case.command.clone(),
            parameters: case.params.iter().cloned().collect(),
            times,
            user,
            system,
            max_rss_bytes: rss,
            exit_codes,
            summary,
        }
    }

    pub fn mean_user(&self) -> Option<f64> {
        (!self.user.is_empty()).then(|| stats::mean(&self.user))
    }
    pub fn mean_system(&self) -> Option<f64> {
        (!self.system.is_empty()).then(|| stats::mean(&self.system))
    }
    pub fn rss_f64(&self) -> Vec<f64> {
        self.max_rss_bytes.iter().map(|&b| b as f64).collect()
    }
    pub fn mean_rss(&self) -> Option<f64> {
        (!self.max_rss_bytes.is_empty()).then(|| stats::mean(&self.rss_f64()))
    }
    pub fn max_rss(&self) -> Option<u64> {
        self.max_rss_bytes.iter().copied().max()
    }
}

/// Top-level JSON document written by `--export-json` and `--save-baseline`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub tool: String,
    pub version: String,
    pub results: Vec<BenchResult>,
}

impl Report {
    pub fn new(results: Vec<BenchResult>) -> Self {
        Report { tool: "benchy".into(), version: env!("CARGO_PKG_VERSION").into(), results }
    }
}

/// Expand one parameter value list: "1,2,4" or a range "1..8" / "1..8:2" (inclusive).
pub fn parse_param_values(spec: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for item in spec.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((a, rest)) = item.split_once("..") {
            let (b, step) = match rest.split_once(':') {
                Some((b, s)) => (b, s),
                None => (rest, "1"),
            };
            let rest_eq = b.strip_prefix('=').unwrap_or(b);
            if let (Ok(a), Ok(b), Ok(step)) =
                (a.parse::<i64>(), rest_eq.parse::<i64>(), step.parse::<i64>())
            {
                if step <= 0 || b < a {
                    return Err(format!("invalid range {item:?}"));
                }
                if (b - a) / step > 10_000 {
                    return Err(format!("range {item:?} is too large"));
                }
                let mut v = a;
                while v <= b {
                    out.push(v.to_string());
                    v += step;
                }
                continue;
            }
        }
        out.push(item.to_string());
    }
    if out.is_empty() {
        return Err(format!("no values in {spec:?}"));
    }
    Ok(out)
}

/// Replace `{name}` placeholders with parameter values.
pub fn substitute(template: &str, params: &[(String, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in params {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// Cartesian product of all parameter lists, in declaration order (last varies fastest).
pub fn param_combinations(params: &[(String, Vec<String>)]) -> Vec<Vec<(String, String)>> {
    let mut combos: Vec<Vec<(String, String)>> = vec![Vec::new()];
    for (name, values) in params {
        let mut next = Vec::with_capacity(combos.len() * values.len());
        for c in &combos {
            for v in values {
                let mut c2 = c.clone();
                c2.push((name.clone(), v.clone()));
                next.push(c2);
            }
        }
        combos = next;
    }
    combos
}

/// Build the full list of benchmark cases.
pub fn build_cases(
    commands: &[String],
    names: &[String],
    params: &[(String, Vec<String>)],
    prepare: Option<&str>,
    cleanup: Option<&str>,
) -> Vec<BenchCase> {
    let mut cases = Vec::new();
    for (i, cmd) in commands.iter().enumerate() {
        // Only sweep parameters this command actually uses, so a fixed command that is
        // compared against a parameterised one is not benchmarked several times.
        let used: Vec<(String, Vec<String>)> = params
            .iter()
            .filter(|(name, _)| {
                let ph = format!("{{{name}}}");
                [Some(cmd.as_str()), names.get(i).map(String::as_str), prepare, cleanup]
                    .iter()
                    .flatten()
                    .any(|t| t.contains(&ph))
            })
            .cloned()
            .collect();
        for combo in &param_combinations(&used) {
            let command = substitute(cmd, combo);
            let name = match names.get(i) {
                Some(n) => substitute(n, combo),
                None => command.clone(),
            };
            cases.push(BenchCase {
                name,
                command,
                prepare: prepare.map(|p| substitute(p, combo)),
                cleanup: cleanup.map(|c| substitute(c, combo)),
                params: combo.clone(),
            });
        }
    }
    cases
}

/// Split a command line into words without a shell (supports '...', "..." and backslash escapes).
pub fn split_words(input: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(ch) => cur.push(ch),
                        None => return Err("unterminated single quote".into()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(ch @ ('"' | '\\' | '$' | '`')) => cur.push(ch),
                            Some(ch) => {
                                cur.push('\\');
                                cur.push(ch)
                            }
                            None => return Err("unterminated double quote".into()),
                        },
                        Some(ch) => cur.push(ch),
                        None => return Err("unterminated double quote".into()),
                    }
                }
            }
            '\\' if !cfg!(windows) => {
                in_word = true;
                if let Some(ch) = chars.next() {
                    cur.push(ch);
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    Ok(words)
}

/// Human-readable duration with an automatically chosen unit.
pub fn fmt_time(secs: f64) -> String {
    let (v, unit) = time_unit(secs);
    format!("{:.1} {}", secs / v, unit)
}

/// Pick a unit (divisor, label) appropriate for a value in seconds.
pub fn time_unit(secs: f64) -> (f64, &'static str) {
    let a = secs.abs();
    if a >= 1.0 {
        (1.0, "s")
    } else if a >= 1e-3 {
        (1e-3, "ms")
    } else if a >= 1e-6 {
        (1e-6, "µs")
    } else {
        (1e-9, "ns")
    }
}

/// Human-readable byte count (binary units).
pub fn fmt_bytes(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn param_values_lists_and_ranges() {
        assert_eq!(parse_param_values("1,2,4").unwrap(), vec!["1", "2", "4"]);
        assert_eq!(parse_param_values("1..4").unwrap(), vec!["1", "2", "3", "4"]);
        assert_eq!(parse_param_values("0..10:5").unwrap(), vec!["0", "5", "10"]);
        assert_eq!(parse_param_values("gzip, zstd").unwrap(), vec!["gzip", "zstd"]);
        assert!(parse_param_values("5..1").is_err());
        assert!(parse_param_values(" , ").is_err());
    }

    #[test]
    fn cases_cartesian_product_and_substitution() {
        let params = vec![
            ("t".to_string(), vec!["1".to_string(), "2".to_string()]),
            ("mode".to_string(), vec!["a".to_string(), "b".to_string()]),
        ];
        let cases = build_cases(
            &["run -j {t} --{mode}".to_string()],
            &["job {t}/{mode}".to_string()],
            &params,
            Some("rm -f out{t}"),
            None,
        );
        assert_eq!(cases.len(), 4);
        assert_eq!(cases[0].command, "run -j 1 --a");
        assert_eq!(cases[3].command, "run -j 2 --b");
        assert_eq!(cases[1].name, "job 1/b");
        assert_eq!(cases[2].prepare.as_deref(), Some("rm -f out2"));
        // No params: exactly one case per command, name = command.
        let plain = build_cases(&["ls".into(), "pwd".into()], &[], &[], None, None);
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[1].name, "pwd");
        // A command without placeholders is not repeated for every parameter value.
        let mixed = build_cases(&["work {t}".into(), "reference".into()], &[], &params, None, None);
        assert_eq!(mixed.len(), 3);
        assert_eq!(mixed[2].command, "reference");
        assert!(mixed[2].params.is_empty());
    }

    #[test]
    fn word_splitting() {
        assert_eq!(
            split_words(r#"grep -r "hello world" 'a b' c\ d"#).unwrap(),
            vec!["grep", "-r", "hello world", "a b", "c d"]
        );
        assert_eq!(split_words("  ").unwrap(), Vec::<String>::new());
        assert_eq!(split_words("echo ''").unwrap(), vec!["echo", ""]);
        assert!(split_words("echo 'oops").is_err());
    }

    #[test]
    fn formatting() {
        assert_eq!(fmt_time(1.5), "1.5 s");
        assert_eq!(fmt_time(0.0123), "12.3 ms");
        assert_eq!(fmt_time(0.000_045), "45.0 µs");
        assert_eq!(fmt_bytes(512.0), "512 B");
        assert_eq!(fmt_bytes(3.0 * 1024.0 * 1024.0), "3.0 MiB");
    }
}
