[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# benchy — 同时测量命令的耗时和*内存*，只在真正的性能退化时让 CI 失败

benchy 是一个命令行基准测试工具：多次运行你的命令，计算统计数据，并告诉你哪个更快。此外，它还会报告每次运行的**峰值内存**，用正规的统计检验来**守护 CI** 不出现性能退化（随机噪声不会让构建失败），并生成带有小提琴图/箱线图和直方图的**单文件 HTML 报告**，可以直接附在 Pull Request 里。

## 核心亮点

- **耗时旁边显示峰值内存。** 在 Linux 和 macOS 上，通过子进程的 `rusage`（`wait4`）测量每次运行的峰值常驻内存（max RSS），并在耗时旁边显示平均值和最大值。JSON/CSV/Markdown/HTML 导出中也包含内存数据。（Windows 上只测量时间，内存显示为 `n/a`。）
- **CI 性能退化守卫。** 用 `--save-baseline base.json` 保存原始样本。之后运行 `--compare base.json --fail-if-slower 5%`，会对每个命令做 Welch t 检验，只有在命令*在统计上显著*变慢*且*变慢幅度超过阈值时，才以退出码 **1** 结束。`--fail-if-more-memory 10%` 对峰值内存做同样的检查。
- **自包含的 HTML 报告。** `--html report.html` 生成一个不含脚本、不依赖 CDN 的文件：汇总表、所有命令在同一时间轴上的小提琴图 + 箱线图（中位数、平均值、IQR、须线、离群点）、峰值内存图，以及每个命令的直方图。可离线查看，自动适配浅色/深色模式。

## 功能

- 预热运行（`-w`）、固定次数（`-r`）或自动次数（至少 10 次，每个命令约 3 秒，`--min-runs/--max-runs/--time-budget`）
- 统计：平均值、标准差、中位数、最小/最大值、四分位数、离群点检测（Tukey 1.5×IQR）、用户态和内核态 CPU 时间
- 通过 shell 执行（`sh -c`，Windows 上为 `cmd /C`，或 `--shell bash`）并自动扣除 shell 启动时间，或用 `-N/--no-shell` 直接执行
- 参数扫描：`--param threads 1,2,4` 或范围 `--param n 1..8` / `0..100:25`，替换到 `{threads}` 中；多个 `--param` 会运行所有组合
- `--prepare`（每次运行前）和 `--cleanup`（每个基准测试后）命令，支持参数替换
- 带误差传播的相对速度比较
- 导出：`--export-json`、`--export-csv`、`--export-markdown`
- 用 `-n/--command-name` 设置易读的名称，`-i/--ignore-failure`，`--show-output`，支持 `NO_COLOR`

## 安装

```sh
cargo build --release
# binary: target/release/benchy   (benchy.exe on Windows)
```

## 用法

比较两个命令：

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

不经过 shell、带 prepare/cleanup 的参数扫描，并生成 HTML 报告：

```sh
benchy -N -r 20 --param n 1,3,5 \
  --prepare 'touch /tmp/prep{n}' --cleanup 'rm /tmp/prep{n}' \
  -n 'sleep x{n}' 'python3 -c "import time; time.sleep(0.01*{n})"' \
  --html report.html --export-markdown results.md
```

CI 性能退化守卫：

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

命令按名称与基线匹配，因此请用 `-n` 设置固定的名称。退出码：`0` 成功，`1` 检测到性能退化，`2` 用法或运行错误。

提示：在 shell 模式下，测得的峰值内存是 shell 和程序中较大的那个；使用 `-N` 时就是程序本身（以及它等待的子进程）的值。

## 许可证

可任选 [Apache License 2.0](LICENSE-APACHE) 或 [MIT License](LICENSE-MIT) 使用。
