//! raku 렉서의 Go 코드(chroma `lexers/raku.go`). 짝이 되는 괄호를 찾아 자리를 옮기고, 닫는 글자에 맞춰 상태의 첫 규칙과
//! 끝 규칙을 바꿔 끼운다.
//!
//! Go 판은 바꿔 끼운 규칙을 렉서에 그대로 두어 다음 글의 결과를 바꿀 수 있다(예는 `porting/lexers/README.md` 「알고 둔 차이」).
//! 여기서는 부를 때마다 처음 규칙에서 시작한다 — 프로세스를 막 띄운 Go 판과 같다.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::Error;
use crate::lexer::{Session, State, dynamic_rule};
use crate::re::escape;
use crate::registry::Registry;
use crate::rules::{self, Def, Rule, StateId};
use crate::token::{Str, TokenType as T};

pub(crate) fn is_raku(def: &Def) -> bool {
    def.name == "Raku"
}

/// 여는 괄호 → 닫는 괄호.
fn brackets() -> &'static HashMap<char, char> {
    static MAP: OnceLock<HashMap<char, char>> = OnceLock::new();
    MAP.get_or_init(|| {
        let line = rules::DATA.lines().find_map(|l| l.strip_prefix("B\t")).unwrap_or("");
        line.split('\t').filter_map(|p| p.chars().next().zip(p.chars().nth(1))).collect()
    })
}

