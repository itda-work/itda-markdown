# 표본과 정답

렌더러의 결과를 고정한 파일이다. 시험(`just rs-test`)이 지금 Rust 판의 결과를 여기와 견준다. 처음의 답은 Go 판이 냈고, 두 판이 같은 것을 확인한 뒤로는
Rust 판으로 다시 쓸 수 있다.

| 폴더·파일 | 내용 | 견주는 시험 |
|---|---|---|
| `samples/` | 공개 함수와 명령줄에 넣은 입력과 결과 | 크레이트마다의 `samples` 시험(`crates/port-samples` 의 `check`) |
| `edges/` | 경계를 겨눈 입력과 결과 | 위와 같다 — `check` 가 두 폴더를 이어 읽는다 |
| `judge/` | 그림 읽개가 받고 거부한 원문과 읽은 값 | `crates/diagram/src/judge.rs` |
| `corpus/` | 무작위 흐름도 300개의 지문 | `crates/diagram/tests/samples.rs` 의 `corpus` |
| `codes/` | 코드 블록과 판서 색칠 | `crates/mdoc/src/codecases.rs` |
| `charts/` | 차트·KPI | `crates/mdoc/tests/charts.rs`, `crates/mdoc/src/charthtml_test.rs` |
| `lexers/` | 코드 색칠의 토큰 | `crates/highlight/tests/go.rs` |
| `goldmarkgen/samples.tsv` | 마크다운 변환의 지문 | `crates/goldmark/tests/samples.rs` |
| `spotgen/samples.tsv` | 자리 찾기를 글의 모든 줄에서 부른 지문 | `crates/mdoc/src/spot_samples.rs` |
| `../mdoc/testdata/*.golden.*` | 견본 문서의 HTML·머리말·목차·경고 | `crates/mdoc/tests/golden.rs` |

## 결과를 일부러 바꿨을 때

```sh
just record        # 다른 줄의 답만 지금 결과로 바꿔 쓰고, 시험을 모두 돌린다
git diff --stat    # 뜻한 것만 바뀌었는지 본다
```

- Go 판이 저장소에 있는 동안은 쓰지 않는다 — 답은 Go 도구(`just samples`·`just answers`)가 만든다. Go 도구의 견주기는 열쇠의 차례까지 본다.
- **실수도 그대로 답이 된다.** 바뀐 답을 읽고, 결과를 바꾸는 고침과 표본을 한 커밋에 넣는다.
- 성질 시험(안전한 HTML·글자 보존·노트 비노출 등)은 답을 읽지 않는다. 답을 다시 써도 그대로 통과해야 한다.
- 입력은 바꾸지 않는다. 콜백의 기록(`calls`)에 없는 값을 새로 묻게 되면 그 표본은 기록하지 못하고 시험이 실패한다 — `calls` 를 손으로 더한다.
- Go 판이 죽어서 답이 없던 칸(`panic`·`endless`)은 바꾸지 않는다.
- 바꿔 쓴 줄은 객체의 열쇠가 이름순이 된다. Rust 의 시험은 차례를 보지 않는다.

## 입력을 더할 때

`samples/` 의 파일 끝에 `out` 없는 줄을 더하고 `just record` 를 돌린다. `id` 는 그 파일에 없는 이름이면 된다. `from` 에는 온 곳을 적는다.

```json
{"id":"list-in-quote","from":["rust:목록이 든 인용"],"args":["> - 가\n",{}]}
```

- `manifest.json` 의 수는 `just record` 가 맞춘다.
- `mdoc.Render`·`mdoc.Parse` 에 더한 글은 `goldmarkgen/samples.tsv` 에도 줄이 생긴다. `spotgen/samples.tsv` 에는 생기지 않는다.
- 차트·KPI 가 든 `mdoc.Render` 표본을 더해도 `charts/` 의 입력은 늘지 않는다. `from` 이 `rust:` 로 시작하는 표본은 그 견주기(`covers_render_samples`)에서 뺀다.
