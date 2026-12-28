//! 노드를 YAML 글로 쓰기(`yaml.Marshal(*yaml.Node)`) — encode.go 의 `node` 와 emitterc.go 를 옮긴 것이다.
//!
//! 들여쓰기는 4칸, 줄 너비 상한은 없다(yaml.v3 의 기본). 그래서 줄 접기·`%YAML`·`%TAG`·`...` 를 쓰는 갈래는 닿지 않아 옮기지 않았다.
//! 노드가 읽개에서 온 것이면 앵커·태그·값이 늘 쓸 수 있는 꼴이라 오류도 없다.

use crate::resolve::{STR, implicit_tag, long_tag};
use crate::{Kind, Node, style};

const INDENT: isize = 4;

/// `nodes[root]` 를 문서 하나로 쓴다. 끝에 줄바꿈이 있다.
pub fn marshal(nodes: &[Node], root: usize) -> String {
    let events = events(nodes, root);
    let mut e = Emitter::default();
    e.states.push(State::DocumentEnd);
    for i in 0..events.len() {
        e.emit(&events[i], events.get(i + 1));
    }
    String::from_utf8(e.out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

#[derive(Clone, Copy, PartialEq)]
enum Ev {
    Alias,
    Scalar,
    SequenceStart,
    SequenceEnd,
    MappingStart,
    MappingEnd,
    DocumentEnd,
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Plain,
    Single,
    Double,
    Literal,
    Folded,
}

struct Event<'a> {
    typ: Ev,
    anchor: &'a str,
    /// 쓸 태그(긴 꼴). 비었으면 쓰지 않는다.
    tag: Vec<u8>,
    value: &'a str,
    style: Style,
    flow: bool,
    head: &'a str,
    line: &'a str,
    foot: &'a str,
    tail: &'a str,
}

impl Event<'_> {
    fn new(typ: Ev) -> Self {
        let tag = Vec::new();
        Event { typ, anchor: "", tag, value: "", style: Style::Plain, flow: false, head: "", line: "", foot: "", tail: "" }
    }
}

/// 노드를 이벤트로 편다. 깊은 노드에서 스택이 넘치지 않게 할 일을 쌓아 둔다.
fn events(nodes: &[Node], root: usize) -> Vec<Event<'_>> {
    enum Step<'a> {
        /// 노드, 앞 쌍의 꼬리 주석, 매핑의 키인지(키의 꼬리 주석은 다음 키가 쓴다).
        Node(usize, &'a str, bool),
        /// 묶음의 끝 — 노드, 마지막 쌍의 꼬리 주석, 매핑의 키인지.
        End(usize, &'a str, bool),
    }
    let mut out = Vec::new();
    let mut todo = vec![Step::Node(root, "", false)];
    while let Some(step) = todo.pop() {
        let (Step::Node(i, tail, key) | Step::End(i, tail, key)) = step;
        let n = &nodes[i];
        let foot = if key { "" } else { &n.foot_comment[..] };
        if matches!(step, Step::End(..)) {
            let typ = if n.kind == Kind::Mapping { Ev::MappingEnd } else { Ev::SequenceEnd };
            out.push(Event { line: &n.line_comment, foot, tail, ..Event::new(typ) });
            continue;
        }
        let (tag, force_quoting) = shown_tag(n);
        let e = Event { anchor: &n.anchor, tag, head: &n.head_comment, ..Event::new(Ev::Alias) };
        match n.kind {
            Kind::Alias => out.push(Event { anchor: &n.value, tag: Vec::new(), line: &n.line_comment, foot, ..e }),
            Kind::Scalar => {
                let style = if n.style & style::DOUBLE_QUOTED != 0 {
                    Style::Double
                } else if n.style & style::SINGLE_QUOTED != 0 {
                    Style::Single
                } else if n.style & style::LITERAL != 0 {
                    Style::Literal
                } else if n.style & style::FOLDED != 0 {
                    Style::Folded
                } else if n.value.contains('\n') {
                    Style::Literal
                } else if force_quoting {
                    Style::Double
                } else {
                    Style::Plain
                };
                out.push(Event { typ: Ev::Scalar, value: &n.value, style, line: &n.line_comment, foot, tail, ..e });
            }
            Kind::Sequence => {
                out.push(Event { typ: Ev::SequenceStart, flow: n.style & style::FLOW != 0, ..e });
                todo.push(Step::End(i, "", key));
                todo.extend(n.children.iter().rev().map(|&c| Step::Node(c, "", false)));
            }
            Kind::Mapping => {
                out.push(Event { typ: Ev::MappingStart, flow: n.style & style::FLOW != 0, tail, ..e });
                let pairs = n.children.as_chunks::<2>().0;
                // 키의 꼬리 주석은 값까지 다 쓴 뒤의 것이라 다음 키의 앞에, 마지막 것은 매핑의 끝에 쓴다
                let foot = |p: Option<&[usize; 2]>| p.map_or("", |p| &nodes[p[0]].foot_comment[..]);
                todo.push(Step::End(i, foot(pairs.last()), key));
                for (j, &[k, v]) in pairs.iter().enumerate().rev() {
                    todo.push(Step::Node(v, "", false));
                    todo.push(Step::Node(k, foot(j.checked_sub(1).map(|p| &pairs[p])), true));
                }
            }
        }
    }
    out.push(Event::new(Ev::DocumentEnd));
    out
}

