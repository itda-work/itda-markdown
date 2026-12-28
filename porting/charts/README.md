# 차트·KPI 의 정답

`cases.jsonl` 은 Go 판의 차트·KPI 가 문서 트리에서 꺼낸 입력과 낸 결과다. `porting/samples` 의 `mdoc.Render` 표본은 문서 전체라 뼈대가 다 옮겨져야 견줄 수 있어, 그 사이의 경계에서 뽑았다. `porting/chartgen` 이 만든다. 손으로 고치지 않는다.

- 만들기: `just charts`. `porting/samples` 나 Go 판의 차트·KPI 가 바뀌면 다시 만든다. 낡으면 `go test ./...` 의 `TestCharts` 가 실패한다.
- 견주기: Rust 쪽은 `crates/mdoc/tests/charts.rs`, `html` 만 `crates/mdoc/src/charthtml_test.rs`.
- 되는대로 만든 문서로 견주기: `just chart-fuzz <씨> <문서 수> <저장소 밖 폴더>`.

한 줄이 하나다: `{"fn":…,"args":[…],"out":[…]}`. 값을 적는 꼴과, 곱셈·덧셈을 합치지 않는 판으로 만드는 것은 `../samples/README.md` 와 같다.

| `fn` | 입력 | 결과 |
|---|---|---|
| `chart` | 컨테이너(`Line`·`ID`·`Classes`·`Data`)와 바로 안의 첫 표(칸의 글자와 줄), `Options.RequireFigureDesc` | 그린 차트(`HTML` 은 `data-line` 없는 `<figure>`, `TableBelow`·`Scatter`·`Series`) 또는 `null`, 경고 |
| `kpi` | 여는 줄, 바로 안의 첫 정의 목록(`List`)과 첫 3열 표의 몸(`Rows`) | 게이트를 지났는지, 항목마다의 dt·dd, 경고 |
| `html` | 온 문서와 `Options.RequireFigureDesc` | 변환 가운데 차트·KPI 와 `data-line` 달기만 하고 그린 온 HTML(차트의 SVG 는 `<svg/>` 로 줄인다), 경고. 표 캡션은 「`: `」 로 시작하는 다음 문단을 통째로 옮기는 간단한 것이다. 머리말이나 펜스 코드가 있는 문서는 넣지 않는다 |
| 나머지 | 작은 함수의 인자 | 그 결과. 이름은 Go 함수의 것이고 `quote` 는 `%q`, `cellText` 는 공백 접기, `kpiTags` 는 KPI 묶음·항목을 열고 닫는 글이다. `settleTicks` 는 `niceTicks` 로 고른 눈금을 고친 것이고 `alignTicksIn` 은 `cover` 를 켠 것이다 |

문서는 넷에서 온다: `mdoc.Render` 표본(그 표본의 옵션으로), 다른 표본의 인자에 든 글, 경계를 겨눠 정한 문서, 고정한 씨로 만든 문서(열마다 값이 float64 몇 칸에서 몇천 칸 차이인 차트를 따로 섞는다). 같은 입력은 한 번만 적는다.
