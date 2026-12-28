//! 들여쓴 코드 블록.

use super::{BlockParser, Context, State};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{Reader, Segment, SourceReader};
use crate::util;

pub struct CodeBlockParser;

/// 코드 줄이 탭으로 시작하면 탭을 공백으로 쪼개지 않고 그대로 둔다.
pub(super) fn preserve_leading_tab(segment: &mut Segment, reader: &mut SourceReader<'_>, indent: isize) {
    let offset = reader.line_offset() + indent;
    let (line, pos) = reader.position();
    reader.set_position(line, Segment::new(pos.start - 1, pos.stop));
    if offset == reader.line_offset() {
        segment.padding = 0;
        segment.start -= 1;
    }
    reader.set_position(line, pos);
}

fn push_line(node: NodeId, (pos, padding): (isize, isize), reader: &mut SourceReader<'_>, cx: &mut Context) {
    reader.advance_and_set_padding(pos, padding);
    let (_, mut segment) = reader.peek_line();
    if segment.padding != 0 {
        preserve_leading_tab(&mut segment, reader, 0);
    }
    segment.force_newline = true;
    cx.tree[node].lines.push(segment);
    reader.advance_to_eol();
}

impl BlockParser for CodeBlockParser {
    fn name(&self) -> &'static str {
        "CodeBlock"
    }

    fn trigger(&self) -> Option<&[u8]> {
        None
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let line = reader.peek_line().0?;
        let pos = util::indent_position(&line, reader.line_offset(), 4)?;
        if util::is_blank(&line) {
            return None;
        }
        let node = cx.tree.new_block(NodeKind::CODE_BLOCK, NodeData::None);
        push_line(node, pos, reader, cx);
        Some((node, State::NO_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let (line, segment) = reader.peek_line();
        let line = line.unwrap_or_default();
        if util::is_blank(&line) {
            cx.tree[node].lines.push(segment.trim_left_space_width(4, reader.source()));
            return State::CONTINUE | State::NO_CHILDREN;
        }
        let Some(pos) = util::indent_position(&line, reader.line_offset(), 4) else { return State::CLOSE };
        push_line(node, pos, reader, cx);
        State::CONTINUE | State::NO_CHILDREN
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let source = reader.source();
        let lines = &mut cx.tree[node].lines;
        while lines.last().is_some_and(|l| util::is_blank(&l.value(source))) {
            lines.pop();
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        false
    }

    fn can_accept_indented_line(&self) -> bool {
        true
    }
}
