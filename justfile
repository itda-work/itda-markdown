# itda-markdown 개발 명령. `just` 또는 `just --list` 로 목록 확인.

set shell := ["bash", "-euo", "pipefail", "-c"]

# 기본: 목록 표시
default:
    @just --list --unsorted

# 정적 검사: gofmt + go vet
check:
    @fmt=$(gofmt -l .); if [ -n "$fmt" ]; then echo "gofmt 필요:"; echo "$fmt"; exit 1; fi
    go vet ./...

# 단위 테스트 전체. ITDA_MARKDOWN_STRICT=1 — node(web 의 쪽 나눔 시험)·CommonMark 예제(spec.json)가 없으면 건너뛰지 않고 실패한다
test: node-check
    ITDA_MARKDOWN_STRICT=1 go test ./...

# test 의 선행 검사
node-check:
    @command -v node >/dev/null || { echo "node 필요: web 의 pager.js 시험"; exit 1; }

# 문법 단일본 다시 만들기: 명세(spec/*.md)의 syntax 구간 → mdsyntax/topics·completions.json.
# 명세를 고치면 돌린다 — 잊으면 TestBundleFresh 가 실패한다
syntax:
    go generate ./mdsyntax

# 렌더러 표본 다시 만들기(porting/samples/README.md). commit 은 정답을 낸 커밋 — 비면 지금 표본의 것
samples commit="":
    go run ./porting/samplegen make -commit "{{commit}}"

# Go 판이나 표본이 바뀐 뒤 나머지 정답을 모두 다시 만든다(함께 돌린다)
[parallel]
answers: goldmark-samples edges judge corpus codes charts rs-lexers spot-samples

# 표본의 입력으로 지금 Go 판을 다시 불러 견준다
samples-check:
    go run ./porting/samplegen check

# 저장소 밖 문서 폴더(in)의 .md 를 같은 형식으로 out(저장소 밖)에 적는다
samples-dir in out:
    go run ./porting/samplegen dir "{{in}}" "{{out}}"

# 브라우저용 렌더 입구: build/web/ 에 itda-markdown.wasm·.wasm.gz·wasm_exec.js·temml.min.js (scripts/build-wasm.sh)
wasm:
    scripts/build-wasm.sh

# 설치 없는 웹 뷰어: build/web/viewer/ 에 정적 번들(뷰어·share.js·base.css·글꼴·Rust 판 wasm·.gz·.br·견본) — scripts/build-web.sh. 필요한 것은 rs-wasm 과 같다.
# 띄워 보기: python3 -m http.server -d build/web/viewer 8000 → http://localhost:8000/
web:
    scripts/build-web.sh

# ---- Rust 판(crates/)

# 서식·린트
rs-check:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings

# 시험. ITDA_MARKDOWN_STRICT=1 — node(web 의 JS 시험)가 없으면 건너뛰지 않고 실패한다(test 와 같은 규칙). Pandoc 대조는 pandoc 이 있을 때만 켠다
rs-test: node-check
    ITDA_MARKDOWN_STRICT=1 cargo test
    @if command -v pandoc >/dev/null; then cargo test -p mdoc --lib -- --ignored inline_math_like_pandoc; else echo "건너뜀: pandoc 이 없어 inline_math_like_pandoc 을 돌리지 않음"; fi

# 표본과 정답의 답을 지금 Rust 판의 결과로 다시 쓰고 시험을 돌린다(porting/README.md). 입력은 그대로 두고 다른 줄의 답만 바꾼다. 결과를
# 일부러 바꾼 뒤 돌리고 `git diff` 로 뜻한 것만 바뀌었는지 본다. 기록할 때의 실패는 넘긴다 — 아직 옛 답을 읽는 시험이 있고, 마지막 시험이 본다
record: rs-syntax
    -PORT_SAMPLES_RECORD=1 cargo test --locked --release --no-fail-fast --lib --tests --workspace --exclude port-samples --exclude wasm
    PORT_SAMPLES_RECORD=1 cargo test --locked --release -p mdoc --lib -- --ignored --exact spot_samples::matches_go_on_every_line_of_big_docs
    just rs-test

# 무작위 글로 보는 성질 시험을 릴리스 빌드로. 개발 빌드에서 수를 줄인 것(testkit::cases)을 Go 시험과 같은 수로 본다. CI 의 rust-wasm 잡도 돌린다
rs-props:
    cargo test --locked --release -p mdoc --lib -- nesting_test textprop_test linkify footnote_combos

# 문법 단일본 다시 만들기의 Rust 판(crates/syntaxgen). just syntax 와 같은 파일을 쓴다
rs-syntax:
    cargo run --locked -q -p syntaxgen

# 브라우저용 렌더 입구의 Rust 판: build/web-rs/ (scripts/build-wasm-rs.sh). wasm32-unknown-unknown 대상과 Cargo.lock 과 같은 판의 wasm-bindgen 명령이 필요하다
rs-wasm:
    scripts/build-wasm-rs.sh

