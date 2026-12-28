//! 바깥 크레이트가 하듯 공개 API 만으로 확장을 끼운다: `:::이름` 컨테이너 블록과 `==형광펜==` 인라인(mdoc 의 것을 줄인 꼴),
//! 등록된 파서 감싸기, 참조 찾기 바꾸기, 렌더러 덮기.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use goldmark::ast::{ExtKind, NodeData, NodeId, NodeKind, NodeType, Tree, WalkStatus};
use goldmark::extension::{Strikethrough, TaskList};
use goldmark::html;
use goldmark::parser::{
    AstTransformer, BlockParser, Context, DefaultReferences, Delimiter, DelimiterProcessor, InlineParser, Reference, References,
    State, scan_delimiter,
};
use goldmark::renderer::{Error, NodeRenderer, RenderContext};
use goldmark::text::{BlockReader, Reader, SourceReader};
use goldmark::{Builder, Extender, Markdown, util};

// ---- 컨테이너

static CONTAINER: ExtKind = ExtKind::new("Container");

struct Container {
    name: String,
    closed: bool,
}

/// 파서와 렌더러 밖에서도 보는 상태.
#[derive(Default)]
struct Shared {
    /// 열려 있는 컨테이너. 닫는 줄은 가장 안쪽의 것이다.
    open: Vec<NodeId>,
    warnings: Vec<String>,
}

struct ContainerParser(Rc<RefCell<Shared>>);

fn colons(line: &[u8]) -> Option<&str> {
    let rest = std::str::from_utf8(line).ok()?.trim_end();
    let name = rest.trim_start_matches(':');
    (rest.len() - name.len() >= 3).then(|| name.trim())
}

impl BlockParser for ContainerParser {
    fn name(&self) -> &'static str {
        "Container"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b":")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let line = reader.peek_line().0?;
        let name = colons(&line[cx.block_offset?..]).filter(|n| !n.is_empty())?;
        let data = Container { name: name.to_owned(), closed: false };
        let node = cx.tree.new_ext(&CONTAINER, NodeType::Block, false, data);
        reader.advance_to_eol();
        self.0.borrow_mut().open.push(node);
        Some((node, State::HAS_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let line = reader.peek_line().0.unwrap_or_default();
        let (w, pos) = util::indent_width(&line, reader.line_offset());
        let closes = w < 4 && line.get(pos..).and_then(colons) == Some("");
        if !closes || self.0.borrow().open.last() != Some(&node) {
            return State::CONTINUE | State::HAS_CHILDREN;
        }
        reader.advance_to_eol();
        cx.tree.ext_mut::<Container>(node).unwrap().closed = true;
        State::CLOSE
    }

    fn close(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let mut st = self.0.borrow_mut();
        st.open.retain(|&n| n != node);
        let c = cx.tree.ext::<Container>(node).unwrap();
        if !c.closed {
            st.warnings.push(format!("{} 가 닫히지 않음({})", c.name, cx.tree.pos(node)));
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        false
    }
}

// ---- 형광펜

static MARK: ExtKind = ExtKind::new("Mark");

struct MarkProcessor;

impl DelimiterProcessor for MarkProcessor {
    fn is_delimiter(&self, c: u8) -> bool {
        c == b'='
    }

    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool {
        opener.char == closer.char
    }

    fn on_match(&self, _consumes: usize, tree: &mut Tree) -> NodeId {
        tree.new_ext(&MARK, NodeType::Inline, false, ())
    }
}

struct MarkParser;

impl InlineParser for MarkParser {
    fn name(&self) -> &'static str {
        "Mark"
    }

    fn trigger(&self) -> &[u8] {
        b"="
    }

    fn parse(&self, _parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let before = block.preceding_character();
        let (line, segment) = block.peek_line();
        let mut d = scan_delimiter(&line?, before, 2, &MarkProcessor)?;
        if d.length != 2 || before == '=' {
            return None;
        }
        d.segment = segment.with_stop(segment.start + 2);
        block.advance(2);
        Some(cx.push_delimiter(d))
    }
}

// ---- 변환기와 렌더러

/// 문서에 딸린 값.
#[derive(Debug, PartialEq)]
struct ContainerCount(usize);

struct Count;

impl AstTransformer for Count {
    fn name(&self) -> &'static str {
        "Count"
    }

    fn transform(&self, document: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let mut n = 0;
        let r: Result<(), std::convert::Infallible> = cx.tree.walk(document, |t, id, entering| {
            n += usize::from(entering && t.kind(id) == CONTAINER.kind());
            Ok(WalkStatus::Continue)
        });
        r.unwrap();
        cx.tree.meta.insert(ContainerCount(n));
    }
}

