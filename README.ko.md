[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# benchy — 명령어의 실행 시간과 *메모리*를 함께 측정하고, 진짜 성능 저하만 CI에서 잡아내요

benchy는 명령어를 여러 번 실행해 통계를 계산하고 어느 쪽이 더 빠른지 알려 주는 커맨드라인 벤치마크 도구예요. 여기에 더해 실행마다 **최대 메모리 사용량**을 보여 주고, 제대로 된 통계 검정으로 **CI에서 성능 저하를 막아 주며**(우연한 노이즈로 빌드가 깨지지 않아요), 풀 리퀘스트에 첨부할 수 있는 바이올린/박스 플롯과 히스토그램이 담긴 **단일 HTML 보고서**를 만들어요.

## 핵심 기능

- **시간 옆에 최대 메모리.** Linux와 macOS에서는 자식 프로세스의 `rusage`(`wait4`)로 실행마다 최대 상주 메모리(max RSS)를 측정해서 시간 옆에 평균과 최댓값으로 보여 줘요. JSON/CSV/Markdown/HTML 내보내기에도 포함돼요. (Windows에서는 시간만 측정하고 메모리는 `n/a`로 표시해요.)
- **CI 성능 저하 감시.** `--save-baseline base.json`으로 원본 측정값을 저장해 두고, 나중에 `--compare base.json --fail-if-slower 5%`를 실행하면 명령어마다 Welch의 t-검정을 해요. *통계적으로 유의하게* 느려졌고 *그 차이가 기준보다 클 때만* 종료 코드 **1**로 끝나요. `--fail-if-more-memory 10%`는 최대 메모리에 대해 같은 일을 해요.
- **독립 실행형 HTML 보고서.** `--html report.html`은 스크립트도 CDN도 없는 파일 하나를 만들어요. 요약 표, 모든 명령어를 같은 시간 축에 그린 바이올린 + 박스 플롯(중앙값, 평균, IQR, 수염, 이상값), 최대 메모리 차트, 명령어별 히스토그램이 들어 있어요. 오프라인에서도 보이고 라이트/다크 모드를 따라가요.

## 기능

- 워밍업 실행(`-w`), 고정 실행 횟수(`-r`) 또는 자동 횟수(최소 10회, 명령어당 약 3초, `--min-runs/--max-runs/--time-budget`)
- 통계: 평균, 표준편차, 중앙값, 최소/최대, 사분위수, 이상값 탐지(Tukey 1.5×IQR), 사용자/시스템 CPU 시간
- 셸 실행(`sh -c`, Windows는 `cmd /C`, 또는 `--shell bash`)과 셸 시작 시간 자동 보정, 또는 `-N/--no-shell`로 직접 실행
- 파라미터 스윕: `--param threads 1,2,4` 또는 범위 `--param n 1..8` / `0..100:25`를 `{threads}` 자리에 대입해요. `--param`을 여러 개 주면 모든 조합을 실행해요
- `--prepare`(매 실행 전)와 `--cleanup`(각 벤치마크 후) 명령어, 파라미터 대입 지원
- 오차 전파를 포함한 상대 속도 비교
- 내보내기: `--export-json`, `--export-csv`, `--export-markdown`
- 읽기 쉬운 이름을 위한 `-n/--command-name`, `-i/--ignore-failure`, `--show-output`, `NO_COLOR` 지원

## 설치

```sh
cargo build --release
# binary: target/release/benchy   (benchy.exe on Windows)
```

## 사용법

두 명령어 비교하기:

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

셸 없이 prepare/cleanup과 함께 파라미터 스윕을 하고 HTML 보고서까지 만들기:

```sh
benchy -N -r 20 --param n 1,3,5 \
  --prepare 'touch /tmp/prep{n}' --cleanup 'rm /tmp/prep{n}' \
  -n 'sleep x{n}' 'python3 -c "import time; time.sleep(0.01*{n})"' \
  --html report.html --export-markdown results.md
```

CI 성능 저하 감시:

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

명령어는 이름으로 기준값과 짝을 맞추니 `-n`으로 고정된 이름을 붙여 주세요. 종료 코드: `0` 성공, `1` 성능 저하 감지, `2` 사용법 또는 실행 오류.

팁: 셸 모드에서는 셸과 프로그램 중 더 큰 메모리 값이 측정돼요. `-N`을 쓰면 정확히 프로그램 자체(그리고 프로그램이 기다린 자식 프로세스)의 값이에요.

## 라이선스

[Apache License 2.0](LICENSE-APACHE)과 [MIT 라이선스](LICENSE-MIT) 중 원하는 쪽을 골라 쓸 수 있어요.
