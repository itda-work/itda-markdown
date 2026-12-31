# 제3자 구성 요소

이 저장소가 쓰거나 함께 배포하는 남의 코드·자원과 그 사용권이다. Go 모듈은 `go.mod` 의 판이고, 사용권은 모듈 캐시
(`go mod download -json <모듈>@<판>` 의 `Dir`)의 사용권 파일을 열어 확인했다(2026-11-02).

## Go 모듈 — 직접 의존(`go.mod` 첫 require)

| 모듈 | 판 | 사용권 | 쓰는 곳 |
|---|---|---|---|
| `github.com/alecthomas/chroma/v2` | v2.23.1 | MIT(`COPYING`) | 코드 블록 구문 강조(mdoc) |
| `github.com/dop251/goja` | v0.0.0-20260826204918-8f1c0696a37b | MIT(`LICENSE`) | Temml 을 돌리는 JS 엔진(texmath) |
| `github.com/mattn/go-runewidth` | v0.0.19 | MIT(`LICENSE`) | 글자 너비(mdoc) |
| `github.com/yuin/goldmark` | v1.8.6 | MIT(`LICENSE`) | CommonMark·GFM 파서(mdoc) |
| `golang.org/x/net` | v0.62.0 | BSD-3-Clause(`LICENSE`) | 시험 전용(HTML 파싱 대조 — `mdoc/{textprop,nesting,security}_test.go`), 배포물에 없음 |
| `gopkg.in/yaml.v3` | v3.0.1 | MIT 와 Apache-2.0(`LICENSE` — 파일마다 둘 중 하나) | frontmatter·`_metadata.yml`(mdoc) |

## Go 모듈 — 간접 의존(빌드에 들어가는 것)

| 모듈 | 판 | 사용권 |
|---|---|---|
| `github.com/clipperhouse/uax29/v2` | v2.6.0 | MIT |
| `github.com/dlclark/regexp2` | v1.11.5 | MIT |
| `github.com/dlclark/regexp2/v2` | v2.5.2 | MIT |
| `github.com/go-sourcemap/sourcemap` | v2.1.3+incompatible | BSD-2-Clause |
| `github.com/google/pprof` | v0.0.0-20230207041349-798e818bf904 | Apache-2.0 |
| `golang.org/x/text` | v0.43.0 | BSD-3-Clause |

시험에서만 쓰는 모듈(`go list -m all` 의 나머지 — goldmark 의 `testutil` 이 끌어오는 것 등)은 배포물에 들어가지 않는다.

## Rust 크레이트 — 직접 의존(`Cargo.toml` 의 `workspace.dependencies`)

| 크레이트 | 사용권 | 쓰는 곳 |
|---|---|---|
| `memchr` | Unlicense 또는 MIT(MIT 로 쓴다) | 바이트·글 찾기(`crates/goldmark`) |
| `regex` | MIT 또는 Apache-2.0 | 자동 링크·HTML 블록(`crates/goldmark`), 그림 문장 읽기(`crates/diagram`) |
| `serde_json` | MIT 또는 Apache-2.0 | 표본 읽기(`crates/port-samples`, `crates/goldmark` 의 시험 — 시험 전용) |
| `base64` | MIT 또는 Apache-2.0 | 표본의 UTF-8 아닌 글(`crates/port-samples`, `crates/goldmark` 의 시험 — 시험 전용) |
| `roxmltree` | MIT 또는 Apache-2.0 | 그린 SVG 를 XML 로 읽어 보기(`crates/diagram` 의 시험 전용) |
| `rquickjs` | MIT | Temml 을 돌리는 JS 실행기(`crates/texmath` 네이티브 판). `rquickjs-sys` 가 QuickJS(quickjs-ng, MIT — 크레이트 안 `quickjs/LICENSE`)의 C 소스를 함께 싣고 빌드한다 |
| `js-sys` · `wasm-bindgen` | MIT 또는 Apache-2.0 | 페이지의 Temml 부르기(`crates/texmath` wasm 판), 렌더 시각(`crates/page` wasm 판 — `js-sys` 만), 브라우저용 렌더 입구(`crates/wasm`). 그 배포물의 `itda-markdown-bindgen.js` 는 `wasm-bindgen` 명령(같은 사용권)이 만든 것이다 |
| `fancy-regex` | MIT | 코드 색칠 규칙의 정규식(`crates/highlight`) |
| `rustix` | MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception 가운데 하나(MIT 로 쓴다) | 사용자 테마 폴더에 가둔 파일 연산(`crates/page` 유닉스 판) |

