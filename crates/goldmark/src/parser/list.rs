//! 목록과 목록 항목.

use super::heading::setext_bar;
use super::thematic_break::is_thematic_break;
use super::{BlockParser, Context, State};
use crate::ast::{List, NodeData, NodeId, NodeKind, Tree};
use crate::text::{Reader, SourceReader};
use crate::util;

/// 항목의 첫 줄.
struct Marker {
    /// 표시 앞 공백 수.
    indent: usize,
    /// 표시(`-`·`1.`) 바로 뒤.
    end: usize,
    /// 내용의 범위. 표시 뒤에 줄바꿈도 없으면 `None`.
    content: Option<(usize, usize)>,
    ordered: bool,
}

impl Marker {
    /// `-`·`*`·`+`·`.`·`)`.
    fn char(&self, line: &[u8]) -> u8 {
        line[self.end - 1]
    }

    fn is_empty_item(&self, line: &[u8]) -> bool {
        self.content.is_none_or(|(from, to)| util::is_blank(&line[from..to]))
    }

    /// 표시 뒤에서 내용까지의 너비.
    fn content_offset(&self, line: &[u8]) -> isize {
        match self.content {
            Some((from, _)) if !util::is_blank(&line[from..]) => {
                let (w, _) = util::indent_width(&line[from..], from as isize);
                if w > 4 { 1 } else { w } // 5칸부터는 들여쓴 코드
            }
            _ => 1,
        }
    }
}

fn parse_marker(line: &[u8]) -> Option<Marker> {
    let indent = line.iter().take_while(|&&c| c == b' ').count();
    if indent > 3 {
        return None;
    }
    let (end, ordered) = match line.get(indent)? {
        b'-' | b'*' | b'+' => (indent + 1, false),
        _ => {
            let digits = line[indent..].iter().take_while(|&&c| util::is_numeric(c)).count();
            if digits == 0 || digits > 9 || !matches!(line.get(indent + digits), Some(b'.' | b')')) {
                return None;
            }
            (indent + digits + 1, true)
        }
    };
    let content = match line.get(end) {
        None => None,
        Some(b'\n') => Some((end, line.len())),
        Some(_) => {
            if util::indent_width(&line[end..], 0).0 == 0 {
                return None;
            }
            Some((end, line.len() - usize::from(line.last() == Some(&b'\n'))))
        }
    };
    Some(Marker { indent, end, content, ordered })
}

/// 목록의 마지막 항목의 내용이 시작하는 너비.
fn last_offset(tree: &Tree, list: NodeId) -> isize {
    match tree.last_child(list).map(|c| &tree[c].data) {
        Some(NodeData::ListItem { offset }) => *offset,
        _ => 0,
    }
}

const TRIGGER: &[u8] = b"-+*0123456789";

/// 목록. [`ListItemParser`] 보다 먼저여야 한다.
pub struct ListParser;

