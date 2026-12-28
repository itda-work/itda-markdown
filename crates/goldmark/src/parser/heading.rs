//! 제목: `#` 꼴과 밑줄 꼴.

use super::{BlockParser, Context, State, parse_attributes};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{EOF, Reader, Segment, SourceReader};
use crate::util;

/// 제목 옵션. [`super::Config::heading`] 에 둔다.
#[derive(Clone, Copy, Debug, Default)]
pub struct HeadingConfig {
    /// id 가 없는 제목에 글로 지은 id 를 단다.
    pub auto_heading_id: bool,
    /// 제목 끝의 `{…}` 를 속성으로 읽는다.
    pub attribute: bool,
}

fn new_heading(level: usize, cx: &mut Context) -> NodeId {
    cx.tree.new_block(NodeKind::HEADING, NodeData::Heading { level })
}

/// id 가 있으면 쓴 것으로 적고, 없으면 짓는다.
fn assign_id(node: NodeId, reader: &SourceReader<'_>, cx: &mut Context) {
    if !cx.heading.auto_heading_id {
        return;
    }
    if let Some(id) = cx.tree[node].attribute(b"id") {
        // 원본은 id 가 글이 아니면(`{id=1}`) panic 한다. 여기서는 적지 않고 넘어간다
        if let Some(id) = id.as_bytes() {
            cx.ids.put(id);
        }
        return;
    }
    let line = cx.tree[node].lines.last().map(|l| l.value(reader.source())).unwrap_or_default();
    let id = cx.ids.generate(&line, NodeKind::HEADING);
    cx.tree[node].set_attribute(&b"id"[..], id);
}

/// 마지막 줄 끝의 속성을 떼어 노드에 단다.
fn take_attributes(node: NodeId, reader: &SourceReader<'_>, cx: &mut Context) {
    let source = reader.source();
    let Some(&last) = cx.tree[node].lines.last() else { return };
    let line = last.value(source);
    let mut r = SourceReader::new(&line);
    loop {
        match r.peek() {
            EOF | b'\n' => return,
            b'\\' => {
                r.advance(1);
                if util::is_punct(r.peek()) {
                    r.advance(1);
                }
                continue;
            }
            b'{' => {
                let (l, start) = r.position();
                if let Some(attrs) = parse_attributes(&mut r)
                    && r.peek_line().0.is_none_or(|l| util::is_blank(&l))
                {
                    for a in attrs {
                        cx.tree[node].set_attribute(a.name, a.value);
                    }
                    let mut last = last;
                    last.stop = last.start + start.start;
                    if let Some(l) = cx.tree[node].lines.last_mut() {
                        *l = last.trim_right_space(source);
                    }
                    return;
                }
                r.set_position(l, start);
            }
            _ => {}
        }
        r.advance(1);
    }
}

/// `# 제목`.
pub struct AtxHeadingParser;

