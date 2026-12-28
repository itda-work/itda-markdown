//! 각주(PHP Markdown Extra).

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{self, FootnoteLink, NodeData, NodeId, NodeKind, Tree, WalkStatus};
use crate::html::{self, GLOBAL_ATTRIBUTES, LIST_ITEM_ATTRIBUTES, render_attributes};
use crate::parser::{AstTransformer, BlockParser, Context, InlineParser, State};
use crate::renderer::{Error, NodeRenderer, RenderContext};
use crate::text::{BlockReader, Reader, Segment, SourceReader};
use crate::util;
use crate::{Builder, Extender};

fn note(tree: &Tree, n: NodeId) -> Option<&ast::Footnote> {
    if let NodeData::Footnote(f) = &tree[n].data { Some(f) } else { None }
}

fn index(tree: &Tree, n: NodeId) -> isize {
    note(tree, n).map_or(-1, |f| f.index)
}

/// 각주 정의(`[^이름]: 글`).
pub struct FootnoteBlockParser;

impl BlockParser for FootnoteBlockParser {
    fn name(&self) -> &'static str {
        "Footnote"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"[")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let (line, segment) = reader.peek_line();
        let line = line?;
        let pos = cx.block_offset?;
        if !line[pos..].starts_with(b"[^") {
            return None;
        }
        let open = pos + 2;
        let close = open + util::find_closure(&line[open..], b'[', b']')?;
        if line.get(close + 1) != Some(&b':') {
            return None;
        }
        let padding = segment.padding;
        let base = segment.start - padding;
        let label = reader.value(Segment::new(base + open as isize, base + close as isize));
        if util::is_blank(&label) {
            return None;
        }
        let data = ast::Footnote { reference: label.into(), index: -1 };
        let node = cx.tree.new_block(NodeKind::FOOTNOTE, NodeData::Footnote(data));
        let pos = close as isize + 2 - padding;
        if pos >= line.len() as isize {
            reader.advance(pos);
            return Some((node, State::NO_CHILDREN));
        }
        reader.advance_and_set_padding(pos, padding);
        Some((node, State::HAS_CHILDREN))
    }

    fn continue_block(&self, _node: NodeId, reader: &mut SourceReader<'_>, _cx: &mut Context) -> State {
        let line = reader.peek_line().0.unwrap_or_default();
        if !util::is_blank(&line) {
            let Some((pos, padding)) = util::indent_position(&line, reader.line_offset(), 4) else {
                return State::CLOSE;
            };
            reader.advance_and_set_padding(pos, padding);
        }
        State::CONTINUE | State::HAS_CHILDREN
    }

    /// 처음 닫힌 각주 자리에 목록을 두고 각주를 모은다. 목록은 [`Transformer`] 가 문서 끝으로 옮긴다.
    fn close(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let list = match cx.builtin.footnote_list {
            Some(l) => l,
            None => {
                let l = cx.tree.new_block(NodeKind::FOOTNOTE_LIST, NodeData::FootnoteList { count: 0 });
                cx.builtin.footnote_list = Some(l);
                if let Some(p) = cx.tree.parent(node) {
                    cx.tree.insert_before(p, Some(node), l);
                }
                l
            }
        };
        cx.tree.append_child(list, node);
        if let NodeData::Footnote(f) = &cx.tree[node].data {
            cx.builtin.footnotes.entry(f.reference.clone()).or_insert(node); // 이름이 같으면 먼저 닫힌 것을 쓴다
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}

/// 각주를 부르는 자리(`[^이름]`).
pub struct FootnoteParser;

impl InlineParser for FootnoteParser {
    fn name(&self) -> &'static str {
        "FootnoteLink"
    }

    fn trigger(&self) -> &[u8] {
        b"![" // 링크 파서가 ![^이름] 을 그림으로 읽기 전에 잡는다
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (line, segment) = block.peek_line();
        let line = line?;
        let bang = line[0] == b'!';
        let pos = 1 + usize::from(bang);
        if line.get(pos) != Some(&b'^') {
            return None;
        }
        let open = pos + 1;
        let close = open + util::find_closure(&line[open..], b'[', b']')?;
        let list = cx.builtin.footnote_list?;
        let value = block.value(Segment::new(segment.start + open as isize, segment.start + close as isize));
        block.advance(close as isize + 1);

        let def = *cx.builtin.footnotes.get(&value[..])?;
        let mut number = index(&cx.tree, def);
        if number < 0 {
            // 처음 부른 차례가 번호다
            if let NodeData::FootnoteList { count } = &mut cx.tree[list].data {
                *count += 1;
                number = *count;
            }
            if let NodeData::Footnote(f) = &mut cx.tree[def].data {
                f.index = number;
            }
        }
        let data = NodeData::FootnoteLink(FootnoteLink { index: number, ..FootnoteLink::default() });
        let link = cx.tree.new_inline(NodeKind::FOOTNOTE_LINK, data);
        cx.builtin.footnote_links.push(link);
        if bang {
            let t = cx.tree.new_text(Segment::new(segment.start, segment.start + 1));
            cx.tree.append_child(parent, t);
        }
        Some(link)
    }
}

/// 부른 각주만 부른 차례로 문서 끝에 모으고, 돌아가는 링크를 단다.
struct Transformer;

