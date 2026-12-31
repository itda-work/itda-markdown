# 렌더러 표본

렌더러를 Rust 로 옮기는 동안 Go 판의 출력을 정답으로 쓴다. 이 폴더는 Go 판의 공개 함수와 명령줄에 넣은 입력과 나온 결과다. 입력으로 옮긴 함수를 부르고, 결과를 `out` 과 견준다. 문자열(HTML 등)은 바이트까지 같아야 하고, 규칙은 아래 「견주는 법」 에 있다.

`README.md`·`.gitattributes` 말고는 `porting/samplegen` 이 만든다. 손으로 고치지 않는다.

| 파일 | 내용 |
|---|---|
| `manifest.json` | 정답 커밋(`commit`), Go·Unicode·의존 판, 함수마다 파일·Go 서명·표본 수 |
| `<함수>.jsonl` | 함수 하나의 표본. 한 줄이 표본 하나다 |
| `tests.tsv` | 저장소의 Go 시험마다 어느 함수에 넣은 입력이 몇 개 표본이 됐고 무엇을 왜 뺐는지. 표본이 0 인 시험은 직접 옮기거나 옮기지 않기로 정한다 |

```sh
just samples-check            # 표본의 입력으로 지금 Go 판을 다시 불러 견준다(go test ./... 에도 든다)
just samples <커밋>           # Go 판을 고쳐 커밋한 뒤 다시 만든다
just samples-dir 문서폴더 결과폴더   # 저장소 밖 문서를 같은 형식으로, 저장소 밖에만 적는다
```

만들 때 시험은 작업본이 아니라 정답 커밋의 파일로 돈다. 그래서 이 README 나 `AGENTS.md` 같은 글을 고쳐도 표본은 바뀌지 않는다.

시험·함수마다 300개, 50KB 까지만 고른다. 입력마다 결과를 못 박는 시험 가운데 `porting/samplegen/full.go` 의 `fullTests` 에 적은 것은 이 상한 없이 모두 싣는다. `TestFullTests`(`porting/samplegen`)가 그 시험의 입력 수(`tests.tsv`)와 표본 파일의 `id` 수를 견주어, 하나라도 빠지면 실패한다.

고르기에서 빠진 입력까지 보려면 상한을 늘려 저장소 밖에 만든다: `go run ./porting/samplegen make -out /tmp/표본 -max 5000 -bytes 5000000`.

`mdoc.Render` 표본의 입력을 임의로 자르고 섞은 글로 Go 판과 `crates/mdoc` 을 견주려면 `just mdoc-fuzz <씨> <개수> <저장소 밖 폴더>`.

저장소의 표본은 입력을 64KB 까지만 담는다. 그보다 큰 글은 저장소 밖에 만들어 `MDOC_SAMPLES_DIR=<폴더> cargo test --release -p mdoc --lib -- --ignored --nocapture samples_in_dir` 로 견준다.

- 시험의 큰 입력: `go run ./porting/samplegen make -out <폴더> -max 400 -bytes 3000000000 -args 4000000` (1.5GB 를 넘게 적는다)
- 저장소의 문서를 이어 붙인 64KB~1MB 의 글: `go run ./porting/samplegen large <씨> <개수> <폴더>`

렌더 시간은 `go run ./porting/samplegen bench <파일> <초>` 와 `cargo run --release -p mdoc --example measure -- bench <파일> <초>` 로 재고, 상한까지 겹친 글이 쓰는 스택은 같은 예제의 `stack` 으로 잰다.

## 표본 한 줄

```json
{"id":"…","from":["mdoc/math_test.go:TestX"],"args":[…],"calls":{…},"out":[…]}
```

- `args` 는 함수의 인자 차례, `out` 은 결과 차례다. 이름과 타입은 `manifest.json` 의 `signature` 에 있다. Go 의 `(값, error)` 는 `out` 두 칸이다.
- `from` 은 온 곳이다. 같은 입력은 한 줄로 합쳤다. `파일_test.go:시험` · `file:경로`(저장소의 문서) · `commonmark:번호` · `limit:이름`(상한 바로 앞과 뒤) · `cli` · `const` · `doc:경로`(`samples-dir`).
- `id` 는 함수와 입력의 지문이다.
- `calls` 는 옵션에 콜백이 있을 때만 있다. 콜백 이름마다 `{"in":[받은 값],"out":[돌려준 값]}` 목록이다. 콜백은 `in` 이 같은 칸의 `out` 을 돌려주면 된다. 목록에 없는 값으로 불렀으면 옮긴 쪽이 다르게 부른 것이다.