/// 쓸 태그(긴 꼴, 쓰지 않으면 빈 것)와, 글이라서 따옴표를 쳐야 하는지.
fn shown_tag(n: &Node) -> (Vec<u8>, bool) {
    if n.style & style::TAGGED == 0 {
        let same = match n.kind {
            Kind::Alias => true,
            Kind::Mapping => n.tag == b"!!map",
            Kind::Sequence => n.tag == b"!!seq",
            Kind::Scalar if n.tag == STR => return (Vec::new(), !n.quoted() && implicit_tag(&n.value) != STR),
            Kind::Scalar => implicit_tag(&n.value) == n.tag,
        };
        if same {
            return (Vec::new(), false);
        }
    }
    (long_tag(&n.tag).into_owned(), false)
}

#[derive(Clone, Copy, Default, PartialEq)]
enum State {
    #[default]
    DocumentContent,
    DocumentEnd,
    End,
    FlowSequenceFirstItem,
    FlowSequenceTrailItem,
    FlowSequenceItem,
    FlowMappingFirstKey,
    FlowMappingTrailKey,
    FlowMappingKey,
    FlowMappingSimpleValue,
    FlowMappingValue,
    BlockSequenceFirstItem,
    BlockSequenceItem,
    BlockMappingFirstKey,
    BlockMappingKey,
    BlockMappingSimpleValue,
    BlockMappingValue,
}

/// 스칼라의 값이 허락하는 꼴(analyze_scalar).
#[derive(Clone, Copy, Default)]
struct Allowed {
    multiline: bool,
    flow_plain: bool,
    block_plain: bool,
    single_quoted: bool,
    block: bool,
}

struct Emitter {
    out: Vec<u8>,
    state: State,
    states: Vec<State>,
    indent: isize,
    indents: Vec<isize>,
    flow_level: usize,
    column: isize,
    /// 마지막 글자가 공백이다.
    whitespace: bool,
    /// 줄에 들여쓰기(와 `-`·`?`·`:`)만 있다.
    indention: bool,
    /// 꼬리 주석을 쓴 들여쓰기 — 바로 다음 것과 빈 줄로 가른다. 없으면 -1.
    foot_indent: isize,
    simple_key: bool,
    /// 태그의 앞머리(`!`·`!!`, 없으면 `!<…>` 꼴)와 나머지.
    tag: Option<(&'static [u8], Vec<u8>)>,
    allowed: Allowed,
    head: String,
    line: String,
    foot: String,
    tail: String,
    key_line: String,
}

impl Default for Emitter {
    fn default() -> Emitter {
        Emitter {
            out: Vec::new(),
            state: State::DocumentContent,
            states: Vec::new(),
            indent: -1,
            indents: Vec::new(),
            flow_level: 0,
            column: 0,
            whitespace: true,
            indention: true,
            foot_indent: -1,
            simple_key: false,
            tag: None,
            allowed: Allowed::default(),
            head: String::new(),
            line: String::new(),
            foot: String::new(),
            tail: String::new(),
            key_line: String::new(),
        }
    }
}

impl Emitter {
    // ---- 글자

