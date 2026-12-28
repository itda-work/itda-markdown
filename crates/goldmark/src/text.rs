//! 원문의 구간([`Segment`])과 그것을 줄 단위로 읽는 두 리더.
//!
//! goldmark `text/segment.go`·`text/reader.go` 를 옮겼다. 자리는 Go 처럼 부호 있는 수다(-1 이 「없음」 이다).

use std::borrow::Cow;

use crate::util;

/// 원문의 한 구간. `padding` 은 앞에 붙는 공백 수(탭을 쪼갰을 때)다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    pub start: isize,
    pub stop: isize,
    pub padding: isize,
    /// 값이 줄바꿈으로 끝나지 않으면 붙인다.
    pub force_newline: bool,
}

/// 블록이 가진 줄들.
pub type Segments = Vec<Segment>;

impl Segment {
    pub const fn new(start: isize, stop: isize) -> Self {
        Self::with_padding(start, stop, 0)
    }

    pub const fn with_padding(start: isize, stop: isize, padding: isize) -> Self {
        Self { start, stop, padding, force_newline: false }
    }

    fn slice<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start as usize..self.stop as usize]
    }

    /// 구간의 글.
    pub fn value<'a>(&self, source: &'a [u8]) -> Cow<'a, [u8]> {
        let s = self.slice(source);
        let newline = self.force_newline && (self.padding > 0 || !s.is_empty()) && s.last() != Some(&b'\n');
        if self.padding == 0 && !newline {
            return Cow::Borrowed(s);
        }
        let mut v = Vec::with_capacity(self.padding as usize + s.len() + 1);
        v.resize(self.padding as usize, b' ');
        v.extend_from_slice(s);
        if newline {
            v.push(b'\n');
        }
        Cow::Owned(v)
    }

    #[allow(clippy::len_without_is_empty)] // is_empty 는 아래에 있고 뜻이 다르다(원본과 같게)
    pub fn len(&self) -> isize {
        self.stop - self.start + self.padding
    }

    pub fn is_empty(&self) -> bool {
        self.start >= self.stop && self.padding == 0
    }

    /// 이 구간의 머리부터 `other` 의 머리까지. 두 구간은 같은 줄이어야 한다.
    pub fn between(&self, other: Segment) -> Segment {
        assert!(self.stop == other.stop, "invalid state");
        Self::with_padding(self.start, other.start, self.padding - other.padding)
    }

    pub fn trim_right_space(&self, source: &[u8]) -> Segment {
        let v = self.slice(source);
        let l = util::trim_right_space_length(v);
        if l == v.len() {
            return Self::new(self.start, self.start);
        }
        Self::with_padding(self.start, self.stop - l as isize, self.padding)
    }

    /// 앞 공백을 뺀다. `padding` 도 없어진다.
    pub fn trim_left_space(&self, source: &[u8]) -> Segment {
        let l = util::trim_left_space_length(self.slice(source));
        Self::new(self.start + l as isize, self.stop)
    }

    /// 앞 공백을 너비 `width` 까지 뺀다.
    pub fn trim_left_space_width(&self, mut width: isize, source: &[u8]) -> Segment {
        let mut padding = self.padding;
        while width > 0 && padding != 0 {
            padding -= 1;
            width -= 1;
        }
        if width == 0 {
            return Self::with_padding(self.start, self.stop, padding);
        }
        let mut start = self.start;
        for &c in self.slice(source) {
            if start >= self.stop - 1 || width <= 0 {
                break;
            }
            match c {
                b' ' => width -= 1,
                b'\t' => width -= 4,
                _ => break,
            }
            start += 1;
        }
        if width < 0 {
            padding = -width;
        }
        Self::with_padding(start, self.stop, padding)
    }

    pub fn with_start(&self, v: isize) -> Segment {
        Self::with_padding(v, self.stop, self.padding)
    }

    pub fn with_stop(&self, v: isize) -> Segment {
        Self::with_padding(self.start, v, self.padding)
    }
}

