# 코드 색칠의 정답

Go 판이 쓰는 chroma v2.23.1 로 뽑은 결과다. Rust 판의 `crates/highlight` 가 같은지 `crates/highlight/tests/go.rs` 가 견준다.
`README.md`·`.gitattributes` 말고는 `just rs-lexers` 가 만든다. 손으로 고치지 않는다.

| 파일 | 내용 |
|---|---|
| `inputs.jsonl` | 나눌 글. 한 줄이 `{"name","lang","text"}` 하나다. `lang` 이 비면 정해진 언어가 없는 글이다 |
| `tokens.tsv` | 렉서마다 한 줄: 이름, 탭, 글마다 토큰의 지문(빈칸으로 나눔, `inputs.jsonl` 차례) |
| `names.tsv` | 이름(`get`)·파일 이름(`match`)·내용(`analyse`)으로 찾은 렉서, 제 언어로 그린 HTML 의 지문(`html`), 모든 이름(`names`) |

- 글은 chroma 의 견본(`testdata:` — chroma 의 `lexers/testdata`, MIT), `porting/samples` 문서의 코드 블록(`sample:`), 손으로 만든
  글(`made:` — `porting/rsdata/lex.go` 의 `madeInputs`)이다.
- 토큰은 mdoc 처럼 `Tokenise(nil, 글)` 을 끝까지 한 번 돌며 받은 것이다. 렉서가 제 언어가 아닌 글에는 앞 2048 바이트만 넣는다.
- 지문은 토큰마다 종류의 값(십진수)·0·글·0 을 이은 것의 FNV-1a 64비트 가운데 아래 32비트다. HTML 은 글 그대로의 지문이다.
- `panic` 은 Go 판이 panic 을 낸 것, `endless` 는 빈 토큰을 10만 개 넘게 이어 내며 끝나지 않는 것이다. Rust 판은 둘 다 오류를
  돌려줘야 한다.
- raku 렉서는 돌면서 전역 규칙을 바꾼다. 글마다 처음 규칙으로 되돌리고 뽑는다(`restoreRules`).

다른 곳을 찾을 때: `go run ./porting/rsdata lex-one porting/lexers/inputs.jsonl <렉서> <글 번호>` 가 토큰을 모두 적는다.