impl BlockParser for ListParser {
    fn name(&self) -> &'static str {
        "List"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(TRIGGER)
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let last = cx.last_opened_block().map(|b| b.node);
        if std::mem::take(&mut cx.builtin.skip_list) || cx.tree.is(last, NodeKind::LIST) {
            return None;
        }
        let line = reader.peek_line().0?;
        let m = parse_marker(&line)?;
        let start = if m.ordered { line[m.indent..m.end - 1].iter().fold(0, |n, &c| n * 10 + isize::from(c - b'0')) } else { 0 };
        if cx.tree.is(last, NodeKind::PARAGRAPH) && last.and_then(|l| cx.tree.parent(l)) == Some(parent) {
            // 문단은 1 로 시작하고 비지 않은 항목만 끊는다
            if (m.ordered && start != 1) || m.is_empty_item(&line) {
                return None;
            }
        }
        let list = List { marker: m.char(&line), is_tight: true, start };
        cx.builtin.empty_item_with_blank_lines = false;
        Some((cx.tree.new_block(NodeKind::LIST, NodeData::List(list)), State::HAS_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        const NEXT: State = State(State::CONTINUE.0 | State::HAS_CHILDREN.0);
        let line = reader.peek_line().0.unwrap_or_default();
        let last_is_empty = cx.tree.last_child(node).is_none_or(|c| cx.tree.child_count(c) == 0);
        if util::is_blank(&line) {
            if last_is_empty {
                cx.builtin.empty_item_with_blank_lines = true;
            }
            return NEXT;
        }

        // 내용보다 덜 들어갔으면 새 항목일 수 있다:
        //
        //     - a
        //      - b
        //
        // 마지막 항목이 비었으면 그 너비를 모르므로 언제나 새 항목일 수 있다:
        //
        //     -
        //
        //       -
        let offset = last_offset(&cx.tree, node);
        let (indent, _) = util::indent_width(&line, reader.line_offset());
        if indent < offset || last_is_empty {
            if indent < 4
                && let Some(m) = parse_marker(&line)
                && m.indent as isize - offset < 4
            {
                let mark = m.char(&line);
                if !cx.tree[node].list().is_some_and(|l| l.can_continue(mark, m.ordered)) {
                    return State::CLOSE;
                }
                // 가로줄이 목록보다 먼저다. 다만 문단 뒤의 --- 는 제목 밑줄이다
                let rest = &line[m.end - 1..];
                if is_thematic_break(rest, 0) {
                    let last = cx.last_opened_block().map(|b| b.node);
                    if !(cx.tree.is(last, NodeKind::PARAGRAPH) && setext_bar(rest) == Some(b'-')) {
                        return State::CLOSE;
                    }
                }
                return NEXT;
            }
            if !last_is_empty || indent < offset {
                return State::CLOSE;
            }
        }
        // 빈 항목 뒤에 빈 줄이 있으면 내용이 이어질 수 없다
        if cx.builtin.empty_item_with_blank_lines { State::CLOSE } else { NEXT }
    }

    fn close(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let tree = &mut cx.tree;
        // 항목 사이나 항목 안의 블록 사이에 빈 줄이 있으면 느슨한 목록이다
        let loose = tree.children(node).enumerate().any(|(i, item)| {
            (i > 0 && tree[item].blank_previous_lines) || tree.children(item).skip(1).any(|c| tree[c].blank_previous_lines)
        });
        if loose {
            if let NodeData::List(l) = &mut tree[node].data {
                l.is_tight = false;
            }
            return;
        }
        let mut item = tree.first_child(node);
        while let Some(i) = item {
            let mut child = tree.first_child(i);
            while let Some(c) = child {
                child = tree.next_sibling(c);
                if tree.kind(c) == NodeKind::PARAGRAPH {
                    paragraph_to_text_block(tree, i, c);
                }
            }
            item = tree.next_sibling(i);
        }
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}

/// 빽빽한 목록의 문단은 `<p>` 없이 그린다.
pub(crate) fn paragraph_to_text_block(tree: &mut Tree, parent: NodeId, paragraph: NodeId) {
    let t = tree.new_block(NodeKind::TEXT_BLOCK, NodeData::None);
    tree[t].lines = std::mem::take(&mut tree[paragraph].lines);
    tree.replace_child(parent, paragraph, t);
}

pub struct ListItemParser;

impl BlockParser for ListItemParser {
    fn name(&self) -> &'static str {
        "ListItem"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(TRIGGER)
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        if cx.tree.kind(parent) != NodeKind::LIST {
            return None;
        }
        let line = reader.peek_line().0?;
        let m = parse_marker(&line)?;
        if m.indent as isize - last_offset(&cx.tree, parent) > 3 {
            return None;
        }
        cx.builtin.empty_item_with_blank_lines = false;

        let content_offset = m.content_offset(&line);
        let offset = m.end as isize + content_offset;
        let node = cx.tree.new_block(NodeKind::LIST_ITEM, NodeData::ListItem { offset });
        let Some((from, _)) = m.content.filter(|_| !m.is_empty_item(&line)) else {
            return Some((node, State::NO_CHILDREN));
        };
        let (pos, padding) = util::indent_position(&line[from..], from as isize, content_offset).unwrap_or((-1, -1));
        reader.advance_and_set_padding(m.end as isize + pos, padding);
        Some((node, State::HAS_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let line = reader.peek_line().0.unwrap_or_default();
        if util::is_blank(&line) {
            reader.advance_to_eol();
            return State::CONTINUE | State::HAS_CHILDREN;
        }
        let offset = cx.tree.parent(node).map_or(0, |p| last_offset(&cx.tree, p));
        let is_empty = cx.tree.child_count(node) == 0 && cx.builtin.empty_item_with_blank_lines;
        let (indent, _) = util::indent_width(&line, reader.line_offset());
        if (is_empty || indent < offset) && indent < 4 {
            if parse_marker(&line).is_some() {
                cx.builtin.skip_list = true; // 새 목록이 아니라 다음 항목이다
                return State::CLOSE;
            }
            if !is_empty {
                return State::CLOSE;
            }
        }
        let (pos, padding) = util::indent_position(&line, reader.line_offset(), offset).unwrap_or((-1, -1));
        reader.advance_and_set_padding(pos, padding);
        State::CONTINUE | State::HAS_CHILDREN
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}
