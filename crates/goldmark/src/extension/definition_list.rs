//! 정의 목록(PHP Markdown Extra).

use crate::ast::{self, NodeData, NodeId, NodeKind, Tree, WalkStatus};
use crate::html::{self, GLOBAL_ATTRIBUTES};
use crate::parser::{BlockParser, Context, State, paragraph_to_text_block};
use crate::renderer::{Error, NodeRenderer, RenderContext};
use crate::text::{Reader, SourceReader};
use crate::util;
use crate::{Builder, Extender};

fn list_data(tree: &mut Tree, n: NodeId) -> Option<&mut ast::DefinitionList> {
    if let NodeData::DefinitionList(l) = &mut tree[n].data { Some(l) } else { None }
}

/// 들여쓰지 않은 `:` 의 자리.
fn mark(line: &[u8], cx: &Context) -> Option<usize> {
    cx.block_offset.filter(|&pos| line[pos] == b':' && cx.block_indent == 0)
}

/// 목록. 줄을 읽지 않고 열기만 한다. 같은 `:` 를 [`DefinitionDescriptionParser`] 가 읽는다.
pub struct DefinitionListParser;

impl BlockParser for DefinitionListParser {
    fn name(&self) -> &'static str {
        "DefinitionList"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b":")
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        if cx.tree.kind(parent) == NodeKind::DEFINITION_LIST {
            return None;
        }
        let line = reader.peek_line().0?;
        let pos = mark(&line, cx)? as isize;
        let (w, _) = util::indent_width(&line[pos as usize + 1..], pos + 1);
        if w < 1 {
            return None;
        }
        // 8칸부터는 들여쓴 코드로 시작한다
        let offset = if w >= 8 { 5 } else { w } + pos + 1;

        let last = cx.tree.last_child(parent)?;
        let (list, paragraph) = if cx.tree.kind(last) == NodeKind::PARAGRAPH {
            (cx.tree.previous_sibling(last), Some(last))
        } else {
            (Some(last), None)
        };
        // 앞에 목록이 있으면 그 목록을 다시 연다
        if let Some(list) = list.filter(|&l| cx.tree.kind(l) == NodeKind::DEFINITION_LIST) {
            if let Some(d) = list_data(&mut cx.tree, list) {
                d.offset = offset;
                d.temporary_paragraph = paragraph;
            }
            return Some((list, State::HAS_CHILDREN));
        }
        let data = ast::DefinitionList { offset, temporary_paragraph: Some(paragraph?) };
        let list = cx.tree.new_block(NodeKind::DEFINITION_LIST, NodeData::DefinitionList(data));
        Some((list, State::HAS_CHILDREN | State::REQUIRE_PARAGRAPH))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let line = reader.peek_line().0.unwrap_or_default();
        if util::is_blank(&line) {
            return State::CONTINUE | State::HAS_CHILDREN;
        }
        let offset = list_data(&mut cx.tree, node).map_or(0, |l| l.offset);
        let (w, _) = util::indent_width(&line, reader.line_offset());
        if w < offset {
            return State::CLOSE;
        }
        let (pos, padding) = util::indent_position(&line, reader.line_offset(), offset).unwrap_or((-1, -1));
        reader.advance_and_set_padding(pos, padding);
        State::CONTINUE | State::HAS_CHILDREN
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}

/// 설명. 목록 앞의 문단이 있으면 줄마다 용어로 바꾼다.
pub struct DefinitionDescriptionParser;

impl BlockParser for DefinitionDescriptionParser {
    fn name(&self) -> &'static str {
        "DefinitionDescription"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b":")
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let line = reader.peek_line().0?;
        let pos = mark(&line, cx)?;
        let list = list_data(&mut cx.tree, parent)?;
        let offset = list.offset;
        if let Some(p) = list.temporary_paragraph.take() {
            for l in std::mem::take(&mut cx.tree[p].lines) {
                let term = cx.tree.new_block(NodeKind::DEFINITION_TERM, NodeData::None);
                cx.tree[term].lines.push(l.trim_right_space(reader.source()));
                cx.tree.append_child(parent, term);
            }
            cx.tree.detach(p);
        }
        let from = pos as isize + 1;
        let (cpos, padding) = util::indent_position(&line[pos + 1..], from, offset - from).unwrap_or((-1, -1));
        reader.advance_and_set_padding(cpos + 1, padding);
        let data = NodeData::DefinitionDescription { tight: false };
        Some((cx.tree.new_block(NodeKind::DEFINITION_DESCRIPTION, data), State::HAS_CHILDREN))
    }

    fn continue_block(&self, _node: NodeId, _reader: &mut SourceReader<'_>, _cx: &mut Context) -> State {
        State::CONTINUE | State::HAS_CHILDREN
    }

    /// 원본의 버그를 그대로 둔다: 빽빽한 설명에서 첫 문단만 `<p>` 없는 글로 바뀐다(바꾼 뒤 다음 형제를 잃는다).
    fn close(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let tight = !cx.tree[node].blank_previous_lines;
        cx.tree[node].data = NodeData::DefinitionDescription { tight };
        if tight {
            let first = cx.tree.children(node).find(|&c| cx.tree.kind(c) == NodeKind::PARAGRAPH);
            if let Some(p) = first {
                paragraph_to_text_block(&mut cx.tree, node, p);
            }
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}

struct HtmlRenderer;

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![NodeKind::DEFINITION_LIST, NodeKind::DEFINITION_TERM, NodeKind::DEFINITION_DESCRIPTION]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        let (tag, close, newline) = match cx.tree.kind(node) {
            NodeKind::DEFINITION_LIST => ("dl", "</dl>\n", true),
            NodeKind::DEFINITION_TERM => ("dt", "</dt>\n", false),
            _ => {
                let tight = matches!(cx.tree[node].data, NodeData::DefinitionDescription { tight: true });
                ("dd", "</dd>\n", !tight)
            }
        };
        html::wrap(cx, node, entering, tag, &GLOBAL_ATTRIBUTES, close);
        if entering && newline {
            cx.push("\n");
        }
        Ok(WalkStatus::Continue)
    }
}

pub struct DefinitionList;

impl Extender for DefinitionList {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_block_parser(DefinitionListParser, 101);
        b.parser.add_block_parser(DefinitionDescriptionParser, 102);
        b.renderer.add_node_renderer(HtmlRenderer, 500);
    }
}
