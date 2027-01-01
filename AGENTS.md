# itda-markdown 에이전트 지침

공개 저장소다. 여기 쓰는 모든 글·코드·커밋은 누구나 읽는다고 보고 쓴다.

## 언어
- 응답·코드 주석·커밋 메시지는 한국어로 쓴다. 식별자·명령·기술 용어는 원래 꼴 그대로 둔다.

## 문법 — 새 기호를 만들지 않는다
- 새 문법이 필요하면 이 차례로 이미 있는 것에서 찾는다: CommonMark → GFM → Pandoc 부분집합 → 컨테이너(`:::이름`)·frontmatter 키 어휘.
  앞 단계에 있는 것을 두고 뒤 단계로 가지 않고, 어디에도 없는 기호는 만들지 않는다.
- 문법의 정본은 `spec/` 이다. 코드와 표는 시험이 묶는다(`mdoc/*guide*_test.go`·`page/guidethemes_test.go`·`mdsyntax`).
  `spec/*.md` 의 `<!-- syntax:주제:begin/end -->` 구간을 고치면 `just syntax` 로 `mdsyntax/topics`·`completions.json` 을 다시 만든다.

## 명세 변경 절차
- 어휘 추가(새 컨테이너·키·값)는 minor 판으로 낸다. 옛 판은 모르는 키로 두고 그린다.
- 이미 있는 키의 뜻은 바꾸지 않는다. 다른 뜻이 필요하면 새 키를 만든다.
- 폐기는 한 판 동안 경고를 낸 뒤에 한다.

## 시험
- `just check`(gofmt·vet)와 `just test`(`ITDA_MARKDOWN_STRICT=1 go test ./...`)가 통과한다(CI `.github/workflows/ci.yml`).
  `ITDA_MARKDOWN_STRICT=1` 이면 node(web 의 쪽 나눔 시험)나 CommonMark 예제(`spec.json`)가 없을 때 건너뛰지 않고 실패한다. 값이 없으면 건너뛴다.
- 뮤테이션 시험은 원본 파일을 고치지 않고 `go test -overlay <json>` 으로 바꿔 끼운 소스를 얹어 돌린다. 이때 `ITDA_MARKDOWN_TEST_OVERLAY=<json>` 도 함께 주면 소스를 읽는 시험(`mdoc/guidemd_test.go`)이 디스크 대신 바꿔 끼운 파일을 읽는다.
- 외부 네트워크가 필요한 시험은 넣지 않는다.

## Rust 로 옮기는 동안
- 렌더러를 Rust 로 옮기는 동안 Go 판의 출력을 정답으로 쓴다. 정답은 `porting/samples/` 의 표본이다(형식은 그 `README.md`).
- 새 문법·기능을 넣지 않는다. Go 판은 버그만 고친다.
- Go 판과 같게 옮긴 다음 고친다. 옮기면서 고치지 않는다.
- Go 판을 고치면 커밋한 뒤 `just samples <커밋>` 으로 표본을 다시 만들고 바뀐 표본을 본다. 잊으면 `TestSamples`(`porting/samplegen`)가 실패한다. 견주기만 하려면 `just samples-check`.
- `porting/samples/` 가 바뀌면 이어서 `just answers` 로 나머지 정답을 모두 다시 만든다(4분쯤, `just` 1.42 이상). 하나씩은 `just goldmark-samples`(`porting/goldmarkgen/samples.tsv`)·`just edges`(경계 표본 `porting/edges`)·`just codes`(코드 블록 `porting/codes`)·`just charts`(차트·KPI `porting/charts`)·`just rs-lexers`(코드 색칠 `porting/lexers`)·`just spot-samples`(자리 찾기 `porting/spotgen`)·`just judge`(그림 읽개의 경계 원문 `porting/judge`)·`just corpus`(흐름도 300개의 지문 `porting/corpus`)다. 낡으면 `go test ./porting/...`(뒤의 둘은 `go test ./diagram/...`)가 실패한다. goldmark 의 정답을 견주기만 하려면 `just goldmark-check`. Go 시험이 표본의 함수에 넣은 입력을 고르지 않고 두 판으로 견주려면 `just go-all <저장소 밖 폴더>`(입력만으로 같은 결과가 나오지 않는 것은 빠지고 그 폴더의 `tests.tsv` 에 적힌다).
- Rust 판은 `crates/` 에 둔다. 표본은 `crates/port-samples` 의 `check` 로 견준다. 검증은 `just rs-check`·`just rs-test`. 의존 크레이트는 관대한 라이선스(MIT·Apache-2.0·BSD 계열·Zlib)만 쓰고 `THIRD-PARTY.md` 에 적는다. 소수 계산에 `mul_add` 를 쓰지 않는다.
- Go 판을 지운 뒤에는 `just record` 로 답을 다시 쓴다(`porting/README.md`). Go 판이 있는 동안은 쓰지 않는다.
- 저장소 밖 문서는 `just samples-dir <문서 폴더> <저장소 밖 폴더>` 로 기록한다. 그 결과를 저장소에 넣지 않는다.

## 강의 MCP 묻기
- `web/ask.js`의 `armSections(flow)`는 쪽·장 나누기 전 원문 흐름에서 섹션을 정한다. `read_section`의 `doc`·`section`·`nth`·`subtree`와 제목만으로 읽기를 요청하고 본문·코드·노트는 지침에 싣지 않는다.

## 새 pane 띄우기 (herdr·tern)

- 다른 에이전트(Claude Code, Codex)는 지금 쓰는 터미널의 새 pane 에 띄운다. `HERDR_ENV=1` 이면 `herdr`, 아니고 `TERM_PROGRAM=tern` 이면 `tern` CLI 를 쓴다. 문서에 「herdr pane」 이라고 적힌 곳도 같다. herdr 공간(workspace)과 `herdr` 를 부르는 스크립트는 herdr 안에서만 쓴다.
- tern 에서는 아래 순서로 한다. `<id>` 는 `split` 이 찍는 `block` 값이다.

  ```sh
  tern split "$TERN_PANE" right --cwd "$PWD" --json -- claude   # 좁으면 down
  tern capture <id>                 # 입력칸이 뜬 것을 보고 보낸다
  tern send <id> text "<요청>"
  tern send <id> keys enter
  tern agents                       # working 을 본 뒤에 기다린다
  tern agents wait <id> --until idle,waiting_input --timeout <초>
  tern capture <id> --scrollback
  tern close <id>                   # 자기가 연 pane 만
  ```

- 긴 요청과 긴 답은 파일로 주고받는다.

## 금지선
- 비밀값·토큰·개인 정보·내부 주소를 파일·커밋·이슈에 적지 않는다.
- 코드가 하지 않는 것을 보장처럼 적지 않는다 — 「~한다(코드 위치)」 또는 「미검증」 으로 쓴다.
