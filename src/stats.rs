//! Descriptive statistics and Welch's t-test, implemented without external crates.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Summary {
    pub n: usize,
    pub mean: f64,
    pub stddev: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub q1: f64,
    pub q3: f64,
    /// Number of samples outside the Tukey fences (1.5 × IQR).
    pub outliers: usize,
}

pub fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.iter().sum::<f64>() / xs.len() as f64
}

/// Sample variance (n - 1 in the denominator). Zero for fewer than two samples.
pub fn variance(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let m = mean(xs);
    xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (xs.len() - 1) as f64
}

/// Linear-interpolated percentile of an already sorted slice, `p` in [0, 1].
pub fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f64;
    sorted[lo] + (sorted[hi] - sorted[lo]) * frac
}

pub fn sorted(xs: &[f64]) -> Vec<f64> {
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v
}

pub fn summarize(xs: &[f64]) -> Summary {
    if xs.is_empty() {
        return Summary::default();
    }
    let s = sorted(xs);
    let q1 = percentile_sorted(&s, 0.25);
    let q3 = percentile_sorted(&s, 0.75);
    let (lo, hi) = tukey_fences(q1, q3);
    Summary {
        n: xs.len(),
        mean: mean(xs),
        stddev: variance(xs).sqrt(),
        median: percentile_sorted(&s, 0.5),
        min: s[0],
        max: s[s.len() - 1],
        q1,
        q3,
        outliers: xs.iter().filter(|&&x| x < lo || x > hi).count(),
    }
}

pub fn tukey_fences(q1: f64, q3: f64) -> (f64, f64) {
    let iqr = q3 - q1;
    (q1 - 1.5 * iqr, q3 + 1.5 * iqr)
}

/// Natural log of the gamma function (Lanczos approximation, g = 7).
pub fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        // Reflection formula.
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = C[0];
    let t = x + 7.5;
    for (i, c) in C.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// Continued fraction for the regularized incomplete beta function (modified Lentz).
fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut c = 1.0;
    let mut d = 1.0 - (a + b) * x / (a + 1.0);
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=300 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((a + m2 - 1.0) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (a + b + m) * x / ((a + m2) * (a + m2 + 1.0));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-14 {
            break;
        }
    }
    h
}

/// Regularized incomplete beta function I_x(a, b).
pub fn inc_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    let front = ln_front.exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_cf(a, b, x) / a
    } else {
        1.0 - front * beta_cf(b, a, 1.0 - x) / b
    }
}