impl AstTransformer for Transformer {
    fn name(&self) -> &'static str {
        "Footnote"
    }

    fn transform(&self, document: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let links = std::mem::take(&mut cx.builtin.footnote_links);
        cx.builtin.footnotes.clear();
        let Some(list) = cx.builtin.footnote_list.take() else { return };
        let tree = &mut cx.tree;

        let mut counts: HashMap<isize, isize> = HashMap::new();
        for &l in &links {
            if let NodeData::FootnoteLink(f) = &mut tree[l].data {
                let n = counts.entry(f.index).or_default();
                f.ref_index = *n;
                *n += 1;
            }
        }
        for &l in &links {
            if let NodeData::FootnoteLink(f) = &mut tree[l].data {
                f.ref_count = counts[&f.index];
            }
        }

        let mut next = tree.first_child(list);
        while let Some(def) = next {
            next = tree.next_sibling(def);
            let number = index(tree, def);
            if number < 0 {
                tree.remove_child(list, def);
                continue;
            }
            let last = tree.last_child(def).filter(|&c| tree.kind(c) == NodeKind::PARAGRAPH);
            let container = last.unwrap_or(def);
            let ref_count = counts.get(&number).copied().unwrap_or(0);
            for ref_index in 0..ref_count.max(1) {
                let data = NodeData::FootnoteLink(FootnoteLink { index: number, ref_count, ref_index });
                let back = tree.new_inline(NodeKind::FOOTNOTE_BACKLINK, data);
                tree.append_child(container, back);
            }
        }
        tree.sort_children(list, |t, a, b| index(t, a) < index(t, b));
        if matches!(tree[list].data, NodeData::FootnoteList { count } if count <= 0) {
            tree.detach(list);
            return;
        }
        tree.append_child(document, list);
    }
}

/// 노드마다 id 앞에 붙일 글을 낸다.
pub type IdPrefix = Rc<dyn Fn(&Tree, NodeId) -> Vec<u8>>;

struct HtmlRenderer {
    id_prefix: Option<IdPrefix>,
}

impl HtmlRenderer {
    fn link(&self, cx: &mut RenderContext<'_>, node: NodeId, prefix: &[u8]) {
        let NodeData::FootnoteLink(f) = cx.tree[node].data else { return };
        let i = f.index;
        // 둘째부터는 부른 차례를 붙인다
        let nth = if f.ref_index > 0 { f.ref_index.to_string() } else { String::new() };
        if cx.tree.kind(node) == NodeKind::FOOTNOTE_LINK {
            cx.push("<sup id=\"");
            cx.push(prefix);
            cx.push(format!("fnref{nth}:{i}\"><a href=\"#"));
            cx.push(prefix);
            cx.push(format!("fn:{i}\" class=\"footnote-ref\" role=\"doc-noteref\">{i}</a></sup>"));
        } else {
            cx.push("&#160;<a href=\"#");
            cx.push(prefix);
            cx.push(format!("fnref{nth}:{i}\" class=\"footnote-backref\" role=\"doc-backlink\">&#x21a9;&#xfe0e;</a>"));
        }
    }
}

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![NodeKind::FOOTNOTE_LINK, NodeKind::FOOTNOTE_BACKLINK, NodeKind::FOOTNOTE, NodeKind::FOOTNOTE_LIST]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        let kind = cx.tree.kind(node);
        if !entering {
            match kind {
                NodeKind::FOOTNOTE => cx.push("</li>\n"),
                NodeKind::FOOTNOTE_LIST => cx.push("</ol>\n</div>\n"),
                _ => {}
            }
            return Ok(WalkStatus::Continue);
        }
        if kind == NodeKind::FOOTNOTE_LIST {
            html::open_tag(cx, node, "div class=\"footnotes\" role=\"doc-endnotes\"", &GLOBAL_ATTRIBUTES, ">");
            cx.push(if cx.options.xhtml { "\n<hr />\n<ol>\n" } else { "\n<hr>\n<ol>\n" });
            return Ok(WalkStatus::Continue);
        }
        let prefix = self.id_prefix.as_ref().map(|f| f(cx.tree, node)).unwrap_or_default();
        if kind == NodeKind::FOOTNOTE {
            cx.push("<li id=\"");
            cx.push(&prefix);
            cx.push(format!("fn:{}\"", index(cx.tree, node)));
            render_attributes(cx.out, &cx.tree[node], &LIST_ITEM_ATTRIBUTES);
            cx.push(">\n");
        } else {
            self.link(cx, node, &prefix);
        }
        Ok(WalkStatus::Continue)
    }
}

/// 각주 확장.
#[derive(Clone, Default)]
pub struct Footnote {
    /// id 앞에 붙일 글. 한 쪽에 문서를 여럿 둘 때 쓴다.
    pub id_prefix: Option<IdPrefix>,
}

impl Extender for Footnote {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_block_parser(FootnoteBlockParser, 999);
        b.parser.add_inline_parser(FootnoteParser, 101);
        b.parser.add_ast_transformer(Transformer, 999);
        b.renderer.add_node_renderer(HtmlRenderer { id_prefix: self.id_prefix.clone() }, 500);
    }
}
