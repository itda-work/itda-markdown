# 코드 블록과 판서 색칠의 정답

`cases.jsonl` 은 Go 판의 코드 블록 층(`mdoc/code*.go`·`highlight.go`·`wbformat.go`)에 넣은 입력과 나온 결과다. `porting/samples` 의 표본이 닿지 않는 작은 함수와, 상한의 바로 안쪽·바깥쪽을 블록 단위로 본다. `porting/codegen` 이 만든다. 손으로 고치지 않는다.

- 만들기: `just codes`. Go 판의 코드 블록이 바뀌면 다시 만든다. 낡으면 `go test ./...` 의 `TestCodes` 가 실패한다.
- 견주기: Rust 쪽은 `crates/mdoc/src/codecases.rs`.
- 되는대로 만든 입력으로 견주기: `just code-fuzz <씨> <묶음 수> <저장소 밖 폴더>`.

한 줄이 하나다: `{"fn":…,"args":[…],"out":[…]}`. 값을 적는 꼴은 `../samples/README.md` 와 같다. 정한 길이를 넘는 결과는 `{"len":바이트 수,"fnv":FNV-1a 64 지문}` 으로 줄인다. Go 판이 panic 하는 입력의 결과는 `["panic", 까닭]` 이다.

| `fn` | 입력 | 결과 |
|---|---|---|
| `blocks` | 본문, `ReadInclude` 의 파일 `[경로, 글, 까닭, 덧말]`(없으면 `null`), `IncludeHref` 를 줄지, `NoMath` | 지시어를 걸며 낸 경고, 블록마다 `[HTML, 경고, 편집기 토큰, 언어, 파일명, 글]`. 중첩 상한을 넘은 본문이면 `[]` |
| `paths` | 원문 | `CodeSrcPaths` |
| `info`·`cols` | 펜스 줄 | `parseCodeInfo` 의 칸과 짐작한 언어, `parseCodeCols` 의 단 수와 경고 |
| `hl` | 줄 목록, 블록 줄 수, 지시어인지 | 정규화한 목록과 버린 낱말 |
| `path` | src 값 | `CheckIncludePath` 의 경로·까닭·덧말과 오류 칸 문구 |
| `wb` | `WbFormat` 의 인자 | 언어와 조각(`종류:길이`), 또는 오류 문장 |
| 나머지 | 작은 함수의 인자 | 그 결과 |

`blocks` 는 문서 변환을 거치지 않는다 — 파싱한 뒤 펜스마다 줄 강조 지시어를 걸고 코드 블록만 문서 차례로 그린다. 그래서 `data-line` 이 없다.

까닭은 `IncludeKind` 의 수이고, `-1` 은 까닭 없는 오류다.
