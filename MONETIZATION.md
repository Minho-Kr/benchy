# Monetization — benchy

## English

**Who pays:** teams that care about performance in CI (backend, CLI, compiler, game-tools and embedded teams), consultants who write performance reports for clients, and companies that cannot use copyleft tools in their internal pipelines.

**Model:** free CLI for individuals (time + memory, exports, HTML report) plus a paid **benchy Pro** license per team, sold as a one-time license or yearly subscription (e.g. via Gumroad or Lemon Squeezy). Optional GitHub Sponsors for individual supporters.

**Suggested price:** around USD 49 one-time per developer, or around USD 199 per team per year for Pro. These are starting points to test, not researched numbers.

**Pro ideas:**
1. **Trend history:** store every CI run in a small local database and render a trend chart across commits in the HTML report (spot slow drifts that a single baseline comparison misses).
2. **PR comment bot / CI action:** a ready-made CI step that posts the Markdown comparison table and the HTML report link to the pull request.
3. **Deeper profiling:** CPU-pinning, cache-drop helpers, hardware counters (instructions, cache misses on Linux perf) and Windows peak-memory support.

**To do before launch (your steps):**
- [ ] Check the license terms of every dependency (`cargo tree`, crate pages) — all are MIT/Apache-2.0 today.
- [ ] Test on macOS and Windows (only Linux was tested so far; Windows shows memory as n/a).
- [ ] Decide price and store (Gumroad / Lemon Squeezy / own site); check their current fees yourself.
- [ ] Write a short EULA for the Pro build and add it to the download.
- [ ] Record a short demo GIF of the CI guard failing a pull request.
- [ ] Set up release builds for Linux, macOS (Intel + Apple Silicon) and Windows.
- [ ] Prepare a landing page with the HTML report as a live example.

## 한국어

**누가 돈을 내나요:** CI에서 성능을 중요하게 보는 팀(백엔드, CLI, 컴파일러, 게임 도구, 임베디드 팀), 고객에게 성능 보고서를 써 주는 컨설턴트, 사내 파이프라인에 카피레프트 도구를 쓸 수 없는 회사예요.

**모델:** 개인용 무료 CLI(시간 + 메모리, 내보내기, HTML 보고서)에 팀 단위 유료 **benchy Pro** 라이선스를 더해요. 일회성 라이선스나 연간 구독으로 판매해요(예: Gumroad, Lemon Squeezy). 개인 후원자를 위한 GitHub Sponsors도 선택 사항이에요.

**추천 가격:** Pro는 개발자당 일회성 약 49달러, 또는 팀당 연 약 199달러 정도에서 시작해 보세요. 조사된 숫자가 아니라 시험해 볼 출발점이에요.

**Pro 아이디어:**
1. **추세 기록:** CI 실행 결과를 작은 로컬 데이터베이스에 저장하고, 커밋별 추세 차트를 HTML 보고서에 그려요(한 번의 기준값 비교로는 놓치는 느린 성능 저하를 찾아요).
2. **PR 댓글 봇 / CI 액션:** 마크다운 비교 표와 HTML 보고서 링크를 풀 리퀘스트에 자동으로 남기는 CI 단계를 제공해요.
3. **더 깊은 프로파일링:** CPU 고정, 캐시 비우기 도우미, 하드웨어 카운터(Linux perf의 명령어 수, 캐시 미스), Windows 최대 메모리 지원.

**출시 전 할 일 (직접 하실 일):**
- [ ] 모든 의존성의 라이선스 조건을 확인하세요(`cargo tree`, crate 페이지). 현재는 모두 MIT/Apache-2.0이에요.
- [ ] macOS와 Windows에서 테스트하세요(지금까지는 Linux에서만 테스트했고, Windows에서는 메모리가 n/a로 표시돼요).
- [ ] 가격과 판매처(Gumroad / Lemon Squeezy / 자체 사이트)를 정하고, 현재 수수료는 직접 확인하세요.
- [ ] Pro 빌드용 짧은 최종 사용자 라이선스(EULA)를 작성해 다운로드에 포함하세요.
- [ ] CI 감시가 풀 리퀘스트를 실패시키는 짧은 데모 GIF를 녹화하세요.
- [ ] Linux, macOS(Intel + Apple Silicon), Windows용 릴리스 빌드를 준비하세요.
- [ ] HTML 보고서를 실제 예시로 보여 주는 랜딩 페이지를 준비하세요.
