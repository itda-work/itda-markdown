# goldmark 표본

마크다운 변환의 지문이다. `crates/goldmark/tests/samples.rs` 가 견준다. 입력과 처음의 답은 지운 Go 판의 도구가 만들었고(태그 `go-final` 의
`porting/goldmarkgen`), 답은 `just record` 가 다시 쓴다(`../README.md`).

## samples.tsv

입력은 `porting/samples` 의 `mdoc.Render`·`mdoc.Parse` 표본의 글(`args[0]`)과, 만들 때 저장소에 있던 `.md` 다. 같은 글은 한 번만 적는다(문서가 이미 표본에 있으면 `file:` 줄이 없다). 한 줄이 입력 하나이고 칸은 탭으로 나눈다.

| 칸 | 내용 |
|---|---|
| 1 | `mdoc.Render/<id>`·`mdoc.Parse/<id>`(표본의 id), `edge:<이름>`(경계 글), `file:<경로>` |
| 2 | mdoc 과 같은 확장·옵션으로 낸 HTML 의 지문 |
| 3 | 옮긴 옵션을 모두 켠 HTML 의 지문(원문 HTML, XHTML, 제목 속성·자동 id, 칸 정렬 style) |
| 4 | 2 의 트리를 적은 것의 지문(`crates/goldmark/tests/common/mod.rs`) |
| 5 | `edge:`·`file:` 줄만: 글(base64). `file:` 은 만들 때의 글이라 문서를 고쳐도 표본은 그대로다 |

지문은 FNV-1a 64 다. Go 가 죽은 조의 칸은 `panic` 이고 Rust 쪽은 그 칸만 견주지 않는다. 한 글의 결과는 이렇게 본다.

```sh
cargo run --release -p goldmark --example goldmark -- tree 글.md
```

## 속도

같은 문서를 되풀이해 파싱·렌더하고 가장 짧은 시간(ns)을 낸다.

```sh
cargo run --release -p goldmark --example goldmark -- bench 글.md 2
```
