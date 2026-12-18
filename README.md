[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# benchy — benchmark commands for time *and* memory, and fail CI on real regressions

benchy runs your commands many times, does the statistics for you and tells you which one is faster — like other command-line benchmark tools. On top of that it reports the **peak memory** of every run, can **guard your CI** against slowdowns with a proper statistical test (so random noise does not break the build), and writes a **single-file HTML report** with violin/box plots and histograms that you can attach to a pull request.

## Killer features

- **Peak memory next to time.** Every run's peak resident set size (max RSS) is measured from the child's `rusage` (via `wait4`) on Linux and macOS and shown as mean and max next to the timing. Memory is also in the JSON/CSV/Markdown/HTML exports. (Windows: time only, memory is shown as `n/a`.)
- **CI regression guard.** `--save-baseline base.json` stores the raw samples. Later, `--compare base.json --fail-if-slower 5%` runs Welch's t-test per command and exits with code **1** only when a command is *statistically significantly* slower *and* slower by more than the threshold. `--fail-if-more-memory 10%` does the same for peak memory.
- **Self-contained HTML report.** `--html report.html` writes one file with no scripts and no CDN: a summary table, violin + box plots of all commands on a shared time axis (median, mean, IQR, whiskers, outliers), a peak-memory chart and a histogram per command. Works offline, follows light/dark mode.

## Features

- Warmup runs (`-w`), fixed (`-r`) or automatic run count (at least 10 runs, about 3 s per command, `--min-runs/--max-runs/--time-budget`)
- Statistics: mean, standard deviation, median, min/max, quartiles, outlier detection (Tukey 1.5×IQR), user and system CPU time
- Shell execution (`sh -c`, `cmd /C` on Windows, or `--shell bash`) with automatic subtraction of shell start-up time, or `-N/--no-shell` to execute directly
- Parameter sweeps: `--param threads 1,2,4` or ranges `--param n 1..8` / `0..100:25`, substituted into `{threads}`; several `--param` give the cartesian product
- `--prepare` (before every run) and `--cleanup` (after each benchmark) commands, with parameter substitution
- Relative speed comparison with error propagation
- Exports: `--export-json`, `--export-csv`, `--export-markdown`
- `-n/--command-name` for readable names, `-i/--ignore-failure`, `--show-output`, `NO_COLOR` respected

## Install

```sh
cargo build --release
# binary: target/release/benchy   (benchy.exe on Windows)
```

## Usage

Compare two commands:

```console
$ benchy -w 2 -r 10 'sleep 0.05' 'python3 -c "b=bytearray(50*1024*1024)"'
Benchmark 1: sleep 0.05
  Time (mean ± σ):     51.6 ms ± 0.1 ms    [User: 1.2 ms, System: 256.9 µs]
  Median:              51.6 ms
  Range (min … max):   51.5 ms … 51.7 ms    10 runs
  Peak memory (RSS):   3.3 MiB mean, 3.3 MiB max

Benchmark 2: python3 -c "b=bytearray(50*1024*1024)"
  Time (mean ± σ):     33.3 ms ± 1.8 ms    [User: 11.4 ms, System: 21.7 ms]
  Median:              32.9 ms
  Range (min … max):   30.9 ms … 36.2 ms    10 runs
  Peak memory (RSS):   58.6 MiB mean, 58.6 MiB max

Summary
  Command                                         Mean ± σ            Relative    Peak RSS (max)
  sleep 0.05                                 51.6 ± 0.1 ms         1.55 ± 0.08           3.3 MiB
  python3 -c "b=bytearray(50*1024*1024)"     33.3 ± 1.8 ms      1.00 (fastest)          58.6 MiB
```

Parameter sweep with prepare/cleanup, without a shell, plus an HTML report:

```sh
benchy -N -r 20 --param n 1,3,5 \
  --prepare 'touch /tmp/prep{n}' --cleanup 'rm /tmp/prep{n}' \
  -n 'sleep x{n}' 'python3 -c "import time; time.sleep(0.01*{n})"' \
  --html report.html --export-markdown results.md
```

CI regression guard:

```console
$ benchy -r 15 -n work './build/app --input big.txt' --save-baseline base.json
...
$ benchy -r 15 -n work './build/app --input big.txt' --compare base.json --fail-if-slower 5%
...
Comparison with baseline (Welch's t-test, α = 0.05, fail if slower > 5.0%):
  work     22.1 ms →    28.7 ms    +29.8%  p<0.001  SLOWER ✗  mem 3.5 MiB (+2.9%)
benchy: performance regression: 1 command(s) slower than baseline by more than 5.0% (statistically significant, α = 0.05).
$ echo $?
1
```

Commands are matched with the baseline by name, so use `-n` to give stable names. Exit codes: `0` success, `1` regression detected, `2` usage or run error.

Tip: in shell mode the peak memory is the larger of the shell and your program; with `-N` it is exactly your program (plus any children it waits for).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any contribution you submit for inclusion in this project, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
