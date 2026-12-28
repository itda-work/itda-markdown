//! `rules.txt`(chroma 의 렉서 규칙, `porting/rsdata` 가 만든다)를 읽는다. 렉서의 규칙은 그 렉서를 처음 쓸 때 읽고,
//! 정규식은 그 규칙에 처음 닿을 때 컴파일한다.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::raku;
use crate::re::Regex;
use crate::token::TokenType;

pub(crate) static DATA: &str = include_str!("rules.txt");

/// 상태의 번호(`Rules::states` 의 자리).
pub(crate) type StateId = usize;

/// 어느 렉서로 감쌌는가.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Plain,
    /// `DelegatingLexer(HTML, …)`: `Other` 토큰을 HTML 렉서가 다시 나눈다.
    Html,
    /// `TypeRemappingLexer`: 낱말에 따라 `NameVariable` 을 다른 종류로 바꾼다.
    Remap,
    /// `httpBodyContentTypeLexer`: 본문을 Content-Type 의 렉서로 나눈다.
    Http,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Flags {
    pub ignore_case: bool,
    pub dot_all: bool,
    pub not_multiline: bool,
    pub ensure_nl: bool,
}

pub(crate) enum Analyse {
    None,
    /// `first` 면 처음 맞은 것의 점수, 아니면 맞은 것의 합.
    Regexes {
        first: bool,
        list: Vec<(Regex, f32)>,
    },
    /// Go 코드로 적힌 것(`registry::analyse_code`).
    Code,
}

/// 렉서 하나의 설정과 규칙.
pub(crate) struct Def {
    pub name: &'static str,
    pub aliases: Vec<&'static str>,
    pub filenames: Vec<&'static str>,
    pub alias_filenames: Vec<&'static str>,
    pub mime_types: Vec<&'static str>,
    pub flags: Flags,
    pub priority: f32,
    pub kind: Kind,
    pub analyse: Analyse,
    pub remap: HashMap<&'static str, TokenType>,
    src: &'static str,
    rules: OnceLock<Result<Rules, String>>,
}

pub(crate) struct Rules {
    pub states: Vec<State>,
    ids: HashMap<String, StateId>,
}

pub(crate) struct State {
    pub name: String,
    /// 없는 상태의 이름이 규칙에 적혀 있을 수 있다. 그 상태에 닿으면 chroma 는 panic 을, 우리는 오류를 낸다.
    pub rules: Option<Vec<Arc<Rule>>>,
}

pub(crate) struct Rule {
    pub regex: Arc<Regex>,
    pub emit: Option<Emit>,
    pub mutate: Option<Mutate>,
}

/// 맞은 글을 토큰으로 내보내는 법(chroma `Emitter`).
#[derive(Clone, Debug)]
pub(crate) enum Emit {
    Type(TokenType),
    ByGroups(Vec<Option<Emit>>),
    Using(String),
    UsingSelf(StateId),
    UsingByGroup {
        name: usize,
        code: usize,
        emits: Vec<Option<Emit>>,
    },
    /// Go 렉서의 역따옴표 글: Go Text Template 으로 나누고 `Other` 를 `LiteralString` 으로 바꾼다.
    GoRawString,
    HttpHeader,
    HttpContinuousHeader,
    HttpContent,
    RstCodeBlock,
    Raku(raku::Emit),
}

/// 맞은 뒤에 상태를 바꾸는 법(chroma `Mutator`).
#[derive(Clone, Debug)]
pub(crate) enum Mutate {
    /// 비면 지금 상태를 다시 얹는다.
    Push(Vec<Target>),
    Pop(usize),
    All(Vec<Mutate>),
    /// 컴파일할 때 풀려야 했던 것(`Include`·`Combined`)이 안쪽에 남은 것. 닿으면 오류다.
    Unreachable,
    HaxePreProc,
    Raku(raku::Mutate),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// `#pop`
    Pop,
    State(StateId),
}

