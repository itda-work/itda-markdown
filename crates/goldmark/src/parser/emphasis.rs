//! 강조(`*`·`_`).

use super::{Context, Delimiter, DelimiterProcessor, InlineParser, scan_delimiter};
use crate::ast::{NodeData, NodeId, NodeKind, Tree};
use crate::text::{BlockReader, Reader};

struct Processor;

impl DelimiterProcessor for Processor {
    fn is_delimiter(&self, c: u8) -> bool {
        matches!(c, b'*' | b'_')
    }

    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool {
        opener.char == closer.char
    }

    fn on_match(&self, consumes: usize, tree: &mut Tree) -> NodeId {
        tree.new_inline(NodeKind::EMPHASIS, NodeData::Emphasis { level: consumes })
    }
}

pub struct EmphasisParser;

impl InlineParser for EmphasisParser {
    fn name(&self) -> &'static str {
        "Emphasis"
    }

    fn trigger(&self) -> &[u8] {
        b"*_"
    }

    fn parse(&self, _parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let before = block.preceding_character();
        let (line, segment) = block.peek_line();
        let mut d = scan_delimiter(&line?, before, 1, &Processor)?;
        d.segment = segment.with_stop(segment.start + d.length as isize);
        block.advance(d.length as isize);
        Some(cx.push_delimiter(d))
    }
}
