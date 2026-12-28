//! frontmatter 가 쓰는 만큼의 YAML — Go 판이 쓰는 `gopkg.in/yaml.v3` v3.0.1 을 차례 그대로 옮긴 것이다. 오류의 줄 번호와
//! 문구까지 같아야 해서 크레이트를 쓰지 않는다. 원문의 사용권은 `THIRD-PARTY.md` 에, yaml.v3 과 다른 점은 `PORTING.md` 에 있다.
//!
//! - 이 파일: 읽개·훑개·파서(readerc·scannerc·parserc)와 노드 만들기(decode.go 의 `parser`)
//! - `resolve`: 스칼라의 태그 풀이와 참·거짓·정수·소수로 바꾸기(resolve.go, decode.go 의 `scalar`)
//! - `emit`: 노드를 YAML 글로 쓰기(encode.go 의 `node`, emitterc.go)

mod emit;
mod resolve;

use std::collections::HashMap;

pub use emit::marshal;
use resolve::{MERGE, STR, short_tag};
pub use resolve::{Value, parse_float, resolve};

/// 노드의 종류.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Scalar,
    Mapping,
    Sequence,
    Alias,
}

/// 노드의 꾸밈([`Node::style`]) — 여럿이면 더한다. 0 이면 맨글(plain)이나 블록 묶음이다.
pub mod style {
    /// 태그를 글에 적었다.
    pub const TAGGED: u8 = 1;
    pub const DOUBLE_QUOTED: u8 = 2;
    pub const SINGLE_QUOTED: u8 = 4;
    pub const LITERAL: u8 = 8;
    pub const FOLDED: u8 = 16;
    /// `[…]`·`{…}`.
    pub const FLOW: u8 = 32;
}

/// 노드 하나.
#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    /// [`style`] 의 합.
    pub style: u8,
    /// 짧은 꼴의 태그(`!!str`). 별칭이면 비었다. `%` 로 적은 태그는 UTF-8 이 아닐 수 있다.
    pub tag: Vec<u8>,
    /// 스칼라의 값. 별칭이면 앵커 이름이다.
    pub value: String,
    /// 이 노드에 붙인 앵커(`&이름`). 없으면 비었다.
    pub anchor: String,
    /// 줄(1부터).
    pub line: usize,
    pub head_comment: String,
    pub line_comment: String,
    pub foot_comment: String,
    /// 자식의 차례([`Doc::nodes`]) — 매핑은 키·값·키·값….
    pub children: Vec<usize>,
    /// 별칭이 가리키는 노드.
    pub alias: usize,
}

impl Node {
    /// 태그가 `!!null` 인 스칼라다.
    pub fn is_null(&self) -> bool {
        self.kind == Kind::Scalar && self.tag == b"!!null"
    }
}

/// 첫 문서. 비었으면 `nodes` 가 비고, 아니면 뿌리가 0번이다.
#[derive(Debug, Default)]
pub struct Doc {
    pub nodes: Vec<Node>,
}

impl Doc {
    /// `other` 의 노드를 뒤에 잇고, 그 뿌리의 차례를 돌려준다(비었으면 `None`). 여러 글의 노드를 한 번호로 다루게 한다.
    pub fn append(&mut self, other: Doc) -> Option<usize> {
        let base = self.nodes.len();
        self.nodes.extend(other.nodes.into_iter().map(|mut n| {
            n.children.iter_mut().for_each(|c| *c += base);
            n.alias += base;
            n
        }));
        (self.nodes.len() > base).then_some(base)
    }
}

/// 첫 문서를 읽는다. UTF-8 이나, BOM 이 있는 UTF-16 이다. 오류는 yaml.v3 의 문구에서 머리의 `yaml: ` 를 뗀 것이다.
/// 문서 노드는 만들지 않는다 — 문서의 머리·꼬리에 붙은 주석은 버린다.
pub fn parse(src: impl AsRef<[u8]>) -> Result<Doc, String> {
    let src = src.as_ref();
    let mut p = Parser::new(if src.is_empty() { b"\n" } else { src });
    let mut doc = Doc::default();
    p.next()?; // STREAM-START
    if p.next()?.typ == Ev::StreamEnd {
        return Ok(doc);
    }
    let mut anchors: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut open: Vec<usize> = Vec::new(); // 열린 묶음 — 재귀 대신 쌓아 깊은 입력에서 스택이 넘치지 않는다
    loop {
        let e = p.next()?;
        if matches!(e.typ, Ev::MappingEnd | Ev::SequenceEnd) {
            let Some(i) = open.pop() else { break }; // 여는 이벤트마다 닫는 이벤트가 하나라 비지 않는다
            let n = &mut doc.nodes[i];
            n.line_comment = text(e.notes.line);
            n.foot_comment = text(e.notes.foot);
            if n.kind == Kind::Mapping
                && n.style & style::FLOW == 0
                && !n.foot_comment.is_empty()
                && let [.., k, _] = n.children[..]
            {
                doc.nodes[k].foot_comment = std::mem::take(&mut doc.nodes[i].foot_comment);
            }
            if let Some(&up) = open.last() {
                move_foot(&mut doc.nodes, up);
            }
        } else {
            let i = doc.nodes.len();
            let kind = match e.typ {
                Ev::Alias => Kind::Alias,
                Ev::MappingStart => Kind::Mapping,
                Ev::SequenceStart => Kind::Sequence,
                _ => Kind::Scalar,
            };
            let mut alias = 0;
            let mut value = text(e.value);
            let mut anchor = String::new();
            if kind == Kind::Alias {
                let name = e.anchor.unwrap_or_default();
                let known = anchors.get(&name).copied();
                value = text(name);
                alias = known.ok_or_else(|| format!("unknown anchor '{value}' referenced"))?;
            } else if let Some(a) = e.anchor {
                anchors.insert(a.clone(), i);
                anchor = text(a);
            }
            let mut style = e.style;
            let tag = match (&e.tag[..], kind) {
                (b"" | b"!", Kind::Alias) => Vec::new(),
                (b"" | b"!", Kind::Mapping) => b"!!map".to_vec(),
                (b"" | b"!", Kind::Sequence) => b"!!seq".to_vec(),
                (b"" | b"!", Kind::Scalar) if style != 0 => STR.into(),
                (b"" | b"!", Kind::Scalar) if value == "<<" => MERGE.into(),
                (b"" | b"!", Kind::Scalar) => resolve::implicit_tag(&value).into(),
                (t, _) => {
                    style |= style::TAGGED;
                    short_tag(t).into_owned()
                }
            };
            doc.nodes.push(Node {
                kind,
                style,
                tag,
                value,
                anchor,
                line: (e.line + 1) as usize,
                head_comment: text(e.notes.head),
                line_comment: text(e.notes.line),
                foot_comment: text(e.notes.foot),
                children: Vec::new(),
                alias,
            });
            let up = open.last().copied();
            if let Some(up) = up {
                doc.nodes[up].children.push(i);
            }
            if matches!(kind, Kind::Mapping | Kind::Sequence) {
                open.push(i);
            } else if let Some(up) = up {
                move_foot(&mut doc.nodes, up);
            }
        }
        if open.is_empty() {
            break;
        }
    }
    p.next()?; // DOCUMENT-END — 다음 토큰의 오류가 여기서 나온다
    Ok(doc)
}

/// 매핑 `up` 의 마지막 자식을 다 읽은 뒤, 그 꼬리 주석을 제 임자에게 옮긴다.
fn move_foot(nodes: &mut [Node], up: usize) {
    if nodes[up].kind != Kind::Mapping {
        return;
    }
    let block = nodes[up].style & style::FLOW == 0;
    match nodes[up].children[..] {
        // 값 — 꼬리 주석은 키가 든다
        [.., k, v] if nodes[up].children.len().is_multiple_of(2) => {
            if nodes[k].foot_comment.is_empty() {
                nodes[k].foot_comment = std::mem::take(&mut nodes[v].foot_comment);
            }
        }
        // 키 — 들여쓰기가 줄었으면 앞 쌍의 꼬리 주석이다
        [.., prior, _, k] if block && !nodes[k].foot_comment.is_empty() => {
            nodes[prior].foot_comment = std::mem::take(&mut nodes[k].foot_comment);
        }
        _ => {}
    }
}