impl Rule {
    pub fn new(pattern: &str, flags: Flags, emit: Option<Emit>, mutate: Option<Mutate>) -> Rule {
        Rule { regex: Arc::new(Regex::new(pattern, flags)), emit, mutate }
    }
}

impl Rules {
    pub fn id(&self, state: &str) -> Option<StateId> {
        self.ids.get(state).copied()
    }
}

/// 줄에서 나눔 글자로 바꾼 것을 되돌린다.
fn unclean(s: &str) -> String {
    if s.contains(['␉', '␊', '␍']) {
        s.replace('␉', "\t").replace('␊', "\n").replace('␍', "\r")
    } else {
        s.to_owned()
    }
}

/// 모든 렉서의 설정을 등록부의 차례로 읽는다. 규칙은 아직 읽지 않는다.
pub(crate) fn defs() -> Vec<Def> {
    let mut defs: Vec<Def> = Vec::new();
    let mut offset = 0;
    let mut rules_from = 0;
    for line in DATA.split_inclusive('\n') {
        let at = offset;
        offset += line.len();
        let (tag, rest) = line.trim_end_matches('\n').split_once('\t').unwrap_or((line.trim_end(), ""));
        if tag == "L" {
            if let Some(last) = defs.last_mut() {
                last.src = &DATA[rules_from..at];
            }
            rules_from = offset;
            defs.push(new_def(rest));
            continue;
        }
        let Some(def) = defs.last_mut() else { continue };
        match tag {
            "A" => def.aliases.push(rest),
            "F" => def.filenames.push(rest),
            "G" => def.alias_filenames.push(rest),
            "M" => def.mime_types.push(rest),
            "y" => def.analyse = Analyse::Regexes { first: true, list: Vec::new() },
            "Y" => {
                let (pattern, score) = rest.rsplit_once('\t').unwrap_or((rest, "0"));
                let regex = Regex::search(&unclean(pattern), def.flags.ignore_case);
                let item = (regex, score.parse().unwrap_or(0.0));
                if let Analyse::Regexes { list, .. } = &mut def.analyse {
                    list.push(item);
                } else {
                    def.analyse = Analyse::Regexes { first: false, list: vec![item] };
                }
            }
            "Z" => def.analyse = Analyse::Code,
            "W" => {
                let mut cells = rest.split('\t');
                if let Some(kind) = cells.next().and_then(TokenType::from_name) {
                    def.remap.extend(cells.map(|w| (w, kind)));
                }
            }
            _ => {}
        }
    }
    if let Some(last) = defs.last_mut() {
        last.src = &DATA[rules_from..];
    }
    defs
}

fn new_def(rest: &'static str) -> Def {
    let mut cells = rest.split('\t');
    let mut cell = || cells.next().unwrap_or("");
    let name = cell();
    let flags = cell();
    let priority = cell().parse().unwrap_or(0.0);
    let kind = match cell() {
        "html" => Kind::Html,
        "remap" => Kind::Remap,
        "http" => Kind::Http,
        _ => Kind::Plain,
    };
    Def {
        name,
        aliases: Vec::new(),
        filenames: Vec::new(),
        alias_filenames: Vec::new(),
        mime_types: Vec::new(),
        flags: Flags {
            ignore_case: flags.contains('i'),
            dot_all: flags.contains('s'),
            not_multiline: flags.contains('n'),
            ensure_nl: flags.contains('e'),
        },
        priority,
        kind,
        analyse: Analyse::None,
        remap: HashMap::new(),
        src: "",
        rules: OnceLock::new(),
    }
}

