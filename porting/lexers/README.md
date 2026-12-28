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
- raku 렉서는 돌면서 전역 규칙을 바꾼다. 글마다 처음 규칙으로 되돌리고 뽑는다(`restoreRules`, 아래 「알고 둔 차이」).

`porting/rsdata` 의 Go 시험이 세 파일을 다시 뽑아 견준다(`TestInputsAreFresh`·`TestTokensAreFresh`·`TestNamesAreFresh`). 다시 뽑지
않는 것은 Jungle·JSONata·SquidConf 의 `endless` 칸 가운데 손으로 만든 글(`made:`)이 아닌 것뿐이다 — 이것까지 뽑으면 시간이
두 배 넘게 든다. 뺀 칸의 수는 렉서마다 `skippedEndless` 와 같아야 한다.

## 알고 둔 차이

여기서 Go 판은 chroma 의 렉서 그대로다. `mdoc` 은 끝나지 않거나 panic 하는 여덟 언어를 색칠하지 않고, 글자가 원문과 어긋나는 블록도 색 없이 그린다
(`mdoc/highlight.go`). 그 층을 옮긴 것은 `crates/mdoc/src/highlight.rs` 이고 정답은 `../codes/` 다.

수식을 그리는 `crates/texmath` 의 것도 여기 함께 적는다.

| 자리 | Go 판 | Rust 판 |
|---|---|---|
| Jungle `a {`, JSONata `/* a`, SquidConf `::T`, Standard ML `exception` | 끝나지 않는다 | 오류 |
| Raku 의 닫지 않은 `=begin pod`, YANG 의 겹친 주석 `/* a /* b */ */`, SourcePawn 의 `가 f() {⏎}⏎`, PSL 의 `#WARN` | panic | 오류 |
| 유니코드 17.0 에 더해진 글자(한자 확장 J 등)와 `ʕ`(U+0295, `\p{Ll}` 만) | Go 1.27 의 표(17.0)를 쓴다 | regex-syntax 0.8.12 의 표(16.0)를 쓴다. 이 글자가 `\w`·`\d`·`\p{…}` 에 드는지가 다르다 |
| 앞의 raku 글 | 뒤의 raku 글의 색을 바꿀 수 있다 | 부를 때마다 처음 규칙에서 시작한다 |
| 규칙 하나가 오래 걸릴 때 | 250ms 에서 끊고 맞지 않은 것으로 본다 | 되짚기 100만 번에서 끊고 맞지 않은 것으로 본다 |
| 수식의 2초 상한에 걸리는 글 | `수식이 너무 오래 걸려 멈춤` | 더 빨라서 끝까지 가 다른 상한의 문장이 나올 수 있다(`수식의 결과가 너무 큼` 등). 오류 코드는 둘 다 `limit` 이다 |

raku 의 예: 한 프로세스에서 `"=begin t\n=end te\ns<+<R-$:"` 를 나눈 다음 `"=begin c\n=end c>"` 를 나누면, Go 판에서 뒤 글의 마지막
`>` 가 `Operator` 가 아니라 `Punctuation` 이 된다. 두 판의 답은 시험이 고정한다(`TestRakuLeak`, `raku_does_not_leak`). Go 판의 색은
앞서 그린 문서에 달린 셈이라 흉내 내지 않는다.

다른 곳을 찾을 때: `go run ./porting/rsdata lex-one porting/lexers/inputs.jsonl <렉서> <글 번호>` 가 토큰을 모두 적는다.
