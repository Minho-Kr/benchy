//! CI regression guard: compare a run against a saved baseline with Welch's t-test.

use crate::stats::welch_t_test;
use crate::{fmt_bytes, fmt_time, BenchResult, Report};

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// No baseline entry with the same command name.
    New,
    /// Not significantly slower than the baseline (or within the threshold).
    Ok,
    /// Significantly faster than baseline.
    Faster,
    /// Significantly slower and beyond the threshold.
    Slower,
}

#[derive(Debug, Clone)]
pub struct Comparison {
    pub command: String,
    pub base_mean: Option<f64>,
    pub new_mean: f64,
    /// Relative change of the mean, e.g. 0.07 = 7% slower.
    pub change: Option<f64>,
    /// One-sided p-value that the new run is slower.
    pub p_slower: Option<f64>,
    pub verdict: Verdict,
    /// Memory change of mean peak RSS (fraction), if both sides have memory data.
    pub mem_change: Option<f64>,
    pub mem_regressed: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Thresholds {
    /// Fail if slower by more than this fraction (None = only report).
    pub slower: Option<f64>,
    /// Fail if mean peak RSS grows by more than this fraction.
    pub memory: Option<f64>,
    /// Significance level for the t-test.
    pub alpha: f64,
}

pub fn compare(base: &Report, new: &[BenchResult], th: Thresholds) -> Vec<Comparison> {
    new.iter()
        .map(|r| {
            let Some(b) = base.results.iter().find(|b| b.command == r.command) else {
                return Comparison {
                    command: r.command.clone(),
                    base_mean: None,
                    new_mean: r.summary.mean,
                    change: None,
                    p_slower: None,
                    verdict: Verdict::New,
                    mem_change: None,
                    mem_regressed: false,
                };
            };
            let change = r.summary.mean / b.summary.mean - 1.0;
            let w = welch_t_test(&b.times, &r.times);
            let p_faster = welch_t_test(&r.times, &b.times).p_greater;
            let limit = th.slower.unwrap_or(0.0);
            let verdict = if w.p_greater < th.alpha && change > limit {
                Verdict::Slower
            } else if p_faster < th.alpha && change < 0.0 {
                Verdict::Faster
            } else {
                Verdict::Ok
            };
            let (mem_change, mem_regressed) = match (b.mean_rss(), r.mean_rss()) {
                (Some(bm), Some(nm)) if bm > 0.0 => {
                    let c = nm / bm - 1.0;
                    let mw = welch_t_test(&b.rss_f64(), &r.rss_f64());
                    let reg = th.memory.is_some_and(|m| c > m && mw.p_greater < th.alpha);
                    (Some(c), reg)
                }
                _ => (None, false),
            };
            Comparison {
                command: r.command.clone(),
                base_mean: Some(b.summary.mean),
                new_mean: r.summary.mean,
                change: Some(change),
                p_slower: Some(w.p_greater),
                verdict,
                mem_change,
                mem_regressed,
            }
        })
        .collect()
}

/// Whether the comparison should make the process fail.
pub fn has_failures(cmps: &[Comparison], th: Thresholds) -> bool {
    cmps.iter().any(|c| (th.slower.is_some() && c.verdict == Verdict::Slower) || c.mem_regressed)
}

pub fn render(cmps: &[Comparison], new: &[BenchResult], th: Thresholds) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Comparison with baseline (Welch's t-test, α = {}{}{}):\n",
        th.alpha,
        th.slower.map(|s| format!(", fail if slower > {:.1}%", s * 100.0)).unwrap_or_default(),
        th.memory.map(|s| format!(", fail if memory > +{:.1}%", s * 100.0)).unwrap_or_default(),
    ));
    let width = cmps.iter().map(|c| c.command.chars().count()).max().unwrap_or(0).min(40);
    for (c, r) in cmps.iter().zip(new) {
        let name: String = c.command.chars().take(40).collect();
        match c.base_mean {
            None => out.push_str(&format!(
                "  {name:<width$}  {:>10}  (new, no baseline entry)\n",
                fmt_time(c.new_mean)
            )),
            Some(b) => {
                let p = c.p_slower.unwrap_or(1.0);
                let p_s = if p < 0.001 { "p<0.001".to_string() } else { format!("p={p:.3}") };
                let tag = match c.verdict {
                    Verdict::Slower if th.slower.is_some() => "SLOWER ✗",
                    Verdict::Slower => "slower",
                    Verdict::Faster => "faster ✓",
                    Verdict::Ok => "ok",
                    Verdict::New => "new",
                };
                let mem = match (c.mem_change, r.mean_rss()) {
                    (Some(m), Some(nm)) => format!(
                        "  mem {} ({:+.1}%){}",
                        fmt_bytes(nm),
                        m * 100.0,
                        if c.mem_regressed { " MORE MEMORY ✗" } else { "" }
                    ),
                    _ => String::new(),
                };
                out.push_str(&format!(
                    "  {name:<width$}  {:>10} → {:>10}  {:>+7.1}%  {p_s:<8} {tag}{mem}\n",
                    fmt_time(b),
                    fmt_time(c.new_mean),
                    c.change.unwrap_or(0.0) * 100.0,
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BenchCase;

    fn result(name: &str, times: Vec<f64>, rss: Vec<u64>) -> BenchResult {
        let case = BenchCase {
            name: name.into(),
            command: name.into(),
            prepare: None,
            cleanup: None,
            params: vec![],
        };
        let n = times.len();
        BenchResult::new(&case, times, vec![], vec![], rss, vec![Some(0); n])
    }

    fn noisy(base: f64, n: usize) -> Vec<f64> {
        (0..n).map(|i| base * (1.0 + 0.02 * (((i * 7) % 5) as f64 - 2.0) / 2.0)).collect()
    }

    #[test]
    fn regression_detected_and_noise_ignored() {
        let base = Report::new(vec![
            result("fast", noisy(0.100, 20), vec![1000; 20]),
            result("stable", noisy(0.050, 20), vec![1000; 20]),
        ]);
        let new = vec![
            result("fast", noisy(0.120, 20), vec![1000; 20]),
            result("stable", noisy(0.0505, 20), vec![1000; 20]),
            result("added", noisy(0.01, 5), vec![]),
        ];
        let th = Thresholds { slower: Some(0.05), memory: None, alpha: 0.05 };
        let cmps = compare(&base, &new, th);
        assert_eq!(cmps[0].verdict, Verdict::Slower);
        assert_eq!(cmps[1].verdict, Verdict::Ok); // +1% is below the 5% threshold
        assert_eq!(cmps[2].verdict, Verdict::New);
        assert!(has_failures(&cmps, th));
        let text = render(&cmps, &new, th);
        assert!(text.contains("SLOWER"));
    }

    #[test]
    fn large_but_noisy_change_is_not_a_failure() {
        // Means differ by 10% but the samples overlap heavily -> not significant.
        let base = Report::new(vec![result("x", vec![1.0, 0.5, 1.5, 0.8, 1.2], vec![])]);
        let new = vec![result("x", vec![1.1, 0.55, 1.65, 0.88, 1.32], vec![])];
        let th = Thresholds { slower: Some(0.05), memory: None, alpha: 0.05 };
        let cmps = compare(&base, &new, th);
        assert_eq!(cmps[0].verdict, Verdict::Ok);
        assert!(!has_failures(&cmps, th));
    }

    #[test]
    fn memory_regression() {
        let base = Report::new(vec![result("m", noisy(0.1, 10), vec![100_000, 101_000, 99_000])]);
        let new = vec![result("m", noisy(0.1, 10), vec![150_000, 151_000, 149_000])];
        let th = Thresholds { slower: None, memory: Some(0.10), alpha: 0.05 };
        let cmps = compare(&base, &new, th);
        assert!(cmps[0].mem_regressed);
        assert!(has_failures(&cmps, th));
    }
}