/// CDF of Student's t distribution with `df` degrees of freedom.
pub fn student_t_cdf(t: f64, df: f64) -> f64 {
    let x = df / (df + t * t);
    let tail = 0.5 * inc_beta(df / 2.0, 0.5, x);
    if t >= 0.0 {
        1.0 - tail
    } else {
        tail
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WelchResult {
    pub t: f64,
    pub df: f64,
    /// One-sided p-value for the alternative "mean(new) > mean(base)".
    pub p_greater: f64,
}

/// Welch's unequal-variance t-test comparing `new` against `base`.
pub fn welch_t_test(base: &[f64], new: &[f64]) -> WelchResult {
    let (n1, n2) = (base.len() as f64, new.len() as f64);
    let (m1, m2) = (mean(base), mean(new));
    let (v1, v2) = (variance(base), variance(new));
    let se2 = v1 / n1.max(1.0) + v2 / n2.max(1.0);
    if se2 <= 0.0 || base.len() < 2 || new.len() < 2 {
        // Degenerate case: no spread information; decide on the means alone.
        let p = if m2 > m1 { 0.0 } else { 1.0 };
        return WelchResult { t: f64::NAN, df: f64::NAN, p_greater: p };
    }
    let t = (m2 - m1) / se2.sqrt();
    let num = se2 * se2;
    let den = (v1 / n1).powi(2) / (n1 - 1.0) + (v2 / n2).powi(2) / (n2 - 1.0);
    let df = if den > 0.0 { num / den } else { n1 + n2 - 2.0 };
    WelchResult { t, df, p_greater: 1.0 - student_t_cdf(t, df) }
}

/// Parse "5%", "5" (percent) or "0.05x"-style thresholds into a fraction.
pub fn parse_percent(s: &str) -> Result<f64, String> {
    let t = s.trim();
    let num = t.strip_suffix('%').unwrap_or(t).trim();
    let v: f64 = num.parse().map_err(|_| format!("invalid percentage: {s:?} (use e.g. 5%)"))?;
    if !(0.0..=10_000.0).contains(&v) {
        return Err(format!("percentage out of range: {s:?}"));
    }
    Ok(v / 100.0)
}

/// Ratio of `a/b` with propagated standard deviation.
pub fn ratio_with_error(a_mean: f64, a_sd: f64, b_mean: f64, b_sd: f64) -> (f64, f64) {
    let r = a_mean / b_mean;
    let rel = ((a_sd / a_mean).powi(2) + (b_sd / b_mean).powi(2)).sqrt();
    (r, if rel.is_finite() { r * rel } else { 0.0 })
}

/// Gaussian kernel density estimate evaluated at `points` (Silverman bandwidth).
pub fn kde(xs: &[f64], points: &[f64]) -> Vec<f64> {
    if xs.is_empty() {
        return vec![0.0; points.len()];
    }
    let sd = variance(xs).sqrt();
    let n = xs.len() as f64;
    let mut h = 1.06 * sd * n.powf(-0.2);
    if h <= 0.0 || !h.is_finite() {
        h = (mean(xs).abs() * 0.01).max(1e-9);
    }
    let norm = 1.0 / (n * h * (2.0 * std::f64::consts::PI).sqrt());
    points
        .iter()
        .map(|&p| xs.iter().map(|&x| (-0.5 * ((p - x) / h).powi(2)).exp()).sum::<f64>() * norm)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_basic() {
        let s = summarize(&[1.0, 2.0, 3.0, 4.0, 100.0]);
        assert_eq!(s.n, 5);
        assert!((s.mean - 22.0).abs() < 1e-12);
        assert_eq!(s.median, 3.0);
        assert_eq!(s.min, 1.0);
        assert_eq!(s.max, 100.0);
        assert_eq!(s.q1, 2.0);
        assert_eq!(s.q3, 4.0);
        assert_eq!(s.outliers, 1);
        // sample stddev of 1,2,3,4,100
        assert!((s.stddev - 43.617657).abs() < 1e-3);
    }

    #[test]
    fn percentile_interpolates() {
        let s = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(percentile_sorted(&s, 0.5), 25.0);
        assert_eq!(percentile_sorted(&s, 0.0), 10.0);
        assert_eq!(percentile_sorted(&s, 1.0), 40.0);
    }

    #[test]
    fn t_cdf_known_values() {
        assert!((student_t_cdf(0.0, 5.0) - 0.5).abs() < 1e-12);
        // t = 2.015 is the 95th percentile for df = 5.
        assert!((student_t_cdf(2.015, 5.0) - 0.95).abs() < 1e-3);
        // t = 1.96 with large df approaches the normal 97.5th percentile.
        assert!((student_t_cdf(1.96, 1e6) - 0.975).abs() < 1e-4);
        assert!((student_t_cdf(-2.015, 5.0) - 0.05).abs() < 1e-3);
    }

    #[test]
    fn welch_detects_real_slowdown_but_not_noise() {
        let base: Vec<f64> = (0..20).map(|i| 1.0 + 0.01 * ((i % 5) as f64 - 2.0)).collect();
        let slower: Vec<f64> = base.iter().map(|x| x * 1.2).collect();
        let same: Vec<f64> = base.iter().rev().cloned().collect();
        assert!(welch_t_test(&base, &slower).p_greater < 1e-6);
        assert!(welch_t_test(&base, &same).p_greater > 0.4);
        // Very noisy samples with small mean shift: not significant.
        let noisy_a = [1.0, 2.0, 0.5, 1.8, 0.7];
        let noisy_b = [1.1, 2.1, 0.6, 1.9, 0.8];
        assert!(welch_t_test(&noisy_a, &noisy_b).p_greater > 0.3);
    }

    #[test]
    fn welch_degenerate() {
        assert_eq!(welch_t_test(&[1.0], &[2.0]).p_greater, 0.0);
        assert_eq!(welch_t_test(&[2.0, 2.0], &[1.0, 1.0]).p_greater, 1.0);
    }

    #[test]
    fn percent_parsing() {
        assert_eq!(parse_percent("5%").unwrap(), 0.05);
        assert_eq!(parse_percent("12.5").unwrap(), 0.125);
        assert!(parse_percent("abc").is_err());
        assert!(parse_percent("-3%").is_err());
    }

    #[test]
    fn ratio_error_propagation() {
        let (r, e) = ratio_with_error(2.0, 0.2, 1.0, 0.1);
        assert!((r - 2.0).abs() < 1e-12);
        assert!((e - 2.0 * (0.02f64).sqrt()).abs() < 1e-12);
    }

    #[test]
    fn kde_integrates_to_about_one() {
        let xs = [1.0, 1.1, 0.9, 1.05, 0.95];
        let pts: Vec<f64> = (0..2001).map(|i| 0.0 + i as f64 * 0.001).collect();
        let d = kde(&xs, &pts);
        let area: f64 = d.iter().sum::<f64>() * 0.001;
        assert!((area - 1.0).abs() < 0.01, "area {area}");
    }
}