fn text(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

// ---- 자리·토큰·이벤트

#[derive(Clone, Copy, Default)]
struct Mark {
    index: i64,
    line: i64,
    column: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Tok {
    StreamStart,
    StreamEnd,
    VersionDirective,
    TagDirective,
    DocumentStart,
    DocumentEnd,
    BlockSequenceStart,
    BlockMappingStart,
    BlockEnd,
    FlowSequenceStart,
    FlowSequenceEnd,
    FlowMappingStart,
    FlowMappingEnd,
    BlockEntry,
    FlowEntry,
    Key,
    Value,
    Alias,
    Anchor,
    Tag,
    Scalar,
}

#[derive(Clone)]
struct Token {
    typ: Tok,
    start: Mark,
    end: Mark,
    value: Vec<u8>,
    /// 태그의 뒷부분, `%TAG` 의 앞머리.
    suffix: Vec<u8>,
    /// 스칼라의 꾸밈([`style`]). 맨글은 0.
    style: u8,
    version: (i64, i64),
}

impl Token {
    fn new(typ: Tok, start: Mark, end: Mark) -> Token {
        Token { typ, start, end, value: Vec::new(), suffix: Vec::new(), style: 0, version: (0, 0) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ev {
    StreamStart,
    StreamEnd,
    DocumentStart,
    DocumentEnd,
    Alias,
    Scalar,
    SequenceStart,
    SequenceEnd,
    MappingStart,
    MappingEnd,
}

struct Event {
    typ: Ev,
    line: i64,
    anchor: Option<Vec<u8>>,
    tag: Vec<u8>,
    value: Vec<u8>,
    /// 스칼라의 꾸밈이나 [`style::FLOW`].
    style: u8,
    notes: Notes,
}

impl Event {
    fn new(typ: Ev, at: Mark) -> Event {
        Event { typ, line: at.line, anchor: None, tag: Vec::new(), value: Vec::new(), style: 0, notes: Notes::default() }
    }
}

/// 이벤트에 붙은 주석 — 위·같은 줄·아래.
#[derive(Default)]
struct Notes {
    head: Vec<u8>,
    line: Vec<u8>,
    foot: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    StreamStart,
    ImplicitDocumentStart,
    DocumentStart,
    DocumentContent,
    DocumentEnd,
    BlockNode,
    BlockSequenceFirstEntry,
    BlockSequenceEntry,
    IndentlessSequenceEntry,
    BlockMappingFirstKey,
    BlockMappingKey,
    BlockMappingValue,
    FlowSequenceFirstEntry,
    FlowSequenceEntry,
    FlowSequenceEntryMappingKey,
    FlowSequenceEntryMappingValue,
    FlowSequenceEntryMappingEnd,
    FlowMappingFirstKey,
    FlowMappingKey,
    FlowMappingValue,
    FlowMappingEmptyValue,
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Reader,
    Scanner,
    Parser,
}

#[derive(Clone, Copy, Default)]
struct SimpleKey {
    possible: bool,
    required: bool,
    token_number: i64,
    mark: Mark,
}

/// 주석 하나. 자리는 BLOCK-END 토큰의 줄(오류의 줄 번호)도 바꾼다.
#[derive(Default)]
struct Comment {
    scan: Mark,
    token: Mark,
    start: Mark,
    end: Mark,
    /// 셋 가운데 하나만 차 있다.
    notes: Notes,
}

/// 입력의 부호화. 첫 글자를 읽을 때 BOM 으로 정한다.
#[derive(Clone, Copy, PartialEq)]
enum Encoding {
    Any,
    Utf8,
    Utf16Le,
    Utf16Be,
}

const RAW: usize = 512; // input_raw_buffer_size
const BUF: usize = RAW * 3; // input_buffer_size
const MAX_DEPTH: usize = 10000; // max_flow_level·max_indents

struct Parser<'a> {
    // 오류
    fault: Fault,
    problem: &'static str,
    problem_line: i64,
    context_line: i64,
    // 읽개
    input: &'a [u8],
    input_pos: usize,
    eof: bool,
    encoding: Encoding,
    raw: Vec<u8>,
    raw_pos: usize,
    buf: Vec<u8>,
    blen: usize,
    pos: usize,
    unread: i64,
    newlines: i64,
    // 훑개
    mark: Mark,
    stream_start_produced: bool,
    stream_end_produced: bool,
    flow_level: usize,
    tokens: Vec<Token>,
    tokens_cap: usize,
    tokens_head: usize,
    tokens_parsed: i64,
    token_available: bool,
    comments: Vec<Comment>,
    comments_head: usize,
    indent: i64,
    indents: Vec<i64>,
    simple_key_allowed: bool,
    simple_keys: Vec<SimpleKey>,
    simple_keys_by_tok: HashMap<i64, usize>,
    // 파서
    state: State,
    states: Vec<State>,
    marks: Vec<Mark>,
    tag_directives: Vec<(Vec<u8>, Vec<u8>)>,
    /// 다음 이벤트에 붙을 주석.
    notes: Notes,
    /// `- ` 다음에 바로 열리는 블록 묶음의 머리 주석.
    stem: Vec<u8>,
}

/// 글자 n 개를 미리 읽어 둔다. 못 읽으면 그 자리에서 실패한다.
macro_rules! need {
    ($p:expr, $n:expr) => {
        if $p.unread < $n && !$p.update_buffer($n) {
            return false;
        }
    };
}

/// 다음 토큰의 (종류, 시작, 끝). 없으면 그 자리에서 실패한다.
macro_rules! peek {
    ($p:expr) => {
        match $p.peek_token() {
            Some(t) => t,
            None => return None,
        }
    };
}

// ---- 읽개(readerc.go)와 글자 판정(yamlprivateh.go)

impl Parser<'_> {
    fn new(input: &[u8]) -> Parser<'_> {
        Parser {
            fault: Fault::None,
            problem: "",
            problem_line: 0,
            context_line: 0,
            input,
            input_pos: 0,
            eof: false,
            encoding: Encoding::Any,
            raw: Vec::with_capacity(RAW),
            raw_pos: 0,
            buf: vec![0; BUF],
            blen: 0,
            pos: 0,
            unread: 0,
            newlines: 0,
            mark: Mark::default(),
            stream_start_produced: false,
            stream_end_produced: false,
            flow_level: 0,
            tokens: Vec::new(),
            tokens_cap: 0,
            tokens_head: 0,
            tokens_parsed: 0,
            token_available: false,
            comments: Vec::new(),
            comments_head: 0,
            indent: 0,
            indents: Vec::new(),
            simple_key_allowed: false,
            simple_keys: Vec::new(),
            simple_keys_by_tok: HashMap::new(),
            state: State::StreamStart,
            states: Vec::new(),
            marks: Vec::new(),
            tag_directives: Vec::new(),
            notes: Notes::default(),
            stem: Vec::new(),
        }
    }

    fn reader_error(&mut self, problem: &'static str) -> bool {
        self.fault = Fault::Reader;
        self.problem = problem;
        false
    }

    fn update_raw(&mut self) {
        if self.raw_pos == 0 && self.raw.len() == RAW || self.eof {
            return;
        }
        self.raw.drain(..self.raw_pos);
        self.raw_pos = 0;
        if self.input_pos == self.input.len() {
            self.eof = true;
            return;
        }
        let n = (RAW - self.raw.len()).min(self.input.len() - self.input_pos);
        self.raw.extend_from_slice(&self.input[self.input_pos..self.input_pos + n]);
        self.input_pos += n;
    }

    fn put(&mut self, at: usize, b: u8) {
        if at >= self.buf.len() {
            self.buf.resize(at + 1, 0);
        }
        self.buf[at] = b;
    }

    fn update_buffer(&mut self, length: i64) -> bool {
        if self.unread >= length {
            return true;
        }
        if self.encoding == Encoding::Any {
            while !self.eof && self.raw.len() - self.raw_pos < 3 {
                self.update_raw();
            }
            let bom;
            (self.encoding, bom) = match &self.raw[self.raw_pos..] {
                [0xFF, 0xFE, ..] => (Encoding::Utf16Le, 2),
                [0xFE, 0xFF, ..] => (Encoding::Utf16Be, 2),
                [0xEF, 0xBB, 0xBF, ..] => (Encoding::Utf8, 3),
                _ => (Encoding::Utf8, 0),
            };
            self.raw_pos += bom;
        }
        let mut blen = self.blen;
        if self.pos > 0 && self.pos < blen {
            self.buf.copy_within(self.pos..blen, 0);
            blen -= self.pos;
            self.pos = 0;
        } else if self.pos == blen {
            blen = 0;
            self.pos = 0;
        }
        self.blen = self.buf.len(); // 오류로 나가면 Go 처럼 버퍼 전체가 보인다
        let mut first = true;
        while self.unread < length {
            if !first || self.raw_pos == self.raw.len() {
                self.update_raw();
            }
            first = false;
            while self.raw_pos != self.raw.len() {
                let (c, width) = match decode_char(&self.raw[self.raw_pos..], self.encoding, self.eof) {
                    Ok(Some(c)) => c,
                    Ok(None) => break,
                    Err(problem) => return self.reader_error(problem),
                };
                if !matches!(c, '\t' | '\n' | '\r' | ' '..='~' | '\u{85}' | '\u{A0}'..='\u{FFFD}' | '\u{10000}'..) {
                    return self.reader_error("control characters are not allowed");
                }
                self.raw_pos += width;
                for &b in c.encode_utf8(&mut [0; 4]).as_bytes() {
                    self.put(blen, b);
                    blen += 1;
                }
                self.unread += 1;
            }
            if self.eof {
                self.put(blen, 0);
                blen += 1;
                self.unread += 1;
                break;
            }
        }
        while (blen as i64) < length {
            self.put(blen, 0);
            blen += 1;
        }
        self.blen = blen;
        true
    }

    /// 지금 자리에서 i 바이트 뒤. 버퍼 밖은 0 이다.
    fn at(&self, i: usize) -> u8 {
        let k = self.pos + i;
        if k < self.blen { self.buf[k] } else { 0 }
    }

    fn is(&self, c: u8) -> bool {
        self.at(0) == c
    }

    fn is_alpha(&self) -> bool {
        let b = self.at(0);
        b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
    }

    fn is_blank(&self, i: usize) -> bool {
        matches!(self.at(i), b' ' | b'\t')
    }

    fn is_break(&self, i: usize) -> bool {
        match self.at(i) {
            b'\r' | b'\n' => true,
            0xC2 => self.at(i + 1) == 0x85,
            0xE2 => self.at(i + 1) == 0x80 && matches!(self.at(i + 2), 0xA8 | 0xA9),
            _ => false,
        }
    }

    fn is_breakz(&self, i: usize) -> bool {
        self.at(i) == 0 || self.is_break(i)
    }

    fn is_blankz(&self, i: usize) -> bool {
        self.is_blank(i) || self.is_breakz(i)
    }

    /// 줄 머리의 `---`·`...` 이다.
    fn is_document_indicator(&self, c: u8) -> bool {
        self.mark.column == 0 && self.at(0) == c && self.at(1) == c && self.at(2) == c && self.is_blankz(3)
    }
}

/// `raw` 의 첫 글자와 그 바이트 수. 글자가 다 들어오지 않았으면 `None`, `eof` 인데 모자라면 오류다. 검사의 차례가 오류 문구를 정한다.
fn decode_char(raw: &[u8], encoding: Encoding, eof: bool) -> Result<Option<(char, usize)>, &'static str> {
    if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) {
        let unit = |i: usize| {
            let b = [*raw.get(i)?, *raw.get(i + 1)?];
            Some(u32::from(if encoding == Encoding::Utf16Le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }))
        };
        let Some(v) = unit(0) else {
            return if eof { Err("incomplete UTF-16 character") } else { Ok(None) };
        };
        return match char::from_u32(v) {
            Some(c) => Ok(Some((c, 2))),
            None if v & 0xFC00 == 0xDC00 => Err("unexpected low surrogate area"),
            None => match unit(2) {
                None if eof => Err("incomplete UTF-16 surrogate pair"),
                None => Ok(None),
                Some(low) if low & 0xFC00 != 0xDC00 => Err("expected low surrogate area"),
                Some(low) => Ok(char::from_u32(0x10000 + ((v & 0x3FF) << 10) + (low & 0x3FF)).map(|c| (c, 4))),
            },
        };
    }
    let first = u32::from(raw[0]);
    let (width, mut value) = match first {
        0..0x80 => (1, first),
        0xC0..0xE0 => (2, first & 0x1F),
        0xE0..0xF0 => (3, first & 0x0F),
        0xF0..0xF8 => (4, first & 0x07),
        _ => return Err("invalid leading UTF-8 octet"),
    };
    if width > raw.len() {
        return if eof { Err("incomplete UTF-8 octet sequence") } else { Ok(None) };
    }
    for &b in &raw[1..width] {
        if b & 0xC0 != 0x80 {
            return Err("invalid trailing UTF-8 octet");
        }
        value = value << 6 | u32::from(b & 0x3F);
    }
    if value < [0, 0x80, 0x800, 0x10000][width - 1] {
        return Err("invalid length of a UTF-8 sequence");
    }
    char::from_u32(value).map(|c| Some((c, width))).ok_or("invalid Unicode character")
}

