//! 글을 토큰으로 나누는 상태 기계(chroma `regexp.go`·`emitters.go`·`mutators.go`·`delegate.go`·`coalesce.go`).
//!
//! chroma 는 안쪽 렉서를 되부르지만(재귀), 여기서는 할 일을 더미(`Work`)에 쌓아 돈다. 깊이 겹친 글에서도 스택이 넘치지 않는다.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::Error;
use crate::clock::Deadline;
use crate::raku;
use crate::re::has_odd_word;
use crate::registry::Registry;
use crate::rules::{Def, Emit, Kind, Mutate, Rule, Rules, StateId, Target};
use crate::token::{Str, Token, TokenType as T};

/// 글자를 하나도 먹지 않는 규칙이 이만큼 이어지면 끝나지 않는 것으로 본다(여기에 글 길이의 네 배를 더한다).
/// 정상인 규칙도 쌓인 상태를 하나씩 내리며 여러 번 제자리에 머문다.
const MAX_IDLE_STEPS: usize = 10_000;

/// 규칙을 이만큼 맞춰 볼 때마다 시계를 본다. 규칙마다 보면 보통 글이 반쯤 더 느려진다.
const CLOCK_EVERY: usize = 16;

/// Go 의 슬라이스처럼 자라는 상태 더미. haxe 렉서가 더미를 따로 적어 두는데, 적어 둔 것과 지금 것이 배열을 나눠 써서
/// 뒤에 쌓은 것이 적어 둔 것을 덮어쓸 수 있다. 그 결과까지 Go 판과 같게 한다.
#[derive(Clone)]
pub(crate) struct Stack {
    buf: Rc<RefCell<Vec<StateId>>>,
    len: usize,
}

impl Stack {
    fn new(state: StateId) -> Stack {
        Stack { buf: Rc::new(RefCell::new(vec![state])), len: 1 }
    }

    fn top(&self) -> Option<StateId> {
        self.len.checked_sub(1).map(|i| self.buf.borrow()[i])
    }

    pub fn push(&mut self, state: StateId) {
        let cap = self.buf.borrow().len();
        if self.len < cap {
            self.buf.borrow_mut()[self.len] = state;
        } else {
            let mut next = Vec::with_capacity(crate::gomem::grow_strings(cap));
            next.extend_from_slice(&self.buf.borrow()[..self.len]);
            next.push(state);
            next.resize(crate::gomem::grow_strings(cap), 0);
            self.buf = Rc::new(RefCell::new(next));
        }
        self.len += 1;
    }

    pub fn pop(&mut self, n: usize) -> Result<(), Error> {
        self.len = self.len.checked_sub(n).ok_or_else(|| Error::new("상태 더미보다 많이 내린다"))?;
        Ok(())
    }
}

/// 렉서를 돌리는 옵션(chroma `TokeniseOptions`).
/// 시작 상태는 여기 두지 않는다: 상태 번호는 그 렉서의 규칙에서만 뜻이 있는데, 옵션은 바탕 렉서로도 넘어간다.
#[derive(Clone, Copy)]
pub(crate) struct Options {
    pub nested: bool,
    pub ensure_lf: bool,
}

impl Options {
    pub const DEFAULT: Options = Options { nested: false, ensure_lf: true };
    pub const NESTED: Options = Options { nested: true, ensure_lf: false };
}

/// 렉서 하나가 글 하나를 나누는 중의 상태.
pub(crate) struct State {
    pub def: &'static Def,
    pub rules: &'static Rules,
    pub text: Str,
    /// `text` 의 [`has_odd_word`]
    odd_word: bool,
    pub pos: usize,
    end: usize,
    pub stack: Stack,
    start: StateId,
    pub state: StateId,
    /// 맞은 묶음의 글. 0 은 전체
    pub groups: Vec<Str>,
    /// 묶음의 이름과 글(raku 만 쓴다). 번호 차례
    pub named: Vec<(String, Str)>,
    haxe: Vec<Stack>,
    pub raku: raku::Context,
    idle: usize,
}