    fn put(&mut self, b: u8) {
        self.out.push(b);
        self.column += 1;
    }

    fn write(&mut self, c: char) {
        self.out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
        self.column += 1;
    }

    fn put_break(&mut self) {
        self.out.push(b'\n');
        self.column = 0;
        self.indention = true;
    }

    fn write_break(&mut self, c: char) {
        self.write(c);
        self.column = 0;
        self.indention = true;
    }

    // ---- 상태

    /// 이벤트 하나를 쓴다. `next` 는 빈 묶음인지 보는 데 쓴다.
    fn emit(&mut self, e: &Event, next: Option<&Event>) {
        self.analyze(e);
        let empty = matches!(
            (e.typ, next.map(|n| n.typ)),
            (Ev::SequenceStart, Some(Ev::SequenceEnd)) | (Ev::MappingStart, Some(Ev::MappingEnd))
        );
        match self.state {
            State::DocumentContent => {
                self.process_head();
                self.node(e, empty, false);
                self.process_line();
                self.process_foot();
            }
            State::DocumentEnd => {
                self.foot_indent = 0;
                self.process_foot();
                self.foot_indent = -1;
                self.write_indent();
                self.state = State::End;
            }
            State::End => {}
            State::FlowSequenceFirstItem => self.flow_sequence_item(e, empty, true, false),
            State::FlowSequenceTrailItem => self.flow_sequence_item(e, empty, false, true),
            State::FlowSequenceItem => self.flow_sequence_item(e, empty, false, false),
            State::FlowMappingFirstKey => self.flow_mapping_key(e, empty, true, false),
            State::FlowMappingTrailKey => self.flow_mapping_key(e, empty, false, true),
            State::FlowMappingKey => self.flow_mapping_key(e, empty, false, false),
            State::FlowMappingSimpleValue => self.flow_mapping_value(e, empty, true),
            State::FlowMappingValue => self.flow_mapping_value(e, empty, false),
            State::BlockSequenceFirstItem => self.block_sequence_item(e, empty, true),
            State::BlockSequenceItem => self.block_sequence_item(e, empty, false),
            State::BlockMappingFirstKey => self.block_mapping_key(e, empty, true),
            State::BlockMappingKey => self.block_mapping_key(e, empty, false),
            State::BlockMappingSimpleValue => self.block_mapping_value(e, empty, true),
            State::BlockMappingValue => self.block_mapping_value(e, empty, false),
        }
    }

    fn analyze(&mut self, e: &Event) {
        for (to, from) in [(&mut self.head, e.head), (&mut self.line, e.line), (&mut self.foot, e.foot), (&mut self.tail, e.tail)]
        {
            if !from.is_empty() {
                *to = from.to_owned();
            }
        }
        self.tag = (!e.tag.is_empty()).then(|| {
            for (handle, prefix) in [(&b"!"[..], &b"!"[..]), (b"!!", b"tag:yaml.org,2002:")] {
                if let Some(rest) = e.tag.strip_prefix(prefix) {
                    return (handle, rest.to_vec());
                }
            }
            (&b""[..], e.tag.clone())
        });
        if e.typ == Ev::Scalar {
            self.allowed = analyze_scalar(e.value);
        }
    }

    fn increase_indent(&mut self, flow: bool) {
        self.indents.push(self.indent);
        self.indent = if self.indent < 0 {
            if flow { INDENT } else { 0 }
        } else if self.states.last() == Some(&State::BlockSequenceItem) {
            self.indent + 2 // 목록 안의 첫 들여쓰기는 `- ` 만큼이다
        } else {
            INDENT * ((self.indent + INDENT) / INDENT)
        };
    }

    fn pop_indent(&mut self) {
        self.indent = self.indents.pop().unwrap_or(-1);
    }

    fn pop_state(&mut self) {
        self.state = self.states.pop().unwrap_or(State::End);
    }

    fn has_after(&self) -> bool {
        !(self.line.is_empty() && self.foot.is_empty() && self.tail.is_empty())
    }

