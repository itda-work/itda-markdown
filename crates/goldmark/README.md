# goldmark (Rust)

[goldmark](https://github.com/yuin/goldmark) v1.8.6(Go, MIT)의 파서·HTML 렌더러·확장을 옮긴 크레이트다. 저장소의 렌더러가 쓰는 것만 옮겼고, 결과를 Go 판과 바이트까지 같게 하는 것이 목표다. 원본의 버그도 그대로다. 견주는 도구와 정답은 `porting/goldmarkgen` 에 있다.

```rust
use goldmark::{Markdown, extension::{Strikethrough, Table}};

let md = Markdown::builder().with(&Table::default()).with(&Strikethrough).build();
let html = md.convert(source)?;
```

## 트리

`ast::Tree` 가 노드를 모두 갖고, 밖에서는 번호 `NodeId` 로 가리킨다. `tree[id]` 로 읽고 고친다.

- 이음(부모·형제·자식)은 `append_child`·`insert_before`·`insert_after`·`replace_child`·`remove_child`·`detach`·`move_children`·`sort_children` 으로만 바꾼다. 이미 다른 데 달린 노드를 넣으면 먼저 떼어 옮긴다.
- 떼어 낸 노드도 번호와 자료가 남고, 번호는 다시 쓰지 않는다. 떼어 두었다가 나중에 다시 달거나 따로 그릴 수 있다.
- 줄(`lines`)·속성(`set_attribute`)·앞 빈 줄(`blank_previous_lines`)·원문 자리(`pos`)는 모든 노드에 있다. 문서에 딸린 값은 `tree.meta` 에 둔다.
- 걷기는 `Tree::walk`, 걷는 동안 다른 것을 빌려야 하면 `Walk` 를 직접 돌린다. 둘 다 재귀하지 않는다.

## 새 노드 종류

종류는 `NodeKind`, 자료는 `NodeData` 다. 내장 종류는 상수(`NodeKind::PARAGRAPH`)이고, 바깥 크레이트는 `ExtKind` 로 종류를 만들고 아무 타입이나 자료로 단다.

```rust
static CONTAINER: ExtKind = ExtKind::new("Container");
struct Container { name: String }

let n = cx.tree.new_ext(&CONTAINER, NodeType::Block, false, Container { name });
cx.tree.kind(n) == CONTAINER.kind();
cx.tree.ext::<Container>(n); // Option<&Container>
```

## 파서·변환기·렌더러 끼우기

확장은 `Extender::extend(&self, &mut Builder)` 에서 구성을 고친다.

| 하는 일 | trait | 넣는 곳 |
|---|---|---|
| 줄을 보고 블록을 열고 잇고 닫는다 | `parser::BlockParser` | `b.parser.add_block_parser(p, 우선순위)` |
| 글 안에서 노드를 만든다 | `parser::InlineParser` | `b.parser.add_inline_parser(…)` |
| 닫힌 문단을 다른 것으로 바꾼다(표) | `parser::ParagraphTransformer` | `b.parser.add_paragraph_transformer(…)` |
| 다 읽은 트리를 고친다 | `parser::AstTransformer` | `b.parser.add_ast_transformer(…)` |
| 종류마다 HTML 을 쓴다 | `renderer::NodeRenderer` | `b.renderer.add_node_renderer(…)` |

- 우선순위는 작은 수가 먼저다. 한 종류를 여러 렌더러가 맡으면 작은 수가 이긴다. 내장 HTML 렌더러는 1000 이다. 내장 파서의 수는 원본과 같다(`parser::Config::default`).
- 같은 우선순위는 넣은 차례다. 원본의 정렬은 안정 정렬이 아니라서, 같은 수를 가진 파서가 같은 글자를 노리면 원본의 차례는 정해져 있지 않다.
- 등록된 파서를 감싸려면 `b.parser.wrap_block_parser("Blockquote", |inner| …)`·`wrap_inline_parser` 를 쓴다. 이름은 trait 의 `name` 이다.
- 여닫는 구분자(`==글==`)는 `scan_delimiter` 로 읽어 `cx.push_delimiter` 로 넣는다. 짝은 블록이 끝날 때 `DelimiterProcessor` 로 맞춘다. 자식을 갖는 인라인을 닫을 때는 `process_delimiters` 를 부른다.
- 자동 링크의 정규식을 바꿀 때는 `LinkifyParser::from_patterns(url, www)` 에 정규식 글을 준다. `Regex::new` 로 만들면 유니코드 모드라 `\d` 가 Go 와 달리 `٣` 도 받는다.
- 렌더러는 `RenderContext::render(자식)` 으로 자식을 스스로 그리고 `SkipChildren` 을 돌려줄 수 있다. 이때는 호출이 겹치므로 깊이만큼 스택을 쓴다. `Renderer::render` 에 문서 아닌 노드를 주면 그 부분만 그린다.

## 상태

`parser::Context` 는 문서 하나의 상태다. 파서들은 `&self` 이므로 문서마다 달라지는 것은 여기 둔다.

- `cx.tree` — 만드는 중인 트리.
- `cx.store` — 확장의 상태. 타입이 열쇠다: `cx.store.entry::<MyState>()`.
- `cx.references` — 링크 참조를 적고 찾는 것. `References` 를 구현해 바꿀 수 있다. `cx.ids` 는 제목 id 다.
- `cx.block_offset`·`block_indent`·`opened_blocks()`·`last_opened_block()`·`is_in_link_label()` — 지금 자리.
- `cx.abort(값)` — 파싱을 멈춘다. `Parser::parse` 가 그 값을 담은 `Aborted` 를 낸다(원본에서 panic 으로 빠져나오던 쓰임).

`tests/custom_nodes.rs` 가 컨테이너 블록(`:::이름`)과 형광펜(`==글==`), 파서 감싸기, 참조 바꾸기를 공개 API 만으로 끼운다.

## 원본과 다른 점

- 속성 값(`{a=[[…]]}`)의 중첩은 128 겹까지만 읽는다(`parser/attribute.rs` `MAX_DEPTH`). 원본은 상한이 없다. Rust 의 재귀는 스택이 넘치면 프로세스가 죽는다.
- `HeadingConfig` 의 `attribute` 와 `auto_heading_id` 를 함께 켠 제목의 `{id=1}` 처럼 글이 아닌 id 에서 원본은 panic 하고, 여기서는 빈 id 를 쓴다.
- 결과를 바꾸지 않고 빠르게 한 곳: 정규식 대신 손으로 쓴 HTML 태그·표 구분 줄 읽기, 차례대로인 각주의 정렬, 노드 밖에 이어 둔 구분자 목록.

## 옮기지 않은 것

- 확장: Typographer, CJK
- 파서·렌더러 옵션: `WithEscapedSpace`, `WithHardWraps`, `WithEastAsianLineBreaks`, `WithWriter`
- Footnote: `IDPrefixFunction` 말고 모든 옵션(`IDPrefix`·`LinkClass`·`BacklinkClass`·`LinkTitle`·`BacklinkTitle`·`BacklinkHTML`)
- Linkify: `AllowedProtocols`, `EmailRegexp`
- API: `Reader` 의 `Match`·`FindSubMatch`, `Node.Dump`, `TableRow.Alignments`

## 시험

- `tests/spec.rs` — `testdata/` 의 goldmark 시험 자료와 원본 시험 몇
- `tests/samples.rs` — Go 판의 지문(`porting/goldmarkgen/samples.tsv`)과 견주기
- `tests/custom_nodes.rs` — 바깥에서 확장 끼우기
- `tests/pathological.rs` — 깊고 긴 입력. 256KB 스택에서 돈다

## 사용권

이 크레이트의 코드는 goldmark v1.8.6 을 옮긴 것이고, `testdata/` 는 그 모듈에서 그대로 베낀 것이다(`go run ./porting/goldmarkgen testdata`). 둘 다 goldmark 의 사용권 `LICENSE-goldmark`(MIT, Yusuke Inuzuka)를 따른다. 다만 `testdata/spec.json` 은 CommonMark 명세의 예제(John MacFarlane, CC BY-SA 4.0)다. `src/util/tables.rs` 의 공백·문장부호 범위와 대소문자 접기는 유니코드 문자 자료에서 온 것이고 `LICENSE-Unicode`(Unicode License V3)를 따른다.