## 값 적는 법

| Go | JSON |
|---|---|
| `string` · `[]byte` | 문자열. UTF-8 이 아니면 `{"$base64":"…"}` |
| 식으로 만든 큰 글자(입력에만) | `{"$repeat":[["글자",횟수],…]}` — 되풀이한 것을 차례로 잇는다 |
| 정수 · 참거짓 | 그대로 |
| `float64` | 되돌리면 같은 값이 되는 십진수. 음의 0 은 `-0` 이다(0 값으로 보지 않아 칸을 빼지 않는다). `NaN`·`+Inf`·`-Inf` 는 `{"$float":"NaN"}`·`{"$float":"+Inf"}`·`{"$float":"-Inf"}` |
| 구조체 | Go 칸 이름의 객체. **0 값인 칸은 뺀다**(`""`·`0`·`false`·`null` · 칸이 모두 0 인 구조체). 끼워 넣은 구조체는 타입 이름의 칸이다 |
| 목록 | 배열. 없는 목록(nil)은 `null`(칸이면 빠짐), 비었지만 있는 목록은 `[]` — 둘은 다르다 |
| `map` | 열쇠 순으로 적은 객체 |
| 포인터 | 가리키는 값, 없으면 `null` |
| 오류 | 없으면 `null`, 있으면 `{"$error":"문장"}`. 이 모듈의 오류는 `type`(Go 타입)과 `value`(칸)도 있다 |
| 콜백 | `{"$calls":"이름"}` — `calls` 의 그 이름 |
| `*page.Themes` | 불러온 재료 `{"builtin":…,"user":…}`. `"repo"` 는 저장소의 `themes/` 가운데 내장 테마(`themes/themes.go`). 파일들이면 `{"경로":"내용"}`, `"이름/":null` 은 빈 폴더. `user` 가 없으면 `LoadThemes(builtin)`, 있으면 그 파일을 푼 폴더로 `LoadThemeSet`. `"missing"` 은 없는 폴더다 |