    fn flow_sequence_item(&mut self, e: &Event, empty: bool, first: bool, trail: bool) {
        if first {
            self.indicator(b"[", true, true, false);
            self.increase_indent(true);
            self.flow_level += 1;
        }
        if e.typ == Ev::SequenceEnd {
            self.flow_level -= 1;
            self.pop_indent();
            if self.column == 0 {
                self.write_indent();
            }
            self.indicator(b"]", false, false, false);
            self.process_line();
            self.process_foot();
            self.pop_state();
            return;
        }
        if !first && !trail {
            self.indicator(b",", false, false, false);
        }
        self.process_head();
        if self.column == 0 {
            self.write_indent();
        }
        self.states.push(if self.has_after() { State::FlowSequenceTrailItem } else { State::FlowSequenceItem });
        self.node(e, empty, false);
        self.after_flow_item();
    }

    fn after_flow_item(&mut self) {
        if self.has_after() {
            self.indicator(b",", false, false, false);
        }
        self.process_line();
        self.process_foot();
    }

    fn flow_mapping_key(&mut self, e: &Event, empty: bool, first: bool, trail: bool) {
        if first {
            self.indicator(b"{", true, true, false);
            self.increase_indent(true);
            self.flow_level += 1;
        }
        if e.typ == Ev::MappingEnd {
            if !(self.head.is_empty() && self.foot.is_empty() && self.tail.is_empty()) && !first && !trail {
                self.indicator(b",", false, false, false);
            }
            self.process_head();
            self.flow_level -= 1;
            self.pop_indent();
            self.indicator(b"}", false, false, false);
            self.process_line();
            self.process_foot();
            self.pop_state();
            return;
        }
        if !first && !trail {
            self.indicator(b",", false, false, false);
        }
        self.process_head();
        if self.column == 0 {
            self.write_indent();
        }
        if self.is_simple_key(e, empty) {
            self.states.push(State::FlowMappingSimpleValue);
            self.node(e, empty, true);
        } else {
            self.indicator(b"?", true, false, false);
            self.states.push(State::FlowMappingValue);
            self.node(e, empty, false);
        }
    }

    fn flow_mapping_value(&mut self, e: &Event, empty: bool, simple: bool) {
        self.indicator(b":", !simple, false, false);
        self.states.push(if self.has_after() { State::FlowMappingTrailKey } else { State::FlowMappingKey });
        self.node(e, empty, false);
        self.after_flow_item();
    }

    fn block_sequence_item(&mut self, e: &Event, empty: bool, first: bool) {
        if first {
            self.increase_indent(false);
        }
        if e.typ == Ev::SequenceEnd {
            self.pop_indent();
            self.pop_state();
            return;
        }
        self.process_head();
        self.write_indent();
        self.indicator(b"-", true, false, true);
        self.states.push(State::BlockSequenceItem);
        self.node(e, empty, false);
        self.process_line();
        self.process_foot();
    }

    fn block_mapping_key(&mut self, e: &Event, empty: bool, first: bool) {
        if first {
            self.increase_indent(false);
        }
        self.process_head();
        if e.typ == Ev::MappingEnd {
            self.pop_indent();
            self.pop_state();
            return;
        }
        self.write_indent();
        if !self.line.is_empty() {
            // 줄 주석은 보통 값에 붙는다. 키에 붙은 것은 두었다가 알맞은 자리에 쓴다
            self.key_line = std::mem::take(&mut self.line);
        }
        if self.is_simple_key(e, empty) {
            self.states.push(State::BlockMappingSimpleValue);
            self.node(e, empty, true);
        } else {
            self.indicator(b"?", true, false, true);
            self.states.push(State::BlockMappingValue);
            self.node(e, empty, false);
        }
    }

    fn block_mapping_value(&mut self, e: &Event, empty: bool, simple: bool) {
        if simple {
            self.indicator(b":", false, false, false);
        } else {
            self.write_indent();
            self.indicator(b":", true, false, true);
        }
        if !self.key_line.is_empty() {
            // 키와 같은 줄에 값이 없으면 그 줄의 주석은 키에 붙어 있다
            if e.typ == Ev::Scalar {
                if self.line.is_empty() {
                    self.line = std::mem::take(&mut self.key_line);
                }
            } else if !e.flow && matches!(e.typ, Ev::MappingStart | Ev::SequenceStart) {
                std::mem::swap(&mut self.line, &mut self.key_line);
                self.process_line();
                std::mem::swap(&mut self.line, &mut self.key_line);
            }
        }
        self.states.push(State::BlockMappingKey);
        self.node(e, empty, false);
        self.process_line();
        self.process_foot();
    }