/// 줄들의 글을 이은 것.
pub fn lines_value(lines: &[Segment], source: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    for l in lines {
        v.extend_from_slice(&l.value(source));
    }
    v
}

/// [`Reader::peek`] 이 글 끝에서 내는 바이트.
pub const EOF: u8 = 0xff;

const INVALID: isize = -1;

/// [`Reader::find_closure`] 의 옵션.
#[derive(Clone, Copy, Debug, Default)]
pub struct FindClosureOptions {
    /// 코드 스팬 안의 닫는 글자를 건너뛴다.
    pub code_span: bool,
    /// 여는 글자가 안에 또 나와도 된다.
    pub nesting: bool,
    /// 여러 줄에 걸쳐도 된다.
    pub newline: bool,
    /// 찾으면 그 뒤로 옮긴다. 거짓이면 자리를 되돌린다.
    pub advance: bool,
}

/// 두 리더의 공통 인터페이스. `'a` 는 원문의 수명이라, 읽은 줄은 리더를 움직여도 남는다.
pub trait Reader<'a> {
    fn source(&self) -> &'a [u8];
    fn reset_position(&mut self);
    /// 지금 바이트. 끝이면 [`EOF`].
    fn peek(&self) -> u8;
    /// 지금 자리부터 줄 끝까지. 끝이면 `None`.
    fn peek_line(&mut self) -> (Option<Cow<'a, [u8]>>, Segment);
    /// 지금 자리 앞 글자.
    fn preceding_character(&self) -> char;
    fn value(&self, seg: Segment) -> Vec<u8>;
    /// 줄 머리에서 지금 자리까지의 너비(탭은 4칸).
    fn line_offset(&mut self) -> isize;
    /// 줄 번호와 자리.
    fn position(&self) -> (isize, Segment);
    fn set_position(&mut self, line: isize, pos: Segment);
    fn set_padding(&mut self, v: isize);
    fn advance(&mut self, n: isize);
    fn advance_to_eol(&mut self);
    fn advance_line(&mut self);

    fn advance_and_set_padding(&mut self, n: isize, padding: isize) {
        self.advance(n);
        if padding > self.position().1.padding {
            self.set_padding(padding);
        }
    }

    /// 공백(줄바꿈도)을 건너뛴다. 결과는 (구간, 건너뛴 바이트 수, 글이 남았는지)다.
    fn skip_spaces(&mut self) -> (Segment, usize, bool) {
        let mut chars = 0;
        loop {
            let (line, segment) = self.peek_line();
            let Some(line) = line else { return (segment, chars, false) };
            for (i, &c) in line.iter().enumerate() {
                if !util::is_space(c) {
                    return (segment.with_start(segment.start + i as isize + 1), chars, true);
                }
                chars += 1;
                self.advance(1);
            }
        }
    }

    /// 빈 줄을 건너뛴다. 결과는 (구간, 건너뛴 줄 수, 글이 남았는지)다.
    fn skip_blank_lines(&mut self) -> (Segment, usize, bool) {
        let mut lines = 0;
        loop {
            let (line, seg) = self.peek_line();
            let Some(line) = line else { return (seg, lines, false) };
            if !util::is_blank(&line) {
                return (seg, lines, true);
            }
            lines += 1;
            self.advance_line();
        }
    }

    /// 글자 하나를 읽고 옮긴다. 끝이거나 U+FFFD(잘못된 UTF-8 포함)면 `None`.
    fn read_char(&mut self) -> Option<(char, usize)> {
        let (line, _) = self.peek_line();
        let (c, size) = util::decode_char(&line?);
        if c == char::REPLACEMENT_CHARACTER {
            return None;
        }
        self.advance(size as isize);
        Some((c, size))
    }

    /// 여는 글자 바로 뒤에서 불러 닫는 글자를 찾는다. 찾으면 그 사이의 구간들을 낸다.
    fn find_closure(&mut self, opener: u8, closer: u8, opts: FindClosureOptions) -> Option<Segments> {
        let (org_line, org_pos) = self.position();
        let ret = scan_closure(self, opener, closer, opts);
        if !opts.advance {
            self.set_position(org_line, org_pos);
        }
        ret
    }
}