문자열에서 이스케이프하는 글자는 `"` `\` 와 U+0020 앞의 제어 문자, U+007F, U+2028, U+2029 뿐이다. `<`·`>`·`&` 는 그대로다.

## 견주는 법

JSON 으로 읽은 값끼리 견준다. 글자의 이스케이프 꼴, 객체의 열쇠 차례, 수의 표기는 견주지 않는다. `samplegen check` 도 이렇게 본다(`porting/samplegen/samples.go` 의 `diffValue`).

- **문자열은 바이트까지 같아야 한다.** HTML·SVG·CSS·MathML 은 문자열이므로 그 안의 수(`cx="27.5"`)도 글자 그대로 같아야 한다.
- **JSON 의 수는 값으로 견준다.** 둘 다 정수 꼴이면 정수로, 아니면 `float64` 로 읽어 비트까지 같은지 본다. `1` 과 `1.0`, `100` 과 `1e2` 는 같다. 음의 0(`-0`)은 0 과 다르다.
- `{"$float":…}` 는 적힌 이름이 같으면 같다. `NaN` 은 `NaN` 과 같다고 본다.
- 객체에 한쪽만 있는 칸, 목록의 길이, `null` 과 `[]` 의 차이는 다른 것이다.

지금 표본에는 음의 0·`NaN`·무한대·지수 표기가 없다.

묶음도 온전해야 한다. 함수마다의 표본 수·바이트 수가 `manifest.json` 과 같고, 한 함수에 같은 `id` 가 두 번 나오지 않고, `manifest.json` 에 없는 `.jsonl` 이 없고, 표본을 만들기로 한 함수(`porting/samplegen/registry.go`)가 모두 있어야 `samplegen check` 가 통과한다.

## 자리표 — 돌 때마다 다른 값

| 값 | 표본에서 |
|---|---|
| 문서 경로의 폴더 | `/samples/` + 파일 이름. 경로가 있는 입력은 `FolderMeta` 가 늘 채워져 있어(없었으면 `[]`) 디스크를 읽지 않는다 |
| `page.View` 의 `Version`(렌더 시각) · `ThemeRev`(테마를 불러온 차례) · `Path` | 싣지 않는다 |
| `page.View` 의 `Themes` | 싣지 않는다. `page.LoadThemes`·`page.LoadThemeSet` 표본의 `List` 다 |
| 사용자 테마 파일 주소의 `?v=<불러온 차례>` | `?v=REV` |

## 소수 계산

Go 는 arm64 등에서 `x*y+z` 를 한 번만 반올림하는 명령(FMA)으로 합친다. 그래서 같은 Go 소스도 기계에 따라 차트 좌표의 소수 첫째 자리가 드물게 다르다. 표본은 **합치지 않은** 결과다 — amd64(`GOAMD64=v1`)와 같다. Rust 에서는 `mul_add` 를 쓰지 않고 적힌 차례대로 곱하고 더한다. `samplegen` 은 합치는 기계에서 그것을 끄고 자신을 다시 띄운다(`porting/samplegen/fma.go`).

## 함수마다 다른 것

- `page.RenderViewOpts`: `EditorTokens` 에 `View.EditorCodeBlocks()` 를 싣는다. `RenderView` 로 부른 시험도 이 표본이 된다.
- `page.CheckOpts`: `Check` 로 부른 시험도 이 표본이 된다. `ts` 가 `null` 이면 내장 테마다.
- `page.LoadThemes`·`page.LoadThemeSet`: `args` 는 위의 재료 하나다. `out[0]` 은 `List`·`ContainerNames` 와, 테마마다 `Theme`·`GroupWarning`·`Scoped`(`StyleSheet(CSSMode{})`)·`Unscoped`(`StyleSheet(CSSMode{Unscoped:true})`). 사용자 테마가 있는 묶음은 사용자 테마만 싣는다.
- `mdoc.Parse`: `out[0]` 은 `Result`·`Source`·`RawLines` 와 노드 트리 `Root`. 노드의 칸은 아래 「문서 모델의 노드」 에 있다.
- `cmd/itda-markdown.run`: 빈 폴더에 `Files` 를 풀고 그 폴더를 작업 폴더와 `HOME` 으로 삼아 `itda-markdown Args…` 를 돌린 `Stdout`·`Stderr`·`Exit` 다.

### 문서 모델의 노드

`mdoc.Parse` 표본의 `Root` 는 문서 노드 하나이고, 노드는 아래 칸의 객체다. 중첩 상한을 넘는 등으로 트리가 없는 문서면 `Root` 가 빠지고 `RawLines` 에 본문 줄이 있다. 모든 노드에 있는 칸:

| 칸 | 값 |
|---|---|
| `Kind` | 노드 종류의 이름. 아래 표와 `Paragraph`·`Table`·`Container` 등 |
| `Line` | 노드가 시작하는 원문 줄(1부터, frontmatter 포함). 모르면 빠진다 |
| `Children` | 자식 노드, 문서 차례. 없으면 빠진다 |

종류에 따라 더 있는 칸. 표에 없는 종류는 위의 칸뿐이다 — 표의 정렬, 목록의 시작 번호, 강조의 단계, 컨테이너의 이름은 `Result` 의 HTML 로만 본다.

| `Kind` | 칸 | 값(`mdoc/doc.go` 의 조회 함수) |
|---|---|---|
| `Heading` | `Heading` | `{ID, Number, Unlisted}` — id, 붙인 번호(`"1.2"`), 목차에서 뺐는지 |
| `Image` | `Image` | `{Kind, Dest, Alt, Title, Width}` — `Kind` 는 0 문서 폴더 기준 또는 절대 경로(0 이라 빠진다), 1 `data:` 주소, 2 원격, 3 막음. `Dest` 는 이스케이프를 푼 원문 주소, `Width` 는 CSS 길이 |
| `Link` | `Link` | 주소. 막은 주소면 칸이 빠진다 |
| `AutoLink` | `Link` · `AutoLabel` | 주소(막았으면 빠진다) · 보이는 글자 |
| `RawHTML` | `RawTag` | 남긴 인라인 태그의 정규화한 꼴(`<br>`·`</sub>`). 버린 태그면 빠진다 |
| `HTMLBlock` | `Breaks` | `<br>` 만 있는 블록의 `<br>` 수. 다른 블록이면 빠진다 |
| `MathInline` · `MathBlock` | `Math` · `MathSource` | 그린 MathML(그리지 못했으면 빠진다) · 구분자를 포함한 원문 |
| `CodeBlock` | `CodeText` | 들여 쓴 코드의 글. 줄 끝 `\n` 포함 |
| `FencedCodeBlock` | `Code` | 늘 있다. `{Lang, Title}` — 언어(없으면 파일명에서 짐작)와 파일명. 둘 다 없으면 `{}` |
| | `CodeText` | 코드의 글. `src=` 로 불러온 블록이면 불러온 글자, 불러오지 못했으면 오류 문구 한 줄 |
| | `CodeSource` | `src=` 를 쓴 블록에만 있다. `{Src, Name, Text, Err, Code}` — 적은 주소, 파일 이름, 불러온 글자, 오류 문구, 오류의 경고 코드 |
| | `Math` | ` ```math ` 블록을 그린 MathML. 아니면 빠진다 |
| | `Diagram` | 그린 mermaid 그림 `{SVG, Caption}`. 그림이 아니거나 코드로 두었으면 빠진다 |
| `Text` · `String` | `Text` | 보이는 글자(백슬래시 이스케이프·엔티티를 푼 것). 줄바꿈 표시는 없다 |