    fn node(&mut self, e: &Event, empty: bool, simple_key: bool) {
        self.simple_key = simple_key;
        if !e.anchor.is_empty() {
            self.indicator(if e.typ == Ev::Alias { b"*" } else { b"&" }, true, false, false);
            e.anchor.chars().for_each(|c| self.write(c));
            self.whitespace = false;
            self.indention = false;
        }
        let flow = self.flow_level > 0 || e.flow || empty;
        match e.typ {
            Ev::Scalar => {
                let style = self.scalar_style(e);
                self.process_tag();
                self.increase_indent(true);
                match style {
                    Style::Plain => self.write_plain(e.value),
                    Style::Single => self.write_single_quoted(e.value),
                    Style::Double => self.write_double_quoted(e.value),
                    Style::Literal => self.write_literal(e.value),
                    Style::Folded => self.write_folded(e.value),
                }
                self.pop_indent();
                self.pop_state();
            }
            Ev::SequenceStart => {
                self.process_tag();
                self.state = if flow { State::FlowSequenceFirstItem } else { State::BlockSequenceFirstItem };
            }
            Ev::MappingStart => {
                self.process_tag();
                self.state = if flow { State::FlowMappingFirstKey } else { State::BlockMappingFirstKey };
            }
            _ => self.pop_state(),
        }
    }

    /// `? ` 없이 쓸 수 있는 키인지.
    fn is_simple_key(&self, e: &Event, empty: bool) -> bool {
        let tag = self.tag.as_ref().map_or(0, |(handle, suffix)| handle.len() + suffix.len());
        match e.typ {
            Ev::Alias => e.anchor.len() <= 128,
            Ev::Scalar => !self.allowed.multiline && e.anchor.len() + tag + e.value.len() <= 128,
            _ => empty && e.anchor.len() + tag <= 128,
        }
    }

    fn scalar_style(&self, e: &Event) -> Style {
        let (a, flow) = (self.allowed, self.flow_level > 0);
        let mut style = e.style;
        if self.simple_key && a.multiline {
            style = Style::Double;
        }
        if style == Style::Plain
            && (!(if flow { a.flow_plain } else { a.block_plain }) || e.value.is_empty() && (flow || self.simple_key))
        {
            style = Style::Single;
        }
        if style == Style::Single && !a.single_quoted {
            style = Style::Double;
        }
        if matches!(style, Style::Literal | Style::Folded) && (!a.block || flow || self.simple_key) {
            style = Style::Double;
        }
        style
    }

    fn process_tag(&mut self) {
        let Some((handle, suffix)) = self.tag.take() else { return };
        if handle.is_empty() {
            self.indicator(b"!<", true, false, false);
            self.write_tag_content(&suffix);
            self.indicator(b">", false, false, false);
        } else {
            self.indicator(handle, true, false, false);
            self.write_tag_content(&suffix);
        }
    }

    fn write_tag_content(&mut self, value: &[u8]) {
        for &b in value {
            if b.is_ascii_alphanumeric() || b";/?:@&=+$,_.~*'()[]-".contains(&b) {
                self.put(b);
            } else {
                format!("%{b:02X}").bytes().for_each(|b| self.put(b));
            }
        }
        if !value.is_empty() {
            self.whitespace = false;
            self.indention = false;
        }
    }

    // ---- 주석

    fn process_head(&mut self) {
        if !self.tail.is_empty() {
            let tail = std::mem::take(&mut self.tail);
            self.write_indent();
            self.write_comment(&tail);
            self.foot_indent = self.indent.max(0);
        }
        if !self.head.is_empty() {
            let head = std::mem::take(&mut self.head);
            self.write_indent();
            self.write_comment(&head);
        }
    }

    fn process_line(&mut self) {
        if !self.line.is_empty() {
            let line = std::mem::take(&mut self.line);
            if !self.whitespace {
                self.put(b' ');
            }
            self.write_comment(&line);
        }
    }