## Rust 크레이트 — 간접 의존

`cargo tree --locked -p <크레이트> -e normal --target <대상>` 로 본 것이다. 사용권은 크레이트가 적은 것이다.

| 끌어오는 것 | 크레이트 | 사용권 |
|---|---|---|
| `fancy-regex`·`regex` | `regex-automata`·`regex-syntax` | MIT 또는 Apache-2.0 |
| `fancy-regex` | `bit-set`·`bit-vec` | MIT 또는 Apache-2.0 |
| `fancy-regex`·`regex` | `aho-corasick`·`memchr` | Unlicense 또는 MIT — MIT 로 쓴다 |
| `rquickjs` | `rquickjs-core`·`rquickjs-sys` | MIT |
| `rquickjs` | `hashbrown`·`allocator-api2`·`equivalent` | MIT 또는 Apache-2.0 |
| `rquickjs`(`hashbrown` 이 쓴다) | `foldhash` | Zlib |
| `js-sys`(wasm 판) | `cfg-if`·`futures-util`·`futures-core`·`futures-task`·`pin-project-lite` | MIT 또는 Apache-2.0 |
| `js-sys`(wasm 판) | `slab` | MIT |
| `wasm-bindgen`(wasm 판) | `wasm-bindgen-shared` | MIT 또는 Apache-2.0 |
| `rustix`(유닉스 판) | `bitflags` | MIT 또는 Apache-2.0 |
| `rustix`(macOS 등 리눅스 밖의 유닉스 판) | `errno`·`libc` | MIT 또는 Apache-2.0 |
| `rustix`(리눅스 판) | `linux-raw-sys` | MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception 가운데 하나 — MIT 로 쓴다 |
| `serde_json`(시험 전용) | `itoa`·`serde_core` | MIT 또는 Apache-2.0 |
| `serde_json`(시험 전용) | `memchr` | Unlicense 또는 MIT — MIT 로 쓴다 |
| `serde_json`(시험 전용) | `zmij` | MIT |

빌드할 때만 쓰고 배포물에 들어가지 않는 것:

| 크레이트 | 사용권 |
|---|---|
| `cc`·`find-msvc-tools`·`shlex`(`rquickjs-sys` 의 C 빌드), `rustversion`·`wasm-bindgen-macro`·`wasm-bindgen-macro-support`·`bumpalo`·`proc-macro2`·`quote`·`syn`(`wasm-bindgen` 의 매크로) | MIT 또는 Apache-2.0 |
| `unicode-ident`(`wasm-bindgen` 의 매크로) | MIT 또는 Apache-2.0, 그리고 Unicode-3.0 |

`Cargo.lock` 에는 네이티브(macOS·Linux·Windows)와 `wasm32-unknown-unknown` 에서 빌드하지 않는 `tokio`·`relative-path`·`serde`·
`serde_derive`·`windows-sys`·`windows-link` 도 적힌다.

## Rust 로 옮겨 적은 남의 코드·표

사용권 전문은 `licenses/` 와 표의 자리에 원본 파일 그대로 있다. 이 코드나 표가 든 것을 배포할 때 함께 싣는다.
`licenses/unicode/Unicode-3.0.txt` 는 <https://www.unicode.org/license.txt> 에서 2026-12-28 에 받았다.

