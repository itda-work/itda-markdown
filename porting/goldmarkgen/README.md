# goldmark 표본

Go 판 goldmark 를 정답으로 삼아 `crates/goldmark` 를 견준다. 손으로 고치는 것은 `.go` 와 이 글뿐이고 `samples.tsv` 는 도구가 만든다.

```sh
just goldmark-check              # 지금 goldmark 의 결과를 samples.tsv·글자 표·testdata 와 견준다(go test ./... 에도 든다)
just goldmark-samples            # samples.tsv·testdata·글자 표를 다시 만든다
just goldmark-fuzz 7 100000 /tmp/f   # 씨 7 로 고친 글 10만 개를 만들어 두 판을 견준다(폴더는 저장소 밖, 미리 만든다)
```

`just rs-test` 가 `samples.tsv` 로 Rust 판을 견준다(`crates/goldmark/tests/samples.rs`).

## samples.tsv

입력은 `porting/samples` 의 `mdoc.Render`·`mdoc.Parse` 표본의 글(`args[0]`)과, 만들 때 저장소에 있던 `.md` 다. 같은 글은 한 번만 적는다(문서가 이미 표본에 있으면 `file:` 줄이 없다). 한 줄이 입력 하나이고 칸은 탭으로 나눈다.

| 칸 | 내용 |
|---|---|
| 1 | `mdoc.Render/<id>`·`mdoc.Parse/<id>`(표본의 id), `edge:<이름>`(`edges.go` 의 경계 글), `file:<경로>` |
| 2 | mdoc 과 같은 확장·옵션으로 낸 HTML 의 지문 |
| 3 | 옮긴 옵션을 모두 켠 HTML 의 지문(원문 HTML, XHTML, 제목 속성·자동 id, 칸 정렬 style) |
| 4 | 2 의 트리를 적은 것의 지문(`samples.go` 의 `dump`) |
| 5 | `edge:`·`file:` 줄만: 글(base64). `file:` 은 만들 때의 글이라 문서를 고쳐도 표본은 그대로다 |

지문은 FNV-1a 64 다. Go 가 죽은 조의 칸은 `panic` 이고 Rust 쪽은 그 칸만 견주지 않는다. 다르면 두 판의 결과를 내어 견준다.

```sh
go run ./porting/goldmarkgen show tree 글.md
cargo run --release -p goldmark --example goldmark -- tree 글.md
```

## 속도

같은 문서를 되풀이해 파싱·렌더하고 가장 짧은 시간(ns)을 낸다.

```sh
go run ./porting/goldmarkgen bench 글.md 2
cargo run --release -p goldmark --example goldmark -- bench 글.md 2
```
