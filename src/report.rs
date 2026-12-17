//! Exporters: JSON, CSV, Markdown and a self-contained HTML report with inline SVG plots.

use crate::stats::{kde, ratio_with_error, sorted, tukey_fences};
use crate::{fmt_bytes, fmt_time, time_unit, BenchResult, Report};
use std::fmt::Write as _;

/// Index of the fastest result by mean.
pub fn fastest_index(results: &[BenchResult]) -> Option<usize> {
    results
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.summary.mean.partial_cmp(&b.1.summary.mean).unwrap())
        .map(|(i, _)| i)
}

/// Relative speed of each result vs. the fastest: (ratio, error).
pub fn relative(results: &[BenchResult]) -> Vec<(f64, f64)> {
    let Some(f) = fastest_index(results) else { return vec![] };
    let fs = &results[f].summary;
    results
        .iter()
        .map(|r| ratio_with_error(r.summary.mean, r.summary.stddev, fs.mean, fs.stddev))
        .collect()
}

pub fn to_json(results: &[BenchResult]) -> String {
    serde_json::to_string_pretty(&Report::new(results.to_vec())).expect("serializable")
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn to_csv(results: &[BenchResult]) -> String {
    let mut param_names: Vec<String> = Vec::new();
    for r in results {
        for k in r.parameters.keys() {
            if !param_names.contains(k) {
                param_names.push(k.clone());
            }
        }
    }
    let mut out = String::from(
        "command,mean,stddev,median,user,system,min,max,runs,outliers,mean_max_rss_bytes,max_rss_bytes",
    );
    for p in &param_names {
        out.push_str(&format!(",parameter_{}", csv_field(p)));
    }
    out.push('\n');
    let opt = |v: Option<f64>| v.map(|x| format!("{x}")).unwrap_or_default();
    for r in results {
        let s = &r.summary;
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}",
            csv_field(&r.command),
            s.mean,
            s.stddev,
            s.median,
            opt(r.mean_user()),
            opt(r.mean_system()),
            s.min,
            s.max,
            s.n,
            s.outliers,
            opt(r.mean_rss().map(|x| x.round())),
            r.max_rss().map(|x| x.to_string()).unwrap_or_default(),
        ));
        for p in &param_names {
            out.push(',');
            out.push_str(&csv_field(r.parameters.get(p).map(String::as_str).unwrap_or("")));
        }
        out.push('\n');
    }
    out
}

pub fn to_markdown(results: &[BenchResult]) -> String {
    let unit_ref = results.iter().map(|r| r.summary.mean).fold(f64::INFINITY, f64::min);
    let (div, unit) = time_unit(if unit_ref.is_finite() { unit_ref } else { 1.0 });
    let rel = relative(results);
    let mut out = format!(
        "| Command | Mean [{unit}] | Min [{unit}] | Max [{unit}] | Relative | Peak RSS |\n|:---|---:|---:|---:|---:|---:|\n"
    );
    for (r, (ratio, err)) in results.iter().zip(rel) {
        let s = &r.summary;
        let rss = r.max_rss().map(|b| fmt_bytes(b as f64)).unwrap_or_else(|| "n/a".into());
        let relstr = if (ratio - 1.0).abs() < 1e-12 {
            "**1.00**".to_string()
        } else {
            format!("{ratio:.2} ± {err:.2}")
        };
        out.push_str(&format!(
            "| `{}` | {:.1} ± {:.1} | {:.1} | {:.1} | {} | {} |\n",
            r.command.replace('|', "\\|"),
            s.mean / div,
            s.stddev / div,
            s.min / div,
            s.max / div,
            relstr,
            rss
        ));
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// "Nice" axis ticks covering [lo, hi].
pub fn nice_ticks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    if hi.partial_cmp(&lo) != Some(std::cmp::Ordering::Greater) {
        return vec![lo];
    }
    let raw = (hi - lo) / target.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag);
    let start = (lo / step).ceil() * step;
    let mut v = Vec::new();
    let mut x = start;
    while x <= hi + step * 1e-9 {
        v.push(x);
        x += step;
    }
    v
}

const COLORS: [&str; 8] =
    ["#3b82f6", "#f97316", "#10b981", "#a855f7", "#ef4444", "#14b8a6", "#eab308", "#ec4899"];