| 원본 | 자리 | 사용권 | 전문 |
|---|---|---|---|
| `github.com/mattn/go-runewidth` v0.0.19 의 너비 표와 규칙 | `crates/text-width/src/` | MIT — Copyright (c) 2016 Yasuhiro Matsumoto. 데이터는 Unicode License v3 | `licenses/go-runewidth/LICENSE`, `licenses/unicode/Unicode-3.0.txt` |
| `github.com/clipperhouse/uax29/v2` v2.6.0 의 글자 묶음 표와 규칙 | `crates/text-width/src/` | MIT — Copyright (c) 2020 Matt Sherman. 데이터는 Unicode License v3 | `licenses/uax29/LICENSE`, `licenses/unicode/Unicode-3.0.txt` |
| `gopkg.in/yaml.v3` v3.0.1 의 `readerc.go`·`scannerc.go`·`parserc.go`·`yamlh.go`·`yamlprivateh.go`·`apic.go`·`emitterc.go` | `crates/yaml/src/`(`lib.rs`·`emit.rs`) | MIT — Copyright (c) 2006-2010 Kirill Simonov, Copyright (c) 2006-2011 Kirill Simonov | `licenses/yaml.v3/LICENSE` |
| `gopkg.in/yaml.v3` v3.0.1 의 `decode.go`·`resolve.go`·`encode.go`(노드 만들기, 태그 풀이, 노드 쓰기) | `crates/yaml/src/` | Apache-2.0 — Copyright (c) 2011-2019 Canonical Ltd. 고쳐서 옮김 | `licenses/yaml.v3/` 의 `LICENSE`·`NOTICE`·`LICENSE-APACHE-2.0.txt` |
| Go 1.27.4 표준 라이브러리 `strconv`·`time` 의 수·날짜 읽는 규칙 | `crates/yaml/src/resolve.rs` | BSD-3-Clause — Copyright 2009 The Go Authors. 고쳐서 옮김 | `licenses/go/LICENSE` |
| goldmark v1.8.6 | `crates/goldmark/src/` | MIT — Copyright (c) 2019 Yusuke Inuzuka | `crates/goldmark/LICENSE-goldmark` |
| 유니코드 17.0.0 문자 자료에서 뽑은 표(공백·문장부호·기호 범위는 Go `unicode` 패키지, 대소문자 접기는 goldmark 를 거침) | `crates/goldmark/src/util/tables.rs` | Unicode License v3. 거친 코드는 Go 가 BSD-3-Clause, goldmark 가 MIT | `crates/goldmark/LICENSE-Unicode`, `licenses/go/LICENSE`, `crates/goldmark/LICENSE-goldmark` |
| Go 1.27.4 표준 라이브러리 `unicode` 의 표(Unicode 17.0.0)와 `strconv.IsPrint` 의 답 | `crates/diagram/src/unicode/tables.rs` | BSD-3-Clause — Copyright 2009 The Go Authors. 데이터는 Unicode License v3 | `licenses/go/LICENSE`, `licenses/unicode/Unicode-3.0.txt` |
| Go 1.27.4 표준 라이브러리 `math` 의 `log`·`log10`·`pow`·`sin`·`cos`·`frexp`·`ldexp`·`max`·`min` | `crates/mdoc/src/gomath.rs` | BSD-3-Clause — Copyright 2009(`max`·`min` 은 2010, `sin`·`cos` 는 2011) The Go Authors. `log` 는 FreeBSD msun(Copyright (C) 1993 by Sun Microsystems, Inc.), `sin`·`cos` 는 Cephes(Stephen L. Moshier)에서 온 것이다 | `licenses/go/LICENSE` |
| Go 1.27.4 표준 라이브러리 `path`·`path/filepath`(`internal/filepathlite` 포함)의 경로 규칙과 `path_test.go` 의 시험 값 일부 | `crates/page/src/gopath.rs` | BSD-3-Clause — Copyright 2009, 2010, 2024 The Go Authors. 고쳐서 옮김 | `licenses/go/LICENSE` |
| Go 1.27.4 표준 라이브러리 `encoding/json`(`jsontext`·`internal/jsonwire` 포함)의 읽기·쓰기 규칙과 오류 문구, `strconv` 의 따옴표 규칙 | `crates/gostd/src/json.rs`, `crates/page/src/themefile.rs` | BSD-3-Clause — Copyright 2009, 2010, 2020, 2023 The Go Authors. 고쳐서 옮김 | `licenses/go/LICENSE` |
| Go 1.27.4 표준 라이브러리 `html` 의 `EscapeString` | `crates/gostd/src/html.rs` | BSD-3-Clause — Copyright 2010 The Go Authors. 고쳐서 옮김 | `licenses/go/LICENSE` |
| Go 1.27.4 표준 라이브러리 `os` 의 `Root`·`Getwd`·`MkdirAll` 과 장치 이름 규칙(`internal/filepathlite`), `io/fs` 의 `ValidPath`·`WalkDir`·`FileMode` 글 | `crates/page/src/` 의 `osfile.rs`·`osfile/`·`files.rs`·`usertheme.rs` | BSD-3-Clause — Copyright 2009, 2010, 2020, 2024 The Go Authors. 고쳐서 옮김 | `licenses/go/LICENSE` |
| Go 1.27.4 표준 라이브러리 `flag` 의 인자 읽기·오류 문구·쓰는 법의 꼴과 `strconv.ParseBool` | `crates/cli/src/flag.rs` | BSD-3-Clause — Copyright 2009 The Go Authors. 고쳐서 옮김 | `licenses/go/LICENSE` |

