[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# benchy — コマンドの実行時間と*メモリ*を計測し、本物の性能劣化だけを CI で検出

benchy はコマンドを何度も実行して統計を計算し、どちらが速いかを教えてくれるコマンドラインのベンチマークツールです。さらに、実行ごとの**ピークメモリ**を表示し、きちんとした統計的検定で **CI の性能劣化を防ぎ**(偶然のノイズでビルドが落ちません)、プルリクエストに添付できるバイオリン/箱ひげ図とヒストグラム入りの**単一ファイルの HTML レポート**を書き出します。

## 注目の機能

- **時間の隣にピークメモリ。** Linux と macOS では子プロセスの `rusage`(`wait4` 経由)から各実行の最大常駐メモリ(max RSS)を計測し、平均と最大値を時間の横に表示します。JSON/CSV/Markdown/HTML の出力にも含まれます。(Windows では時間のみで、メモリは `n/a` と表示されます。)
- **CI の性能劣化ガード。** `--save-baseline base.json` で生の計測値を保存し、後で `--compare base.json --fail-if-slower 5%` を実行すると、コマンドごとに Welch の t 検定を行います。*統計的に有意に*遅く、*かつ*しきい値を超えて遅い場合にだけ終了コード **1** で終わります。`--fail-if-more-memory 10%` はピークメモリについて同じことを行います。
- **自己完結型 HTML レポート。** `--html report.html` はスクリプトも CDN も使わない 1 ファイルを出力します。サマリー表、全コマンドを共通の時間軸に並べたバイオリン図 + 箱ひげ図(中央値、平均、IQR、ひげ、外れ値)、ピークメモリのグラフ、コマンドごとのヒストグラムを含みます。オフラインで表示でき、ライト/ダークモードに対応します。

## 機能

- ウォームアップ実行(`-w`)、固定回数(`-r`)または自動回数(最低 10 回、コマンドあたり約 3 秒、`--min-runs/--max-runs/--time-budget`)
- 統計: 平均、標準偏差、中央値、最小/最大、四分位数、外れ値検出(Tukey 1.5×IQR)、ユーザー/システム CPU 時間
- シェル経由の実行(`sh -c`、Windows では `cmd /C`、または `--shell bash`)とシェル起動時間の自動補正、または `-N/--no-shell` で直接実行
- パラメータスイープ: `--param threads 1,2,4` や範囲 `--param n 1..8` / `0..100:25` を `{threads}` に代入。`--param` を複数指定すると全組み合わせを実行
- `--prepare`(各実行の前)と `--cleanup`(各ベンチマークの後)コマンド、パラメータ代入対応
- 誤差伝播つきの相対速度比較
- 出力: `--export-json`、`--export-csv`、`--export-markdown`
- 読みやすい名前のための `-n/--command-name`、`-i/--ignore-failure`、`--show-output`、`NO_COLOR` 対応

## インストール

```sh
cargo build --release
# binary: target/release/benchy   (benchy.exe on Windows)
```

## 使い方

2 つのコマンドを比較:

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

シェルを使わず prepare/cleanup つきでパラメータスイープし、HTML レポートも出力:

```sh
benchy -N -r 20 --param n 1,3,5 \
  --prepare 'touch /tmp/prep{n}' --cleanup 'rm /tmp/prep{n}' \
  -n 'sleep x{n}' 'python3 -c "import time; time.sleep(0.01*{n})"' \
  --html report.html --export-markdown results.md
```

CI の性能劣化ガード:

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

コマンドは名前でベースラインと照合されるので、`-n` で固定の名前を付けてください。終了コード: `0` 成功、`1` 性能劣化を検出、`2` 使い方または実行のエラー。

ヒント: シェルモードではシェルとプログラムのうち大きい方のメモリが計測されます。`-N` を使うとプログラム自身(と、それが待機した子プロセス)の値になります。

## ライセンス

[Apache License 2.0](LICENSE-APACHE) または [MIT License](LICENSE-MIT) のいずれかを選んで利用できます。
