//! 가로줄.

use super::{BlockParser, Context, State};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{Reader, SourceReader};
use crate::util;

pub struct ThematicBreakParser;

pub(super) fn is_thematic_break(line: &[u8], offset: isize) -> bool {
    let (w, pos) = util::indent_width(line, offset);
    if w > 3 {
        return false;
    }
    let mut marks = line[pos..].iter().filter(|&&c| !util::is_space(c));
    let Some(&mark) = marks.next() else { return false };
    let mut count = 1;
    matches!(mark, b'*' | b'-' | b'_')
        && marks.all(|&c| {
            count += 1;
            c == mark
        })
        && count > 2
}

impl BlockParser for ThematicBreakParser {
    fn name(&self) -> &'static str {
        "ThematicBreak"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"-*_")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let line = reader.peek_line().0?;
        if !is_thematic_break(&line, reader.line_offset()) {
            return None;
        }
        reader.advance_to_eol();
        Some((cx.tree.new_block(NodeKind::THEMATIC_BREAK, NodeData::None), State::NO_CHILDREN))
    }

    fn continue_block(&self, _node: NodeId, _reader: &mut SourceReader<'_>, _cx: &mut Context) -> State {
        State::CLOSE
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}
