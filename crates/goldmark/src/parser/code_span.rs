//! 코드 스팬.

use super::{Context, InlineParser};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{BlockReader, Reader, Segments};
use crate::util;

pub struct CodeSpanParser;

fn is_space_or_newline(c: u8) -> bool {
    matches!(c, b' ' | b'\n')
}

impl InlineParser for CodeSpanParser {
    fn name(&self) -> &'static str {
        "CodeSpan"
    }

    fn trigger(&self) -> &[u8] {
        b"`"
    }

    fn parse(&self, _parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (line, start) = block.peek_line();
        let opener = line?.iter().take_while(|&&c| c == b'`').count();
        block.advance(opener as isize);
        let (l, pos) = block.position();
        // 닫히지 않으면 버리므로 노드는 닫힌 뒤에 만든다
        let mut segments = Segments::new();
        'lines: loop {
            let (line, segment) = block.peek_line();
            let Some(line) = line else {
                block.set_position(l, pos);
                return Some(cx.tree.new_text(start.with_stop(start.start + opener as isize)));
            };
            let mut i = 0;
            while let Some(at) = util::index_byte(&line[i..], b'`') {
                i += at;
                let n = line[i..].iter().take_while(|&&c| c == b'`').count();
                i += n;
                if n == opener {
                    let segment = segment.with_stop(segment.start + (i - n) as isize);
                    if !segment.is_empty() {
                        segments.push(segment);
                    }
                    block.advance(i as isize);
                    break 'lines;
                }
            }
            segments.push(segment);
            block.advance_line();
        }

        let source = block.source();
        let count = segments.len();
        if segments.iter().any(|s| !util::is_blank(&s.value(source))) {
            // 양끝이 모두 공백이면 하나씩 뺀다
            let (first, last) = (segments[0], segments[count - 1]);
            if !first.is_empty()
                && is_space_or_newline(source[first.start as usize])
                && !last.is_empty()
                && is_space_or_newline(source[last.stop as usize - 1])
            {
                segments[0] = first.with_start(first.start + 1);
                let last = segments[count - 1];
                segments[count - 1] = last.with_stop(last.stop - 1);
            }
        }
        let node = cx.tree.new_inline(NodeKind::CODE_SPAN, NodeData::None);
        for s in segments {
            let t = cx.tree.new_raw_text(s);
            cx.tree.append_child(node, t);
        }
        Some(node)
    }
}