fn width(b: u8) -> usize {
    match b {
        0..0x80 => 1,
        0xC0..0xE0 => 2,
        0xE0..0xF0 => 3,
        0xF0..0xF8 => 4,
        _ => 1, // Go 는 0 — 버퍼에는 온전한 글자만 들어가 닿지 않는다
    }
}

/// `append` 가 넓힌 토큰 목록의 용량(64비트 Go 1.27, 토큰 144바이트에서 잰 값). 다 쓴 토큰을 버리는 때가 이 용량에 달려 있고,
/// 남아 있는 앞 토큰이 주석의 자리를 바꾼다.
fn grown(cap: usize) -> usize {
    const CAPS: [usize; 18] = [1, 2, 4, 8, 18, 37, 75, 151, 341, 625, 1024, 1479, 2048, 2787, 3697, 4835, 6257, 8021];
    CAPS.into_iter().find(|&c| c > cap).unwrap_or(cap + cap / 4 + 192)
}

// ---- 훑개(scannerc.go)

impl Parser<'_> {
    fn insert_token(&mut self, pos: i64, token: Token) {
        if self.tokens_head > 0 && self.tokens.len() == self.tokens_cap {
            self.tokens.drain(..self.tokens_head);
            self.tokens_head = 0;
        }
        if self.tokens.len() == self.tokens_cap {
            self.tokens_cap = grown(self.tokens_cap);
        }
        if pos < 0 {
            self.tokens.push(token);
        } else {
            let at = (self.tokens_head + pos as usize).min(self.tokens.len());
            self.tokens.insert(at, token);
        }
    }

    fn skip(&mut self) {
        if !self.is_blank(0) {
            self.newlines = 0;
        }
        self.mark.index += 1;
        self.mark.column += 1;
        self.unread -= 1;
        self.pos += width(self.at(0));
    }

    fn skip_line(&mut self) {
        let n = if self.at(0) == b'\r' && self.at(1) == b'\n' {
            2
        } else if self.is_break(0) {
            1
        } else {
            return;
        };
        self.pos += if n == 2 { 2 } else { width(self.at(0)) };
        self.mark.index += n;
        self.mark.column = 0;
        self.mark.line += 1;
        self.unread -= n;
        self.newlines += 1;
    }

    fn read(&mut self, s: &mut Vec<u8>) {
        if !self.is_blank(0) {
            self.newlines = 0;
        }
        let w = width(self.at(0));
        for k in 0..w {
            s.push(self.at(k));
        }
        self.pos += w;
        self.mark.index += 1;
        self.mark.column += 1;
        self.unread -= 1;
    }

    fn read_line(&mut self, s: &mut Vec<u8>) {
        match (self.at(0), self.at(1), self.at(2)) {
            (b'\r', b'\n', _) => {
                s.push(b'\n');
                self.pos += 2;
                self.mark.index += 1;
                self.unread -= 1;
            }
            (b'\r' | b'\n', ..) => {
                s.push(b'\n');
                self.pos += 1;
            }
            (0xC2, 0x85, _) => {
                s.push(b'\n');
                self.pos += 2;
            }
            (0xE2, 0x80, c @ (0xA8 | 0xA9)) => {
                s.extend([0xE2, 0x80, c]);
                self.pos += 3;
            }
            _ => return,
        }
        self.mark.index += 1;
        self.mark.column = 0;
        self.mark.line += 1;
        self.unread -= 1;
        self.newlines += 1;
    }

    fn scanner_error(&mut self, context: Mark, problem: &'static str) -> bool {
        self.fault = Fault::Scanner;
        self.context_line = context.line;
        self.problem = problem;
        self.problem_line = self.mark.line;
        false
    }

    fn fetch_more_tokens(&mut self) -> bool {
        loop {
            if self.tokens_head as i64 >= self.tokens.len() as i64 - 2 {
                // 토큰이 모자란다
            } else {
                let Some(&k) = self.simple_keys_by_tok.get(&self.tokens_parsed) else { break };
                match self.simple_key_is_valid(k) {
                    None => return false,
                    Some(false) => break,
                    Some(true) => {}
                }
            }
            if !self.fetch_next_token() {
                return false;
            }
        }
        self.token_available = true;
        true
    }

    fn fetch_next_token(&mut self) -> bool {
        need!(self, 1);
        if !self.stream_start_produced {
            self.indent = -1;
            self.simple_keys.push(SimpleKey::default());
            self.simple_key_allowed = true;
            self.stream_start_produced = true;
            self.insert_token(-1, Token::new(Tok::StreamStart, self.mark, self.mark));
            return true;
        }
        let scan_mark = self.mark;
        if !self.scan_to_next_token() || !self.unroll_indent(self.mark.column, scan_mark) {
            return false;
        }
        need!(self, 4);
        if self.is(0) {
            return self.fetch_stream_end();
        }
        if self.mark.column == 0 && self.is(b'%') {
            return self.fetch_directive();
        }
        if self.is_document_indicator(b'-') {
            return self.fetch_document_indicator(Tok::DocumentStart);
        }
        if self.is_document_indicator(b'.') {
            return self.fetch_document_indicator(Tok::DocumentEnd);
        }
        let mut comment_mark = self.mark;
        if let Some(t) = self.tokens.last()
            && (self.flow_level == 0 && self.is(b':') || self.flow_level > 0 && self.is(b','))
        {
            comment_mark = t.start; // 앞 값에 붙은 줄 주석으로 본다
        }
        if !self.fetch_content_token() {
            return false;
        }
        if self.tokens.last().is_some_and(|t| t.typ == Tok::BlockEntry) {
            return true;
        }
        self.scan_line_comment(comment_mark)
    }

    fn fetch_content_token(&mut self) -> bool {
        let flow = self.flow_level > 0;
        match self.at(0) {
            b'[' => self.fetch_flow_collection_start(Tok::FlowSequenceStart),
            b'{' => self.fetch_flow_collection_start(Tok::FlowMappingStart),
            b']' => self.fetch_flow_collection_end(Tok::FlowSequenceEnd),
            b'}' => self.fetch_flow_collection_end(Tok::FlowMappingEnd),
            b',' => {
                if !self.remove_simple_key() {
                    return false;
                }
                self.simple_key_allowed = true;
                self.push_indicator(Tok::FlowEntry)
            }
            b'-' if self.is_blankz(1) => self.fetch_block_entry(),
            b'?' if flow || self.is_blankz(1) => self.fetch_key(),
            b':' if flow || self.is_blankz(1) => self.fetch_value(),
            b'*' => self.fetch_anchor(Tok::Alias),
            b'&' => self.fetch_anchor(Tok::Anchor),
            b'!' => {
                if !self.save_simple_key() {
                    return false;
                }
                self.simple_key_allowed = false;
                self.scan_tag()
            }
            b'|' if !flow => self.fetch_block_scalar(true),
            b'>' if !flow => self.fetch_block_scalar(false),
            b'\'' => self.fetch_flow_scalar(true),
            b'"' => self.fetch_flow_scalar(false),
            c if !(self.is_blankz(0) || b"-?:,[]{}#&*!|>'\"%@`".contains(&c))
                || c == b'-' && !self.is_blank(1)
                || !flow && matches!(c, b'?' | b':') && !self.is_blankz(1) =>
            {
                if !self.save_simple_key() {
                    return false;
                }
                self.simple_key_allowed = false;
                self.scan_plain_scalar()
            }
            _ => self.scanner_error(self.mark, "found character that cannot start any token"),
        }
    }

    /// 글자 하나짜리 표시를 먹고 토큰을 넣는다.
    fn push_indicator(&mut self, typ: Tok) -> bool {
        let start = self.mark;
        self.skip();
        self.insert_token(-1, Token::new(typ, start, self.mark));
        true
    }

    /// 단순 키가 아직 될 수 있는지. 있어야 할 키가 끊겼으면 오류를 적고 `None`.
    fn simple_key_is_valid(&mut self, k: usize) -> Option<bool> {
        let key = *self.simple_keys.get(k)?;
        if !key.possible {
            return Some(false);
        }
        if key.mark.line < self.mark.line || key.mark.index + 1024 < self.mark.index {
            if key.required {
                self.scanner_error(key.mark, "could not find expected ':'");
                return None;
            }
            self.simple_keys[k].possible = false;
            return Some(false);
        }
        Some(true)
    }

    fn next_token_number(&self) -> i64 {
        self.tokens_parsed + (self.tokens.len() - self.tokens_head) as i64
    }

    fn save_simple_key(&mut self) -> bool {
        let required = self.flow_level == 0 && self.indent == self.mark.column;
        if self.simple_key_allowed {
            let key = SimpleKey { possible: true, required, token_number: self.next_token_number(), mark: self.mark };
            if !self.remove_simple_key() {
                return false;
            }
            let last = self.simple_keys.len() - 1;
            self.simple_keys[last] = key;
            self.simple_keys_by_tok.insert(key.token_number, last);
        }
        true
    }

    fn remove_simple_key(&mut self) -> bool {
        let last = self.simple_keys.len() - 1;
        let key = self.simple_keys[last];
        if key.possible {
            if key.required {
                return self.scanner_error(key.mark, "could not find expected ':'");
            }
            self.simple_keys[last].possible = false;
            self.simple_keys_by_tok.remove(&key.token_number);
        }
        true
    }

    fn roll_indent(&mut self, column: i64, number: i64, typ: Tok, mark: Mark) -> bool {
        if self.flow_level > 0 {
            return true;
        }
        if self.indent < column {
            self.indents.push(self.indent);
            self.indent = column;
            if self.indents.len() > MAX_DEPTH {
                let at = self.simple_keys[self.simple_keys.len() - 1].mark;
                return self.scanner_error(at, "exceeded max depth of 10000");
            }
            let number = if number > -1 { number - self.tokens_parsed } else { number };
            self.insert_token(number, Token::new(typ, mark, mark));
        }
        true
    }

    fn unroll_indent(&mut self, column: i64, scan_mark: Mark) -> bool {
        if self.flow_level > 0 {
            return true;
        }
        let mut block_mark = scan_mark;
        block_mark.index -= 1;
        while self.indent > column {
            let mut stop = block_mark.index;
            for c in self.comments.iter().rev() {
                if c.end.index < stop {
                    break;
                }
                if c.start.column == self.indent + 1 {
                    block_mark = c.start;
                }
                stop = c.scan.index;
            }
            self.insert_token(-1, Token::new(Tok::BlockEnd, block_mark, block_mark));
            self.indent = self.indents.pop().unwrap_or(-1);
        }
        true
    }

    /// 들여쓰기를 모두 닫고 단순 키를 지운다(문서 표시·지시문·끝의 앞).
    fn reset_block(&mut self) -> bool {
        if !self.unroll_indent(-1, self.mark) || !self.remove_simple_key() {
            return false;
        }
        self.simple_key_allowed = false;
        true
    }

    fn fetch_stream_end(&mut self) -> bool {
        if self.mark.column != 0 {
            self.mark.column = 0;
            self.mark.line += 1;
        }
        if !self.reset_block() {
            return false;
        }
        self.insert_token(-1, Token::new(Tok::StreamEnd, self.mark, self.mark));
        true
    }

    fn fetch_directive(&mut self) -> bool {
        self.reset_block() && self.scan_directive()
    }

    fn fetch_document_indicator(&mut self, typ: Tok) -> bool {
        if !self.reset_block() {
            return false;
        }
        let start = self.mark;
        self.skip();
        self.skip();
        self.skip();
        self.insert_token(-1, Token::new(typ, start, self.mark));
        true
    }

    fn fetch_flow_collection_start(&mut self, typ: Tok) -> bool {
        if !self.save_simple_key() {
            return false;
        }
        self.simple_keys.push(SimpleKey {
            possible: false,
            required: false,
            token_number: self.next_token_number(),
            mark: self.mark,
        });
        self.flow_level += 1;
        if self.flow_level > MAX_DEPTH {
            return self.scanner_error(self.mark, "exceeded max depth of 10000");
        }
        self.simple_key_allowed = true;
        self.push_indicator(typ)
    }

    fn fetch_flow_collection_end(&mut self, typ: Tok) -> bool {
        if !self.remove_simple_key() {
            return false;
        }
        if self.flow_level > 0 {
            self.flow_level -= 1;
            if let Some(k) = self.simple_keys.pop() {
                self.simple_keys_by_tok.remove(&k.token_number);
            }
        }
        self.simple_key_allowed = false;
        self.push_indicator(typ)
    }

    fn fetch_block_entry(&mut self) -> bool {
        if self.flow_level == 0 {
            if !self.simple_key_allowed {
                return self.scanner_error(self.mark, "block sequence entries are not allowed in this context");
            }
            if !self.roll_indent(self.mark.column, -1, Tok::BlockSequenceStart, self.mark) {
                return false;
            }
        }
        if !self.remove_simple_key() {
            return false;
        }
        self.simple_key_allowed = true;
        self.push_indicator(Tok::BlockEntry)
    }

    fn fetch_key(&mut self) -> bool {
        if self.flow_level == 0 {
            if !self.simple_key_allowed {
                return self.scanner_error(self.mark, "mapping keys are not allowed in this context");
            }
            if !self.roll_indent(self.mark.column, -1, Tok::BlockMappingStart, self.mark) {
                return false;
            }
        }
        if !self.remove_simple_key() {
            return false;
        }
        self.simple_key_allowed = self.flow_level == 0;
        self.push_indicator(Tok::Key)
    }

    fn fetch_value(&mut self) -> bool {
        let last = self.simple_keys.len() - 1;
        match self.simple_key_is_valid(last) {
            None => return false,
            Some(true) => {
                let key = self.simple_keys[last];
                self.insert_token(key.token_number - self.tokens_parsed, Token::new(Tok::Key, key.mark, key.mark));
                if !self.roll_indent(key.mark.column, key.token_number, Tok::BlockMappingStart, key.mark) {
                    return false;
                }
                self.simple_keys[last].possible = false;
                self.simple_keys_by_tok.remove(&key.token_number);
                self.simple_key_allowed = false;
            }
            Some(false) => {
                if self.flow_level == 0 {
                    if !self.simple_key_allowed {
                        return self.scanner_error(self.mark, "mapping values are not allowed in this context");
                    }
                    if !self.roll_indent(self.mark.column, -1, Tok::BlockMappingStart, self.mark) {
                        return false;
                    }
                }
                self.simple_key_allowed = self.flow_level == 0;
            }
        }
        self.push_indicator(Tok::Value)
    }

    fn fetch_anchor(&mut self, typ: Tok) -> bool {
        if !self.save_simple_key() {
            return false;
        }
        self.simple_key_allowed = false;
        let start = self.mark;
        self.skip();
        need!(self, 1);
        let mut s = Vec::new();
        while self.is_alpha() {
            self.read(&mut s);
            need!(self, 1);
        }
        if s.is_empty() || !(self.is_blankz(0) || matches!(self.at(0), b'?' | b':' | b',' | b']' | b'}' | b'%' | b'@' | b'`')) {
            return self.scanner_error(start, "did not find expected alphabetic or numeric character");
        }
        self.insert_token(-1, Token { value: s, ..Token::new(typ, start, self.mark) });
        true
    }

    fn fetch_block_scalar(&mut self, literal: bool) -> bool {
        if !self.remove_simple_key() {
            return false;
        }
        self.simple_key_allowed = true;
        self.scan_block_scalar(literal)
    }

    fn fetch_flow_scalar(&mut self, single: bool) -> bool {
        if !self.save_simple_key() {
            return false;
        }
        self.simple_key_allowed = false;
        self.scan_flow_scalar(single)
    }

    fn scan_to_next_token(&mut self) -> bool {
        let scan_mark = self.mark;
        loop {
            need!(self, 1);
            // Go 의 is_bom 은 지금 자리가 아니라 버퍼의 맨 앞을 본다
            if self.mark.column == 0 && self.blen >= 3 && self.buf.starts_with(b"\xef\xbb\xbf") {
                self.skip();
            }
            need!(self, 1);
            while self.is(b' ') || (self.flow_level > 0 || !self.simple_key_allowed) && self.is(b'\t') {
                self.skip();
                need!(self, 1);
            }
            if let [.., a, b] = &self.tokens[..]
                && let Some(c) = self.comments.last()
                && a.typ == Tok::BlockSequenceStart
                && b.typ == Tok::BlockEntry
                && !c.notes.line.is_empty()
                && !self.is_break(0)
            {
                // `- # 주석` 다음 줄의 내용에 붙은 머리 주석으로 바꾼다
                let (mark, i) = (self.mark, self.comments.len() - 1);
                let c = &mut self.comments[i];
                c.notes.head = std::mem::take(&mut c.notes.line);
                if c.start.line == mark.line - 1 {
                    c.token = mark;
                }
            }
            if self.is(b'#') && !self.scan_comments(scan_mark) {
                return false;
            }
            if !self.is_break(0) {
                return true;
            }
            need!(self, 2);
            self.skip_line();
            if self.flow_level == 0 {
                self.simple_key_allowed = true;
            }
        }
    }

    fn skip_blanks(&mut self) -> bool {
        need!(self, 1);
        while self.is_blank(0) {
            self.skip();
            need!(self, 1);
        }
        true
    }

    fn skip_to_break(&mut self) -> bool {
        while !self.is_breakz(0) {
            self.skip();
            need!(self, 1);
        }
        true
    }

    fn scan_directive(&mut self) -> bool {
        let start = self.mark;
        self.skip();
        need!(self, 1);
        let mut name = Vec::new();
        while self.is_alpha() {
            self.read(&mut name);
            need!(self, 1);
        }
        if name.is_empty() {
            return self.scanner_error(start, "could not find expected directive name");
        }
        if !self.is_blankz(0) {
            return self.scanner_error(start, "found unexpected non-alphabetical character");
        }
        let token = match &name[..] {
            b"YAML" => {
                if !self.skip_blanks() {
                    return false;
                }
                let Some(major) = self.scan_version_number(start) else { return false };
                if !self.is(b'.') {
                    return self.scanner_error(start, "did not find expected digit or '.' character");
                }
                self.skip();
                let Some(minor) = self.scan_version_number(start) else { return false };
                Token { version: (major, minor), ..Token::new(Tok::VersionDirective, start, self.mark) }
            }
            b"TAG" => {
                if !self.skip_blanks() {
                    return false;
                }
                let Some(handle) = self.scan_tag_handle(true, start) else { return false };
                need!(self, 1);
                if !self.is_blank(0) {
                    return self.scanner_error(start, "did not find expected whitespace");
                }
                if !self.skip_blanks() {
                    return false;
                }
                let Some(prefix) = self.scan_tag_uri(&[], start) else { return false };
                need!(self, 1);
                if !self.is_blankz(0) {
                    return self.scanner_error(start, "did not find expected whitespace or line break");
                }
                Token { value: handle, suffix: prefix, ..Token::new(Tok::TagDirective, start, self.mark) }
            }
            _ => return self.scanner_error(start, "found unknown directive name"),
        };
        if !self.skip_blanks() || self.is(b'#') && !self.skip_to_break() {
            return false;
        }
        if !self.is_breakz(0) {
            return self.scanner_error(start, "did not find expected comment or line break");
        }
        if self.is_break(0) {
            need!(self, 2);
            self.skip_line();
        }
        self.insert_token(-1, token);
        true
    }

    fn scan_version_number(&mut self, start: Mark) -> Option<i64> {
        if self.unread < 1 && !self.update_buffer(1) {
            return None;
        }
        let (mut value, mut length) = (0, 0);
        while self.at(0).is_ascii_digit() {
            length += 1;
            if length > 2 {
                self.scanner_error(start, "found extremely long version number");
                return None;
            }
            value = value * 10 + i64::from(self.at(0) - b'0');
            self.skip();
            if self.unread < 1 && !self.update_buffer(1) {
                return None;
            }
        }
        if length == 0 {
            self.scanner_error(start, "did not find expected version number");
            return None;
        }
        Some(value)
    }

    fn scan_tag(&mut self) -> bool {
        let start = self.mark;
        need!(self, 2);
        let (mut handle, mut suffix) = (Vec::new(), Vec::new());
        if self.at(1) == b'<' {
            self.skip();
            self.skip();
            let Some(s) = self.scan_tag_uri(&[], start) else { return false };
            suffix = s;
            if !self.is(b'>') {
                return self.scanner_error(start, "did not find the expected '>'");
            }
            self.skip();
        } else {
            let Some(h) = self.scan_tag_handle(false, start) else { return false };
            if h.len() > 1 && h.starts_with(b"!") && h.ends_with(b"!") {
                let Some(s) = self.scan_tag_uri(&[], start) else { return false };
                (handle, suffix) = (h, s);
            } else {
                let Some(s) = self.scan_tag_uri(&h, start) else { return false };
                if s.is_empty() {
                    suffix.push(b'!'); // `!` 하나뿐인 태그
                } else {
                    handle.push(b'!');
                    suffix = s;
                }
            }
        }
        need!(self, 1);
        if !self.is_blankz(0) {
            return self.scanner_error(start, "did not find expected whitespace or line break");
        }
        self.insert_token(-1, Token { value: handle, suffix, ..Token::new(Tok::Tag, start, self.mark) });
        true
    }

    fn scan_tag_handle(&mut self, directive: bool, start: Mark) -> Option<Vec<u8>> {
        if self.unread < 1 && !self.update_buffer(1) {
            return None;
        }
        if !self.is(b'!') {
            self.scanner_error(start, "did not find expected '!'");
            return None;
        }
        let mut s = Vec::new();
        loop {
            self.read(&mut s);
            if self.unread < 1 && !self.update_buffer(1) {
                return None;
            }
            if !self.is_alpha() {
                break;
            }
        }
        if self.is(b'!') {
            self.read(&mut s);
        } else if directive && s != b"!" {
            self.scanner_error(start, "did not find expected '!'");
            return None;
        }
        Some(s)
    }

    fn scan_tag_uri(&mut self, head: &[u8], start: Mark) -> Option<Vec<u8>> {
        let mut has_tag = !head.is_empty();
        let mut s = head.get(1..).unwrap_or_default().to_vec();
        if self.unread < 1 && !self.update_buffer(1) {
            return None;
        }
        while self.is_alpha() || b";/?:@&=+$,.!~*'()[]%".contains(&self.at(0)) {
            if self.is(b'%') {
                if !self.scan_uri_escapes(start, &mut s) {
                    return None;
                }
            } else {
                self.read(&mut s);
            }
            if self.unread < 1 && !self.update_buffer(1) {
                return None;
            }
            has_tag = true;
        }
        if !has_tag {
            self.scanner_error(start, "did not find expected tag URI");
            return None;
        }
        Some(s)
    }

    fn scan_uri_escapes(&mut self, start: Mark, s: &mut Vec<u8>) -> bool {
        let mut w = 0;
        let mut first = true;
        while first || w > 0 {
            need!(self, 3);
            let (Some(a), Some(b), true) = (hex(self.at(1)), hex(self.at(2)), self.is(b'%')) else {
                return self.scanner_error(start, "did not find URI escaped octet");
            };
            let octet = (a << 4 | b) as u8;
            if first {
                w = match octet {
                    0x80..0xC0 | 0xF8.. => return self.scanner_error(start, "found an incorrect leading UTF-8 octet"),
                    _ => width(octet),
                };
                first = false;
            } else if octet & 0xC0 != 0x80 {
                return self.scanner_error(start, "found an incorrect trailing UTF-8 octet");
            }
            s.push(octet);
            self.skip();
            self.skip();
            self.skip();
            w -= 1;
        }
        true
    }

    fn scan_block_scalar(&mut self, literal: bool) -> bool {
        let start = self.mark;
        self.skip();
        need!(self, 1);
        let (mut chomping, mut increment) = (0, 0);
        // 다듬기 표시(+·-)와 들여쓰기 수는 어느 쪽이 먼저여도 된다
        for turn in 0..2 {
            match self.at(0) {
                c @ (b'+' | b'-') if chomping == 0 => {
                    chomping = if c == b'+' { 1 } else { -1 };
                    self.skip();
                }
                b'0' if increment == 0 => return self.scanner_error(start, "found an indentation indicator equal to 0"),
                c @ b'1'..=b'9' if increment == 0 => {
                    increment = i64::from(c - b'0');
                    self.skip();
                }
                _ => break,
            }
            if turn == 0 {
                need!(self, 1);
            }
        }
        if !self.skip_blanks() {
            return false;
        }
        if self.is(b'#') && (!self.scan_line_comment(start) || !self.skip_to_break()) {
            return false;
        }
        if !self.is_breakz(0) {
            return self.scanner_error(start, "did not find expected comment or line break");
        }
        if self.is_break(0) {
            need!(self, 2);
            self.skip_line();
        }
        let mut end = self.mark;
        let mut indent = if increment > 0 { self.indent.max(0) + increment } else { 0 };
        let (mut s, mut leading_break, mut trailing_breaks) = (Vec::new(), Vec::new(), Vec::new());
        if !self.scan_block_scalar_breaks(&mut indent, &mut trailing_breaks, start, &mut end) {
            return false;
        }
        need!(self, 1);
        let mut leading_blank = false;
        while self.mark.column == indent && !self.is(0) {
            let trailing_blank = self.is_blank(0);
            if !literal && !leading_blank && !trailing_blank && leading_break.first() == Some(&b'\n') {
                if trailing_breaks.is_empty() {
                    s.push(b' ');
                }
            } else {
                s.extend_from_slice(&leading_break);
            }
            leading_break.clear();
            s.append(&mut trailing_breaks);
            leading_blank = self.is_blank(0);
            while !self.is_breakz(0) {
                self.read(&mut s);
                need!(self, 1);
            }
            need!(self, 2);
            self.read_line(&mut leading_break);
            if !self.scan_block_scalar_breaks(&mut indent, &mut trailing_breaks, start, &mut end) {
                return false;
            }
        }
        if chomping != -1 {
            s.append(&mut leading_break);
        }
        if chomping == 1 {
            s.append(&mut trailing_breaks);
        }
        let style = if literal { style::LITERAL } else { style::FOLDED };
        self.insert_token(-1, Token { value: s, style, ..Token::new(Tok::Scalar, start, end) });
        true
    }

    fn scan_block_scalar_breaks(&mut self, indent: &mut i64, breaks: &mut Vec<u8>, start: Mark, end: &mut Mark) -> bool {
        *end = self.mark;
        let mut max_indent = 0;
        loop {
            need!(self, 1);
            while (*indent == 0 || self.mark.column < *indent) && self.is(b' ') {
                self.skip();
                need!(self, 1);
            }
            max_indent = max_indent.max(self.mark.column);
            if (*indent == 0 || self.mark.column < *indent) && self.is(b'\t') {
                return self.scanner_error(start, "found a tab character where an indentation space is expected");
            }
            if !self.is_break(0) {
                break;
            }
            need!(self, 2);
            self.read_line(breaks);
            *end = self.mark;
        }
        if *indent == 0 {
            *indent = max_indent.max(self.indent + 1).max(1);
        }
        true
    }

    fn scan_flow_scalar(&mut self, single: bool) -> bool {
        let start = self.mark;
        self.skip();
        let (mut s, mut leading_break, mut trailing_breaks, mut whitespaces) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let quote = if single { b'\'' } else { b'"' };
        loop {
            need!(self, 4);
            if self.is_document_indicator(b'-') || self.is_document_indicator(b'.') {
                return self.scanner_error(start, "found unexpected document indicator");
            }
            if self.is(0) {
                return self.scanner_error(start, "found unexpected end of stream");
            }
            let mut leading_blanks = false;
            while !self.is_blankz(0) {
                if single && self.is(b'\'') && self.at(1) == b'\'' {
                    s.push(b'\'');
                    self.skip();
                    self.skip();
                } else if self.is(quote) {
                    break;
                } else if !single && self.is(b'\\') && self.is_break(1) {
                    need!(self, 3);
                    self.skip();
                    self.skip_line();
                    leading_blanks = true;
                    break;
                } else if !single && self.is(b'\\') {
                    if !self.scan_escape(start, &mut s) {
                        return false;
                    }
                } else {
                    self.read(&mut s);
                }
                need!(self, 2);
            }
            need!(self, 1);
            if self.is(quote) {
                break;
            }
            if !self.scan_folds(&mut leading_blanks, &mut leading_break, &mut trailing_breaks, &mut whitespaces, None) {
                return false;
            }
            if leading_blanks {
                fold(&mut s, &mut leading_break, &mut trailing_breaks);
            } else {
                s.append(&mut whitespaces);
            }
        }
        self.skip();
        let style = if single { style::SINGLE_QUOTED } else { style::DOUBLE_QUOTED };
        self.insert_token(-1, Token { value: s, style, ..Token::new(Tok::Scalar, start, self.mark) });
        true
    }

    /// 겹따옴표 글의 `\…` 하나.
    fn scan_escape(&mut self, start: Mark, s: &mut Vec<u8>) -> bool {
        let mut code_length = 0;
        match self.at(1) {
            b'0' => s.push(0),
            b'a' => s.push(7),
            b'b' => s.push(8),
            b't' | b'\t' => s.push(9),
            b'n' => s.push(10),
            b'v' => s.push(11),
            b'f' => s.push(12),
            b'r' => s.push(13),
            b'e' => s.push(0x1B),
            c @ (b' ' | b'"' | b'\'' | b'\\') => s.push(c),
            b'N' => s.extend("\u{85}".bytes()),
            b'_' => s.extend("\u{A0}".bytes()),
            b'L' => s.extend("\u{2028}".bytes()),
            b'P' => s.extend("\u{2029}".bytes()),
            b'x' => code_length = 2,
            b'u' => code_length = 4,
            b'U' => code_length = 8,
            _ => return self.scanner_error(start, "found unknown escape character"),
        }
        self.skip();
        self.skip();
        if code_length > 0 {
            need!(self, code_length as i64);
            let mut value = 0u32;
            for k in 0..code_length {
                let Some(d) = hex(self.at(k)) else {
                    return self.scanner_error(start, "did not find expected hexdecimal number");
                };
                value = value << 4 | d;
            }
            let Some(c) = char::from_u32(value) else {
                return self.scanner_error(start, "found invalid Unicode character escape code");
            };
            s.extend(c.encode_utf8(&mut [0; 4]).bytes());
            for _ in 0..code_length {
                self.skip();
            }
        }
        true
    }

    /// 글 사이의 빈칸과 줄바꿈을 먹는다. `tab_check` 는 (들여쓰기, 글의 시작) — 그 앞의 탭은 오류다.
    fn scan_folds(
        &mut self,
        leading_blanks: &mut bool,
        leading_break: &mut Vec<u8>,
        trailing_breaks: &mut Vec<u8>,
        whitespaces: &mut Vec<u8>,
        tab_check: Option<(i64, Mark)>,
    ) -> bool {
        while self.is_blank(0) || self.is_break(0) {
            if self.is_blank(0) {
                if let Some((indent, start)) = tab_check
                    && *leading_blanks
                    && self.mark.column < indent
                    && self.is(b'\t')
                {
                    return self.scanner_error(start, "found a tab character that violates indentation");
                }
                if *leading_blanks {
                    self.skip();
                } else {
                    self.read(whitespaces);
                }
            } else {
                need!(self, 2);
                if *leading_blanks {
                    self.read_line(trailing_breaks);
                } else {
                    whitespaces.clear();
                    self.read_line(leading_break);
                    *leading_blanks = true;
                }
            }
            need!(self, 1);
        }
        true
    }

    fn scan_plain_scalar(&mut self) -> bool {
        let (mut s, mut leading_break, mut trailing_breaks, mut whitespaces) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut leading_blanks = false;
        let indent = self.indent + 1;
        let start = self.mark;
        let mut end = self.mark;
        loop {
            need!(self, 4);
            if self.is_document_indicator(b'-') || self.is_document_indicator(b'.') || self.is(b'#') {
                break;
            }
            while !self.is_blankz(0) {
                if self.is(b':') && self.is_blankz(1)
                    || self.flow_level > 0 && matches!(self.at(0), b',' | b'?' | b'[' | b']' | b'{' | b'}')
                {
                    break;
                }
                if leading_blanks {
                    fold(&mut s, &mut leading_break, &mut trailing_breaks);
                    leading_blanks = false;
                } else {
                    s.append(&mut whitespaces);
                }
                self.read(&mut s);
                end = self.mark;
                need!(self, 2);
            }
            if !(self.is_blank(0) || self.is_break(0)) {
                break;
            }
            need!(self, 1);
            let tab_check = Some((indent, start));
            if !self.scan_folds(&mut leading_blanks, &mut leading_break, &mut trailing_breaks, &mut whitespaces, tab_check) {
                return false;
            }
            if self.flow_level == 0 && self.mark.column < indent {
                break;
            }
        }
        self.insert_token(-1, Token { value: s, ..Token::new(Tok::Scalar, start, end) });
        if leading_blanks {
            self.simple_key_allowed = true;
        }
        true
    }

    /// `seen` 자리부터 줄 끝까지의 주석을 읽는다. 돌려주는 자리는 주석의 시작이다.
    fn read_comment(&mut self, seen: i64, text: &mut Vec<u8>) -> Option<Mark> {
        let mut start = Mark::default();
        loop {
            if self.unread < 1 && !self.update_buffer(1) {
                return None;
            }
            if self.is_breakz(0) {
                if self.mark.index >= seen {
                    return Some(start);
                }
                if self.unread < 2 && !self.update_buffer(2) {
                    return None;
                }
                self.skip_line();
            } else if self.mark.index >= seen {
                if text.is_empty() {
                    start = self.mark;
                }
                self.read(text);
            } else {
                self.skip();
            }
        }
    }

    fn scan_line_comment(&mut self, token_mark: Mark) -> bool {
        if self.newlines > 0 {
            return true;
        }
        for peek in 0..512 {
            if self.unread < peek + 1 && !self.update_buffer(peek + 1) {
                break;
            }
            if self.is_blank(peek as usize) {
                continue;
            }
            if self.at(peek as usize) == b'#' {
                let mut text = Vec::new();
                let Some(start) = self.read_comment(self.mark.index + peek, &mut text) else { return false };
                if !text.is_empty() {
                    let notes = Notes { line: text, ..Notes::default() };
                    self.comments.push(Comment { token: token_mark, start, notes, ..Comment::default() });
                }
            }
            break;
        }
        true
    }

    fn scan_comments(&mut self, mut scan_mark: Mark) -> bool {
        let token = match &self.tokens[..] {
            [.., t, last] if last.typ == Tok::FlowEntry => t,
            [.., last] => last,
            [] => return true, // Go 는 여기서 멈춘다(panic) — 첫 토큰(STREAM-START) 뒤라 닿지 않는다
        };
        let value_token = token.typ == Tok::Value;
        let mut token_mark = token.start;
        let mut start_mark = Mark::default();
        let mut next_indent = self.indent.max(0);
        let mut recent_empty = false;
        let mut first_empty = self.newlines <= 1;
        let mut line = self.mark.line;
        let mut column = self.mark.column;
        let mut text: Vec<u8> = Vec::new();
        let mut foot_line = -1;
        if scan_mark.line > 0 {
            foot_line = self.mark.line - self.newlines + 1;
            if self.newlines == 0 && self.mark.column > 1 {
                foot_line += 1;
            }
        }
        let mut peek = 0i64;
        while peek < 512 {
            if self.unread < peek + 1 && !self.update_buffer(peek + 1) {
                break;
            }
            column += 1;
            let p = peek as usize;
            if self.is_blank(p) {
                peek += 1;
                continue;
            }
            let c = self.at(p);
            let here = Mark { index: self.mark.index + peek, line, column };
            let close_flow = self.flow_level > 0 && matches!(c, b']' | b'}');
            if close_flow || self.is_breakz(p) {
                if close_flow || !recent_empty {
                    if close_flow
                        || first_empty && (start_mark.line == foot_line && !value_token || start_mark.column - 1 < next_indent)
                    {
                        if !text.is_empty() {
                            if start_mark.column - 1 < next_indent {
                                token_mark = start_mark;
                            }
                            self.comments.push(Comment {
                                scan: scan_mark,
                                token: token_mark,
                                start: start_mark,
                                end: here,
                                notes: Notes { foot: std::mem::take(&mut text), ..Notes::default() },
                            });
                            scan_mark = here;
                            token_mark = here;
                        }
                    } else if !text.is_empty() && c != 0 {
                        text.push(b'\n');
                    }
                }
                if !self.is_break(p) {
                    break;
                }
                first_empty = false;
                recent_empty = true;
                column = 0;
                line += 1;
                peek += 1;
                continue;
            }
            if !text.is_empty() && column - 1 < next_indent && column != start_mark.column {
                self.comments.push(Comment {
                    scan: scan_mark,
                    token: token_mark,
                    start: start_mark,
                    end: here,
                    notes: Notes { foot: std::mem::take(&mut text), ..Notes::default() },
                });
                scan_mark = here;
                token_mark = here;
            }
            if c != b'#' {
                break;
            }
            if text.is_empty() {
                start_mark = here;
            } else {
                text.push(b'\n');
            }
            recent_empty = false;
            if self.read_comment(here.index, &mut text).is_none() {
                return false;
            }
            peek = 1; // Go 는 0 으로 되돌린 뒤 for 의 peek++ 를 지난다
            column = 0;
            line = self.mark.line;
            next_indent = self.indent.max(0);
        }
        if !text.is_empty() {
            self.comments.push(Comment {
                scan: scan_mark,
                token: start_mark,
                start: start_mark,
                end: Mark { index: self.mark.index + peek - 1, line, column },
                notes: Notes { head: text, ..Notes::default() },
            });
        }
        true
    }
}

