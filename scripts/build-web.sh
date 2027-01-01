#!/usr/bin/env bash
# 설치 없는 웹 뷰어의 정적 번들을 만든다 — just web 이 부른다(itda-work/itda-hyve#577 2b).
#   scripts/build-web.sh
# 먼저 scripts/build-wasm-rs.sh 로 build/web-rs/ 의 wasm 산출물(Rust 판)을 만들고, build/web/viewer/ 에 다음을 모은다(커밋하지 않음 — .gitignore 의 build/):
#   index.html·viewer.js·viewer.css·itda-markdown-rs.js   web/viewer/ 그대로
#   base.css·pager.js·slides.js·codecopy.js·codelines.js·lightbox.js·share.js·share.css web/ 그대로(공유 화면과 같은 파일 — 뷰어는 share.js 의 그리기를 쓴다)
#   fonts/*.woff2·fonts/OFL-Pretendard.txt·LICENSE-Lucide.txt
#   LICENSE-Temml.txt(temml.min.js — texmath/temml/LICENSE, MIT)
#   LICENSES.txt   wasm 에 든 남의 코드의 사용권 전문 — 옮겨 적은 코드·표(THIRD-PARTY.md)와 크레이트(Cargo.lock 의 판에 든 파일)
#   LICENSE-Rust.html   wasm 에 든 Rust 표준 라이브러리의 고지(rustc 에 딸린 것)
#   itda-markdown.wasm·.wasm.gz·.wasm.br·itda-markdown-bindgen.js·temml.min.js   build/web-rs/ 의 산출물(.br 은 여기서 brotli -q 11 로)
#   samples/*.md·samples/index.json   저장소의 견본 셋(아래 SAMPLES — 사용자 데이터·비공개 이슈 링크가 없는 것)
# 같은 입력이면 같은 바이트다(컴파일러·wasm-bindgen·gzip·brotli 가 같은 판일 때). brotli 가 없으면 .br 없이 만들고 알린다.
# 띄워 보기: python3 -m http.server -d build/web/viewer 8000 → http://localhost:8000/ (그 서버는 .br·.gz 를 Content-Encoding 으로 내지 않는다 — 원본 .wasm 을 받는다)
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/build-wasm-rs.sh
BUILT=build/web-rs
OUT=build/web/viewer
# 지난 번들의 남은 파일(이름이 바뀐 견본 등)이 섞이지 않게 비우고 다시 만든다 — build/ 아래만 지운다
rm -rf "$OUT"
mkdir -p "$OUT/fonts" "$OUT/samples"
cp web/viewer/index.html web/viewer/viewer.js web/viewer/viewer.css "$OUT/"
cp web/base.css web/pager.js web/slides.js web/codecopy.js web/codelines.js web/lightbox.js web/share.js web/share.css web/LICENSE-Lucide.txt "$OUT/"
cp web/fonts/*.woff2 web/fonts/OFL-Pretendard.txt "$OUT/fonts/"
cp "$BUILT"/itda-markdown.wasm "$BUILT"/itda-markdown.wasm.gz "$BUILT"/itda-markdown-bindgen.js "$BUILT"/itda-markdown-rs.js "$BUILT"/temml.min.js "$OUT/"
# 고지 없이 싣지 않는다 — 찾지 못하면 멈춘다
license() { # <이름> <파일…>
  local name=$1 f
  shift
  for f in "$@"; do
    if [ ! -s "$f" ]; then echo "사용권 파일을 찾지 못함: $name ($f)" >&2; return 1; fi
    printf '==== %s — %s\n\n' "$name" "$(basename "$f")"
    cat "$f"
    printf '\n\n'
  done
}
CRATES=$(cargo tree --locked -p wasm --target wasm32-unknown-unknown -e normal,no-proc-macro --prefix none -f '{p}' | awk '!/\(\// { print $1 "-" substr($2, 2) }' | LC_ALL=C sort -u)
if [ -z "$CRATES" ]; then echo "wasm 에 든 크레이트를 찾지 못함" >&2; exit 1; fi
{
  license "itda-markdown" LICENSE
  license "goldmark" crates/goldmark/LICENSE-goldmark
  license "chroma" crates/highlight/LICENSE-chroma.txt
  license "Go" licenses/go/LICENSE
  license "go-runewidth" licenses/go-runewidth/LICENSE
  license "uax29" licenses/uax29/LICENSE
  license "yaml.v3" licenses/yaml.v3/LICENSE licenses/yaml.v3/NOTICE licenses/yaml.v3/LICENSE-APACHE-2.0.txt
  license "Unicode" licenses/unicode/Unicode-3.0.txt
  for c in $CRATES; do
    # MIT 로 쓴다. 파일 이름은 크레이트마다 LICENSE-MIT 이거나 LICENSE 다
    found=""
    for f in "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$c"/LICENSE-MIT "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$c"/LICENSE; do
      if [ -f "$f" ]; then found=$f; break; fi
    done
    license "$c" "${found:-$c/LICENSE}"
  done
} > "$OUT/LICENSES.txt"
RUST_NOTICE=$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html
if [ ! -s "$RUST_NOTICE" ]; then echo "Rust 표준 라이브러리의 고지를 찾지 못함($RUST_NOTICE)" >&2; exit 1; fi
cp "$RUST_NOTICE" "$OUT/LICENSE-Rust.html"
cp texmath/temml/LICENSE "$OUT/LICENSE-Temml.txt"
if command -v brotli >/dev/null 2>&1; then
  brotli -q 11 -c "$OUT/itda-markdown.wasm" > "$OUT/itda-markdown.wasm.br"
else
  echo "알림: brotli 가 없어 itda-markdown.wasm.br 없이 만든다" >&2
fi
# 견본: <저장소 경로>|<번들 이름>|<고르기 글>. 고르기 글에 | 와 " 를 쓰지 않는다(아래 JSON 을 손으로 짓는다)
SAMPLES=(
  "mdoc/testdata/report.md|report.md|보고서 — 표·그림·목차"
  "mdoc/testdata/math.md|math.md|수식 — 재무 지표와 통계"
  "spec/samples/charts-guide.md|charts-guide.md|차트 — 안내서 예제"
)
{
  printf '['
  sep=""
  for s in "${SAMPLES[@]}"; do
    IFS='|' read -r from name label <<<"$s"
    cp "$from" "$OUT/samples/$name"
    printf '%s\n  {"file": "%s", "label": "%s"}' "$sep" "$name" "$label"
    sep=","
  done
  printf '\n]\n'
} > "$OUT/samples/index.json"
echo "==> $OUT ($(find "$OUT" -type f | wc -l | tr -d ' ') 파일)"
for f in itda-markdown.wasm itda-markdown.wasm.gz itda-markdown.wasm.br; do
  if [ -f "$OUT/$f" ]; then echo "    $f $(wc -c < "$OUT/$f" | tr -d ' ') bytes"; fi
done