fn scan_closure<'a, R: Reader<'a> + ?Sized>(r: &mut R, opener: u8, closer: u8, opts: FindClosureOptions) -> Option<Segments> {
    let mut opened = 1;
    let mut code_span_opener = 0;
    let mut ret = Segments::new();
    // ` 묶음의 길이와, 묶음 마지막 ` 의 자리(글이 묶음으로 끝나면 글의 길이)
    let ticks = |bs: &[u8], i: usize| {
        let n = bs[i..].iter().take_while(|&&c| c == b'`').count();
        (n, if i + n < bs.len() { i + n - 1 } else { i + n })
    };
    loop {
        let (bs, seg) = r.peek_line();
        let bs = bs?;
        let mut i = 0;
        while i < bs.len() {
            let c = bs[i];
            if opts.code_span && code_span_opener != 0 && c == b'`' {
                let (n, at) = ticks(&bs, i);
                i = at;
                if n == code_span_opener {
                    code_span_opener = 0;
                }
            } else if code_span_opener == 0 && c == b'\\' && i + 1 < bs.len() && util::is_punct(bs[i + 1]) {
                i += 2;
                continue;
            } else if opts.code_span && code_span_opener == 0 && c == b'`' {
                (code_span_opener, i) = ticks(&bs, i);
            } else if !opts.code_span || code_span_opener == 0 {
                if c == closer {
                    opened -= 1;
                    if opened == 0 {
                        ret.push(seg.with_stop(seg.start + i as isize - seg.padding));
                        r.advance(i as isize + 1);
                        return Some(ret);
                    }
                } else if c == opener {
                    if !opts.nesting {
                        return None;
                    }
                    opened += 1;
                }
            }
            i += 1;
        }
        if !opts.newline {
            return None;
        }
        r.advance_line();
        ret.push(seg);
    }
}

fn width_between(source: &[u8], from: isize, to: isize) -> isize {
    if from >= to {
        return 0;
    }
    // 깊은 인용·목록에서는 줄 하나를 열린 블록마다 다시 재므로 탭만 찾아 건너뛴다
    let mut rest = &source[from as usize..to as usize];
    let mut v = 0;
    while let Some(i) = util::index_byte(rest, b'\t') {
        v += i as isize;
        v += util::tab_width(v);
        rest = &rest[i + 1..];
    }
    v + rest.len() as isize
}

/// 원문 전체를 읽는 리더. 블록 파서와 변환기가 받는다.
pub struct SourceReader<'a> {
    source: &'a [u8],
    line: isize,
    // set_position·set_padding 은 이것을 지우지 않는다(원본과 같다)
    peeked_line: Option<Cow<'a, [u8]>>,
    pos: Segment,
    head: isize,
    line_offset: isize,
}

impl<'a> SourceReader<'a> {
    pub fn new(source: &'a [u8]) -> Self {
        let mut r = Self { source, line: -1, peeked_line: None, pos: Segment::default(), head: 0, line_offset: -1 };
        r.reset_position();
        r
    }

    fn len(&self) -> isize {
        self.source.len() as isize
    }

    fn newline_from(&self, at: isize) -> Option<isize> {
        util::index_byte(&self.source[at as usize..], b'\n').map(|i| i as isize)
    }
}

