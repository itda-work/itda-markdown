# itda-markdown 개발 명령. `just` 또는 `just --list` 로 목록 확인.

set shell := ["bash", "-euo", "pipefail", "-c"]

# 기본: 목록 표시
default:
    @just --list --unsorted

# 서식·린트
check:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings

# 시험. ITDA_MARKDOWN_STRICT=1 — node(web 의 JS 시험)가 없으면 건너뛰지 않고 실패한다. Pandoc 대조는 pandoc 이 있을 때만 켠다
test: node-check
    ITDA_MARKDOWN_STRICT=1 cargo test
    @if command -v pandoc >/dev/null; then cargo test -p mdoc --lib -- --ignored inline_math_like_pandoc; else echo "건너뜀: pandoc 이 없어 inline_math_like_pandoc 을 돌리지 않음"; fi

# test 의 선행 검사
node-check:
    @command -v node >/dev/null || { echo "node 필요: web 의 pager.js 시험"; exit 1; }

# 문법 단일본 다시 만들기: 명세(spec/*.md)의 syntax 구간 → mdsyntax/topics·completions.json(crates/syntaxgen).
# 명세를 고치면 돌린다 — 잊으면 시험 bundle_fresh 가 실패한다
syntax:
    cargo run --locked -q -p syntaxgen

# 표본과 정답의 답을 지금 결과로 다시 쓰고 시험을 돌린다(porting/README.md). 입력은 그대로 두고 다른 줄의 답만 바꾼다. 결과를 일부러 바꾼
# 뒤 돌리고 `git diff` 로 뜻한 것만 바뀌었는지 본다. 기록할 때의 실패는 넘긴다 — 아직 옛 답을 읽는 시험이 있고, 마지막 시험이 본다
record: syntax
    -PORT_SAMPLES_RECORD=1 cargo test --locked --release --no-fail-fast --lib --tests --workspace --exclude port-samples --exclude wasm
    PORT_SAMPLES_RECORD=1 cargo test --locked --release -p mdoc --lib -- --ignored --exact spot_samples::matches_go_on_every_line_of_big_docs
    just test

# 무작위 글로 보는 성질 시험을 릴리스 빌드로. 개발 빌드에서 수를 줄인 것(testkit::cases)을 줄이지 않고 본다. CI 의 rust-wasm 잡도 돌린다
props:
    cargo test --locked --release -p mdoc --lib -- nesting_test textprop_test linkify footnote_combos

# 큰 글까지 자리 찾기를 그 정답과 견준다(porting/spotgen/README.md)
spot-check:
    cargo test --release -p mdoc --lib -- --include-ignored --nocapture matches_go_on_every_line

# 브라우저용 렌더 입구: build/web-rs/ (scripts/build-wasm-rs.sh). wasm32-unknown-unknown 대상과 Cargo.lock 과 같은 판의 wasm-bindgen 명령이 필요하다
wasm:
    scripts/build-wasm-rs.sh

# 그 wasm 을 만들어 node 에서 네이티브 판과 견준다. 일부러 죽는 시험용 판(build/web-rs-fail/)도 만든다
wasm-test: node-check wasm
    scripts/build-wasm-rs.sh --fail-on-purpose
    cargo test --locked --release -p wasm -- --include-ignored

# 설치 없는 웹 뷰어: build/web/viewer/ 에 정적 번들(뷰어·share.js·base.css·글꼴·wasm·.gz·.br·견본) — scripts/build-web.sh. 필요한 것은 wasm 과 같다.
# 띄워 보기: python3 -m http.server -d build/web/viewer 8000 → http://localhost:8000/
web:
    scripts/build-web.sh
