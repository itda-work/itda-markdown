# 경계 표본

`porting/samples` 는 시험과 문서에서 거둔 입력이라 닿지 않는 갈래가 있다. 여기에는 그 갈래를 겨눠 정한 입력과 Go 판의 답이 있다.
입력은 `porting/edgegen` 이 정하고, 답은 모두 Go 가 낸다. 손으로 고치지 않는다.

- 만들기: `go run ./porting/edgegen make`
- 견주기: `go run ./porting/edgegen check` — `go test ./...` 의 `TestEdges` 도 같은 일을 한다. Go 판이 바뀌어 답이 달라지면 실패한다.
- Rust 쪽은 `crates/port-samples` 의 `load`·`check` 가 `samples` 와 이 폴더를 이어 읽는다.

한 줄의 형식과 값을 적는 꼴은 `../samples/README.md` 와 같고, 곱셈·덧셈을 합치지 않는 판으로 만드는 것도 같다.
`manifest.json` 에는 파일 목록과 수만 있다. `from` 은 입력을 정한 자리다.

| 함수 | `from` | 입력 |
|---|---|---|
| `diagram.ParseFrontmatter` | `edge:yaml-error` | 오류 문구마다의 입력과 그 이웃, 지시자·태그·별칭·줄 끝 |
| 〃 | `edge:yaml-value` | `title` 자리의 값 — null 꼴, 따옴표, 여러 줄 |
| 〃 | `edge:yaml-escape` | 큰따옴표 안의 이스케이프 모두 |
| 〃 | `edge:yaml-block` | 블록 스칼라의 꼴 × 다듬기 × 들여쓰기 × 몸 |
| 〃 | `edge:yaml-buffer`·`yaml-key`·`yaml-depth` | 읽기 버퍼의 끝, 단순 키의 길이, 겹침의 상한 |
| 〃 | `edge:yaml-random` | 위의 조각을 고정한 씨로 이은 것 |
| 그림 일곱 종류의 `Render` | `edge:wrap:자리` | 줄바꿈 너비마다, 한 줄에 드는 가장 넓은 라벨과 넘치는 가장 좁은 라벨(너비 차이 1 미만) |
| 〃(흐름도 빼고) | `edge:read:시험` | 그림 시험 가운데 읽개만 부르는 것의 원문(`porting/samples` 는 `Render` 를 부른 입력만 거둔다) |
| `diagram.WrapLabel`·`diagram.F1` | `edge:wrap-number`·`edge:number` | NaN·무한대·음의 0·반올림의 경계 |
| `strconv.FormatFloat` | `edge:float-tie` | 가장 짧은 십진수 둘의 한가운데에 있는 수와 그 이웃(`diagram.F1`·`mdoc.MetaValues` 의 `edge:number` 에도 든다) |
| 〃 | `edge:float`·`float-pow2`·`float-random` | 반올림과 지수 꼴의 경계, 2의 거듭제곱, 고정한 씨로 고른 수 |
| `uax29.Graphemes`·`runewidth.StringWidth` | `edge:cluster` | 글자 묶음의 갈래마다 고른 글자의 모든 쌍과, 고정한 씨로 이은 것 |
| `yaml.Unmarshal` | `edge:yaml-text` | 위 `yaml-error` 의 글, 주석이 붙는 자리마다의 글, 다시 쓸 때 꼴이 달라지는 글 |
| 〃 | `edge:yaml-scalar`·`yaml-tagged` | 참·거짓·수·날짜로 읽히는 꼴과 그 이웃, 태그 × 값 |
| 〃 | `edge:yaml-bytes` | 잘못된 UTF-8, UTF-16, BOM |
| 〃 | `edge:yaml-random` | 주석·앵커·태그를 섞어 고정한 씨로 이은 것 |
| `mdoc.ResolveFrontmatter`·`mdoc.MetaValues` | `edge:meta-value`·`meta-key`·`meta-group` | 아는 키 × 값의 꼴, 모르는 키, `slides`·`code` 의 하위 키와 묶음 값 |
| 〃 | `edge:meta-doc`·`meta-folder`·`meta-random` | 여닫는 줄과 줄 끝, 폴더 파일의 오류와 겹침, 고정한 씨로 이은 문서와 폴더 |
| `mdoc.MetaValues` | `edge:number` | 소수를 적는 꼴이 바뀌는 자리 |
| `mdoc.TidyFolderMetaNode` | `edge:tidy`·`tidy-random` | 같은 키·별칭의 겹침, `meta-random` 의 폴더 파일 |
| `mdoc.NormalizeListStyle`·`mdoc.NormalizeAliasKey` | `edge:list-style`·`edge:alias` | 값의 모음, 묶음 × 키 |

`yaml.Unmarshal` 의 답은 첫 문서의 노드 목록(종류·꾸밈·태그·값·앵커·줄·주석·자식, 스칼라는 `Decode` 의 결과까지)과 `Marshal` 로 다시 쓴 글이다.
`mdoc.TidyFolderMetaNode` 는 노드 대신 글로 적는다 — 받은 글의 뿌리 매핑을 정리해 다시 쓴 글이다.
`strconv.FormatFloat` 의 답은 가장 짧은 `'f'`·`'g'` 꼴과, 소수 0~6 자리의 `'f'` 꼴이다.
더 많은 글과 소수로 견주려면 `just meta-fuzz <씨> <수> <저장소 밖 폴더>`.

`uax29.Graphemes` 는 `graphemes.FromString` 이 낸 묶음의 목록이고, `runewidth.StringWidth` 는 `Condition{EastAsianWidth: false}` 의 답이다.
`WrapLabel` 의 음수 너비는 Go 판이 panic 해서 표본이 없다.
