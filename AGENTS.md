# itda-markdown 에이전트 지침

공개 저장소다. 여기 쓰는 모든 글·코드·커밋은 누구나 읽는다고 보고 쓴다.

## 언어
- 응답·코드 주석·커밋 메시지는 한국어로 쓴다. 식별자·명령·기술 용어는 원래 꼴 그대로 둔다.

## 문법 — 새 기호를 만들지 않는다
- 새 문법이 필요하면 이 차례로 이미 있는 것에서 찾는다: CommonMark → GFM → Pandoc 부분집합 → 컨테이너(`:::이름`)·frontmatter 키 어휘.
  앞 단계에 있는 것을 두고 뒤 단계로 가지 않고, 어디에도 없는 기호는 만들지 않는다.
- 문법의 정본은 `spec/` 이다. 코드와 표는 시험이 묶는다(`crates/mdoc/tests/guides/`·`crates/page/src/tests.rs`·`crates/syntaxgen`).
  `spec/*.md` 의 `<!-- syntax:주제:begin/end -->` 구간을 고치면 `just syntax` 로 `mdsyntax/topics`·`completions.json` 을 다시 만든다.

## 명세 변경 절차
- 어휘 추가(새 컨테이너·키·값)는 minor 판으로 낸다. 옛 판은 모르는 키로 두고 그린다.
- 이미 있는 키의 뜻은 바꾸지 않는다. 다른 뜻이 필요하면 새 키를 만든다.
- 폐기는 한 판 동안 경고를 낸 뒤에 한다.

## 시험
- `just check`(rustfmt·clippy)와 `just test`(`ITDA_MARKDOWN_STRICT=1 cargo test`)가 통과한다(CI `.github/workflows/ci.yml`).
  `ITDA_MARKDOWN_STRICT=1` 이면 node(web 의 JS 시험)가 없을 때 건너뛰지 않고 실패한다. 값이 없으면 건너뛴다.
- 결과를 일부러 바꾸면 `just record` 로 답을 다시 쓰고, 바뀐 답을 읽은 뒤 고침과 한 커밋에 넣는다(`porting/README.md`).
- 뮤테이션 시험은 원본 파일을 고치지 않고 저장소 밖의 사본에서 돌린다.
- 외부 네트워크가 필요한 시험은 넣지 않는다.

## 코드
- 렌더러는 `crates/` 의 Rust 다. Go 판은 2027-01-02 에 지웠고 마지막 모습은 태그 `go-final` 에 있다. 주석의 「Go 판」·「Go 시험」 과 `Test…` 이름, `porting/` 의 표본에 적힌 `.go` 파일은 그 태그의 것이다.
- 의존 크레이트는 관대한 라이선스(MIT·Apache-2.0·BSD 계열·Zlib)만 쓰고 `THIRD-PARTY.md` 에 적는다.
- 소수 계산에 `mul_add` 를 쓰지 않는다 — 기계마다 결과가 달라진다(`porting/samples/README.md`).
- 저장소 밖 문서에서 얻은 표본을 저장소에 넣지 않는다.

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
