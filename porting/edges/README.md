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
| `diagram.WrapLabel`·`diagram.F1` | `edge:wrap-number`·`edge:number` | NaN·무한대·음의 0·반올림의 경계 |
| `uax29.Graphemes`·`runewidth.StringWidth` | `edge:cluster` | 글자 묶음의 갈래마다 고른 글자의 모든 쌍과, 고정한 씨로 이은 것 |

`uax29.Graphemes` 는 `graphemes.FromString` 이 낸 묶음의 목록이고, `runewidth.StringWidth` 는 `Condition{EastAsianWidth: false}` 의 답이다.
`WrapLabel` 의 음수 너비는 Go 판이 panic 해서 표본이 없다.