    fn process_foot(&mut self) {
        if !self.foot.is_empty() {
            let foot = std::mem::take(&mut self.foot);
            self.write_indent();
            self.write_comment(&foot);
            self.foot_indent = self.indent.max(0);
        }
    }

    fn write_comment(&mut self, comment: &str) {
        let (mut breaks, mut pound) = (false, false);
        for c in comment.chars() {
            if is_break(c) {
                self.write_break(c);
                breaks = true;
                pound = false;
                continue;
            }
            if breaks {
                self.write_indent();
            }
            if !pound {
                if c != '#' {
                    self.put(b'#');
                    self.put(b' ');
                }
                pound = true;
            }
            self.write(c);
            self.indention = false;
            breaks = false;
        }
        if !breaks {
            self.put_break();
        }
        self.whitespace = true;
    }

    // ---- 쓰기

    fn write_indent(&mut self) {
        let indent = self.indent.max(0);
        if !self.indention || self.column > indent || self.column == indent && !self.whitespace {
            self.put_break();
        }
        if self.foot_indent == indent {
            self.put_break();
        }
        while self.column < indent {
            self.put(b' ');
        }
        self.whitespace = true;
        self.foot_indent = -1;
    }

    fn indicator(&mut self, indicator: &[u8], need_whitespace: bool, is_whitespace: bool, is_indention: bool) {
        if need_whitespace && !self.whitespace {
            self.put(b' ');
        }
        indicator.iter().for_each(|&b| self.put(b));
        self.whitespace = is_whitespace;
        self.indention &= is_indention;
    }

    fn write_plain(&mut self, value: &str) {
        if !value.is_empty() && !self.whitespace {
            self.put(b' ');
        }
        self.write_lines(value, false);
        if !value.is_empty() {
            self.whitespace = false;
        }
        self.indention = false;
    }

    fn write_single_quoted(&mut self, value: &str) {
        self.indicator(b"'", true, false, false);
        self.write_lines(value, true);
        self.indicator(b"'", false, false, false);
        self.whitespace = false;
        self.indention = false;
    }

    /// 맨글·작은따옴표 글의 몸. 줄바꿈 하나는 빈 줄 하나가 된다.
    fn write_lines(&mut self, value: &str, quoted: bool) {
        let mut breaks = false;
        for c in value.chars() {
            if c == ' ' {
                self.write(c);
            } else if is_break(c) {
                if !breaks && c == '\n' {
                    self.put_break();
                }
                self.write_break(c);
                breaks = true;
            } else {
                if breaks {
                    self.write_indent();
                }
                if quoted && c == '\'' {
                    self.put(b'\'');
                }
                self.write(c);
                self.indention = false;
                breaks = false;
            }
        }
    }

    fn write_double_quoted(&mut self, value: &str) {
        self.indicator(b"\"", true, false, false);
        let bom = value.starts_with('\u{FEFF}'); // 첫 글자가 BOM 이면 모든 글자를 이스케이프한다(yaml.v3 의 is_bom)
        for c in value.chars() {
            if is_printable(c) && !bom && !is_break(c) && c != '"' && c != '\\' {
                self.write(c);
                continue;
            }
            self.put(b'\\');
            let short = match c {
                '\0' => b'0',
                '\x07' => b'a',
                '\x08' => b'b',
                '\t' => b't',
                '\n' => b'n',
                '\x0B' => b'v',
                '\x0C' => b'f',
                '\r' => b'r',
                '\x1B' => b'e',
                '"' => b'"',
                '\\' => b'\\',
                '\u{85}' => b'N',
                '\u{A0}' => b'_',
                '\u{2028}' => b'L',
                '\u{2029}' => b'P',
                _ => {
                    let v = c as u32;
                    let hex = match v {
                        0..=0xFF => format!("x{v:02X}"),
                        0x100..=0xFFFF => format!("u{v:04X}"),
                        _ => format!("U{v:08X}"),
                    };
                    hex.bytes().for_each(|b| self.put(b));
                    continue;
                }
            };
            self.put(short);
        }
        self.indicator(b"\"", false, false, false);
        self.whitespace = false;
        self.indention = false;
    }