impl<'a> Reader<'a> for SourceReader<'a> {
    fn source(&self) -> &'a [u8] {
        self.source
    }

    fn reset_position(&mut self) {
        self.line = -1;
        self.head = 0;
        self.line_offset = -1;
        self.advance_line();
    }

    fn peek(&self) -> u8 {
        if self.pos.start >= 0 && self.pos.start < self.len() {
            if self.pos.padding != 0 {
                return b' ';
            }
            return self.source[self.pos.start as usize];
        }
        EOF
    }

    fn peek_line(&mut self) -> (Option<Cow<'a, [u8]>>, Segment) {
        if self.pos.start < 0 || self.pos.start >= self.len() {
            return (None, self.pos);
        }
        if self.peeked_line.is_none() {
            self.peeked_line = Some(self.pos.value(self.source));
        }
        (self.peeked_line.clone(), self.pos)
    }

    fn preceding_character(&self) -> char {
        if self.pos.start <= 0 {
            return if self.pos.padding != 0 { ' ' } else { '\n' };
        }
        util::char_at(self.source, self.pos.start as usize - 1)
    }

    fn value(&self, seg: Segment) -> Vec<u8> {
        seg.value(self.source).into_owned()
    }

    fn line_offset(&mut self) -> isize {
        if self.line_offset < 0 {
            self.line_offset = width_between(self.source, self.head, self.pos.start) - self.pos.padding;
        }
        self.line_offset
    }

    fn position(&self) -> (isize, Segment) {
        (self.line, self.pos)
    }

    fn set_position(&mut self, line: isize, pos: Segment) {
        self.line_offset = -1;
        self.line = line;
        self.pos = pos;
    }

    fn set_padding(&mut self, v: isize) {
        self.pos.padding = v;
    }

    fn advance(&mut self, mut n: isize) {
        self.line_offset = -1;
        let peeked = self.peeked_line.take().map_or(0, |l| l.len() as isize);
        if n < peeked && self.pos.padding == 0 {
            self.pos.start += n;
            return;
        }
        while n > 0 && self.pos.start < self.len() {
            n -= 1;
            if self.pos.padding != 0 {
                self.pos.padding -= 1;
            } else if self.source[self.pos.start as usize] == b'\n' {
                self.advance_line();
            } else {
                self.pos.start += 1;
            }
        }
    }

    fn advance_to_eol(&mut self) {
        if self.pos.start >= self.len() {
            return;
        }
        self.line_offset = -1;
        let mut at_newline = false;
        if let Some(l) = self.peeked_line.take() {
            self.pos.start += l.len() as isize - self.pos.padding - 1;
            at_newline = self.source[self.pos.start as usize] == b'\n';
        }
        if !at_newline {
            match self.newline_from(self.pos.start) {
                Some(i) => self.pos.start += i,
                None => self.pos.start = self.len(),
            }
        }
        self.pos.padding = 0;
    }

    fn advance_line(&mut self) {
        self.line_offset = -1;
        self.peeked_line = None;
        self.pos.start = self.pos.stop;
        self.head = self.pos.start;
        if self.pos.start < 0 || self.pos.start >= self.len() {
            return;
        }
        self.pos.stop = match self.newline_from(self.pos.start) {
            Some(i) => self.pos.start + i + 1,
            None => self.len(),
        };
        self.line += 1;
        self.pos.padding = 0;
    }
}

/// 블록 하나의 줄들을 읽는 리더. 인라인 파서가 받는다.
pub struct BlockReader<'a> {
    source: &'a [u8],
    segments: Segments,
    line: isize,
    pos: Segment,
    head: isize,
    last: isize,
    line_offset: isize,
}

impl<'a> BlockReader<'a> {
    pub fn new(source: &'a [u8], segments: &[Segment]) -> Self {
        let mut r =
            Self { source, segments: Segments::new(), line: -1, pos: Segment::default(), head: 0, last: 0, line_offset: -1 };
        r.reset(segments);
        r
    }

    /// 다른 줄들을 처음부터 읽는다. 줄들은 이때의 것을 베낀다.
    pub fn reset(&mut self, segments: &[Segment]) {
        debug_assert!(segments.is_sorted_by_key(|s| s.start), "줄이 원문 차례가 아님"); // value 가 둘로 나눠 찾는다
        self.segments.clear();
        self.segments.extend_from_slice(segments);
        self.reset_position();
    }

    fn lines(&self) -> isize {
        self.segments.len() as isize
    }

    fn at_text(&self) -> bool {
        self.line < self.lines() && self.pos.start >= 0 && self.pos.start < self.last
    }
}

