//! 할 일(`- [ ] 글`).

use crate::ast::{NodeData, NodeId, NodeKind, WalkStatus};
use crate::parser::{Context, InlineParser};
use crate::renderer::{Error, NodeRenderer, RenderContext};
use crate::text::{BlockReader, Reader};
use crate::{Builder, Extender};

pub struct TaskCheckBoxParser;

/// 정규식 `\s` 의 공백(폼 피드도 든다).
fn is_space(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

impl InlineParser for TaskCheckBoxParser {
    fn name(&self) -> &'static str {
        "TaskCheckBox"
    }

    fn trigger(&self) -> &[u8] {
        b"["
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        // 항목의 첫 블록 맨 앞에서만
        let item = cx.tree.parent(parent)?;
        if cx.tree.first_child(item) != Some(parent) || cx.tree.has_children(parent) || cx.tree.kind(item) != NodeKind::LIST_ITEM
        {
            return None;
        }
        let line = block.peek_line().0?;
        let [b'[', c, b']', rest @ ..] = &*line else { return None };
        let checked = matches!(c, b'x' | b'X');
        if !checked && !is_space(*c) {
            return None;
        }
        block.advance(3 + rest.iter().take_while(|&&c| is_space(c)).count() as isize);
        Some(cx.tree.new_inline(NodeKind::TASK_CHECK_BOX, NodeData::TaskCheckBox { checked }))
    }
}

struct HtmlRenderer;

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![NodeKind::TASK_CHECK_BOX]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        if entering {
            let checked = matches!(cx.tree[node].data, NodeData::TaskCheckBox { checked: true });
            cx.push(if checked { "<input checked=\"\" " } else { "<input " });
            cx.push("disabled=\"\" type=\"checkbox\"");
            cx.push(if cx.options.xhtml { " /> " } else { "> " });
        }
        Ok(WalkStatus::Continue)
    }
}

pub struct TaskList;

impl Extender for TaskList {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_inline_parser(TaskCheckBoxParser, 0);
        b.renderer.add_node_renderer(HtmlRenderer, 500);
    }
}