impl Def {
    pub fn rules(&self) -> Result<&Rules, String> {
        self.rules
            .get_or_init(|| compile(self.src, self.flags).map_err(|e| format!("{}: {e}", self.name)))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// `Include`·`Combined` 를 아직 풀지 않은 규칙.
enum Raw {
    Include(String),
    /// 묶은 상태들과 그 규칙의 정규식·내보내기
    Combined(Vec<String>, Arc<Rule>),
    Rule(Arc<Rule>),
}

struct Compiler {
    ids: HashMap<String, StateId>,
    names: Vec<String>,
}

fn compile(src: &str, flags: Flags) -> Result<Rules, String> {
    let mut c = Compiler { ids: HashMap::new(), names: Vec::new() };
    let mut raw: Vec<(StateId, Vec<Raw>)> = Vec::new();
    for line in src.lines() {
        let mut cells = line.split('\t');
        match cells.next() {
            Some("S") => {
                let id = c.id(&unclean(cells.next().unwrap_or("")));
                raw.push((id, Vec::new()));
            }
            Some("R") => {
                let mut cell = || cells.next().ok_or("칸이 모자란 규칙");
                let (pattern, emit, mutate) = (unclean(cell()?), cell()?, cell()?);
                let emit = c.emit(emit)?;
                let rule = match mutate.as_bytes()[0] {
                    b'<' => Raw::Include(decode(&mutate[1..])),
                    b'&' => {
                        let states = mutate[1..].split(',').map(decode).collect();
                        Raw::Combined(states, Arc::new(Rule::new(&pattern, flags, emit, None)))
                    }
                    _ => {
                        let mutate = c.mutate(mutate)?;
                        Raw::Rule(Arc::new(Rule::new(&pattern, flags, emit, mutate)))
                    }
                };
                raw.last_mut().ok_or("상태 밖의 규칙")?.1.push(rule);
            }
            _ => {}
        }
    }
    let raw: HashMap<StateId, Vec<Raw>> = raw.into_iter().collect();
    let mut done: HashMap<StateId, Vec<Arc<Rule>>> = HashMap::new();
    let ids: Vec<StateId> = raw.keys().copied().collect();
    for id in ids {
        c.expand(id, &raw, &mut done, 0)?;
    }
    let states = c.names.into_iter().enumerate().map(|(id, name)| State { name, rules: done.remove(&id) }).collect();
    Ok(Rules { states, ids: c.ids })
}

/// 이름의 %16진수를 되돌린다.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        match rest.get(at + 1..at + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => out.push(b as char),
            None => out.push('%'),
        }
        rest = rest.get(at + 3..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

/// 괄호 안을 건너뛰며 `sep` 로 나눈다.
fn split_list(s: &str, sep: u8) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    let (mut out, mut depth, mut from) = (Vec::new(), 0, 0);
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            _ if b == sep && depth == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

impl Compiler {
    fn id(&mut self, name: &str) -> StateId {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.names.len();
        self.names.push(name.to_owned());
        self.ids.insert(name.to_owned(), id);
        id
    }

    /// 상태의 규칙에서 `Include` 를 그 상태의 규칙으로, `Combined` 를 묶은 상태를 얹는 것으로 바꾼다.
    fn expand(
        &mut self,
        id: StateId,
        raw: &HashMap<StateId, Vec<Raw>>,
        done: &mut HashMap<StateId, Vec<Arc<Rule>>>,
        depth: usize,
    ) -> Result<Vec<Arc<Rule>>, String> {
        if let Some(rules) = done.get(&id) {
            return Ok(rules.clone());
        }
        if depth > raw.len() {
            return Err(format!("돌고 도는 include: {}", self.names[id]));
        }
        let items = raw.get(&id).ok_or_else(|| format!("invalid include state {:?}", self.names[id]))?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Raw::Rule(rule) => out.push(rule.clone()),
                Raw::Include(state) => {
                    let sub = self.id(state);
                    out.extend(self.expand(sub, raw, done, depth + 1)?);
                }
                Raw::Combined(states, rule) => {
                    let name = format!("__combined_{}", states.join("__"));
                    let combined = self.id(&name);
                    if !done.contains_key(&combined) {
                        // 자기를 묶는 상태가 있어 먼저 빈 자리를 채워 둔다
                        done.insert(combined, Vec::new());
                        let mut all = Vec::new();
                        for state in states {
                            let sub = self.id(state);
                            all.extend(self.expand(sub, raw, done, depth + 1)?);
                        }
                        done.insert(combined, all);
                    }
                    let mutate = Some(Mutate::Push(vec![Target::State(combined)]));
                    out.push(Arc::new(Rule { regex: rule.regex.clone(), emit: rule.emit.clone(), mutate }));
                }
            }
        }
        done.insert(id, out.clone());
        Ok(out)
    }