# 그 wasm 을 만들어 node 에서 네이티브 Rust 판과 견준다. 일부러 죽는 시험용 판(build/web-rs-fail/)도 만든다
rs-wasm-test: node-check rs-wasm
    scripts/build-wasm-rs.sh --fail-on-purpose
    cargo test --locked --release -p wasm -- --include-ignored

# 두 판의 wasm 을 한 node 에 올려 표본의 원문과 지어낸 옵션 n 개로 견준다
rs-wasm-go seed n: node-check wasm rs-wasm
    node porting/wasmcmp/compare.cjs "{{seed}}" "{{n}}" build/web/wasm_exec.js build/web build/web-rs porting/samples/mdoc.Render.jsonl porting/samples/page.RenderViewOpts.jsonl

# 경계를 겨눈 표본(porting/edges)을 지금 Go 판으로 다시 만든다(porting/edges/README.md)
edges:
    go run ./porting/edgegen make

# 그림 읽개의 정답(porting/judge)을 다시 만든다 — 판정기 시험(TestJudgeBoundaryProperties)이 지어낸 원문, 읽개만 부르는 시험의 원문
# (porting/edges 에서 읽는다)과 그 답(porting/judge/README.md)
judge: edges
    ITDA_JUDGE_ANSWERS=make go test ./diagram/er ./diagram/state ./diagram/classdiag ./diagram/sequence -run '^TestJudgeBoundaryProperties$' -count=1

# 무작위 흐름도 300개의 원문과 그린 결과의 지문(porting/corpus)을 다시 만든다(porting/corpus/README.md)
corpus:
    ITDA_CORPUS=make go test ./diagram/flowchart -run '^TestCorpusAnswers$' -count=1

# 고르지 않은 원문까지 모두 두 판의 읽개로 견준다. dir 은 저장소 밖의 있는 폴더(절대 경로)
judge-all dir:
    ITDA_JUDGE_ANSWERS="{{dir}}" go test ./diagram/er ./diagram/state ./diagram/classdiag ./diagram/sequence -run '^TestJudgeBoundaryProperties$' -count=1
    JUDGE_DIR="{{dir}}" cargo test --release -p diagram --lib -- --ignored --nocapture judge_answers_in_dir

# crates/goldmark 의 정답(Go goldmark 의 지문)·시험 자료·글자 표를 다시 만든다(porting/goldmarkgen/README.md)
goldmark-samples:
    go run ./porting/goldmarkgen tables
    go run ./porting/goldmarkgen testdata
    go run ./porting/goldmarkgen make

# 지금 Go goldmark 의 결과를 그 정답과 견준다
goldmark-check:
    go run ./porting/goldmarkgen check

# 고친 글 n 개를 만들어 Go 와 Rust 의 goldmark 를 견준다. dir 은 저장소 밖의 있는 폴더
goldmark-fuzz seed n dir:
    go run ./porting/goldmarkgen fuzz "{{seed}}" "{{n}}" "{{dir}}"
    GOLDMARK_FUZZ_DIR="{{dir}}" cargo test --release -p goldmark --test samples -- --ignored --nocapture

# 머리말·폴더 기본값·YAML 을 지어낸 글 n 묶음과 소수 20n 개로 Go 와 Rust 를 견준다. dir 은 저장소 밖의 있는 폴더
meta-fuzz seed n dir:
    go run ./porting/edgegen fuzz "{{seed}}" "{{n}}" "{{dir}}"
    META_FUZZ_DIR="{{dir}}" cargo test --release -p yaml -p mdoc -p diagram matches_go_on_fuzz -- --ignored --nocapture

# 고친 글 n 개를 만들어 Go 와 Rust 의 mdoc 을 견준다. dir 은 저장소 밖의 폴더
mdoc-fuzz seed n dir:
    go run ./porting/samplegen fuzz "{{seed}}" "{{n}}" "{{dir}}"
    MDOC_SAMPLES_DIR="{{dir}}" cargo test --release -p mdoc --lib -- --ignored --nocapture samples_in_dir

# Go 시험이 공개 함수에 넣은 입력을 고르지 않고 두 판으로 견준다. 표본(porting/samples)은 시험마다 수와 크기를 제한하지만 여기서는 풀고, 큰
# 입력도 거둔다. 표본을 읽는 시험이 그 폴더를 대신 읽는다(crates/port-samples). 입력만으로 같은 결과가 나오지 않는 것은 빠지고 dir 의 tests.tsv
# 에 적힌다. 커밋한 상태에서 돌린다. dir 은 저장소 밖의 폴더
go-all dir:
    go run ./porting/samplegen make -commit HEAD -max 1000000 -bytes 4000000000 -args 4194304 -out "{{dir}}"
    PORT_SAMPLES_DIR="{{absolute_path(dir)}}" cargo test --locked --release --no-fail-fast -p port-samples -p text-width -p texmath -p mdsyntax -p diagram -p page -p cli -- --nocapture
    PORT_SAMPLES_DIR="{{absolute_path(dir)}}" cargo test --locked --release --no-fail-fast -p mdoc --lib --test meta_samples --test charts -- --nocapture samples::render_samples samples::render_toc_samples samples::container_names samples::parse_samples samples::table_ matches_samples sample_functions constants frontmatter_schema meta_values resolve severity tidy normalize