impl BlockParser for AtxHeadingParser {
    fn name(&self) -> &'static str {
        "ATXHeading"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"#")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let (line, segment) = reader.peek_line();
        let line = line?;
        let pos = cx.block_offset?;
        let level = line[pos..].iter().take_while(|&&c| c == b'#').count();
        if level == 0 || level > 6 {
            return None;
        }
        let i = pos + level;
        if i == line.len() {
            return Some((new_heading(level, cx), State::NO_CHILDREN)); // 줄바꿈 없는 `#`
        }
        let spaces = util::trim_left_space_length(&line[i..]);
        if spaces == 0 {
            return None;
        }
        let start = (i + spaces).min(line.len() - 1) as isize;
        let node = new_heading(level, cx);
        let base = segment.start - segment.padding;
        let mut head = Segment::new(base + start, base + line.len() as isize).trim_right_space(reader.source());
        if head.is_empty() {
            reader.advance_to_eol();
            return Some((node, State::NO_CHILDREN));
        }
        if cx.heading.attribute {
            cx.tree[node].lines.push(head);
            take_attributes(node, reader, cx);
            head = cx.tree[node].lines[0];
            cx.tree[node].lines.clear();
        }

        // 닫는 # 들
        let line = head.value(reader.source());
        let mut stop = line.len();
        if stop > 0 {
            let mut i = stop - 1;
            while line[i] == b'#' && i > 0 {
                i -= 1;
            }
            if i == 0 && line[0] == b'#' {
                reader.advance_to_eol();
                return Some((node, State::NO_CHILDREN)); // `### ###`
            }
            if i != stop - 1 && util::is_space(line[i]) {
                stop = i - util::trim_right_space_length(&line[..i]);
            }
        }
        head.stop = head.start + stop as isize;
        cx.tree[node].lines.push(head);
        reader.advance_to_eol();
        Some((node, State::NO_CHILDREN))
    }

    fn continue_block(&self, _node: NodeId, _reader: &mut SourceReader<'_>, _cx: &mut Context) -> State {
        State::CLOSE
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        assign_id(node, reader, cx);
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}

/// 제목 밑줄의 글자(`=` 나 `-`).
pub(super) fn setext_bar(line: &[u8]) -> Option<u8> {
    let start = line.iter().take_while(|&&c| c == b' ').count();
    if start > 3 {
        return None;
    }
    let rest = &line[start..];
    let c = if rest.first() == Some(&b'=') { b'=' } else { b'-' };
    let n = rest.iter().take_while(|&&x| x == c).count();
    (n > 0 && n == rest.len() - util::trim_right_space_length(rest)).then_some(c)
}

/// 밑줄 꼴 제목. 앞 문단을 제목으로 바꾼다.
pub struct SetextHeadingParser;

impl BlockParser for SetextHeadingParser {
    fn name(&self) -> &'static str {
        "SetextHeading"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"-=")
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let last = cx.last_opened_block()?.node;
        if cx.tree.kind(last) != NodeKind::PARAGRAPH || cx.tree.parent(last) != Some(parent) {
            return None;
        }
        let (line, segment) = reader.peek_line();
        let level = if setext_bar(&line?)? == b'-' { 2 } else { 1 };
        let node = new_heading(level, cx);
        cx.tree[node].lines.push(segment);
        cx.builtin.temporary_paragraph = Some(last);
        Some((node, State::NO_CHILDREN | State::REQUIRE_PARAGRAPH))
    }

    fn continue_block(&self, _node: NodeId, _reader: &mut SourceReader<'_>, _cx: &mut Context) -> State {
        State::CLOSE
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let Some(paragraph) = cx.builtin.temporary_paragraph.take() else { return };
        let bar = std::mem::take(&mut cx.tree[node].lines);
        if let Some(first) = cx.tree[paragraph].lines.first() {
            let start = first.start;
            cx.tree.set_pos(node, start);
            cx.tree[node].lines = cx.tree[paragraph].lines.clone();
            cx.tree[node].blank_previous_lines = cx.tree[paragraph].blank_previous_lines;
            cx.tree.detach(paragraph);
        } else {
            // 문단이 모두 참조 정의였다. 밑줄은 글이 된다
            let bar = bar[0].trim_left_space(reader.source());
            let next = cx.tree.next_sibling(node).filter(|&n| cx.tree.kind(n) == NodeKind::PARAGRAPH);
            if let Some(next) = next {
                cx.tree[next].lines.insert(0, bar);
            } else if let Some(parent) = cx.tree.parent(node) {
                let p = cx.tree.new_block(NodeKind::PARAGRAPH, NodeData::None);
                cx.tree[p].lines.push(bar);
                cx.tree.insert_after(parent, node, p);
            }
            cx.tree.detach(node);
        }
        if cx.heading.attribute {
            take_attributes(node, reader, cx);
        }
        assign_id(node, reader, cx);
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}
