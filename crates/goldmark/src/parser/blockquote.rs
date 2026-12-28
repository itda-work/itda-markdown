//! 인용.

use super::{BlockParser, Context, State};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{Reader, SourceReader};
use crate::util;

pub struct BlockquoteParser;

/// `>` 와 그 뒤 공백 하나를 읽는다.
fn read_mark(reader: &mut SourceReader<'_>) -> bool {
    let line = reader.peek_line().0.unwrap_or_default();
    let (w, pos) = util::indent_width(&line, reader.line_offset());
    if w > 3 || line.get(pos) != Some(&b'>') {
        return false;
    }
    let pos = pos + 1;
    reader.advance(pos as isize);
    match line.get(pos) {
        Some(b' ') => reader.advance_and_set_padding(1, 0),
        Some(b'\t') => {
            let padding = util::tab_width(reader.line_offset()) - 1;
            reader.advance_and_set_padding(1, padding);
        }
        _ => {}
    }
    true
}

impl BlockParser for BlockquoteParser {
    fn name(&self) -> &'static str {
        "Blockquote"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b">")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        read_mark(reader).then(|| (cx.tree.new_block(NodeKind::BLOCKQUOTE, NodeData::None), State::HAS_CHILDREN))
    }

    fn continue_block(&self, _node: NodeId, reader: &mut SourceReader<'_>, _cx: &mut Context) -> State {
        if read_mark(reader) { State::CONTINUE | State::HAS_CHILDREN } else { State::CLOSE }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}