/// 할 일. 더미의 위부터 한다.
enum Work {
    Lex(Box<State>),
    Token(T, Str),
    /// 포장까지 모두 거쳐 root 에서 시작한다
    Begin(&'static Def, Options, Str),
    /// 같은 렉서의 안쪽 규칙만 이 상태에서 시작한다. 포장은 바깥에서 한 번만 한다(chroma 의 `LexerState.Lexer` 는 포장 안쪽이다)
    BeginSelf(&'static Def, StateId, Str),
    /// 바탕 렉서로 나눌 `Other` 를 모은다
    DelegateRoot {
        from: usize,
        options: Options,
        text: Str,
    },
    DelegateMerge {
        from: usize,
        insertions: Vec<Insertion>,
    },
    Remap {
        from: usize,
        def: &'static Def,
    },
    BeginGoRawString(&'static Def, Str),
    GoRawString {
        from: usize,
    },
    Http {
        from: usize,
    },
}

struct Insertion {
    start: usize,
    end: usize,
    tokens: Vec<Token>,
}

/// 부르는 동안 함께 쓰는 것.
pub(crate) struct Session {
    /// 안쪽 언어를 찾는 곳
    registry: &'static Registry,
    out: Vec<Token>,
    work: Vec<Work>,
    deadline: Deadline,
    pub raku: raku::Shared,
}

pub(crate) fn tokenise(
    registry: &'static Registry,
    def: &'static Def,
    text: Str,
    deadline: Deadline,
) -> Result<Vec<Token>, Error> {
    let mut s = Session { registry, out: Vec::new(), work: Vec::new(), deadline, raku: raku::Shared::default() };
    s.begin(def, Options::DEFAULT, text)?;
    while let Some(work) = s.work.pop() {
        match work {
            Work::Token(kind, text) => {
                if kind != T::Ignore {
                    s.out.push(Token { kind, text });
                }
            }
            Work::Lex(state) => s.lex(state)?,
            Work::Begin(def, options, text) => s.begin(def, options, text)?,
            Work::BeginSelf(def, state, text) => s.begin_rules(def, Some(state), Options::NESTED, text)?,
            Work::DelegateRoot { from, options, text } => s.delegate_root(from, options, text)?,
            Work::DelegateMerge { from, insertions } => {
                let root = coalesce(s.out.split_off(from));
                merge(root, insertions, &mut s.out)?;
            }
            Work::Remap { from, def } => {
                for t in &mut s.out[from..] {
                    if t.kind == T::NameVariable
                        && let Some(&kind) = def.remap.get(t.text.as_str())
                    {
                        t.kind = kind;
                    }
                }
            }
            Work::BeginGoRawString(def, text) => {
                s.work.push(Work::GoRawString { from: s.out.len() });
                s.begin(def, Options::NESTED, text)?;
            }
            Work::GoRawString { from } => {
                for t in &mut s.out[from..] {
                    if t.kind == T::Other {
                        t.kind = T::LiteralString;
                    }
                }
            }
            Work::Http { from } => s.http_body(from),
        }
    }
    Ok(s.out)
}

/// 빈 토큰을 빼고 이어지는 같은 종류를 묶는다. 8192 바이트가 넘으면 더 묶지 않는다.
fn coalesce(tokens: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut tokens = tokens.into_iter().filter(|t| !t.text.is_empty()).peekable();
    while let Some(first) = tokens.next() {
        let mut len = first.text.len();
        let mut parts = vec![first];
        while len < 8192
            && let Some(t) = tokens.next_if(|t| t.kind == parts[0].kind)
        {
            len += t.text.len();
            parts.push(t);
        }
        let kind = parts[0].kind;
        out.push(Token { kind, text: Str::concat(&parts) });
    }
    out
}

fn ensure_lf(text: Str) -> Str {
    if text.contains('\r') { Str::new(&text.replace("\r\n", "\n").replace('\r', "\n")) } else { text }
}

impl Session {
    fn begin(&mut self, def: &'static Def, options: Options, text: Str) -> Result<(), Error> {
        let from = self.out.len();
        match def.kind {
            Kind::Plain => {}
            Kind::Html => {
                self.work.push(Work::DelegateRoot { from, options, text: text.clone() });
            }
            Kind::Remap => self.work.push(Work::Remap { from, def }),
            Kind::Http => self.work.push(Work::Http { from }),
        }
        self.begin_rules(def, None, options, text)
    }

    /// 포장 없이 `def` 의 규칙만 돌린다. `state` 가 없으면 root 에서 시작한다.
    fn begin_rules(&mut self, def: &'static Def, state: Option<StateId>, options: Options, text: Str) -> Result<(), Error> {
        let rules = def.rules().map_err(Error::new)?;
        let mut text = if options.ensure_lf { ensure_lf(text) } else { text };
        let mut end = text.len();
        if !options.nested && def.flags.ensure_nl && !text.ends_with('\n') {
            text = Str::new(&format!("{}\n", text.as_str()));
            end = text.len() - 1;
        }
        let start = match state {
            Some(state) => state,
            None => rules.id("root").ok_or_else(|| Error::new("no \"root\" state"))?,
        };
        self.work.push(Work::Lex(Box::new(State {
            def,
            rules,
            odd_word: has_odd_word(&text),
            text,
            pos: 0,
            end,
            stack: Stack::new(start),
            start,
            state: start,
            groups: Vec::new(),
            named: Vec::new(),
            haxe: Vec::new(),
            raku: raku::Context::default(),
            idle: 0,
        })));
        Ok(())
    }

    /// 규칙 하나가 토큰을 낼 때까지 나아간다(chroma `LexerState.Iterator`).
    fn lex(&mut self, mut s: Box<State>) -> Result<(), Error> {
        while s.pos < s.end
            && let Some(top) = s.stack.top()
        {
            s.state = top;
            let state = s.rules.states.get(top).ok_or_else(|| Error::new(format!("{} 에 없는 상태 {top}", s.def.name)))?;
            let Some(rules) = &state.rules else {
                return Err(Error::new(format!("unknown state {}", state.name)));
            };
            let is_raku = !self.raku.is_empty() && raku::is_raku(s.def);
            let mut found = None;
            for (i, rule) in rules.iter().enumerate() {
                if i % CLOCK_EVERY == 0 && self.deadline.passed() {
                    return Err(Error::new(format!("{} 렉서가 {} 에서 시간 상한을 넘었다", s.def.name, s.pos)));
                }
                let replaced = if is_raku { self.raku.rule(top, i, rules.len()) } else { None };
                let rule = replaced.unwrap_or(rule);
                if let Some(spans) = rule.regex.match_at(&s.text, s.pos, s.odd_word).map_err(Error::new)? {
                    found = Some((rule.clone(), spans));
                    break;
                }
            }
            let Some((rule, spans)) = found else {
                let c = s.text[s.pos..].chars().next().unwrap_or('\n');
                if c == '\n' && s.state != s.start {
                    // 줄 끝에서 맞는 것이 없으면 처음 상태로 돌아간다
                    s.stack = Stack::new(s.start);
                    s.idle += 1;
                    self.check_idle(&s)?;
                    continue;
                }
                let text = s.text.slice(s.pos, s.pos + c.len_utf8());
                s.pos += c.len_utf8();
                s.idle = 0;
                self.out.push(Token { kind: T::Error, text });
                continue;
            };
            let before = s.pos;
            s.groups = spans.iter().map(|g| g.map_or_else(|| Str::new(""), |(a, b)| s.text.slice(a, b))).collect();
            if raku::is_raku(s.def) {
                s.named = s.groups.iter().enumerate().map(|(i, g)| (rule.regex.group_name(i), g.clone())).collect();
            }
            s.pos += s.groups[0].len();
            if let Some(m) = &rule.mutate {
                self.mutate(&mut s, m)?;
            }
            if s.pos == before {
                s.idle += 1;
                self.check_idle(&s)?;
            } else {
                s.idle = 0;
            }
            if let Some(emit) = &rule.emit {
                // 흔한 것은 할 일을 거치지 않고 바로 낸다
                if let Emit::Type(kind) = emit {
                    if *kind != T::Ignore {
                        self.out.push(Token { kind: *kind, text: s.groups[0].clone() });
                    }
                    continue;
                }
                let mut works = Vec::new();
                self.emit(&s, emit, &s.groups, &mut works)?;
                self.work.push(Work::Lex(s));
                self.work.extend(works.into_iter().rev());
                return Ok(());
            }
        }
        if s.pos != s.text.len() && s.stack.len == 0 {
            if s.pos > s.text.len() {
                return Err(Error::new("글 끝을 넘어갔다"));
            }
            self.out.push(Token { kind: T::Error, text: s.text.slice(s.pos, s.text.len()) });
        }
        Ok(())
    }

    fn check_idle(&self, s: &State) -> Result<(), Error> {
        if s.idle > MAX_IDLE_STEPS + 4 * s.text.len() {
            return Err(Error::new(format!("{} 렉서가 {} 에서 나아가지 않는다", s.def.name, s.pos)));
        }
        Ok(())
    }

    pub(crate) fn mutate(&mut self, s: &mut State, m: &Mutate) -> Result<(), Error> {
        match m {
            Mutate::Push(targets) if targets.is_empty() => s.stack.push(s.state),
            Mutate::Push(targets) => {
                for t in targets {
                    match t {
                        Target::Pop => s.stack.pop(1)?,
                        Target::State(id) => s.stack.push(*id),
                    }
                }
            }
            Mutate::Pop(n) => {
                if s.stack.len == 0 {
                    return Err(Error::new("nothing to pop"));
                }
                s.stack.pop(*n)?;
            }
            Mutate::All(all) => {
                for m in all {
                    self.mutate(s, m)?;
                }
            }
            Mutate::Unreachable => return Err(Error::new("should never reach here")),
            Mutate::HaxePreProc => haxe_pre_proc(s)?,
            Mutate::Raku(m) => raku::mutate(self, s, m)?,
        }
        Ok(())
    }

    /// 묶음들을 할 일로 바꿔 차례대로 `out` 에 더한다.
    fn emit(&self, s: &State, emit: &Emit, groups: &[Str], out: &mut Vec<Work>) -> Result<(), Error> {
        match emit {
            Emit::Type(kind) => out.push(Work::Token(*kind, groups[0].clone())),
            Emit::ByGroups(emits) => {
                if emits.len() != groups.len() - 1 {
                    out.push(Work::Token(T::Error, groups[0].clone()));
                } else {
                    for (e, g) in emits.iter().zip(&groups[1..]) {
                        if let Some(e) = e {
                            self.emit(s, e, std::slice::from_ref(g), out)?;
                        }
                    }
                }
            }
            Emit::Using(name) => {
                let def = self.registry.get(name).ok_or_else(|| Error::new(format!("no such lexer {name:?}")))?;
                out.push(Work::Begin(def, Options::NESTED, groups[0].clone()));
            }
            Emit::UsingSelf(state) => {
                out.push(Work::BeginSelf(s.def, *state, groups[0].clone()));
            }
            Emit::UsingByGroup { name, code, emits } => {
                if emits.len() != groups.len() - 1 {
                    return Err(Error::new("UsingByGroup expects number of emitters to be the same as len(groups)-1"));
                }
                let sub = self.registry.get(&groups[*name]);
                for (i, (e, g)) in emits.iter().zip(&groups[1..]).enumerate() {
                    match (sub, e) {
                        (Some(def), _) if i + 1 == *code => {
                            out.push(Work::Begin(def, Options::DEFAULT, g.clone()));
                        }
                        (_, Some(e)) => self.emit(s, e, std::slice::from_ref(g), out)?,
                        (_, None) => return Err(Error::new("UsingByGroup 에 빈 내보내기가 있다")),
                    }
                }
            }
            Emit::GoRawString => {
                let def = self.registry.get("Go Text Template").ok_or_else(|| Error::new("Go Text Template 렉서가 없다"))?;
                out.push(Work::BeginGoRawString(def, groups[0].clone()));
            }
            Emit::HttpHeader => {
                for (kind, g) in [T::Name, T::Text, T::Operator, T::Text, T::Literal, T::Text].iter().zip(&groups[1..]) {
                    out.push(Work::Token(*kind, g.clone()));
                }
            }
            Emit::HttpContinuousHeader => {
                for (kind, g) in [T::Text, T::Literal, T::Text].iter().zip(&groups[1..]) {
                    out.push(Work::Token(*kind, g.clone()));
                }
            }
            Emit::HttpContent => out.push(Work::Token(T::Generic, groups[0].clone())),
            Emit::RstCodeBlock => {
                let kinds = [T::Punctuation, T::Text, T::OperatorWord, T::Punctuation, T::Text, T::Keyword, T::Text];
                for (kind, g) in kinds.iter().zip(&groups[1..]) {
                    out.push(Work::Token(*kind, g.clone()));
                }
                let code = Str::new(&groups[8..].iter().map(Str::as_str).collect::<String>());
                out.push(match self.registry.get(&groups[6]) {
                    Some(def) => Work::Begin(def, Options::DEFAULT, code),
                    None => Work::Token(T::LiteralString, code),
                });
            }
            Emit::Raku(e) => {
                for part in raku::emit(self.registry, s, e, groups)? {
                    match part {
                        raku::Part::Token(kind, text) => out.push(Work::Token(kind, text)),
                        raku::Part::Lex(state, text) => out.push(Work::BeginSelf(s.def, state, text)),
                        raku::Part::Other(def, text) => out.push(Work::Begin(def, Options::DEFAULT, text)),
                    }
                }
            }
        }
        Ok(())
    }

    /// 언어 렉서가 낸 것에서 `Other` 를 모아 바탕 렉서에 넘긴다.
    fn delegate_root(&mut self, from: usize, options: Options, text: Str) -> Result<(), Error> {
        let html = Registry::html()?;
        let tokens = coalesce(self.out.split_off(from));
        let mut others = String::new();
        let mut insertions: Vec<Insertion> = Vec::new();
        let mut offset = 0;
        let mut last: Option<T> = None;
        for t in tokens {
            let (kind, len) = (t.kind, t.text.len());
            if kind == T::Other {
                if last.is_some_and(|l| l != T::Other)
                    && let Some(insert) = insertions.last_mut()
                {
                    insert.end = offset;
                }
                others.push_str(&t.text);
            } else {
                if last.is_none_or(|l| l == T::Other) {
                    insertions.push(Insertion { start: offset, end: 0, tokens: Vec::new() });
                }
                if let Some(insert) = insertions.last_mut() {
                    insert.tokens.push(t);
                }
            }
            last = Some(kind);
            offset += len;
        }
        if insertions.is_empty() {
            self.work.push(Work::Begin(html, options, text));
            return Ok(());
        }
        self.work.push(Work::DelegateMerge { from, insertions });
        self.work.push(Work::Begin(html, options, Str::new(&others)));
        Ok(())
    }

    /// HTTP 본문의 종류를 정한다.
    ///
    /// Content-Type 이 아는 형식이면 chroma 는 본문을 그 렉서로 나누지만, 반복기가 본문 앞에서 끝(EOF)을 한 번 돌려준다. 거기서
    /// 멈추는 쪽은 본문을 받지 못하고, 한 번 더 부르는 쪽(Go 판 mdoc 의 `httpBodyLexer`)은 본문의 토큰까지 받는다.
    /// 앞의 것이 `keep_http_body` 가 거짓일 때다: 본문부터 버린다.
    fn http_body(&mut self, from: usize) {
        let mut content_type = String::new();
        let mut is_content_type = false;
        for i in from..self.out.len() {
            let t = &mut self.out[i];
            if t.kind == T::Name && crate::registry::go_lower(&t.text) == "content-type" {
                is_content_type = true;
            } else if t.kind == T::Literal && is_content_type {
                is_content_type = false;
                content_type = t.text.trim().to_owned();
                if let Some(at) = content_type.find(';').filter(|&at| at > 0) {
                    content_type = content_type[..at].trim().to_owned();
                }
            } else if t.kind == T::Generic && !content_type.is_empty() {
                let mut lexer = self.registry.match_mime_type(&content_type);
                if lexer.is_none()
                    && let Some(plus) = content_type.rfind('+')
                {
                    let slash = content_type.find('/').map_or(0, |at| at + 1);
                    content_type = format!("{}{}", &content_type[..slash], &content_type[plus + 1..]);
                    lexer = self.registry.match_mime_type(&content_type);
                }
                if let Some(def) = lexer {
                    if self.registry.keep_http_body {
                        self.work.push(Work::Begin(def, Options::DEFAULT, t.text.clone()));
                    }
                    self.out.truncate(i);
                    return;
                }
                t.kind = T::Text;
            }
        }
    }
}

/// 바탕 렉서의 토큰 사이에 언어 렉서의 토큰을 끼운다.
fn merge(root: Vec<Token>, insertions: Vec<Insertion>, out: &mut Vec<Token>) -> Result<(), Error> {
    let mut root = root.into_iter();
    let mut insertions = insertions.into_iter();
    // Go 판의 셈을 그대로 둔다. 마지막 끼움은 끝(end)이 0 이라 뺄셈이 음수가 된다
    let mut offset = 0isize;
    let mut t = root.next();
    let mut i = insertions.next();
    loop {
        match (t.take(), i.take()) {
            (None, None) => return Ok(()),
            (token, Some(insert)) if token.as_ref().is_none_or(|t| (insert.start as isize) < offset + t.text.len() as isize) => {
                let mut rest = None;
                if let Some(token) = token {
                    let at = insert.start as isize - offset;
                    let len = token.text.len();
                    if at == 0 {
                        rest = Some(token);
                    } else if at == len as isize {
                        offset += len as isize;
                        out.push(token);
                    } else {
                        let at = usize::try_from(at).map_err(|_| Error::new("끼울 자리가 앞에 있다"))?;
                        if !token.text.is_char_boundary(at) {
                            return Err(Error::new("글자 가운데에 끼운다"));
                        }
                        offset += at as isize;
                        out.push(Token { kind: token.kind, text: token.text.slice(0, at) });
                        rest = Some(Token { kind: token.kind, text: token.text.slice(at, len) });
                    }
                }
                out.extend(insert.tokens);
                offset += insert.end as isize - insert.start as isize;
                t = match rest {
                    Some(rest) => Some(rest),
                    None => root.next(),
                };
                i = insertions.next();
            }
            (Some(token), insert) => {
                offset += token.text.len() as isize;
                out.push(token);
                t = root.next();
                i = insert;
            }
            (None, Some(_)) => return Ok(()),
        }
    }
}

/// `#if`·`#else`·`#end` 에서 상태 더미를 적어 두고 되돌린다.
fn haxe_pre_proc(s: &mut State) -> Result<(), Error> {
    let proc = s.groups.get(2).cloned().ok_or_else(|| Error::new("묶음이 모자란다"))?;
    match proc.as_str() {
        "if" => s.haxe.push(s.stack.clone()),
        "else" | "elseif" => {
            if let Some(saved) = s.haxe.last() {
                s.stack = saved.clone();
            }
        }
        "end" => {
            s.haxe.pop();
        }
        _ => {}
    }
    let next = match proc.as_str() {
        "if" | "elseif" => "preproc-expr",
        "error" => "preproc-error",
        _ => return Ok(()),
    };
    let id = s.rules.id(next).ok_or_else(|| Error::new(format!("unknown state {next}")))?;
    s.stack.push(id);
    Ok(())
}

/// 정규식을 미리 만들지 않는 규칙(raku 가 돌면서 만드는 것).
pub(crate) fn dynamic_rule(pattern: String, emit: Option<Emit>, mutate: Option<Mutate>) -> Arc<Rule> {
    // 깃발 없이 컴파일한다: 여러 줄 깃발도 없다
    let flags = crate::rules::Flags { not_multiline: true, ..Default::default() };
    Arc::new(Rule::new(&pattern, flags, emit, mutate))
}