    /// `|`·`>` 와 들여쓰기·끝 줄바꿈 표시, 그 줄의 주석.
    fn block_header(&mut self, sign: &[u8], value: &str) {
        self.indicator(sign, true, false, false);
        if value.starts_with(|c| c == ' ' || is_break(c)) {
            self.indicator(b"4", false, false, false);
        }
        let mut last = value.chars().rev();
        match last.next() {
            Some(c) if is_break(c) => {
                if last.next().is_none_or(is_break) {
                    self.indicator(b"+", false, false, false);
                }
            }
            _ => self.indicator(b"-", false, false, false),
        }
        self.process_line();
        self.whitespace = true;
    }

    fn write_literal(&mut self, value: &str) {
        self.block_header(b"|", value);
        let mut breaks = true;
        for c in value.chars() {
            if is_break(c) {
                self.write_break(c);
                breaks = true;
                continue;
            }
            if breaks {
                self.write_indent();
            }
            self.write(c);
            self.indention = false;
            breaks = false;
        }
    }

    fn write_folded(&mut self, value: &str) {
        self.block_header(b">", value);
        // yaml.v3 은 지금 자리가 아니라 값의 처음에서 줄바꿈을 건너뛴 글자를 본다
        let blank = |c: char| c == ' ' || c == '\t';
        let after = value.chars().find(|&c| !is_break(c)).is_some_and(|c| !blank(c) && c != '\0');
        let (mut breaks, mut leading_spaces) = (true, true);
        for c in value.chars() {
            if is_break(c) {
                if !breaks && !leading_spaces && c == '\n' && after {
                    self.put_break();
                }
                self.write_break(c);
                breaks = true;
                continue;
            }
            if breaks {
                self.write_indent();
                leading_spaces = blank(c);
            }
            self.write(c);
            self.indention = false;
            breaks = false;
        }
    }
}

fn is_break(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// yaml.v3 의 `is_printable` — U+FFFF 를 넘는 글자(그림 글자)는 아니다.
fn is_printable(c: char) -> bool {
    matches!(c, '\n' | ' '..='~' | '\u{A0}'..='\u{FFFD}') && c != '\u{FEFF}'
}

fn analyze_scalar(value: &str) -> Allowed {
    if value.is_empty() {
        return Allowed { multiline: false, flow_plain: false, block_plain: true, single_quoted: true, block: false };
    }
    let blank = |c: char| c == ' ' || c == '\t';
    let dashes = value.starts_with("---") || value.starts_with("...");
    let (mut block_indicators, mut flow_indicators) = (dashes, dashes);
    let (mut line_breaks, mut special, mut tab) = (false, false, false);
    let (mut break_space, mut space_break) = (false, false);
    let (mut previous_space, mut previous_break, mut after_blank) = (false, false, true);
    let mut chars = value.chars().enumerate().peekable();
    while let Some((i, c)) = chars.next() {
        let before_blank = chars.peek().is_none_or(|&(_, c)| blank(c));
        let (flow, block) = match c {
            ',' | '[' | ']' | '{' | '}' => (true, i == 0),
            '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%' | '@' | '`' => (i == 0, i == 0),
            '?' => (true, i == 0 && before_blank),
            ':' => (true, before_blank),
            '-' => (i == 0 && before_blank, i == 0 && before_blank),
            '#' => (after_blank, after_blank),
            _ => (false, false),
        };
        flow_indicators |= flow;
        block_indicators |= block;
        if c == '\t' {
            tab = true;
        } else if !is_printable(c) {
            special = true;
        }
        break_space |= c == ' ' && previous_break;
        space_break |= is_break(c) && previous_space;
        line_breaks |= is_break(c);
        previous_space = c == ' ';
        previous_break = is_break(c);
        after_blank = blank(c) || is_break(c) || c == '\0';
    }
    let edge = |c: char| c == ' ' || is_break(c);
    let plain =
        !(value.starts_with(edge) || value.ends_with(edge) || break_space || space_break || tab || special || line_breaks);
    Allowed {
        multiline: line_breaks,
        flow_plain: plain && !flow_indicators,
        block_plain: plain && !block_indicators,
        single_quoted: !(break_space || space_break || tab || special),
        block: !(value.ends_with(' ') || space_break || special),
    }
}
