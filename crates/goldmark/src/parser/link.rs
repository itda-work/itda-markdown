//! 링크와 그림.

use super::{Bottom, Context, InlineParser, process_delimiters};
use crate::ast::{Bytes, Link, NodeData, NodeId, NodeKind, ReferenceLink, ReferenceLinkType, Tree};
use crate::text::{BlockReader, FindClosureOptions, Reader, Segment};
use crate::util;

pub(super) const CLOSURE: FindClosureOptions =
    FindClosureOptions { code_span: false, nesting: false, newline: true, advance: true };

/// 이름은 대괄호 안에서 999 글자까지다. 아래 비교들의 단위는 원본처럼 바이트다.
const MAX_LABEL: usize = 999;

pub struct LinkParser;

/// 여는 `[` 나 `![`.
#[derive(Clone, Copy)]
struct Label {
    node: NodeId,
    segment: Segment,
    is_image: bool,
}

fn label_segment(tree: &Tree, n: NodeId) -> (Segment, bool) {
    match tree[n].data {
        NodeData::LinkLabelState { segment, is_image } => (segment, is_image),
        _ => unreachable!("링크 라벨이 아닌 노드"),
    }
}

/// 구간들의 글을 잇는다.
pub(super) fn join(block: &BlockReader<'_>, segments: &[Segment]) -> Vec<u8> {
    segments.iter().flat_map(|&s| block.value(s)).collect()
}

/// 제목. 여러 줄인데 모두 비면 제목이 없는 것으로 본다(원본의 nil 과 같게).
pub(super) fn join_title(block: &BlockReader<'_>, segments: &[Segment]) -> Option<Bytes> {
    let v = join(block, segments);
    (segments.len() == 1 || !v.is_empty()).then(|| v.into())
}

fn open_label(block: &mut BlockReader<'_>, pos: isize, is_image: bool, cx: &mut Context) -> NodeId {
    cx.builtin.link_bottoms.push(Bottom::current(cx));
    let segment = Segment::new(pos - isize::from(is_image), pos + 1);
    let n = cx.tree.new_inline(NodeKind::LINK_LABEL_STATE, NodeData::LinkLabelState { segment, is_image });
    cx.builtin.link_labels.push(n);
    block.advance(1);
    n
}

/// 링크가 되지 않은 `[` 를 글로 되돌린다.
fn give_up(label: Label, cx: &mut Context) -> Option<NodeId> {
    if let Some(p) = cx.tree.parent(label.node) {
        cx.tree.merge_or_replace_text(p, label.node, label.segment);
    }
    cx.builtin.link_bottoms.pop();
    None
}

/// `n` 과 그 뒤 형제들, 그 자손에 링크가 있는지.
fn contains_link(tree: &Tree, n: NodeId) -> bool {
    let mut stack = vec![n];
    while let Some(n) = stack.pop() {
        if tree.kind(n) == NodeKind::LINK {
            return true;
        }
        stack.extend(tree.next_sibling(n));
        stack.extend(tree.first_child(n));
    }
    false
}

/// 링크 노드를 만들고, `[` 뒤의 노드들을 그 안으로 옮긴다.
fn finish(parent: NodeId, label: Label, link: Link, cx: &mut Context) -> NodeId {
    let bottom = cx.builtin.link_bottoms.pop();
    process_delimiters(bottom, cx);
    let kind = if label.is_image { NodeKind::IMAGE } else { NodeKind::LINK };
    let n = cx.tree.new_inline(kind, NodeData::Link(Box::new(link)));
    let mut child = cx.tree.next_sibling(label.node);
    while let Some(c) = child {
        child = cx.tree.next_sibling(c);
        cx.tree.append_child(n, c);
    }
    cx.tree.remove_child(parent, label.node);
    cx.tree.set_pos(n, label.segment.start);
    n
}

fn reference_link(cx: &mut Context, link_type: ReferenceLinkType, value: Vec<u8>) -> Option<Link> {
    let r = cx.find_reference(&value)?;
    Some(Link { destination: r.destination, title: r.title, reference: Some(ReferenceLink { link_type, value }) })
}

/// `[글](주소 "제목")` 의 괄호.
fn parse_inline_link(block: &mut BlockReader<'_>) -> Option<Link> {
    block.advance(1); // (
    block.skip_spaces();
    let mut link = Link::default();
    if block.peek() != b')' {
        link.destination = parse_destination(block)?;
        block.skip_spaces();
        if block.peek() != b')' {
            link.title = parse_title(block)?;
            block.skip_spaces();
            if block.peek() != b')' {
                return None;
            }
        }
    }
    block.advance(1);
    Some(link)
}

enum Full {
    Link(Link),
    /// `[` 가 닫혔지만 그런 참조가 없다. 앞의 `[글]` 도 링크가 아니다.
    NoReference,
    NotClosed,
}

