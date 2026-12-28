//! `*`·`_`·`~~` 처럼 여닫는 구분자(CommonMark 의 「delimiter run」).

use super::Context;
use crate::ast::{NodeId, Tree};
use crate::text::Segment;
use crate::util;

/// 구분자 종류마다의 규칙.
pub trait DelimiterProcessor {
    fn is_delimiter(&self, c: u8) -> bool;
    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool;
    /// 짝이 맞았을 때 감쌀 노드를 만든다. `consumes` 는 쓴 글자 수(1 이나 2)다.
    fn on_match(&self, consumes: usize, tree: &mut Tree) -> NodeId;
}

/// 구분자 묶음 하나. [`scan_delimiter`] 로 만들어 `segment` 를 채우고 [`Context::push_delimiter`] 로 넣는다.
#[derive(Clone)]
pub struct Delimiter {
    pub segment: Segment,
    pub can_open: bool,
    pub can_close: bool,
    /// 남은 글자 수.
    pub length: usize,
    pub original_length: usize,
    pub char: u8,
    pub processor: &'static dyn DelimiterProcessor,
}

impl Delimiter {
    pub fn new(can_open: bool, can_close: bool, length: usize, char: u8, processor: &'static dyn DelimiterProcessor) -> Self {
        Self { segment: Segment::default(), can_open, can_close, length, original_length: length, char, processor }
    }

    fn consume(&mut self, n: usize) {
        self.length -= n;
        self.segment = self.segment.with_stop(self.segment.start + self.length as isize);
    }

    /// `closer` 와 짝지을 때 쓸 글자 수. 0 이면 짝이 아니다(「3 의 배수」 규칙).
    fn consumption(&self, closer: &Delimiter) -> usize {
        if (self.can_close || closer.can_open)
            && (self.original_length + closer.original_length).is_multiple_of(3)
            && !closer.original_length.is_multiple_of(3)
        {
            return 0;
        }
        if self.length >= 2 && closer.length >= 2 { 2 } else { 1 }
    }
}

/// 줄 머리의 구분자 묶음을 읽는다. `before` 는 바로 앞 글자다. `minimum` 보다 짧으면 `None`.
pub fn scan_delimiter(
    line: &[u8],
    before: char,
    minimum: usize,
    processor: &'static dyn DelimiterProcessor,
) -> Option<Delimiter> {
    let c = *line.first()?;
    if !processor.is_delimiter(c) {
        return None;
    }
    let n = line.iter().take_while(|&&x| x == c).count();
    if n < minimum {
        return None;
    }
    let after = if n == line.len() { ' ' } else { util::char_at(line, n) };
    let (before_punct, before_space) = (util::is_punct_char(before), util::is_space_char(before));
    let (after_punct, after_space) = (util::is_punct_char(after), util::is_space_char(after));
    let left = !after_space && (!after_punct || before_space || before_punct);
    let right = !before_space && (!before_punct || after_space || after_punct);
    let (can_open, can_close) =
        if c == b'_' { (left && (!right || before_punct), right && (!left || after_punct)) } else { (left, right) };
    Some(Delimiter::new(can_open, can_close, n, c, processor))
}

/// 구분자 처리를 멈출 자리: 그때의 마지막 구분자. 구분자가 없었으면 `None` 이다.
///
/// 원본은 「바닥을 주지 않음」 과 「바닥이 빈 구분자」 를 다르게 다루므로([`process_delimiters`]) 둘을 나눠 둔다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bottom(pub Option<NodeId>);

impl Bottom {
    pub fn current(cx: &Context) -> Self {
        Self(cx.last_delimiter())
    }
}

/// 구분자의 짝을 맞춰 노드로 감싸고, 남은 것은 글로 바꾼다. `bottom` 까지만 본다.
///
/// 자식을 갖는 인라인을 닫을 때 부른다. `bottom` 이 없으면 처음 구분자부터 보고, 있으면 마지막 구분자의 앞 형제를 훑어 시작을 찾는다.
/// 그래서 있을 때는 마지막 구분자 하나뿐이면 짝을 맞추지 않는다(원본과 같다).
pub fn process_delimiters(bottom: Option<Bottom>, cx: &mut Context) {
    let Some(last) = cx.last_delimiter() else { return };
    let stop = bottom.and_then(|b| b.0);
    let mut closer = None; // 아래의 closer·opener·open·close 는 cx.delimiters 의 자리다
    if bottom.is_none() {
        closer = cx.first_delimiter;
    } else if stop != Some(last) {
        let mut c = cx.tree.previous_sibling(last);
        while let Some(n) = c.filter(|_| c != stop) {
            closer = cx.delimiter_index(n).or(closer);
            c = cx.tree.previous_sibling(n);
        }
    }
    while let Some(close) = closer {
        let list = &cx.delimiters;
        let slot = &list[close];
        let d = &slot.delimiter;
        if !d.can_close {
            closer = slot.next;
            continue;
        }
        let mut consume = 0;
        let mut maybe_opener = false;
        let before = |i: Option<usize>| i.map(|i| (i, &list[i])).filter(|(_, s)| Some(s.node) != stop);
        let mut opener = before(slot.previous);
        while let Some((_, s)) = opener {
            let od = &s.delimiter;
            if od.can_open && od.processor.can_open_closer(od, d) {
                maybe_opener = true;
                consume = od.consumption(d);
                if consume > 0 {
                    break;
                }
            }
            opener = before(s.previous);
        }
        let close_node = slot.node;
        let Some((open, open_slot)) = opener else {
            closer = slot.next;
            if !maybe_opener && !d.can_open {
                cx.remove_delimiter(close_node);
            }
            continue;
        };
        let open_node = open_slot.node;
        cx.delimiters[close].delimiter.consume(consume);
        let o = &mut cx.delimiters[open].delimiter;
        o.consume(consume);
        let node = o.processor.on_match(consume, &mut cx.tree);
        cx.tree.set_pos(node, o.segment.start);

        let mut child = cx.tree.next_sibling(open_node);
        while let Some(c) = child.filter(|&c| c != close_node) {
            child = cx.tree.next_sibling(c);
            cx.tree.append_child(node, c);
        }
        if let Some(parent) = cx.tree.parent(open_node) {
            cx.tree.insert_after(parent, open_node, node);
        }

        // 사이에 남은 구분자는 짝이 없다
        while let Some(n) = cx.delimiters[open].next.filter(|&n| n != close) {
            cx.remove_delimiter(cx.delimiters[n].node);
        }
        if cx.delimiters[open].delimiter.length == 0 {
            cx.remove_delimiter(open_node);
        }
        if cx.delimiters[close].delimiter.length == 0 {
            closer = cx.delimiters[close].next;
            cx.remove_delimiter(close_node);
        }
    }
    cx.clear_delimiters(stop);
}