fn hex(b: u8) -> Option<u32> {
    (b as char).to_digit(16)
}

/// 접힌 줄을 글에 붙인다.
fn fold(s: &mut Vec<u8>, leading_break: &mut Vec<u8>, trailing_breaks: &mut Vec<u8>) {
    if leading_break.first() == Some(&b'\n') {
        if trailing_breaks.is_empty() {
            s.push(b' ');
        }
        leading_break.clear();
    }
    s.append(leading_break);
    s.append(trailing_breaks);
}

// ---- 파서(parserc.go). `None` 은 오류다(까닭은 fault·problem)

impl Parser<'_> {
    /// 다음 이벤트. 오류 문구는 yaml.v3 의 `parser.fail` 이 만드는 것과 같다.
    fn next(&mut self) -> Result<Event, String> {
        let e = self.state_machine();
        match e {
            Some(e) if self.fault == Fault::None => Ok(e),
            _ => {
                let mut line = if self.context_line != 0 { self.context_line } else { self.problem_line };
                if line != 0 && self.fault == Fault::Scanner {
                    line += 1;
                }
                let at = if line != 0 { format!("line {line}: ") } else { String::new() };
                let problem = if self.problem.is_empty() { "unknown problem parsing YAML content" } else { self.problem };
                Err(format!("{at}{problem}"))
            }
        }
    }

    fn peek_token(&mut self) -> Option<(Tok, Mark, Mark)> {
        if !self.token_available && !self.fetch_more_tokens() {
            return None;
        }
        let t = &self.tokens[self.tokens_head];
        let (typ, start, end) = (t.typ, t.start, t.end);
        while let Some(c) = self.comments.get_mut(self.comments_head)
            && start.index >= c.token.index
        {
            if !c.notes.head.is_empty() && typ == Tok::BlockEnd {
                break; // 묶음의 끝에는 머리 주석이 없다 — 다음 토큰에 붙인다
            }
            let c = std::mem::take(c).notes;
            for (to, from) in [(&mut self.notes.head, c.head), (&mut self.notes.foot, c.foot), (&mut self.notes.line, c.line)] {
                if !to.is_empty() && !from.is_empty() {
                    to.push(b'\n');
                }
                to.extend(from);
            }
            self.comments_head += 1;
        }
        Some((typ, start, end))
    }

    fn skip_token(&mut self) -> Token {
        self.token_available = false;
        self.tokens_parsed += 1;
        let t = &mut self.tokens[self.tokens_head];
        self.stream_end_produced = t.typ == Tok::StreamEnd;
        self.tokens_head += 1;
        Token { value: std::mem::take(&mut t.value), suffix: std::mem::take(&mut t.suffix), ..*t }
    }

    fn parser_error(&mut self, context: Option<Mark>, problem: &'static str, at: Mark) -> Option<Event> {
        self.fault = Fault::Parser;
        if let Some(c) = context {
            self.context_line = c.line;
        }
        self.problem = problem;
        self.problem_line = at.line;
        None
    }

    /// 지금까지 모인 주석을 이벤트에 붙인다(set_event_comments).
    fn with_notes(&mut self, e: Event) -> Option<Event> {
        self.stem.clear();
        Some(Event { notes: std::mem::take(&mut self.notes), ..e })
    }

    fn pop_state(&mut self) {
        self.state = self.states.pop().unwrap_or(State::End);
    }

    fn state_machine(&mut self) -> Option<Event> {
        match self.state {
            State::StreamStart => {
                let (_, start, _) = peek!(self);
                self.state = State::ImplicitDocumentStart;
                self.skip_token();
                Some(Event::new(Ev::StreamStart, start))
            }
            State::ImplicitDocumentStart => self.document_start(true),
            State::DocumentStart => self.document_start(false),
            State::DocumentContent => self.document_content(),
            State::DocumentEnd => {
                let (typ, start, _) = peek!(self);
                if typ == Tok::DocumentEnd {
                    self.skip_token();
                }
                self.tag_directives.clear();
                self.state = State::DocumentStart;
                self.with_notes(Event::new(Ev::DocumentEnd, start))
            }
            State::BlockNode => self.node(true, false),
            State::BlockSequenceFirstEntry => self.block_sequence_entry(true),
            State::BlockSequenceEntry => self.block_sequence_entry(false),
            State::IndentlessSequenceEntry => self.indentless_sequence_entry(),
            State::BlockMappingFirstKey => self.block_mapping_key(true),
            State::BlockMappingKey => self.block_mapping_key(false),
            State::BlockMappingValue => self.block_mapping_value(),
            State::FlowSequenceFirstEntry => self.flow_sequence_entry(true),
            State::FlowSequenceEntry => self.flow_sequence_entry(false),
            State::FlowSequenceEntryMappingKey => self.flow_sequence_entry_mapping_key(),
            State::FlowSequenceEntryMappingValue => self.flow_sequence_entry_mapping_value(),
            State::FlowSequenceEntryMappingEnd => {
                let (_, start, _) = peek!(self);
                self.state = State::FlowSequenceEntry;
                Some(Event::new(Ev::MappingEnd, start))
            }
            State::FlowMappingFirstKey => self.flow_mapping_key(true),
            State::FlowMappingKey => self.flow_mapping_key(false),
            State::FlowMappingValue => self.flow_mapping_value(false),
            State::FlowMappingEmptyValue => self.flow_mapping_value(true),
            State::End => Some(Event::new(Ev::StreamEnd, self.mark)),
        }
    }

    fn document_start(&mut self, implicit: bool) -> Option<Event> {
        let (mut typ, mut start, _) = peek!(self);
        if !implicit {
            while typ == Tok::DocumentEnd {
                self.skip_token();
                (typ, start, _) = peek!(self);
            }
        }
        if typ == Tok::StreamEnd {
            self.state = State::End;
            self.skip_token();
            return Some(Event::new(Ev::StreamEnd, start));
        }
        if implicit && !matches!(typ, Tok::VersionDirective | Tok::TagDirective | Tok::DocumentStart) {
            self.process_directives()?;
            self.states.push(State::DocumentEnd);
            self.state = State::BlockNode;
            // 빈 줄로 떨어진 앞쪽 머리 주석은 문서의 것이다
            let h = &self.notes.head;
            for i in (1..h.len()).rev() {
                if h[i] == b'\n' && (i == h.len() - 1 || h[i - 1] == b'\n') {
                    self.notes.head.drain(..=i);
                    break;
                }
            }
            return Some(Event::new(Ev::DocumentStart, start));
        }
        self.process_directives()?;
        let (typ, at, _) = peek!(self);
        if typ != Tok::DocumentStart {
            return self.parser_error(None, "did not find expected <document start>", at);
        }
        self.states.push(State::DocumentEnd);
        self.state = State::DocumentContent;
        self.skip_token();
        Some(Event::new(Ev::DocumentStart, start))
    }

    fn document_content(&mut self) -> Option<Event> {
        let (typ, start, _) = peek!(self);
        if matches!(typ, Tok::VersionDirective | Tok::TagDirective | Tok::DocumentStart | Tok::DocumentEnd | Tok::StreamEnd) {
            self.pop_state();
            return Self::empty_scalar(start);
        }
        self.node(true, false)
    }

    fn empty_scalar(at: Mark) -> Option<Event> {
        Some(Event::new(Ev::Scalar, at))
    }

    fn node(&mut self, block: bool, indentless_sequence: bool) -> Option<Event> {
        let (mut typ, start, _) = peek!(self);
        let mut token_start = start;
        if typ == Tok::Alias {
            self.pop_state();
            let name = self.skip_token().value;
            return self.with_notes(Event { anchor: Some(name), ..Event::new(Ev::Alias, start) });
        }
        let (mut anchor, mut tag) = (None, None);
        // 앵커와 태그는 어느 쪽이 먼저여도 되고 하나씩만이다
        for _ in 0..2 {
            match typ {
                Tok::Anchor if anchor.is_none() => anchor = Some(self.skip_token().value),
                Tok::Tag if tag.is_none() => {
                    let t = self.skip_token();
                    tag = Some((t.value, t.suffix, token_start));
                }
                _ => break,
            }
            (typ, token_start, _) = peek!(self);
        }
        let mut full = Vec::new();
        if let Some((handle, suffix, tag_mark)) = tag {
            if handle.is_empty() {
                full = suffix;
            } else {
                if let Some((_, prefix)) = self.tag_directives.iter().find(|d| d.0 == handle) {
                    full = [&prefix[..], &suffix].concat();
                }
                if full.is_empty() {
                    return self.parser_error(Some(start), "found undefined tag handle", tag_mark);
                }
            }
        }
        let has_properties = anchor.is_some() || !full.is_empty();
        let event = |typ| Event { anchor, tag: full, ..Event::new(typ, start) };
        match typ {
            Tok::BlockEntry if indentless_sequence => {
                self.state = State::IndentlessSequenceEntry;
                Some(event(Ev::SequenceStart))
            }
            Tok::Scalar => {
                self.pop_state();
                let t = self.skip_token();
                self.with_notes(Event { value: t.value, style: t.style, ..event(Ev::Scalar) })
            }
            Tok::FlowSequenceStart => {
                self.state = State::FlowSequenceFirstEntry;
                self.with_notes(Event { style: style::FLOW, ..event(Ev::SequenceStart) })
            }
            Tok::FlowMappingStart => {
                self.state = State::FlowMappingFirstKey;
                self.with_notes(Event { style: style::FLOW, ..event(Ev::MappingStart) })
            }
            Tok::BlockSequenceStart if block => {
                self.state = State::BlockSequenceFirstEntry;
                let notes = Notes { head: std::mem::take(&mut self.stem), ..Notes::default() };
                Some(Event { notes, ..event(Ev::SequenceStart) })
            }
            Tok::BlockMappingStart if block => {
                self.state = State::BlockMappingFirstKey;
                let notes = Notes { head: std::mem::take(&mut self.stem), ..Notes::default() };
                Some(Event { notes, ..event(Ev::MappingStart) })
            }
            _ if has_properties => {
                self.pop_state();
                Some(event(Ev::Scalar))
            }
            _ => self.parser_error(Some(start), "did not find expected node content", token_start),
        }
    }

    /// 묶음의 첫 토큰을 먹고 자리를 쌓는다.
    fn open(&mut self) -> Option<()> {
        let (_, start, _) = peek!(self);
        self.marks.push(start);
        self.skip_token();
        Some(())
    }

    /// 묶음을 닫는다.
    fn close(&mut self, typ: Ev, at: Mark) -> Option<Event> {
        self.pop_state();
        self.marks.pop();
        self.skip_token();
        Some(Event::new(typ, at))
    }

    fn collection_error(&mut self, problem: &'static str, at: Mark) -> Option<Event> {
        let context = self.marks.pop();
        self.parser_error(context, problem, at)
    }

    /// `-` 뒤의 토큰을 본다. 앞 토큰에 붙은 머리 주석은 새 묶음의 것으로 떼어 낸다(split_stem_comment).
    fn after_entry(&mut self) -> Option<(Tok, Mark, Mark)> {
        let stem = self.notes.head.len();
        self.skip_token();
        if stem > 0
            && let Some((Tok::BlockSequenceStart | Tok::BlockMappingStart, ..)) = self.peek_token()
        {
            self.stem = self.notes.head[..stem].to_vec();
            self.notes.head.drain(..(stem + 1).min(self.notes.head.len()));
        }
        self.peek_token()
    }

    fn block_sequence_entry(&mut self, first: bool) -> Option<Event> {
        if first {
            self.open()?;
        }
        let (typ, start, end) = peek!(self);
        match typ {
            Tok::BlockEntry => {
                let (typ, ..) = self.after_entry()?;
                if matches!(typ, Tok::BlockEntry | Tok::BlockEnd) {
                    self.state = State::BlockSequenceEntry;
                    return Self::empty_scalar(end);
                }
                self.states.push(State::BlockSequenceEntry);
                self.node(true, false)
            }
            Tok::BlockEnd => self.close(Ev::SequenceEnd, start),
            _ => self.collection_error("did not find expected '-' indicator", start),
        }
    }

    fn indentless_sequence_entry(&mut self) -> Option<Event> {
        let (typ, start, end) = peek!(self);
        if typ != Tok::BlockEntry {
            self.pop_state();
            return Some(Event::new(Ev::SequenceEnd, start));
        }
        let (typ, ..) = self.after_entry()?;
        if matches!(typ, Tok::BlockEntry | Tok::Key | Tok::Value | Tok::BlockEnd) {
            self.state = State::IndentlessSequenceEntry;
            return Self::empty_scalar(end);
        }
        self.states.push(State::IndentlessSequenceEntry);
        self.node(true, false)
    }

    fn block_mapping_key(&mut self, first: bool) -> Option<Event> {
        if first {
            self.open()?;
        }
        let (typ, start, end) = peek!(self);
        match typ {
            Tok::Key => {
                self.skip_token();
                self.block_mapping_part(end, State::BlockMappingValue)
            }
            Tok::BlockEnd => {
                let e = self.close(Ev::MappingEnd, start)?;
                self.with_notes(e)
            }
            _ => self.collection_error("did not find expected key", start),
        }
    }

    /// 블록 매핑의 키나 값. 없으면 빈 스칼라다.
    fn block_mapping_part(&mut self, end: Mark, next: State) -> Option<Event> {
        let (typ, ..) = peek!(self);
        if matches!(typ, Tok::Key | Tok::Value | Tok::BlockEnd) {
            self.state = next;
            return Self::empty_scalar(end);
        }
        self.states.push(next);
        self.node(true, true)
    }

    fn block_mapping_value(&mut self) -> Option<Event> {
        let (typ, start, end) = peek!(self);
        if typ == Tok::Value {
            self.skip_token();
            return self.block_mapping_part(end, State::BlockMappingKey);
        }
        self.state = State::BlockMappingKey;
        Self::empty_scalar(start)
    }

    fn flow_sequence_entry(&mut self, first: bool) -> Option<Event> {
        if first {
            self.open()?;
        }
        let (mut typ, mut start, _) = peek!(self);
        if typ != Tok::FlowSequenceEnd {
            if !first {
                if typ != Tok::FlowEntry {
                    return self.collection_error("did not find expected ',' or ']'", start);
                }
                self.skip_token();
                (typ, start, _) = peek!(self);
            }
            if typ == Tok::Key {
                self.state = State::FlowSequenceEntryMappingKey;
                self.skip_token();
                return Some(Event { style: style::FLOW, ..Event::new(Ev::MappingStart, start) });
            }
            if typ != Tok::FlowSequenceEnd {
                self.states.push(State::FlowSequenceEntry);
                return self.node(false, false);
            }
        }
        let e = self.close(Ev::SequenceEnd, start)?;
        self.with_notes(e)
    }

    fn flow_sequence_entry_mapping_key(&mut self) -> Option<Event> {
        let (typ, _, end) = peek!(self);
        if !matches!(typ, Tok::Value | Tok::FlowEntry | Tok::FlowSequenceEnd) {
            self.states.push(State::FlowSequenceEntryMappingValue);
            return self.node(false, false);
        }
        self.skip_token();
        self.state = State::FlowSequenceEntryMappingValue;
        Self::empty_scalar(end)
    }

    fn flow_sequence_entry_mapping_value(&mut self) -> Option<Event> {
        let (typ, start, _) = peek!(self);
        if typ == Tok::Value {
            self.skip_token();
            let (typ, ..) = peek!(self);
            if !matches!(typ, Tok::FlowEntry | Tok::FlowSequenceEnd) {
                self.states.push(State::FlowSequenceEntryMappingEnd);
                return self.node(false, false);
            }
        }
        self.state = State::FlowSequenceEntryMappingEnd;
        Self::empty_scalar(start)
    }

    fn flow_mapping_key(&mut self, first: bool) -> Option<Event> {
        if first {
            self.open()?;
        }
        let (mut typ, mut start, _) = peek!(self);
        if typ != Tok::FlowMappingEnd {
            if !first {
                if typ != Tok::FlowEntry {
                    return self.collection_error("did not find expected ',' or '}'", start);
                }
                self.skip_token();
                (typ, start, _) = peek!(self);
            }
            if typ == Tok::Key {
                self.skip_token();
                (typ, start, _) = peek!(self);
                if !matches!(typ, Tok::Value | Tok::FlowEntry | Tok::FlowMappingEnd) {
                    self.states.push(State::FlowMappingValue);
                    return self.node(false, false);
                }
                self.state = State::FlowMappingValue;
                return Self::empty_scalar(start);
            }
            if typ != Tok::FlowMappingEnd {
                self.states.push(State::FlowMappingEmptyValue);
                return self.node(false, false);
            }
        }
        let e = self.close(Ev::MappingEnd, start)?;
        self.with_notes(e)
    }

    fn flow_mapping_value(&mut self, empty: bool) -> Option<Event> {
        let (typ, mut start, _) = peek!(self);
        if !empty && typ == Tok::Value {
            self.skip_token();
            let (typ, at, _) = peek!(self);
            if !matches!(typ, Tok::FlowEntry | Tok::FlowMappingEnd) {
                self.states.push(State::FlowMappingKey);
                return self.node(false, false);
            }
            start = at;
        }
        self.state = State::FlowMappingKey;
        Self::empty_scalar(start)
    }

    fn process_directives(&mut self) -> Option<()> {
        let mut version = false;
        let (mut typ, mut start, _) = peek!(self);
        while matches!(typ, Tok::VersionDirective | Tok::TagDirective) {
            let t = &self.tokens[self.tokens_head];
            if typ == Tok::VersionDirective {
                if version {
                    self.parser_error(None, "found duplicate %YAML directive", start);
                    return None;
                }
                if t.version != (1, 1) {
                    self.parser_error(None, "found incompatible YAML document", start);
                    return None;
                }
                version = true;
                self.skip_token();
            } else {
                if self.tag_directives.iter().any(|d| d.0 == t.value) {
                    self.parser_error(None, "found duplicate %TAG directive", start);
                    return None;
                }
                let t = self.skip_token();
                self.tag_directives.push((t.value, t.suffix));
            }
            (typ, start, _) = peek!(self);
        }
        for (handle, prefix) in [("!", "!"), ("!!", "tag:yaml.org,2002:")] {
            if !self.tag_directives.iter().any(|d| d.0 == handle.as_bytes()) {
                self.tag_directives.push((handle.into(), prefix.into()));
            }
        }
        Some(())
    }
}
