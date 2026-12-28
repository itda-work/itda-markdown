//! `porting/goldmarkgen` 과 같은 두 조의 구성, 트리 적기, 지문. Go 쪽은 `porting/goldmarkgen/samples.go` 다.
#![allow(dead_code)] // 시험마다 쓰는 것이 다르다

use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use goldmark::Markdown;
use goldmark::ast::{Bytes, NodeData, NodeId, NodeKind, NodeType, ReferenceLink, ReferenceLinkType, Tree};
use goldmark::extension::{CellAlignMethod, DefinitionList, Footnote, Linkify, Strikethrough, Table, TaskList};
use goldmark::parser::Context;
use goldmark::text::{Segment, SourceReader};

fn extensions(b: goldmark::Builder, align: CellAlignMethod, footnote: Footnote) -> goldmark::Builder {
    b.with(&Table { align }).with(&Strikethrough).with(&TaskList).with(&DefinitionList).with(&footnote).with(&Linkify::default())
}

/// mdoc 이 켜는 확장·옵션 그대로다(`mdoc/state.go` newState).
pub fn new_mdoc() -> Markdown {
    let footnote = Footnote { id_prefix: Some(Rc::new(|_, _| Vec::new())) };
    extensions(Markdown::builder(), CellAlignMethod::Attribute, footnote).build()
}

/// 옮긴 옵션을 모두 켠 것.
pub fn new_full() -> Markdown {
    let mut b = extensions(Markdown::builder(), CellAlignMethod::Style, Footnote::default());
    b.parser.heading.attribute = true;
    b.parser.heading.auto_heading_id = true;
    b.renderer.options.allow_unsafe = true;
    b.renderer.options.xhtml = true;
    b.build()
}

pub struct Output {
    pub mdoc: Vec<u8>,
    pub full: Vec<u8>,
    pub tree: String,
}

pub struct Pair {
    mdoc: Markdown,
    full: Markdown,
}

impl Pair {
    pub fn new() -> Self {
        Self { mdoc: new_mdoc(), full: new_full() }
    }

    pub fn render(&self, src: &[u8]) -> Output {
        let (mdoc, tree) = self.render_mdoc(src);
        Output { mdoc, full: self.full.convert(src).unwrap(), tree }
    }

    fn render_mdoc(&self, src: &[u8]) -> (Vec<u8>, String) {
        let mut cx = Context::new();
        let doc = self.mdoc.parser.parse(&mut SourceReader::new(src), &mut cx).unwrap();
        let tree = dump(&cx.tree, doc, src);
        let mut mdoc = Vec::new();
        self.mdoc.renderer.render(&mut mdoc, src, &mut cx.tree, doc).unwrap();
        (mdoc, tree)
    }

    /// 지문 셋: mdoc 조 HTML, 모두 켠 HTML, mdoc 조 트리. 죽은 조의 칸은 `None` 이다.
    pub fn cells(&self, src: &[u8]) -> [Option<String>; 3] {
        let print = |b: &[u8]| format!("{:016x}", hash(b));
        let mdoc = catch_unwind(AssertUnwindSafe(|| self.render_mdoc(src))).ok();
        let full = catch_unwind(AssertUnwindSafe(|| self.full.convert(src).unwrap())).ok();
        let (html, tree) = mdoc.unzip();
        [html.map(|b| print(&b)), full.map(|b| print(&b)), tree.map(|t| print(t.as_bytes()))]
    }
}

/// FNV-1a 64.
pub fn hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3))
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, c| {
        let _ = write!(s, "{c:02x}");
        s
    })
}

fn seg(s: Segment) -> String {
    format!("{},{},{},{};", s.start, s.stop, s.padding, s.force_newline)
}

fn segs(s: &[Segment]) -> String {
    s.iter().map(|&s| seg(s)).collect()
}

fn link(dest: &[u8], title: Option<&Bytes>, reference: Option<&ReferenceLink>) -> String {
    let mut s = format!(" dest={} title={},{}", hex(dest), title.is_some(), hex(title.map_or(&[], |t| &t[..])));
    if let Some(r) = reference {
        let kind = match r.link_type {
            ReferenceLinkType::Full => "Full",
            ReferenceLinkType::Collapsed => "Collapsed",
            ReferenceLinkType::Shortcut => "Shortcut",
        };
        let _ = write!(s, " ref={kind},{}", hex(&r.value));
    }
    s
}

pub fn dump(tree: &Tree, root: NodeId, src: &[u8]) -> String {
    let mut out = String::new();
    let mut stack = vec![(root, 0)];
    while let Some((id, depth)) = stack.pop() {
        let n = &tree[id];
        let _ = write!(out, "{depth} {} pos={} n={} raw={}", n.kind().name(), tree.pos(id), tree.child_count(id), n.raw);
        if n.node_type() != NodeType::Inline {
            let _ = write!(out, " blank={} lines={}", n.blank_previous_lines, segs(&n.lines));
        }
        out.push_str(&match &n.data {
            NodeData::Heading { level } | NodeData::Emphasis { level } => format!(" level={level}"),
            NodeData::List(l) => format!(" marker={} tight={} start={}", l.marker, l.is_tight, l.start),
            NodeData::ListItem { offset } => format!(" offset={offset}"),
            NodeData::FencedCodeBlock { info } => {
                let lang = tree.language(id, src);
                let info = info.map(|i| format!(" info={}", seg(i))).unwrap_or_default();
                format!(" lang={},{}{info}", lang.is_some(), hex(&lang.unwrap_or_default()))
            }
            NodeData::HtmlBlock(h) => {
                format!(" type={} closure={}", h.block_type, seg(h.closure_line.unwrap_or(Segment::new(-1, -1))))
            }
            NodeData::LinkReferenceDefinition(d) => {
                format!(" label={}{}", hex(&d.label), link(&d.destination, d.title.as_ref(), None))
            }
            NodeData::Text(t) => format!(" soft={} hard={} seg={}", t.soft_line_break, t.hard_line_break, seg(t.segment)),
            NodeData::Link(l) => link(&l.destination, l.title.as_ref(), l.reference.as_ref()),
            NodeData::AutoLink(a) => {
                let t = if a.link_type == goldmark::ast::AutoLinkType::Email { 1 } else { 2 };
                format!(" type={t} label={} url={}", hex(&a.label(src)), hex(&a.url(src)))
            }
            NodeData::RawHtml(s) => format!(" segs={}", segs(s)),
            NodeData::Table { alignments } => {
                let v: Vec<String> = alignments.iter().map(|&a| (a as u8).to_string()).collect();
                format!(" align=[{}]", v.join(" "))
            }
            NodeData::TableCell { alignment } => format!(" align={}", *alignment as u8),
            NodeData::TaskCheckBox { checked } => format!(" checked={checked}"),
            NodeData::DefinitionList(d) => format!(" offset={}", d.offset),
            NodeData::DefinitionDescription { tight } => format!(" tight={tight}"),
            NodeData::FootnoteList { count } => format!(" count={count}"),
            NodeData::Footnote(f) => format!(" index={} ref={}", f.index, hex(&f.reference)),
            NodeData::FootnoteLink(f) => format!(" index={},{},{}", f.index, f.ref_count, f.ref_index),
            _ => String::new(),
        });
        out.push('\n');
        assert!(n.kind() != NodeKind::DELIMITER && n.kind() != NodeKind::LINK_LABEL_STATE, "임시 노드가 남음");
        let mut children: Vec<_> = tree.children(id).map(|c| (c, depth + 1)).collect();
        children.reverse();
        stack.append(&mut children);
    }
    out
}