#[derive(Clone, Debug)]
pub(crate) enum Emit {
    /// 열쇠를 이름으로 볼지(`NameAttribute`), 글로 나눌지
    ColonPair {
        attribute: bool,
    },
    Quote,
    PodCode,
    PodConfig,
    /// 이름 있는 묶음마다 정해진 종류로(chroma `ByGroupNames`)
    Names(Names),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Names {
    Delimiters,
    PodDeclaration,
    PodBegin,
    Method,
}

/// 내보낼 것 하나.
pub(crate) enum Part {
    Token(T, Str),
    /// raku 렉서를 이 상태에서 시작해 나눈다
    Lex(StateId, Str),
    /// 다른 렉서로 나눈다
    Other(&'static Def, Str),
}

impl Emit {
    pub fn new(func: &str, state: &str, index: usize) -> Result<Emit, String> {
        Ok(match (func, state, index) {
            ("lexers.colonPair.func1", ..) => Emit::ColonPair { attribute: state != "colon-pair" },
            ("lexers.quote", ..) => Emit::Quote,
            ("lexers.podCode", ..) => Emit::PodCode,
            ("lexers.podConfig", ..) => Emit::PodConfig,
            ("v2.ByGroupNames.func1", "pod", 1) => Emit::Names(Names::PodDeclaration),
            ("v2.ByGroupNames.func1", "pod-blocks", 1) => Emit::Names(Names::PodBegin),
            ("v2.ByGroupNames.func1", "rx" | "substitution", 1) => Emit::Names(Names::Delimiters),
            ("v2.ByGroupNames.func1", "qq-variable-extras", 0) => Emit::Names(Names::Method),
            _ => return Err(format!("모르는 내보내기 {func} {state} {index}")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Find {
    Quote,
    NameAttribute,
    Pod,
    PodFormatter,
    PodDeclaration,
    MultilineComment,
    MatchRegex,
    SubstitutionRegex,
}

#[derive(Clone, Debug)]
pub(crate) enum Mutate {
    Find(Find),
    Replace(Arc<Replace>),
    PopRule(Arc<Replace>),
}

/// 상태의 첫 규칙(또는 끝 규칙)을 바꿔 끼우는 법(chroma `ruleReplacingConfig`).
#[derive(Clone, Debug)]
pub(crate) struct Replace {
    pattern: String,
    emit: Option<rules::Emit>,
    /// 이 규칙이 맞으면 함께 되돌릴 규칙
    append: Option<Arc<Replace>>,
    bottom: bool,
    state: StateId,
    /// 앞 규칙으로 되돌리는 중이면 참. 더미에 적지 않는다
    pop: bool,
    pop_state: bool,
    push_state: bool,
}

impl Replace {
    /// 앞에 빗금이 없는 `delimiter` 에서 맞는 규칙.
    fn delimiter(delimiter: &str, state: StateId) -> Replace {
        Replace {
            pattern: format!("(?<!(?<!\\\\)\\\\){}", escape(delimiter)),
            emit: Some(rules::Emit::Type(T::Punctuation)),
            append: None,
            bottom: false,
            state,
            pop: false,
            pop_state: false,
            push_state: true,
        }
    }

    fn placeholder(state: StateId, bottom: bool) -> Replace {
        Replace {
            pattern: "\\A\\z".to_owned(),
            emit: None,
            append: None,
            bottom,
            state,
            pop: false,
            pop_state: false,
            push_state: false,
        }
    }
}

impl Mutate {
    pub fn new(func: &str, state: &str, index: usize, id: &mut dyn FnMut(&str) -> StateId) -> Result<Mutate, String> {
        let unknown = || format!("모르는 바꾸기 {func} {state} {index}");
        match func {
            "lexers.rakuRules.func1.func1" => Ok(Mutate::Find(match (state, index) {
                ("colon-pair" | "colon-pair-attribute" | "colon-pair-attribute-keyvalue", 0) => Find::NameAttribute,
                ("common", 2) => Find::MultilineComment,
                ("common", _) => Find::Quote,
                ("pod", 1) => Find::PodDeclaration,
                ("pod-blocks", 1) => Find::Pod,
                ("pre-pod-formatter", 0) => Find::PodFormatter,
                ("rx" | "substitution", 1) => Find::MatchRegex,
                ("substitution", 2) => Find::SubstitutionRegex,
                _ => return Err(unknown()),
            })),
            "lexers.replaceRule.func1" => {
                let (delimiter, to, pop_state) = match (state, index) {
                    ("closure", 0) => ("}", "root", false),
                    ("qq-variable-extras", 1) => (")", "root", false),
                    ("regex", 3) => (")", "root", false),
                    ("regex", 11) => (";", "root", false),
                    ("regex", 12) => ("}>", "root", false),
                    ("regex", 19) => (">", "regex", false),
                    ("regex-function", 1) => (")>", "root", true),
                    ("regex-function", 2) => (">", "regex", true),
                    ("regex-function", 3) => (">", "root", true),
                    ("token", 0) => (")", "root", false),
                    ("token", 1) => ("}", "regex", true),
                    _ => return Err(unknown()),
                };
                Ok(Mutate::Replace(Arc::new(Replace { pop_state, ..Replace::delimiter(delimiter, id(to)) })))
            }
            _ => Err(unknown()),
        }
    }
}

/// 한 번 부르는 동안 raku 렉서들이 함께 쓰는, 바꿔 끼운 규칙. 열쇠는 (상태, 끝 규칙인가).
#[derive(Default)]
pub(crate) struct Shared {
    rules: HashMap<(StateId, bool), Arc<Rule>>,
}

impl Shared {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// 상태의 `i` 째 규칙이 바뀌었으면 그 규칙.
    pub fn rule(&self, state: StateId, i: usize, len: usize) -> Option<&Arc<Rule>> {
        let bottom = i + 1 == len;
        if i == 0 {
            self.rules.get(&(state, false))
        } else if bottom {
            self.rules.get(&(state, true))
        } else {
            None
        }
    }
}

/// 글 하나를 나누는 동안의 바꿔 끼운 차례. 열쇠는 (상태, 끝 규칙인가).
#[derive(Default)]
pub(crate) struct Context {
    stacks: HashMap<(StateId, bool), Vec<Arc<Replace>>>,
}

pub(crate) fn mutate(session: &mut Session, s: &mut State, m: &Mutate) -> Result<(), Error> {
    match m {
        Mutate::Find(kind) => find_brackets(session, s, *kind),
        Mutate::Replace(rule) => replace_rule(session, s, rule),
        Mutate::PopRule(rule) => pop_rule(session, s, rule),
    }
}

fn pop_rule(session: &mut Session, s: &mut State, rule: &Replace) -> Result<(), Error> {
    let Some(stack) = s.raku.stacks.get_mut(&(rule.state, rule.bottom)) else { return Ok(()) };
    if stack.pop().is_none() {
        return Ok(());
    }
    let last = stack.last().ok_or_else(|| Error::new("되돌릴 raku 규칙이 없다"))?;
    let last = Replace { push_state: false, pop_state: false, pop: true, ..Replace::clone(last) };
    replace_rule(session, s, &Arc::new(last))
}

fn replace_rule(session: &mut Session, s: &mut State, rule: &Arc<Replace>) -> Result<(), Error> {
    let key = (rule.state, rule.bottom);
    let stack = s.raku.stacks.entry(key).or_default();
    if stack.is_empty() {
        stack.push(Arc::new(Replace::placeholder(rule.state, rule.bottom)));
    }
    let mut mutators = Vec::new();
    if !rule.bottom {
        mutators.push(rules::Mutate::Pop(1));
        mutators.push(rules::Mutate::Raku(Mutate::PopRule(rule.clone())));
    }
    if let Some(append) = &rule.append {
        mutators.push(rules::Mutate::Raku(Mutate::PopRule(append.clone())));
    }
    let mutate = (!mutators.is_empty()).then_some(rules::Mutate::All(mutators));
    session.raku.rules.insert(key, dynamic_rule(rule.pattern.clone(), rule.emit.clone(), mutate));
    if rule.pop_state {
        s.stack.pop(1)?;
    }
    if rule.push_state {
        s.stack.push(rule.state);
    }
    if !rule.pop {
        s.raku.stacks.entry(key).or_default().push(rule.clone());
    }
    Ok(())
}

fn state_id(s: &State, name: &str) -> Result<StateId, Error> {
    s.rules.id(name).ok_or_else(|| Error::new(format!("unknown state {name}")))
}

fn named(s: &State, name: &str) -> Str {
    s.named.iter().find(|(n, _)| n == name).map_or_else(|| Str::new(""), |(_, v)| v.clone())
}

fn set_named(s: &mut State, name: &str, value: &str) {
    let value = Str::new(value);
    match s.named.iter_mut().find(|(n, _)| n == name) {
        Some(slot) => slot.1 = value,
        None => s.named.push((name.to_owned(), value)),
    }
}

/// 지금 자리부터의 글을 글자 번호로 다룬다.
struct Rest<'a> {
    text: &'a str,
    /// 글자마다 시작하는 바이트. 끝에 글의 길이가 하나 더 있다
    offsets: Vec<usize>,
    /// 지금 자리 앞의 글자 수
    before: usize,
}

impl<'a> Rest<'a> {
    fn new(whole: &'a str, at: usize) -> Rest<'a> {
        let text = &whole[at..];
        let mut offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        offsets.push(text.len());
        Rest { text, offsets, before: whole[..at].chars().count() }
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// `[from, to)` 의 글. Go 의 슬라이스는 용량까지 늘릴 수 있어, 끝을 조금 넘으면 NUL 이 붙고 많이 넘으면 panic 이다.
    fn slice(&self, from: usize, to: usize) -> Result<String, Error> {
        let len = self.len();
        if from > to {
            return Err(Error::new("거꾸로 된 글 자리"));
        }
        if to <= len {
            return Ok(self.text[self.offsets[from]..self.offsets[to]].to_owned());
        }
        if self.before + to > crate::gomem::rune_cap(self.before + len) {
            return Err(Error::new("글 끝을 넘은 자리"));
        }
        let mut s = self.text[self.offsets[from.min(len)]..].to_owned();
        s.extend(std::iter::repeat_n('\0', to - len.max(from)));
        Ok(s)
    }

    /// `pos` 글자부터 `sub` 를 찾는다. 앞에 빗금이 있는 것은 한 번 건너뛴다(chroma `indexAt`).
    fn index_at(&self, sub: &str, pos: usize) -> Result<Option<usize>, Error> {
        let start = self.offsets[pos.min(self.len())];
        let from = &self.text[start..];
        let Some(byte) = from.find(sub) else { return Ok(None) };
        let char_at = |b: usize| self.offsets.partition_point(|&o| o < start + b) - pos;
        let mut idx = char_at(byte);
        let before = |n: usize| from[..byte].chars().rev().nth(n - 1);
        if (idx > 1 && before(1) == Some('\\') && before(2) != Some('\\')) || (idx == 1 && before(1) == Some('\\')) {
            let next = Rest { text: from, offsets: self.offsets[pos..].iter().map(|o| o - start).collect(), before: 0 };
            // 다시 찾지 못하면 Go 판은 -1 로 글을 잘라 panic 이 난다
            let again = next.index_at(sub, idx + 1)?.ok_or_else(|| Error::new("빗금 뒤에 닫는 글자가 없다"))?;
            // Go 판은 글자 번호를 바이트로 잘못 쓴다. 한글이 섞이면 자리가 어긋나는데 그대로 옮긴다
            idx = runes_in_bytes(from, again);
        }
        Ok(Some(idx + pos))
    }
}

/// 앞 `n` 바이트의 글자 수. 잘린 글자는 바이트마다 하나로 센다.
fn runes_in_bytes(s: &str, n: usize) -> usize {
    let mut count = 0;
    for (i, c) in s.char_indices() {
        if i >= n {
            break;
        }
        count += if i + c.len_utf8() <= n { 1 } else { n - i };
    }
    count
}

/// `=end 이름` 을 찾아 자리와 글을 준다.
fn find_pod_end<'a>(rest: &Rest<'a>, from: usize, ws: &str, name: &str) -> Option<(usize, &'a str)> {
    let head = format!("{ws}=end");
    let mut at = rest.offsets[from.min(rest.len())];
    loop {
        at += rest.text[at..].find(&head)?;
        let tail = &rest.text[at + head.len()..];
        let trimmed = tail.trim_start();
        if trimmed.len() < tail.len() && trimmed.starts_with(name) {
            let end = rest.text.len() - trimmed.len() + name.len();
            return Some((rest.offsets.partition_point(|&o| o < at), &rest.text[at..end]));
        }
        at += rest.text[at..].chars().next()?.len_utf8();
    }
}

/// `:to`·`:heredoc` 이 낱말로 있는가.
fn is_heredoc(adverbs: &str) -> bool {
    [":to", ":heredoc"].iter().any(|word| {
        adverbs
            .match_indices(word)
            .any(|(i, _)| !adverbs[i + word.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    })
}

fn find_brackets(session: &mut Session, s: &mut State, kind: Find) -> Result<(), Error> {
    let short = || Error::new("묶음이 모자란다");
    let opening: String = if kind == Find::Pod {
        s.groups.get(1..5).ok_or_else(short)?.iter().map(Str::as_str).collect()
    } else {
        named(s, "opening_delimiters").as_str().to_owned()
    };
    let first = opening.chars().next().ok_or_else(|| Error::new("여는 글자가 없다"))?;
    let mut n = opening.chars().count();
    let closing_char = if kind == Find::Pod { Some('\0') } else { brackets().get(&first).copied() };

    match kind {
        Find::PodFormatter => {
            let state = state_id(s, "pod-formatter")?;
            let kind = match named(s, "keyword").as_str() {
                "B" => T::GenericStrong,
                "I" => T::GenericEmph,
                "U" => T::GenericUnderline,
                _ => T::LiteralStringOther,
            };
            let formatter = Arc::new(Replace {
                pattern: ".+?".to_owned(),
                emit: Some(rules::Emit::Type(kind)),
                bottom: true,
                ..Replace::placeholder(state, true)
            });
            replace_rule(session, s, &formatter)?;
            let delimiter = String::from(closing_char.unwrap_or('\0')).repeat(n);
            let rule = Replace { append: Some(formatter), ..Replace::delimiter(&delimiter, state) };
            return replace_rule(session, s, &Arc::new(rule));
        }
        Find::MatchRegex => {
            let state = state_id(s, "regex")?;
            let delimiter = closing_char.map_or_else(|| opening.clone(), String::from);
            let rule = Replace { pop_state: true, ..Replace::delimiter(&delimiter, state) };
            return replace_rule(session, s, &Arc::new(rule));
        }
        Find::SubstitutionRegex => {
            let state = state_id(s, "regex")?;
            let d = escape(&opening);
            let punctuation = Some(rules::Emit::Type(T::Punctuation));
            let rule = Replace {
                pattern: format!("({d})((?:\\\\\\\\|\\\\/|.)*?)({d})"),
                emit: Some(rules::Emit::ByGroups(vec![
                    punctuation.clone(),
                    Some(rules::Emit::UsingSelf(state_id(s, "qq")?)),
                    punctuation,
                ])),
                pop_state: true,
                push_state: true,
                ..Replace::placeholder(state, false)
            };
            return replace_rule(session, s, &Arc::new(rule));
        }
        _ => {}
    }

    // 여기부터 자리는 s.pos 에서 센 글자 수다
    let whole = s.text.clone();
    let rest = Rest::new(&whole, s.pos);
    let mut closing = String::new();
    let found = match closing_char {
        None => {
            closing.clone_from(&opening);
            rest.index_at(&closing, 0)?
        }
        Some(c) => {
            let (ws, name) = (named(s, "ws"), named(s, "name"));
            if kind != Find::Pod {
                closing = String::from(c).repeat(n);
            }
            let mut nesting = 1;
            let mut from = 0;
            let mut end = 0;
            while nesting > 0 {
                let close = if kind == Find::Pod {
                    // 닫는 =end 가 없으면 Go 판은 nil 을 읽어 panic 이 난다
                    let (at, text) = find_pod_end(&rest, from, &ws, &name).ok_or_else(|| Error::new("닫지 않은 =begin"))?;
                    text.clone_into(&mut closing);
                    Some(at)
                } else {
                    rest.index_at(&closing, from)?
                };
                let open = rest.index_at(&opening, from)?;
                match (close, open) {
                    (None, _) => {
                        end = rest.len();
                        nesting = 0;
                    }
                    (Some(close), Some(open)) if open < close => {
                        nesting += 1;
                        n = opening.chars().count();
                        from = open + n;
                        end = close;
                    }
                    (Some(close), _) => {
                        nesting -= 1;
                        n = closing.chars().count();
                        from = close + n;
                        end = close;
                    }
                }
            }
            Some(end)
        }
    };
    let mut end = found.unwrap_or(rest.len());

    let mut terminator = String::new();
    let mut heredoc_closed = true;
    if is_heredoc(&named(s, "adverbs")) {
        if end == rest.len() {
            end = 1;
            n = 0;
        } else {
            terminator = rest.slice(0, end)?;
            n = terminator.chars().count();
        }
        if n > 0 {
            let tail = Rest::new(rest.text, rest.offsets[end]);
            match tail.index_at(&terminator, 0)? {
                Some(at) => end += at,
                None => {
                    end = rest.len();
                    heredoc_closed = false;
                }
            }
        }
    }

    let between = rest.slice(0, end)?;
    match kind {
        Find::Pod | Find::PodDeclaration | Find::NameAttribute => {
            set_named(s, "value", &between);
            set_named(s, "closing_delimiters", &closing);
        }
        Find::Quote if !terminator.is_empty() => {
            // 끝 표시와 닫는 글자와 `;` 의 길이
            let head = n + opening.chars().count() + 1;
            set_named(s, "opening_delimiters", &format!("{opening}{}", rest.slice(0, head)?));
            set_named(s, "value", &rest.slice(head, end)?);
            if heredoc_closed {
                set_named(s, "closing_delimiters", &terminator);
            }
        }
        Find::Quote => {
            set_named(s, "value", &between);
            if n > 0 {
                set_named(s, "closing_delimiters", &closing);
            }
        }
        _ => s.groups = vec![Str::new(&format!("{}{}", s.groups[0].as_str(), rest.slice(0, end + n)?))],
    }
    let to = end + n;
    s.pos += if to <= rest.len() { rest.offsets[to] } else { rest.text.len() + to - rest.len() };
    Ok(())
}

pub(crate) fn emit(registry: &Registry, s: &State, e: &Emit, groups: &[Str]) -> Result<Vec<Part>, Error> {
    let get = |name: &str| named(s, name);
    let token = |kind, name: &str| Part::Token(kind, named(s, name));
    let lex = |state: &str, text: Str| Ok::<_, Error>(Part::Lex(state_id(s, state)?, text));
    match e {
        Emit::PodConfig => Ok(vec![lex("colon-pair-attribute", groups[0].clone())?]),
        Emit::ColonPair { attribute } => {
            let mut out = vec![token(T::Punctuation, "colon")];
            let key = get("key");
            out.push(if *attribute {
                Part::Token(T::NameAttribute, key)
            } else if !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()) {
                lex("common", key)?
            } else {
                lex("Q", key)?
            });
            let opening = get("opening_delimiters");
            out.push(Part::Token(T::Punctuation, opening.clone()));
            let state = match opening.as_str() {
                "(" | "{" | "[" => "root",
                "<<" | "«" => "ww",
                "<" => "Q",
                _ => "",
            };
            if !state.is_empty() {
                out.push(lex(state, get("value"))?);
            }
            out.push(token(T::Punctuation, "closing_delimiters"));
            Ok(out)
        }
        Emit::Quote => {
            let (keyword, adverbs) = (get("keyword"), get("adverbs"));
            let has = |words: &[&str]| adverbs.split(':').any(|a| words.contains(&a));
            let closure = has(&["c", "closure"]);
            let variable = has(&["s", "scalar", "a", "array", "h", "hash", "f", "function"]);
            let state = if keyword.as_str() == "qq" || has(&["qq"]) {
                "qq"
            } else if adverbs.as_str() == "ww" || has(&["ww"]) {
                "ww"
            } else if closure && variable {
                "qq"
            } else if closure {
                "Q-closure"
            } else if variable {
                "Q-variable"
            } else {
                "Q"
            };
            Ok(vec![
                Part::Token(T::Keyword, keyword),
                Part::Token(T::LiteralStringAffix, adverbs.clone()),
                token(T::Text, "ws"),
                token(T::Punctuation, "opening_delimiters"),
                lex(state, get("value"))?,
                token(T::Punctuation, "closing_delimiters"),
            ])
        }
        Emit::PodCode => {
            let config = get("config");
            let code = match registry.get(pod_lang(&config)) {
                Some(def) => Part::Other(def, get("value")),
                None => token(T::LiteralStringDoc, "value"),
            };
            Ok(vec![
                token(T::Comment, "ws"),
                token(T::Keyword, "keyword"),
                token(T::Keyword, "ws2"),
                token(T::Keyword, "name"),
                lex("colon-pair-attribute", config)?,
                code,
                token(T::Comment, "ws3"),
                token(T::Keyword, "end_keyword"),
                token(T::Keyword, "ws4"),
                token(T::Keyword, "name"),
            ])
        }
        Emit::Names(names) => {
            let mut out = Vec::new();
            for (name, text) in s.named.iter().skip(1) {
                let text = text.clone();
                let kind = match (names, name.as_str()) {
                    (Names::Delimiters | Names::PodDeclaration, "delimiter") => continue,
                    (Names::Delimiters | Names::PodDeclaration, "opening_delimiters") => T::Punctuation,
                    (Names::PodDeclaration, "closing_delimiters") => T::Punctuation,
                    (Names::PodDeclaration | Names::PodBegin, "keyword") => T::Keyword,
                    (Names::PodDeclaration, "value") => {
                        out.push(lex("pod-declaration", text)?);
                        continue;
                    }
                    (Names::PodBegin, "value") => {
                        out.push(lex("pod-begin", text)?);
                        continue;
                    }
                    (Names::PodBegin, "config") => {
                        out.push(lex("colon-pair-attribute", text)?);
                        continue;
                    }
                    (Names::PodBegin, "ws") => T::Comment,
                    (Names::PodBegin, "ws2") => T::LiteralStringDoc,
                    (Names::PodBegin, "name" | "closing_delimiters") => T::Keyword,
                    (Names::Method, "operator") => T::Operator,
                    (Names::Method, "method_name") => T::NameFunction,
                    _ => T::Error,
                };
                out.push(Part::Token(kind, text));
            }
            Ok(out)
        }
    }
}

/// `:lang\W+(\w+)` 의 언어 이름. 없으면 빈 글.
fn pod_lang(config: &str) -> &str {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    config
        .match_indices(":lang")
        .find_map(|(i, p)| {
            let tail = &config[i + p.len()..];
            let name = tail.trim_start_matches(|c| !word(c));
            let end = name.find(|c| !word(c)).unwrap_or(name.len());
            (name.len() < tail.len() && end > 0).then(|| &name[..end])
        })
        .unwrap_or("")
}