## 함께 넣은 자원

| 자원 | 자리 | 사용권 |
|---|---|---|
| Temml 0.13.5(`temml.min.js`) | `texmath/temml/` | MIT — `texmath/temml/LICENSE` |
| chroma v2.23.1 의 렉서 규칙(`porting/rsdata` 가 뽑은 것) | `crates/highlight/src/rules.txt` | MIT — `crates/highlight/LICENSE-chroma.txt` |
| chroma v2.23.1 의 렉서 견본(`lexers/testdata`) | `porting/lexers/inputs.jsonl` 의 `testdata:` 글(개발용 — 배포물에 없음) | MIT — `crates/highlight/LICENSE-chroma.txt` |
| Pretendard(regular·semibold·bold woff2) | `web/fonts/` | SIL Open Font License 1.1 — `web/fonts/OFL-Pretendard.txt` |
| Noto Serif KR(Bold, 한글·라틴 subset woff2 — editorial 테마) | `themes/editorial/assets/` | SIL Open Font License 1.1 — `themes/editorial/assets/OFL-NotoSerifKR.md` |
| Lucide 아이콘 모양(공유 화면 `share.html` 의 심볼) | `web/share.html` | ISC(일부 MIT — Feather) — `web/LICENSE-Lucide.txt` |
| CommonMark 0.31.2 명세의 예제 글(John MacFarlane) | `porting/samples/` 의 `commonmark:` 표본(개발용 — 배포물에 없음) | CC BY-SA 4.0 — 출처와 적은 꼴은 `porting/samples/README.md` |
| GFM 0.29 명세의 예제 50개(GitHub, John MacFarlane 의 CommonMark 명세를 바탕으로 함) | `mdoc/testdata/gfm-spec.json` 과 `porting/samples/` 의 `TestProfileGFM` 표본(개발용 — 배포물에 없음) | CC BY-SA 4.0 — [cmark-gfm 의 `test/spec.txt`](https://github.com/github/cmark-gfm/blob/828322d1ee4facdab56f0d3edccb13e9af90dcd2/test/spec.txt)에서 골라 JSON 으로 옮김(탭을 나타내는 `→` 는 탭으로 바꿈) |
| goldmark v1.8.6 의 시험 자료 | `crates/goldmark/testdata/`(개발용 — 배포물에 없음) | MIT — `crates/goldmark/LICENSE-goldmark`. `spec.json` 은 CommonMark 명세의 예제(John MacFarlane, CC BY-SA 4.0) |
| Claude·OpenAI 서비스 아이콘(섹션 묻기 단추) | `web/base.css` `.itda-section-ask` | 각 회사의 상표 — 출처(Simple Icons 묶음 CC0-1.0·OpenAI 공식 로고 묶음)·상표 지침·표기는 `web/LICENSE-ask-icons.txt`. 묶음의 CC0 는 로고 사용 허락이 아니다 |