/// `[글][이름]` 이나 `[글][]` 의 뒤 대괄호.
fn parse_full_reference(label: Label, block: &mut BlockReader<'_>, cx: &mut Context) -> Full {
    let (_, org) = block.position();
    block.advance(1); // [
    let Some(segments) = block.find_closure(b'[', b']', CLOSURE) else { return Full::NotClosed };
    let mut name = join(block, &segments);
    let mut link_type = ReferenceLinkType::Full;
    if util::is_blank(&name) {
        name = block.value(Segment::new(label.segment.stop, org.start - 1));
        link_type = ReferenceLinkType::Collapsed;
    }
    if name.len() > MAX_LABEL {
        return Full::NoReference;
    }
    reference_link(cx, link_type, name).map_or(Full::NoReference, Full::Link)
}

pub(super) fn parse_destination(block: &mut BlockReader<'_>) -> Option<Bytes> {
    block.skip_spaces();
    let (line, _) = block.peek_line();
    let line = line.unwrap_or_default();
    let escaped = |i: usize| line[i] == b'\\' && i + 1 < line.len() && util::is_punct(line[i + 1]);
    if block.peek() == b'<' {
        let mut i = 1;
        while i < line.len() {
            if escaped(i) {
                i += 2;
                continue;
            }
            if line[i] == b'>' {
                block.advance(i as isize + 1);
                return Some(line[1..i].into());
            }
            i += 1;
        }
        return None;
    }
    let mut opened = 0;
    let mut i = 0;
    while i < line.len() {
        if escaped(i) {
            i += 2;
            continue;
        }
        match line[i] {
            b'(' => opened += 1,
            b')' if opened == 0 => break,
            b')' => opened -= 1,
            c if util::is_space(c) => break,
            _ => {}
        }
        i += 1;
    }
    block.advance(i as isize);
    (i != 0).then(|| line[..i].into())
}

/// 바깥 `None` 은 제목이 아니라는 뜻이다.
fn parse_title(block: &mut BlockReader<'_>) -> Option<Option<Bytes>> {
    block.skip_spaces();
    let opener = block.peek();
    let closer = title_closer(opener)?;
    block.advance(1);
    let segments = block.find_closure(opener, closer, CLOSURE)?;
    Some(join_title(block, &segments))
}

pub(super) fn title_closer(opener: u8) -> Option<u8> {
    match opener {
        b'"' | b'\'' => Some(opener),
        b'(' => Some(b')'),
        _ => None,
    }
}

impl InlineParser for LinkParser {
    fn name(&self) -> &'static str {
        "Link"
    }

    fn trigger(&self) -> &[u8] {
        b"![]"
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (line, segment) = block.peek_line();
        let line = line?;
        match line[0] {
            b'!' => {
                if line.get(1) != Some(&b'[') {
                    return None;
                }
                block.advance(1);
                return Some(open_label(block, segment.start + 1, true, cx));
            }
            b'[' => return Some(open_label(block, segment.start, false, cx)),
            _ => {}
        }

        // ]
        let node = cx.builtin.link_labels.pop()?;
        let (label_seg, is_image) = label_segment(&cx.tree, node);
        let label = Label { node, segment: label_seg, is_image };
        block.advance(1);
        if let (Some(&first), Some(&last)) = (cx.builtin.link_labels.first(), cx.builtin.link_labels.last()) {
            let length = label_segment(&cx.tree, last).0.stop - label_segment(&cx.tree, first).0.start;
            if length > MAX_LABEL as isize - 1 {
                return give_up(label, cx);
            }
        }
        // 링크 안에는 링크가 올 수 없다
        if !is_image && contains_link(&cx.tree, node) {
            return give_up(label, cx);
        }

        let (l, pos) = block.position();
        let mut link = None;
        match block.peek() {
            b'(' => link = parse_inline_link(block),
            b'[' => match parse_full_reference(label, block, cx) {
                Full::Link(l) => link = Some(l),
                Full::NoReference => return give_up(label, cx),
                Full::NotClosed => {}
            },
            _ => {}
        }
        if link.is_none() {
            block.set_position(l, pos);
            let name = block.value(Segment::new(label.segment.stop, segment.start));
            if name.len() <= MAX_LABEL {
                link = reference_link(cx, ReferenceLinkType::Shortcut, name);
            }
        }
        match link {
            Some(link) => Some(finish(parent, label, link, cx)),
            None => give_up(label, cx),
        }
    }

    fn close_block(&self, _parent: NodeId, _block: &mut BlockReader<'_>, cx: &mut Context) {
        cx.builtin.link_bottoms.clear();
        for n in std::mem::take(&mut cx.builtin.link_labels) {
            let (segment, _) = label_segment(&cx.tree, n);
            if let Some(p) = cx.tree.parent(n) {
                let t = cx.tree.new_text(segment);
                cx.tree.replace_child(p, n, t);
            }
        }
    }
}
