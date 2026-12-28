#!/usr/bin/env bash
# 브라우저용 렌더 입구의 Rust 판(crates/wasm)을 만든다 — just rs-wasm 이 부른다. Go 판은 scripts/build-wasm.sh 그대로다.
#   scripts/build-wasm-rs.sh [--fail-on-purpose]
# 결과(커밋하지 않음 — .gitignore 의 build/): build/web-rs/ 아래
#   itda-markdown.wasm          wasm-bindgen 을 거친 wasm
#   itda-markdown.wasm.gz       gzip -9 -n
#   itda-markdown-bindgen.js    wasm-bindgen 이 만든 이음매. 부를 때마다 새 인스턴스를 만들 수 있게 함수로 감쌌다(전역 ItdaMarkdownBindgen)
#   itda-markdown-rs.js         받침이자 로더(web/viewer/ 그대로)
#   temml.min.js                texmath/temml/temml.min.js 그대로
# --fail-on-purpose 는 일부러 죽는 길을 넣은 시험용 판을 build/web-rs-fail/ 에 만든다. 배포물로 쓰지 않는다.
#
# wasm-bindgen 명령은 Cargo.lock 의 wasm-bindgen 과 판이 같아야 한다. 다르면 멈춘다.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=build/web-rs
FEATURES=()
case "${1:-}" in
  "") ;;
  --fail-on-purpose) OUT=build/web-rs-fail; FEATURES=(--features fail-on-purpose) ;;
  *) echo "모르는 인자: $1" >&2; exit 2 ;;
esac

WANT=$(awk '$0 == "name = \"wasm-bindgen\"" { getline; gsub(/version = |"/, ""); print }' Cargo.lock)
if [ -z "$WANT" ]; then echo "Cargo.lock 에서 wasm-bindgen 의 판을 찾지 못함" >&2; exit 1; fi
BINDGEN=${WASM_BINDGEN:-$(command -v wasm-bindgen || echo "$HOME/.cargo/bin/wasm-bindgen")}
HAVE=$("$BINDGEN" --version 2>/dev/null | awk '{ print $2 }') || HAVE=""
if [ "$HAVE" != "$WANT" ]; then
  echo "wasm-bindgen 명령의 판이 Cargo.lock 과 다름: 명령 ${HAVE:-없음}($BINDGEN), Cargo.lock $WANT" >&2
  echo "맞는 판 깔기: cargo install wasm-bindgen-cli --version $WANT --locked" >&2
  exit 1
fi

# 커밋: 작업 트리가 깨끗하지 않으면 -dirty 를 붙인다. git 이 없으면 비운다(scripts/build-wasm.sh 와 같다)
COMMIT=""
if git rev-parse --git-dir >/dev/null 2>&1; then
  COMMIT=$(git rev-parse --short=12 HEAD)
  if [ -n "$(git status --porcelain)" ]; then COMMIT="$COMMIT-dirty"; fi
fi
TOOLCHAIN=$(rustc --version | awk '{ print $1 " " $2 }')

ITDA_MARKDOWN_COMMIT="$COMMIT" ITDA_MARKDOWN_TOOLCHAIN="$TOOLCHAIN" \
  cargo build --locked --profile wasm --target wasm32-unknown-unknown -p wasm ${FEATURES[@]+"${FEATURES[@]}"}
BUILT=${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm/wasm.wasm

mkdir -p "$OUT"
# 임시 이름에 다 쓴 뒤 옮긴다 — 중간에 끊겨도 잘린 파일이 남지 않게
trap 'rm -rf "$OUT"/*.tmp' EXIT
"$BINDGEN" --target no-modules --no-typescript --remove-producers-section --remove-name-section \
  --out-dir "$OUT/bindgen.tmp" --out-name itda-markdown "$BUILT"
# 일부러 죽는 길이 배포물에 들지 않았는지 본다
if [ ${#FEATURES[@]} -eq 0 ] && grep -q itdaMarkdownFail "$OUT/bindgen.tmp/itda-markdown_bg.wasm"; then
  echo "배포물에 시험용 길(fail-on-purpose)이 들었음" >&2; exit 1
fi
# Chrome 은 주 스레드에서 8MB 넘는 모듈의 인스턴스를 바로 만들지 못한다 — 넘으면 죽은 뒤의 복구(itda-markdown-rs.js)가 안 된다
SIZE=$(wc -c < "$OUT/bindgen.tmp/itda-markdown_bg.wasm" | tr -d ' ')
if [ "$SIZE" -gt 8388608 ]; then
  echo "wasm 이 너무 큼: $SIZE 바이트(한도 8388608). Chrome 이 주 스레드에서 인스턴스를 다시 만들지 못해, 한 번 죽으면 되살아나지 않는다" >&2; exit 1
fi
# 이음매가 제 주소를 읽는 자리를 뺀다. 부를 때마다 돌아 주소가 about:srcdoc 같은 문서에서는 던지는데, 로더는 늘 모듈을 넘겨 쓸 일이 없다
SELF_URL="    if (typeof document !== 'undefined' && document.currentScript !== null) {
        script_src = new URL(document.currentScript.src, location.href).toString();
    }
"
GLUE=$(cat "$OUT/bindgen.tmp/itda-markdown.js")
BARE=${GLUE/"$SELF_URL"/}
if [ "$BARE" = "$GLUE" ] || [[ $BARE == *currentScript* ]]; then
  echo "wasm-bindgen 이 낸 이음매의 꼴이 예상과 다름: document.currentScript 를 읽는 자리를 빼지 못함(scripts/build-wasm-rs.sh 의 SELF_URL)" >&2; exit 1
fi
mv "$OUT/bindgen.tmp/itda-markdown_bg.wasm" "$OUT/itda-markdown.wasm.tmp"
gzip -9 -n -c "$OUT/itda-markdown.wasm.tmp" > "$OUT/itda-markdown.wasm.gz.tmp"
{
  echo '// wasm-bindgen 이 만든 이음매 — scripts/build-wasm-rs.sh. 손으로 고치지 않는다.'
  echo 'globalThis.ItdaMarkdownBindgen = function () {'
  printf '%s\n' "$BARE"
  echo 'return wasm_bindgen;'
  echo '};'
} > "$OUT/itda-markdown-bindgen.js.tmp"
cp web/viewer/itda-markdown-rs.js "$OUT/itda-markdown-rs.js.tmp"
cp texmath/temml/temml.min.js "$OUT/temml.min.js.tmp"
for f in itda-markdown.wasm itda-markdown.wasm.gz itda-markdown-bindgen.js itda-markdown-rs.js temml.min.js; do mv -f "$OUT/$f.tmp" "$OUT/$f"; done
echo "==> $OUT/itda-markdown.wasm $(wc -c < "$OUT/itda-markdown.wasm" | tr -d ' ') bytes, .gz $(wc -c < "$OUT/itda-markdown.wasm.gz" | tr -d ' ') bytes ($TOOLCHAIN, commit ${COMMIT:-없음})"