빠질 수 있다고 적은 `Link`·`RawTag`·`Math` 는 값이 빈 글자여도 `""` 로 적는다. 그 밖의 빈 글자는 「값 적는 법」 대로 빠진다.

### 되풀이해 만든 값

시험에서 온 표본은 시험 안에서 나온 결과의 지문과, 표본의 입력만으로 새 프로세스에서 다시 부른 결과의 지문이 같을 때만 싣는다. 다만 지문이 덮지 않는 칸이 있다. 이 칸은 다시 부를 때 만든 값이고, 시험 당시의 값과 견주지 않았다.

| 함수 | 지문으로 견준 것 | 다시 부를 때 만든 값 |
|---|---|---|
| `mdoc.Parse` | `Result`(HTML·목차·경고 등) · 오류 | `Source` · `RawLines` · `Root` |
| `page.LoadThemes` · `page.LoadThemeSet` | `List` · 오류 | `ContainerNames` · `Themes` |

정답은 모든 표본에서 「입력만으로 새로 부른 결과」 이므로, 시험이 패키지 변수를 바꿔 두고 불렀더라도 이 칸에 그 상태가 섞이지 않는다. 그 시험이 바뀐 상태에서 무엇을 보았는지는 표본에 없다.

## 표본이 판정하지 못하는 것

- 수식 하나의 시간 상한(2초, `texmath/temml.go` 의 `renderTimeout`)과 큰 입력의 처리 시간. 벽시계에 달린 일이라 표본이 없다 — 시간 시험을 따로 옮긴다.
- 폴더 기본값을 디스크에서 찾는 일은 `cmd/itda-markdown.run` 의 몇 개로만 본다.
- 입력이 64KB 를 넘는 시험과 상한을 넘어 고르지 않은 입력. 시험마다의 수는 `tests.tsv` 에 있다. 표본이 있는 시험도 모든 갈래를 덮지는 않으니, 시험을 「표본으로 대신함」으로 적기 전에 고르지 않은 수를 본다.

## 출처

`commonmark:` 표본의 입력은 [CommonMark 0.31.2 명세](https://spec.commonmark.org/0.31.2/)의 예제(John MacFarlane, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/))이고 goldmark 모듈의 `_test/spec.json` 에서 읽었다. 결과는 이 렌더러의 출력이다.

`mdoc/profile_test.go:TestProfileGFM` 표본의 입력은 [GFM 0.29 명세](https://github.github.com/gfm/)의 예제([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/))이고 `mdoc/testdata/gfm-spec.json` 에서 읽었다. 결과는 이 렌더러의 출력이다.
