//! 문단.

use super::{BlockParser, Context, State};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{Reader, SourceReader};
use crate::util;

pub struct ParagraphParser;

impl BlockParser for ParagraphParser {
    fn name(&self) -> &'static str {
        "Paragraph"
    }

    fn trigger(&self) -> Option<&[u8]> {
        None
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let (line, segment) = reader.peek_line();
        if line.is_none_or(|l| util::is_blank(&l)) {
            return None;
        }
        let node = cx.tree.new_block(NodeKind::PARAGRAPH, NodeData::None);
        cx.tree[node].lines.push(segment);
        reader.advance_to_eol();
        Some((node, State::NO_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let (line, segment) = reader.peek_line();
        if line.is_none_or(|l| util::is_blank(&l)) {
            return State::CLOSE;
        }
        cx.tree[node].lines.push(segment);
        reader.advance_to_eol();
        State::CONTINUE | State::NO_CHILDREN
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let source = reader.source();
        let lines = &mut cx.tree[node].lines;
        for l in lines.iter_mut() {
            *l = l.trim_left_space(source);
        }
        match lines.last_mut() {
            Some(l) => *l = l.trim_right_space(source),
            None => cx.tree.detach(node),
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        false
    }
}