impl<'a> Reader<'a> for BlockReader<'a> {
    fn source(&self) -> &'a [u8] {
        self.source
    }

    fn reset_position(&mut self) {
        self.line = -1;
        self.head = 0;
        self.line_offset = -1;
        self.pos.start = INVALID;
        self.pos.stop = INVALID;
        self.pos.padding = 0;
        self.last = self.segments.last().map_or(0, |s| s.stop);
        self.advance_line();
    }

    fn peek(&self) -> u8 {
        if self.at_text() {
            if self.pos.padding != 0 {
                return b' ';
            }
            return self.source[self.pos.start as usize];
        }
        EOF
    }

    fn peek_line(&mut self) -> (Option<Cow<'a, [u8]>>, Segment) {
        if self.at_text() { (Some(self.pos.value(self.source)), self.pos) } else { (None, self.pos) }
    }

    fn preceding_character(&self) -> char {
        if self.pos.padding != 0 {
            return ' ';
        }
        let Some(first) = self.segments.first() else { return '\n' };
        if self.line == 0 && self.pos.start <= first.start {
            return '\n';
        }
        let i = self.pos.start - 1;
        if i < 0 || i >= self.source.len() as isize || !self.source[..=i as usize].iter().rev().any(|&c| util::is_char_start(c)) {
            return '\n';
        }
        util::char_at(self.source, i as usize)
    }

    /// 구간의 글. 여러 줄에 걸친 구간이면 줄마다의 `padding` 을 넣고, 줄 사이에 빠진 원문(인용 표시 등)은 뺀다.
    fn value(&self, seg: Segment) -> Vec<u8> {
        let mut ret = Vec::with_capacity((seg.stop - seg.start + 1).max(0) as usize);
        let line = self.segments.partition_point(|s| s.start <= seg.start).checked_sub(1).expect("구간이 블록 앞에 있음");
        let mut i = seg.start;
        for s in &self.segments[line..] {
            if i < 0 {
                i = s.start;
            }
            ret.resize(ret.len() + s.padding.max(0) as usize, b' ');
            let stop = seg.stop.min(s.stop);
            if i < stop {
                ret.extend_from_slice(&self.source[i as usize..stop as usize]);
            }
            i = -1;
            if s.stop > seg.stop {
                break;
            }
        }
        ret
    }

    fn line_offset(&mut self) -> isize {
        if self.line_offset < 0 {
            self.line_offset = width_between(self.source, self.head, self.pos.start) - self.pos.padding;
        }
        self.line_offset
    }

    fn position(&self) -> (isize, Segment) {
        (self.line, self.pos)
    }

    fn set_position(&mut self, line: isize, pos: Segment) {
        self.line_offset = -1;
        self.line = line;
        let seg = if line < self.lines() { Some(self.segments[line as usize]) } else { None };
        if let Some(s) = seg {
            self.head = s.start;
        }
        if pos.start != INVALID {
            self.pos = pos;
        } else if let Some(s) = seg {
            self.pos = s;
        }
    }

    fn set_padding(&mut self, v: isize) {
        self.line_offset = -1;
        self.pos.padding = v;
    }

    fn advance(&mut self, mut n: isize) {
        self.line_offset = -1;
        if n < self.pos.stop - self.pos.start && self.pos.padding == 0 {
            self.pos.start += n;
            return;
        }
        while n > 0 {
            n -= 1;
            if self.pos.padding != 0 {
                self.pos.padding -= 1;
            } else if self.pos.start >= self.pos.stop - 1 && self.pos.stop < self.last {
                self.advance_line();
            } else {
                self.pos.start += 1;
            }
        }
    }

    fn advance_to_eol(&mut self) {
        self.line_offset = -1;
        self.pos.padding = 0;
        let newline = self.source[self.pos.stop as usize - 1] == b'\n';
        self.pos.start = if newline { self.pos.stop - 1 } else { self.pos.stop };
    }

    fn advance_line(&mut self) {
        self.set_position(self.line + 1, Segment::new(INVALID, INVALID));
        self.head = self.pos.start;
    }
}
