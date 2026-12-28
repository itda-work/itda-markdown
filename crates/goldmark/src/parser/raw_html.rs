//! 글 안의 HTML 태그·주석·선언.

use super::{Context, InlineParser};
use crate::ast::{NodeData, NodeId, NodeKind};
use crate::text::{BlockReader, Reader, Segment, Segments};

pub struct RawHtmlParser;

/// 리더에서 글자를 하나 앞서 보며 읽는다.
struct Chars<'r, 'a> {
    block: &'r mut BlockReader<'a>,
    /// 아직 쓰지 않은 글자와 그 바로 앞의 자리.
    next: Option<char>,
    before: (isize, Segment),
}

impl<'r, 'a> Chars<'r, 'a> {
    fn new(block: &'r mut BlockReader<'a>) -> Self {
        let before = block.position();
        let next = block.read_char().map(|c| c.0);
        Self { block, next, before }
    }

    fn bump(&mut self) {
        self.before = self.block.position();
        self.next = self.block.read_char().map(|c| c.0);
    }

    fn eat(&mut self, c: char) -> bool {
        let ok = self.next == Some(c);
        if ok {
            self.bump();
        }
        ok
    }

    fn eat_while(&mut self, pred: impl Fn(char) -> bool) -> usize {
        let mut n = 0;
        while self.next.is_some_and(&pred) {
            self.bump();
            n += 1;
        }
        n
    }

    /// 공백과 줄바꿈. 결과는 (글자 수, 줄바꿈이 뒤따르지 않는 CR 이 있었는지)다.
    fn spaces(&mut self) -> (usize, bool) {
        let (mut n, mut lone_cr) = (0, false);
        while let Some(c @ (' ' | '\t' | '\n' | '\r')) = self.next {
            self.bump();
            n += 1;
            lone_cr |= c == '\r' && self.next != Some('\n');
        }
        (n, lone_cr)
    }
}

/// `<` 뒤부터 태그 하나를 읽는다. 태그면 리더는 `>` 바로 뒤에 있다.
///
/// 원본은 정규식으로 찾는다. 닫히지 않는 태그에서도 읽은 만큼만 드는 것은 같다.
fn read_tag(block: &mut BlockReader<'_>) -> bool {
    let mut r = Chars::new(block);
    let close = r.eat('/');
    if !r.next.is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    r.eat_while(|c| c.is_ascii_alphanumeric() || c == '-');
    let mut spaces = r.spaces();
    while !close && spaces.0 > 0 && r.next.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '_' | ':')) {
        r.eat_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '_' | '-'));
        spaces = r.spaces();
        if !r.eat('=') {
            continue;
        }
        r.spaces();
        let ok = match r.next {
            Some(q @ ('"' | '\'')) => {
                r.bump();
                r.eat_while(|c| c != q);
                r.eat(q)
            }
            _ => r.eat_while(|c| c > ' ' && !matches!(c, '"' | '\'' | '=' | '<' | '>' | '`')) > 0,
        };
        if !ok {
            return false;
        }
        spaces = r.spaces();
    }
    if spaces.1 {
        return false; // 태그 끝에는 홀로 있는 CR 이 올 수 없다
    }
    if !close {
        r.eat('/');
    }
    if r.next != Some('>') {
        return false;
    }
    let (line, pos) = r.before;
    r.block.set_position(line, pos);
    r.block.advance(1);
    true
}

/// 두 자리 사이의 구간들.
fn segments_between(block: &mut BlockReader<'_>, start: (isize, Segment), end: (isize, Segment)) -> Segments {
    let mut segments = Segments::new();
    block.set_position(start.0, start.1);
    while block.peek_line().0.is_some() {
        let (l, seg) = block.position();
        if l == end.0 {
            segments.push(Segment::new(seg.start, end.1.start));
            block.advance(end.1.start - seg.start);
            break;
        }
        segments.push(Segment::new(seg.start, seg.stop));
        block.advance_line();
    }
    segments
}

/// `closer` 까지의 구간들. `skip` 은 찾기 전에 건너뛸 여는 글자 수다.
fn until(block: &mut BlockReader<'_>, mut skip: usize, closer: &[u8]) -> Option<Segments> {
    let mut segments = Segments::new();
    loop {
        let (line, segment) = block.peek_line();
        let line = line?;
        // 닫는 글은 모두 `>` 로 끝난다. 닫히지 않는 것이 이어지면 문단 끝까지 되풀이해 찾으므로 한 바이트 찾기를 쓴다
        let text = &line[skip..];
        if let Some(i) = memchr::memchr_iter(b'>', text).find(|&i| text[..=i].ends_with(closer)) {
            let n = (skip + i + 1) as isize;
            segments.push(segment.with_stop(segment.start + n));
            block.advance(n);
            return Some(segments);
        }
        skip = 0;
        segments.push(segment);
        block.advance_line();
    }
}

impl InlineParser for RawHtmlParser {
    fn name(&self) -> &'static str {
        "RawHTML"
    }

    fn trigger(&self) -> &[u8] {
        b"<"
    }

    fn parse(&self, _parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (line, segment) = block.peek_line();
        let line = line?;
        let short = |block: &mut BlockReader<'_>, n: isize| {
            block.advance(n);
            Some(vec![segment.with_stop(segment.start + n)])
        };
        let segments = match &line[1..] {
            [c, ..] | [b'/', c, ..] if c.is_ascii_alphanumeric() => {
                let start = block.position();
                block.advance(1);
                if !read_tag(block) {
                    return None;
                }
                let end = block.position();
                Some(segments_between(block, start, end))
            }
            [b'!', b'-', b'-', b'>', ..] => short(block, 5),
            [b'!', b'-', b'-', b'-', b'>', ..] => short(block, 6),
            [b'!', b'-', b'-', ..] => until(block, 4, b"-->"),
            [b'?', ..] => until(block, 0, b"?>"),
            [b'!', b'A'..=b'Z', ..] => until(block, 0, b">"),
            rest if rest.starts_with(b"![CDATA[") => until(block, 0, b"]]>"),
            _ => None,
        }?;
        Some(cx.tree.new_inline(NodeKind::RAW_HTML, NodeData::RawHtml(segments)))
    }
}