    fn emits(&mut self, s: &str) -> Result<Vec<Option<Emit>>, String> {
        split_list(s, b',').into_iter().map(|s| self.emit(s)).collect()
    }

    fn emit(&mut self, s: &str) -> Result<Option<Emit>, String> {
        Ok(Some(match s.as_bytes().first() {
            Some(b'-') => return Ok(None),
            Some(b'(') => Emit::ByGroups(self.emits(&s[1..s.len() - 1])?),
            Some(b'>') => Emit::Using(decode(&s[1..])),
            Some(b'@') => Emit::UsingSelf(self.id(&decode(&s[1..]))),
            Some(b'{') => {
                let mut parts = s[1..s.len() - 1].splitn(3, ';');
                let mut next = || parts.next().ok_or("칸이 모자란 UsingByGroup");
                let (name, code, emits) = (next()?, next()?, next()?);
                let num = |s: &str| s.parse::<usize>().map_err(|e| e.to_string());
                Emit::UsingByGroup { name: num(name)?, code: num(code)?, emits: self.emits(emits)? }
            }
            Some(b'!') => {
                let (func, state, index) = func(s)?;
                match func {
                    "v2.UsingLexer.func1" => Emit::GoRawString,
                    "lexers.httpHeaderBlock" => Emit::HttpHeader,
                    "lexers.httpContinuousHeaderBlock" => Emit::HttpContinuousHeader,
                    "lexers.httpContentBlock" => Emit::HttpContent,
                    "lexers.rstCodeBlock" => Emit::RstCodeBlock,
                    _ => Emit::Raku(raku::Emit::new(func, &state, index)?),
                }
            }
            _ => Emit::Type(TokenType::from_name(s).ok_or_else(|| format!("모르는 토큰 종류 {s:?}"))?),
        }))
    }

    fn mutate(&mut self, s: &str) -> Result<Option<Mutate>, String> {
        Ok(Some(match s.as_bytes().first() {
            Some(b'-') => return Ok(None),
            Some(b'+') if s.len() == 1 => Mutate::Push(Vec::new()),
            Some(b'+') => Mutate::Push(
                s[1..]
                    .split(',')
                    .map(|n| match decode(n).as_str() {
                        "#pop" => Target::Pop,
                        n => Target::State(self.id(n)),
                    })
                    .collect(),
            ),
            Some(b'^') => Mutate::Pop(s[1..].parse().map_err(|_| format!("모르는 Pop {s:?}"))?),
            Some(b'[') => {
                let mut all = Vec::new();
                for m in split_list(&s[1..s.len() - 1], b';') {
                    all.extend(self.mutate(m)?);
                }
                Mutate::All(all)
            }
            Some(b'<' | b'&') => Mutate::Unreachable,
            Some(b'!') => {
                let (func, state, index) = func(s)?;
                match func {
                    "lexers.haxePreProcMutator" => Mutate::HaxePreProc,
                    _ => {
                        let mut id = |name: &str| self.id(name);
                        Mutate::Raku(raku::Mutate::new(func, &state, index, &mut id)?)
                    }
                }
            }
            _ => return Err(format!("모르는 바꾸기 {s:?}")),
        }))
    }
}

/// `!함수 상태 번호`
fn func(s: &str) -> Result<(&str, String, usize), String> {
    let mut parts = s[1..].split(' ');
    match (parts.next(), parts.next(), parts.next().and_then(|n| n.parse().ok())) {
        (Some(f), Some(state), Some(i)) => Ok((f, decode(state), i)),
        _ => Err(format!("모르는 함수 {s:?}")),
    }
}