# 테마·폴더 기본값·회사 테마·View JSON 의 입력 n 묶음을 지어내 Go 와 Rust 의 page 를 견준다. dir 은 저장소 밖의 있는 폴더.
# -d=fmahash=n 은 곱셈·덧셈을 합치지 않게 한다(porting/samplegen/fma.go). 그 값이 빌드에 내는 기록은 실패했을 때만 보인다
page-fuzz seed n dir:
    GSHS_LOGFILE=/dev/null go build -gcflags=all=-d=fmahash=n -o "{{dir}}/pagegen" ./porting/pagegen > "{{dir}}/build.log" 2>&1 || { tail -n 40 "{{dir}}/build.log"; exit 1; }
    "{{dir}}/pagegen" "{{seed}}" "{{n}}" "{{dir}}"
    PAGE_FUZZ_DIR="{{dir}}" cargo test --release -p page --lib -- --ignored --nocapture matches_go_on_fuzz

# 지어낸 인자 n 묶음으로 명령줄 도구의 Go 판과 Rust 판을 나란히 돌려 출력과 끝난 꼴을 견준다. dir 은 저장소 밖의 있는 폴더
cli-fuzz seed n dir:
    GSHS_LOGFILE=/dev/null go build -gcflags=all=-d=fmahash=n -o "{{dir}}/cli-go" ./cmd/itda-markdown > "{{dir}}/build.log" 2>&1 || { tail -n 40 "{{dir}}/build.log"; exit 1; }
    cargo build --release -p cli
    go run ./porting/clicmp "{{seed}}" "{{n}}" "{{dir}}" "{{dir}}/cli-go" target/release/itda-markdown

# 코드 블록과 판서 색칠의 정답을 지금 Go 판으로 다시 만든다(porting/codes/README.md)
codes:
    go run ./porting/codegen make

# 되는대로 만든 입력 n 묶음으로 Go 와 Rust 의 코드 블록·판서 색칠을 견준다. dir 은 저장소 밖의 있는 폴더
code-fuzz seed n dir:
    go run ./porting/codegen fuzz "{{seed}}" "{{n}}" "{{dir}}"
    MDOC_CODE_FUZZ_DIR="{{dir}}" cargo test --release -p mdoc --lib -- --ignored --nocapture go_fuzz

# 차트·KPI 의 정답을 지금 Go 판으로 다시 만든다(porting/charts/README.md). porting/samples 가 바뀌어도 다시 만든다
charts:
    go run ./porting/chartgen make

# 되는대로 만든 문서 n 개로 Go 와 Rust 의 차트·KPI 를 견준다. dir 은 저장소 밖의 있는 폴더
chart-fuzz seed n dir:
    go run ./porting/chartgen fuzz "{{seed}}" "{{n}}" "{{dir}}"
    MDOC_CHART_FUZZ_DIR="{{dir}}" cargo test --release -p mdoc --lib --test charts -- --ignored --nocapture fuzz

# mdoc 의 자리 찾기(InsertSpotAt·NotesAt 등)를 글의 모든 줄에서 부른 정답을 다시 만든다(porting/spotgen/README.md)
spot-samples:
    go run ./porting/spotgen make

# 큰 글까지 두 판의 자리 찾기를 그 정답과 견준다
spot-check:
    go run ./porting/spotgen check all
    cargo test --release -p mdoc --lib -- --include-ignored --nocapture matches_go_on_every_line

# 고친 글 n 개를 만들어 Go 와 Rust 의 자리 찾기를 견준다. dir 은 저장소 밖의 있는 폴더
spot-fuzz seed n dir:
    go run ./porting/spotgen fuzz "{{seed}}" "{{n}}" "{{dir}}"
    SPOT_FUZZ_DIR="{{dir}}" cargo test --release -p mdoc --lib -- --ignored --nocapture matches_go_on_fuzz

# Go 판에서 뽑는 표를 다시 만든다(porting/rsdata)
rs-data:
    go run ./porting/rsdata xml crates/texmath/src/tables.rs
    go run ./porting/rsdata chroma crates/highlight/src/rules.txt
    go run ./porting/rsdata mdoc crates/mdoc/src/tables.rs

# 코드 색칠의 정답을 다시 만든다(porting/lexers, 1~2분). 프로세스 셋으로 나눠 돌린다
rs-lexers:
    mkdir -p build
    go build -o build/rsdata ./porting/rsdata
    build/rsdata lex-inputs porting/samples porting/lexers/inputs.jsonl
    build/rsdata lex-names porting/lexers/inputs.jsonl porting/lexers/names.tsv
    build/rsdata lex porting/lexers/inputs.jsonl build/tokens.0 0/3 & a=$!; \
    build/rsdata lex porting/lexers/inputs.jsonl build/tokens.1 1/3 & b=$!; \
    build/rsdata lex porting/lexers/inputs.jsonl build/tokens.2 2/3 && wait $a && wait $b
    cat build/tokens.0 build/tokens.1 build/tokens.2 > porting/lexers/tokens.tsv
