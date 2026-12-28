//! 펜스 코드 블록.

use super::code_block::preserve_leading_tab;
use super::{BlockParser, Context, FenceData, State};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{Reader, Segment, SourceReader};
use crate::util;

pub struct FencedCodeBlockParser;

fn run(line: &[u8], c: u8) -> usize {
    line.iter().take_while(|&&x| x == c).count()
}

impl BlockParser for FencedCodeBlockParser {
    fn name(&self) -> &'static str {
        "FencedCodeBlock"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"~`")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let (line, segment) = reader.peek_line();
        let line = line?;
        let pos = cx.block_offset?;
        let char = line[pos];
        if !matches!(char, b'`' | b'~') {
            return None;
        }
        let length = run(&line[pos..], char);
        if length < 3 {
            return None;
        }
        let i = pos + length;
        let mut info = None;
        if i + 1 < line.len() {
            let rest = &line[i..];
            let left = util::trim_left_space_length(rest);
            let right = util::trim_right_space_length(rest);
            if left + right < rest.len() {
                if char == b'`' && rest[left..rest.len() - right].contains(&b'`') {
                    return None;
                }
                let start = segment.start - segment.padding + (i + left) as isize;
                let stop = segment.stop - right as isize;
                if start != stop {
                    info = Some(Segment::new(start, stop));
                }
            }
        }
        let node = cx.tree.new_block(NodeKind::FENCED_CODE_BLOCK, NodeData::FencedCodeBlock { info });
        cx.builtin.fence = Some(FenceData { char, indent: pos as isize, length, node });
        Some((node, State::NO_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let (line, segment) = reader.peek_line();
        let line = line.unwrap_or_default();
        let Some(fence) = &cx.builtin.fence else { return State::CLOSE };
        let (w, pos) = util::indent_width(&line, reader.line_offset());
        if w < 4 {
            let n = run(&line[pos..], fence.char);
            if n >= fence.length && util::is_blank(&line[pos + n..]) {
                reader.advance_to_eol();
                return State::CLOSE;
            }
        }
        let (pos, padding) = util::indent_position_padding(&line, reader.line_offset(), segment.padding, fence.indent)
            .filter(|p| p.0 >= 0)
            .unwrap_or_else(|| (util::first_non_space_position(&line).unwrap_or(0) as isize - segment.padding, 0));
        let mut seg = Segment::with_padding(segment.start + pos, segment.stop, padding);
        if padding != 0 {
            preserve_leading_tab(&mut seg, reader, fence.indent);
        }
        seg.force_newline = true; // 글이 줄바꿈 없이 끝나도 줄은 끝난다
        cx.tree[node].lines.push(seg);
        reader.advance_to_eol();
        State::CONTINUE | State::NO_CHILDREN
    }

    fn close(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        if cx.builtin.fence.as_ref().is_some_and(|f| f.node == node) {
            cx.builtin.fence = None;
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}