fn violin_box_svg(results: &[BenchResult]) -> String {
    let row_h = 64.0;
    let left = 230.0;
    let width = 920.0;
    let plot_w = width - left - 30.0;
    let height = row_h * results.len() as f64 + 50.0;
    let lo_all = results.iter().map(|r| r.summary.min).fold(f64::INFINITY, f64::min);
    let hi_all = results.iter().map(|r| r.summary.max).fold(f64::NEG_INFINITY, f64::max);
    let pad = ((hi_all - lo_all) * 0.06).max(hi_all.abs() * 0.01).max(1e-9);
    let (lo, hi) = ((lo_all - pad).max(0.0), hi_all + pad);
    let (div, unit) = time_unit(hi);
    let xp = |v: f64| left + (v - lo) / (hi - lo) * plot_w;
    let mut s = String::new();
    let _ = write!(
        s,
        r#"<svg viewBox="0 0 {width} {height}" width="100%" role="img" aria-label="Distribution of run times" xmlns="http://www.w3.org/2000/svg">"#
    );
    let axis_y = height - 30.0;
    for t in nice_ticks(lo, hi, 6) {
        let x = xp(t);
        let _ = write!(
            s,
            r#"<line x1="{x:.1}" y1="10" x2="{x:.1}" y2="{axis_y}" class="grid"/><text x="{x:.1}" y="{}" class="tick" text-anchor="middle">{:.4} {unit}</text>"#,
            axis_y + 18.0,
            trim_num(t / div)
        );
    }
    for (i, r) in results.iter().enumerate() {
        let color = COLORS[i % COLORS.len()];
        let cy = 10.0 + row_h * i as f64 + row_h / 2.0;
        let label: String = r.command.chars().take(30).collect();
        let _ = write!(
            s,
            r#"<text x="{}" y="{:.1}" class="label" text-anchor="end"><title>{}</title>{}</text>"#,
            left - 10.0,
            cy + 4.0,
            esc(&r.command),
            esc(&label)
        );
        // Violin from a kernel density estimate.
        let n_pts = 80;
        let pts: Vec<f64> = (0..=n_pts).map(|k| lo + (hi - lo) * k as f64 / n_pts as f64).collect();
        let dens = kde(&r.times, &pts);
        let dmax = dens.iter().cloned().fold(0.0, f64::max);
        // Trim the near-zero tails so the outline does not run across the whole axis.
        let keep = |v: &f64| *v > dmax * 0.005;
        let first = dens.iter().position(keep).unwrap_or(0);
        let last = dens.iter().rposition(keep).unwrap_or(0);
        let (pts, dens) = (&pts[first..=last], &dens[first..=last]);
        if dmax > 0.0 && pts.len() > 1 {
            let half = row_h * 0.42;
            let mut d = String::new();
            for (k, (&p, &v)) in pts.iter().zip(dens).enumerate() {
                let _ = write!(d, "{}{:.1},{:.1} ", if k == 0 { "M" } else { "L" }, xp(p), cy - v / dmax * half);
            }
            for (&p, &v) in pts.iter().zip(dens).rev() {
                let _ = write!(d, "L{:.1},{:.1} ", xp(p), cy + v / dmax * half);
            }
            let _ = write!(s, r#"<path d="{d}Z" fill="{color}" fill-opacity="0.18" stroke="{color}" stroke-opacity="0.5"/>"#);
        }
        // Box plot.
        let sm = &r.summary;
        let (f_lo, f_hi) = tukey_fences(sm.q1, sm.q3);
        let srt = sorted(&r.times);
        let w_lo = srt.iter().cloned().find(|&x| x >= f_lo).unwrap_or(sm.min);
        let w_hi = srt.iter().rev().cloned().find(|&x| x <= f_hi).unwrap_or(sm.max);
        let bh = 14.0;
        let _ = write!(
            s,
            r#"<line x1="{:.1}" y1="{cy:.1}" x2="{:.1}" y2="{cy:.1}" stroke="{color}" stroke-width="1.5"/>"#,
            xp(w_lo),
            xp(w_hi)
        );
        for w in [w_lo, w_hi] {
            let _ = write!(
                s,
                r#"<line x1="{x:.1}" y1="{:.1}" x2="{x:.1}" y2="{:.1}" stroke="{color}" stroke-width="1.5"/>"#,
                cy - bh / 3.0,
                cy + bh / 3.0,
                x = xp(w)
            );
        }
        let _ = write!(
            s,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{bh}" fill="{color}" fill-opacity="0.55" stroke="{color}"><title>Q1 {} · median {} · Q3 {}</title></rect>"#,
            xp(sm.q1),
            cy - bh / 2.0,
            (xp(sm.q3) - xp(sm.q1)).max(1.0),
            fmt_time(sm.q1),
            fmt_time(sm.median),
            fmt_time(sm.q3)
        );
        let _ = write!(
            s,
            r#"<line x1="{x:.1}" y1="{:.1}" x2="{x:.1}" y2="{:.1}" class="median"/>"#,
            cy - bh / 2.0 - 2.0,
            cy + bh / 2.0 + 2.0,
            x = xp(sm.median)
        );
        let mx = xp(sm.mean);
        let _ = write!(
            s,
            r#"<path d="M{mx:.1},{:.1} L{:.1},{cy:.1} L{mx:.1},{:.1} L{:.1},{cy:.1} Z" class="mean"><title>mean {}</title></path>"#,
            cy - 5.0,
            mx + 5.0,
            cy + 5.0,
            mx - 5.0,
            fmt_time(sm.mean)
        );
        for &x in r.times.iter().filter(|&&x| x < f_lo || x > f_hi) {
            let _ = write!(
                s,
                r#"<circle cx="{:.1}" cy="{cy:.1}" r="3" fill="none" stroke="{color}"><title>outlier {}</title></circle>"#,
                xp(x),
                fmt_time(x)
            );
        }
    }
    s.push_str("</svg>");
    s
}

fn trim_num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

/// Histogram counts for `xs` with `bins` equal-width bins over [lo, hi].
pub fn histogram(xs: &[f64], bins: usize, lo: f64, hi: f64) -> Vec<usize> {
    let mut counts = vec![0; bins.max(1)];
    let span = hi - lo;
    for &x in xs {
        let idx = if span > 0.0 { (((x - lo) / span) * bins as f64).floor() as isize } else { 0 };
        let idx = idx.clamp(0, bins as isize - 1) as usize;
        counts[idx] += 1;
    }
    counts
}

fn histogram_svg(r: &BenchResult, color: &str) -> String {
    let (w, h) = (440.0, 210.0);
    let (ml, mr, mt, mb) = (36.0, 12.0, 12.0, 38.0);
    let bins = ((r.times.len() as f64).sqrt().ceil() as usize).clamp(5, 30);
    let (lo, hi) = (r.summary.min, r.summary.max);
    let (lo, hi) = if hi > lo { (lo, hi) } else { (lo * 0.99, hi * 1.01 + 1e-12) };
    let counts = histogram(&r.times, bins, lo, hi);
    let cmax = *counts.iter().max().unwrap_or(&1) as f64;
    let pw = w - ml - mr;
    let ph = h - mt - mb;
    let bw = pw / bins as f64;
    let (div, unit) = time_unit(hi);
    let mut s = format!(
        r#"<svg viewBox="0 0 {w} {h}" width="100%" role="img" aria-label="Histogram" xmlns="http://www.w3.org/2000/svg">"#
    );
    for (i, &c) in counts.iter().enumerate() {
        let bh = c as f64 / cmax * ph;
        let b_lo = lo + (hi - lo) * i as f64 / bins as f64;
        let b_hi = lo + (hi - lo) * (i + 1) as f64 / bins as f64;
        let _ = write!(
            s,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{bh:.1}" fill="{color}" fill-opacity="0.75"><title>{} – {}: {c} runs</title></rect>"#,
            ml + bw * i as f64 + 0.5,
            mt + ph - bh,
            (bw - 1.0).max(0.5),
            fmt_time(b_lo),
            fmt_time(b_hi)
        );
    }
    let _ = write!(
        s,
        r#"<line x1="{ml}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" class="axis"/><line x1="{ml}" y1="{mt}" x2="{ml}" y2="{y:.1}" class="axis"/>"#,
        w - mr,
        y = mt + ph
    );
    let _ = write!(s, r#"<text x="{:.1}" y="{:.1}" class="tick" text-anchor="end">{}</text>"#, ml - 4.0, mt + 10.0, cmax);
    let _ = write!(s, r#"<text x="{:.1}" y="{:.1}" class="tick" text-anchor="end">0</text>"#, ml - 4.0, mt + ph);
    for t in nice_ticks(lo, hi, 4) {
        let x = ml + (t - lo) / (hi - lo) * pw;
        let _ = write!(
            s,
            r#"<text x="{x:.1}" y="{:.1}" class="tick" text-anchor="middle">{} {unit}</text>"#,
            mt + ph + 16.0,
            trim_num(t / div)
        );
    }
    let mx = ml + (r.summary.mean - lo) / (hi - lo) * pw;
    let _ = write!(
        s,
        r#"<line x1="{mx:.1}" y1="{mt}" x2="{mx:.1}" y2="{:.1}" class="meanline"/><text x="{:.1}" y="{:.1}" class="tick" text-anchor="middle">time →  (dashed: mean)</text></svg>"#,
        mt + ph,
        ml + pw / 2.0,
        h - 4.0
    );
    s
}

fn memory_svg(results: &[BenchResult]) -> Option<String> {
    if results.iter().all(|r| r.max_rss_bytes.is_empty()) {
        return None;
    }
    let row_h = 30.0;
    let left = 230.0;
    let width = 920.0;
    let plot_w = width - left - 130.0;
    let height = row_h * results.len() as f64 + 10.0;
    let maxv = results.iter().filter_map(|r| r.max_rss()).max().unwrap_or(1).max(1) as f64;
    let mut s = format!(
        r#"<svg viewBox="0 0 {width} {height}" width="100%" role="img" aria-label="Peak memory" xmlns="http://www.w3.org/2000/svg">"#
    );
    for (i, r) in results.iter().enumerate() {
        let y = 5.0 + row_h * i as f64;
        let color = COLORS[i % COLORS.len()];
        let label: String = r.command.chars().take(30).collect();
        let _ = write!(s, r#"<text x="{}" y="{:.1}" class="label" text-anchor="end">{}</text>"#, left - 10.0, y + 15.0, esc(&label));
        if let (Some(mean), Some(mx)) = (r.mean_rss(), r.max_rss()) {
            let bw = mean / maxv * plot_w;
            let xm = left + mx as f64 / maxv * plot_w;
            let _ = write!(
                s,
                r#"<rect x="{left}" y="{:.1}" width="{bw:.1}" height="18" fill="{color}" fill-opacity="0.7"><title>mean peak RSS {}</title></rect><line x1="{xm:.1}" y1="{:.1}" x2="{xm:.1}" y2="{:.1}" stroke="{color}" stroke-width="2"><title>max {}</title></line><text x="{:.1}" y="{:.1}" class="tick">{} (max {})</text>"#,
                y + 1.0,
                fmt_bytes(mean),
                y - 1.0,
                y + 21.0,
                fmt_bytes(mx as f64),
                left + plot_w + 8.0,
                y + 14.0,
                fmt_bytes(mean),
                fmt_bytes(mx as f64)
            );
        } else {
            let _ = write!(s, r#"<text x="{left}" y="{:.1}" class="tick">n/a</text>"#, y + 15.0);
        }
    }
    s.push_str("</svg>");
    Some(s)
}

pub fn to_html(results: &[BenchResult], title: &str) -> String {
    let rel = relative(results);
    let mut rows = String::new();
    for (i, (r, (ratio, err))) in results.iter().zip(&rel).enumerate() {
        let s = &r.summary;
        let mem = match (r.mean_rss(), r.max_rss()) {
            (Some(m), Some(x)) => format!("{} / {}", fmt_bytes(m), fmt_bytes(x as f64)),
            _ => "n/a".into(),
        };
        let _ = write!(
            rows,
            "<tr><td><span class=\"sw\" style=\"background:{}\"></span><code>{}</code></td><td>{} ± {}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            COLORS[i % COLORS.len()],
            esc(&r.command),
            fmt_time(s.mean),
            fmt_time(s.stddev),
            fmt_time(s.median),
            fmt_time(s.min),
            fmt_time(s.max),
            if (ratio - 1.0).abs() < 1e-12 { "<b>1.00</b>".to_string() } else { format!("{ratio:.2} ± {err:.2}") },
            mem,
            s.n,
            s.outliers
        );
    }
    let mut hists = String::new();
    for (i, r) in results.iter().enumerate() {
        let _ = write!(
            hists,
            "<figure><figcaption><code>{}</code></figcaption>{}</figure>",
            esc(&r.command),
            histogram_svg(r, COLORS[i % COLORS.len()])
        );
    }
    let mem_section = memory_svg(results)
        .map(|svg| format!("<h2>Peak memory (max RSS)</h2><p class=\"note\">Bar: mean of per-run peak resident set size. Tick: largest run.</p>{svg}"))
        .unwrap_or_else(|| "<h2>Peak memory</h2><p class=\"note\">Not measured on this platform.</p>".into());
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
:root{{--bg:#ffffff;--fg:#1f2937;--muted:#6b7280;--grid:#e5e7eb;--card:#f9fafb}}
@media (prefers-color-scheme: dark){{:root{{--bg:#111827;--fg:#e5e7eb;--muted:#9ca3af;--grid:#374151;--card:#1f2937}}}}
body{{background:var(--bg);color:var(--fg);font:15px/1.5 system-ui,-apple-system,Segoe UI,sans-serif;margin:0 auto;max-width:980px;padding:24px}}
h1{{font-size:24px;margin:0 0 4px}} h2{{font-size:18px;margin:28px 0 8px}}
table{{border-collapse:collapse;width:100%;font-size:14px}} th,td{{padding:6px 8px;border-bottom:1px solid var(--grid);text-align:right}}
th:first-child,td:first-child{{text-align:left}} code{{font-size:13px}}
.sw{{display:inline-block;width:10px;height:10px;border-radius:2px;margin-right:6px}}
.note{{color:var(--muted);font-size:13px;margin:2px 0 8px}}
.grid{{stroke:var(--grid);stroke-width:1}} .axis{{stroke:var(--muted)}} .tick{{fill:var(--muted);font-size:11px}}
.label{{fill:var(--fg);font-size:12px;font-family:ui-monospace,monospace}} .median{{stroke:var(--fg);stroke-width:2}}
.mean{{fill:var(--bg);stroke:var(--fg);stroke-width:1.5}} .meanline{{stroke:var(--fg);stroke-dasharray:4 3}}
.hists{{display:grid;grid-template-columns:repeat(auto-fill,minmax(420px,1fr));gap:12px}}
figure{{margin:0;background:var(--card);border-radius:8px;padding:8px}} figcaption{{font-size:13px;margin-bottom:4px}}
</style></head><body>
<h1>{title}</h1>
<p class="note">Generated by benchy {ver} · {os}/{arch} · {n} command(s)</p>
<h2>Summary</h2>
<table><thead><tr><th>Command</th><th>Mean ± σ</th><th>Median</th><th>Min</th><th>Max</th><th>Relative</th><th>Peak RSS mean / max</th><th>Runs</th><th>Outliers</th></tr></thead><tbody>{rows}</tbody></table>
<h2>Run-time distribution</h2>
<p class="note">Shaded area: density estimate (violin). Box: interquartile range, bar: median, diamond: mean, whiskers: 1.5×IQR, circles: outliers.</p>
{violin}
{mem_section}
<h2>Histograms</h2>
<div class="hists">{hists}</div>
</body></html>
"#,
        title = esc(title),
        ver = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        n = results.len(),
        violin = violin_box_svg(results),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BenchCase;

    fn sample() -> Vec<BenchResult> {
        let mk = |name: &str, times: Vec<f64>, rss: Vec<u64>| {
            let case = BenchCase {
                name: name.into(),
                command: name.into(),
                prepare: None,
                cleanup: None,
                params: vec![("n".into(), "1".into())],
            };
            let n = times.len();
            BenchResult::new(&case, times, vec![0.001; n], vec![0.0; n], rss, vec![Some(0); n])
        };
        vec![
            mk("sleep 0.1 <a>", vec![0.10, 0.11, 0.105, 0.30], vec![2_000_000; 4]),
            mk("echo \"x,y\"", vec![0.01, 0.012, 0.011, 0.0105], vec![1_000_000, 1_100_000, 1_000_000, 1_000_000]),
        ]
    }

    #[test]
    fn html_is_self_contained_and_escaped() {
        let html = to_html(&sample(), "Bench <test>");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<svg"));
        assert!(html.contains("Bench &lt;test&gt;"));
        assert!(html.contains("sleep 0.1 &lt;a&gt;"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("src=\"http"));
        assert!(!html.contains("href=\"http"));
        // One histogram figure per command.
        assert_eq!(html.matches("<figure>").count(), 2);
        assert!(html.contains("outlier"));
    }

    #[test]
    fn csv_and_markdown() {
        let r = sample();
        let csv = to_csv(&r);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].ends_with("parameter_n"));
        assert!(lines[2].starts_with("\"echo \"\"x,y\"\"\","));
        let md = to_markdown(&r);
        assert!(md.contains("Mean [ms]"));
        assert!(md.contains("**1.00**"));
        assert!(md.contains("1.9 MiB"));
    }

    #[test]
    fn json_roundtrip() {
        let r = sample();
        let back: Report = serde_json::from_str(&to_json(&r)).unwrap();
        assert_eq!(back.results.len(), 2);
        assert_eq!(back.results[1].times, r[1].times);
        assert_eq!(back.results[0].parameters.get("n").unwrap(), "1");
    }

    #[test]
    fn histogram_and_ticks() {
        let h = histogram(&[0.0, 0.1, 0.5, 0.99, 1.0], 4, 0.0, 1.0);
        assert_eq!(h, vec![2, 0, 1, 2]);
        let t = nice_ticks(0.0, 1.0, 5);
        assert_eq!(t.first(), Some(&0.0));
        assert!((t.last().unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(relative(&sample())[1].0, 1.0);
    }
}