struct Html;

impl NodeRenderer for Html {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![CONTAINER.kind(), MARK.kind(), NodeKind::THEMATIC_BREAK]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        if let Some(c) = cx.tree.ext::<Container>(node) {
            let summary = c.name == "details";
            let open = format!("<div class=\"{}\"", c.name);
            if !entering {
                cx.push("</div>\n");
                return Ok(WalkStatus::Continue);
            }
            cx.push(open);
            html::render_attributes(cx.out, &cx.tree[node], &html::GLOBAL_ATTRIBUTES);
            cx.push(">\n");
            if summary {
                // 자식을 스스로 그린다
                let children: Vec<NodeId> = cx.tree.children(node).collect();
                for (i, c) in children.into_iter().enumerate() {
                    cx.push(format!("<!--{i}-->"));
                    cx.render(c)?;
                }
                return Ok(WalkStatus::SkipChildren);
            }
        } else if cx.tree.kind(node) == MARK.kind() {
            cx.push(if entering { "<mark>" } else { "</mark>" });
        } else if entering {
            cx.push("<hr class=\"page\">\n"); // 내장 렌더러를 덮는다
        }
        Ok(WalkStatus::Continue)
    }
}

struct Mdoc(Rc<RefCell<Shared>>);

impl Extender for Mdoc {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_block_parser(ContainerParser(self.0.clone()), 99);
        b.parser.add_inline_parser(MarkParser, 499);
        b.parser.add_ast_transformer(Count, 100);
        b.renderer.add_node_renderer(Html, 100);
    }
}

fn convert(src: &str) -> (String, Rc<RefCell<Shared>>) {
    let shared = Rc::new(RefCell::new(Shared::default()));
    let md = Markdown::builder().with(&Strikethrough).with(&TaskList).with(&Mdoc(shared.clone())).build();
    (String::from_utf8(md.convert(src.as_bytes()).unwrap()).unwrap(), shared)
}

#[test]
fn container_holds_blocks() {
    let (html, st) = convert(":::note\n# a\n\n- b\n\n  :::tip\n  ==c== *d*\n  :::\n\ne\n:::\nf\n");
    assert_eq!(
        html,
        "<div class=\"note\">\n<h1>a</h1>\n<ul>\n<li>\n<p>b</p>\n<div class=\"tip\">\n<p><mark>c</mark> <em>d</em></p>\n</div>\n</li>\n</ul>\n<p>e</p>\n</div>\n<p>f</p>\n"
    );
    assert!(st.borrow().warnings.is_empty() && st.borrow().open.is_empty());
}

#[test]
fn unclosed_container_is_reported() {
    let (html, st) = convert("a\n\n> :::note\n> b\n\nc\n");
    assert_eq!(html, "<p>a</p>\n<blockquote>\n<div class=\"note\">\n<p>b</p>\n</div>\n</blockquote>\n<p>c</p>\n");
    assert_eq!(st.borrow().warnings, ["note 가 닫히지 않음(5)"]);
}

#[test]
fn mark_mixes_with_builtin_inlines() {
    for (src, want) in [
        ("==a **b** ~~c~~==", "<p><mark>a <strong>b</strong> <del>c</del></mark></p>\n"),
        ("**==a==** [==b==](/u)", "<p><strong><mark>a</mark></strong> <a href=\"/u\"><mark>b</mark></a></p>\n"),
        ("==a *b== c*", "<p><mark>a *b</mark> c*</p>\n"),
        ("==a", "<p>==a</p>\n"),
        ("===a===", "<p>===a===</p>\n"),
    ] {
        assert_eq!(convert(src).0, want, "{src}");
    }
}

#[test]
fn renderer_draws_children_itself_and_overrides_builtin() {
    let (html, _) = convert(":::details\na\n\n---\n:::\n");
    assert_eq!(html, "<div class=\"details\">\n<!--0--><p>a</p>\n<!--1--><hr class=\"page\">\n</div>\n");
}

#[test]
fn transformer_leaves_metadata() {
    let md = Markdown::builder().with(&Mdoc(Rc::default())).build();
    let mut cx = Context::new();
    let src = b":::a\n:::b\n:::\n:::\n";
    let doc = md.parser.parse(&mut SourceReader::new(src), &mut cx).unwrap();
    assert_eq!(cx.tree.meta.get(), Some(&ContainerCount(2)));
    // 문서의 일부만 그린다
    let inner = cx.tree.first_child(cx.tree.first_child(doc).unwrap()).unwrap();
    let mut out = Vec::new();
    md.renderer.render(&mut out, src, &mut cx.tree, inner).unwrap();
    assert_eq!(out, b"<div class=\"b\">\n</div>\n");
}

// ---- 감싸기와 멈추기(mdoc 의 중첩 상한)

struct Gate {
    inner: Box<dyn BlockParser>,
    limit: usize,
}

#[derive(Debug, PartialEq)]
struct TooDeep(usize);

impl BlockParser for Gate {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn trigger(&self) -> Option<&[u8]> {
        self.inner.trigger()
    }
    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let r = self.inner.open(parent, reader, cx)?;
        let depth = std::iter::successors(Some(parent), |&p| cx.tree.parent(p)).count();
        if depth > self.limit {
            cx.abort(TooDeep(depth));
        }
        Some(r)
    }
    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        self.inner.continue_block(node, reader, cx)
    }
    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        self.inner.close(node, reader, cx);
    }
    fn can_interrupt_paragraph(&self) -> bool {
        self.inner.can_interrupt_paragraph()
    }
    fn can_accept_indented_line(&self) -> bool {
        self.inner.can_accept_indented_line()
    }
}

#[test]
fn wrapped_parser_can_abort() {
    let mut b = Markdown::builder();
    assert!(b.parser.wrap_block_parser("Blockquote", |inner| Box::new(Gate { inner, limit: 3 })));
    assert!(!b.parser.wrap_block_parser("없는 이름", |p| p));
    let md = b.build();
    assert!(md.convert(b">>> a").is_ok());
    let mut cx = Context::new();
    let e = md.parser.parse(&mut SourceReader::new(b"b\n\n>>>>>>>>\n"), &mut cx).unwrap_err();
    assert_eq!(e.0.downcast_ref(), Some(&TooDeep(4)));
}

// ---- 참조 찾기 바꾸기(mdoc 의 노트 안 참조)

/// `x-` 로 시작하는 이름은 찾지 못하게 하고 센다.
#[derive(Default)]
struct Scoped {
    inner: DefaultReferences,
    hidden: Cell<usize>,
}

impl References for Scoped {
    fn add(&self, key: Vec<u8>, reference: Reference, cx: &mut Context) {
        self.inner.add(key, reference, cx);
    }

    fn find(&self, key: &[u8], cx: &mut Context) -> Option<Reference> {
        if key.starts_with(b"x-") {
            self.hidden.set(self.hidden.get() + 1);
            return None;
        }
        self.inner.find(key, cx)
    }
}

/// 앞뒤가 없는 둘은 차례가 뒤집히고, 앞뒤 이음이 모두 맞는다.
#[test]
fn sort_children_reverses_ties() {
    for keys in [&[][..], &[1], &[2, 1], &[1, 2, 3], &[1, 1, 1], &[3, 1, 2, 1, 3, 2, 2], &[1, 2, 2, 3, 1]] {
        let mut tree = Tree::new();
        let doc = tree.new_document();
        let mut want = Vec::new();
        for &k in keys {
            let n = tree.new_inline(NodeKind::EMPHASIS, NodeData::None);
            tree.set_pos(n, k);
            tree.append_child(doc, n);
            want.insert(want.iter().position(|&(w, _)| w >= k).unwrap_or(want.len()), (k, n));
        }
        tree.sort_children(doc, |t, a, b| t.pos(a) < t.pos(b));
        let want: Vec<NodeId> = want.into_iter().map(|(_, n)| n).collect();
        assert_eq!(tree.children(doc).collect::<Vec<_>>(), want, "{keys:?}");
        let mut back: Vec<_> = std::iter::successors(tree.last_child(doc), |&n| tree.previous_sibling(n)).collect();
        back.reverse();
        assert_eq!(back, want, "{keys:?}");
    }
}

#[test]
fn references_can_be_replaced() {
    let md = Markdown::builder().build();
    let src = b"[a] [x-b]\n\n[a]: /a\n[x-b]: /b\n";
    let scoped = Rc::new(Scoped::default());
    let mut cx = Context::new();
    cx.references = scoped.clone();
    let doc = md.parser.parse(&mut SourceReader::new(src), &mut cx).unwrap();
    let mut out = Vec::new();
    md.renderer.render(&mut out, src, &mut cx.tree, doc).unwrap();
    assert_eq!(out, b"<p><a href=\"/a\">a</a> [x-b]</p>\n");
    assert_eq!(scoped.hidden.get(), 1);
}
