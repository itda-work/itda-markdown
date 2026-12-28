//! 규칙의 정규식. chroma 는 .NET 꼴 정규식(regexp2)을 쓴다. 그 문법을 fancy-regex 가 받는 꼴로 바꿔 돌린다.
//!
//! 바꾸는 것(왼쪽이 regexp2 의 뜻이다):
//! - 글자 부류 안의 `[`·`&&`·`~~` 는 그 글자다. fancy-regex 는 안쪽 부류나 연산으로 읽는다.
//! - `[a-z-[b]]` 는 빼기다.
//! - 글자 부류 안에서 `\W`·`\D`·`\S`·`\P` 뒤의 다른 `\w`·`\d` 들은 보지 않는다(regexp2 의 버그). `[^\W\d]` 는 숫자에도
//!   맞는다.
//! - `\w`·`\b` 의 글자는 L·Mn·Nd·Pc 와 U+200C·U+200D 다. fancy-regex 는 `Ⅷ`·`ⓐ`·Mc 까지 넣는다.
//! - 대소문자를 가리지 않을 때는 글과 규칙을 글자마다 소문자로 바꿔 견준다. `İ` 는 `i` 와 맞고 `ſ` 는 `s` 와 맞지 않는다.
//!   역참조도 그렇다(`backref_fold`).
//! - `\<`·`\h`·`\R` 처럼 뜻이 없는 백슬래시는 그 글자다. fancy-regex 는 낱말 경계 등으로 읽는다.
//! - 여러 줄 깃발이 없는 `$` 와 `\Z` 는 끝의 줄바꿈 앞에서도 맞는다.
//! - 앞뒤 보기에도 되풀이가 붙는다(`(?=…)?`).
//! - `(?:(?:a)*|b)*` 처럼 몸통이 비어도 맞는 되풀이는, 몸통이 빈 바퀴가 나오면 되풀이를 끝내고 뒤로 나아간다.
//!   fancy-regex 의 되짚기도 같지만, 앞뒤 보기나 역참조가 없으면 뜻이 다른 regex 크레이트에 넘긴다.
//! - 묶음 번호는 이름 없는 것을 먼저 센다.

use std::sync::OnceLock;

use fancy_regex::{Expr, Regex as Fancy, RegexBuilder};

use crate::registry::go_lower_char;
use crate::rules::Flags;

/// 되짚기를 이만큼 하고도 끝나지 않으면 맞지 않은 것으로 본다. chroma 는 규칙마다 250ms 를 준다.
const BACKTRACK_LIMIT: usize = 1_000_000;

/// regexp2 의 `\w`
const WORD: &str = "\\p{L}\\p{Mn}\\p{Nd}\\p{Pc}\\x{200c}\\x{200d}";

/// Svelte 규칙의 뒤보기. 정규식 대신 [`in_open_tag`] 로 본다. fancy-regex 는 이것을 볼 때마다 글의 처음까지 가며 앞의 태그를
/// 모두 다시 맞춰 보지만, regexp2 는 가장 가까운 `</script>` 에서 멈춘다.
pub(crate) const OPEN_TAG: &str = r"(?<!<\s*(?:script|style)(?:(?!(?:script|style)\s*>).)*?)";

pub(crate) struct Regex {
    pattern: String,
    /// [`OPEN_TAG`] 로 시작하던 것. `pattern` 에는 그 뒤만 있다
    not_in_open_tag: bool,
    flags: Flags,
    /// 정해진 자리에서만 맞는가
    anchored: bool,
    /// 맞으려면 그 자리에 있어야 하는 글자([`first_char`])
    first: OnceLock<Option<char>>,
    /// `\w`·`\b` 를 fancy-regex 의 것으로 둔 것
    plain: OnceLock<Result<Compiled, String>>,
    /// `\w`·`\b` 를 regexp2 의 글자로 풀어 쓴 것. 느려서 [`has_odd_word`] 인 글에만 쓴다
    exact: OnceLock<Result<Compiled, String>>,
}

struct Compiled {
    inner: Fancy,
    /// 바깥에 보이는 번호(0 은 전체) → 이름과 fancy-regex 의 번호
    groups: Vec<(Option<String>, usize)>,
}

/// 맞은 자리들. 번호는 .NET 의 것이다. 맞지 않은 묶음은 `None`.
pub(crate) type Spans = Vec<Option<(usize, usize)>>;

/// `\w` 인지가 regexp2 와 fancy-regex 에서 갈리는 글자가 있는가.
pub(crate) fn has_odd_word(text: &str) -> bool {
    static ODD: OnceLock<Option<Fancy>> = OnceLock::new();
    if text.is_ascii() {
        return false;
    }
    let odd = ODD.get_or_init(|| Fancy::new(&format!("[\\w--[{WORD}]]|[[{WORD}]--\\w]")).ok());
    odd.as_ref().is_none_or(|re| re.is_match(text).unwrap_or(true))
}

impl Regex {
    /// 정해진 자리에서만 맞는 정규식. 처음 쓸 때 컴파일한다.
    pub fn new(pattern: &str, flags: Flags) -> Regex {
        // in_open_tag 는 그 자리의 글자가 `{` 이고 `.` 이 줄바꿈에도 맞을 때만 뜻이 같다
        let rest = pattern.strip_prefix(OPEN_TAG).filter(|r| r.starts_with('{') && flags.dot_all && !flags.ignore_case);
        Regex {
            pattern: rest.unwrap_or(pattern).to_owned(),
            not_in_open_tag: rest.is_some(),
            flags,
            anchored: true,
            first: OnceLock::new(),
            plain: OnceLock::new(),
            exact: OnceLock::new(),
        }
    }

    /// 어디서든 맞는 정규식(언어 짐작용).
    pub fn search(pattern: &str, ignore_case: bool) -> Regex {
        let flags = Flags { not_multiline: true, ignore_case, ..Flags::default() };
        Regex { anchored: false, ..Regex::new(pattern, flags) }
    }

    fn compiled(&self, exact: bool) -> Result<&Compiled, String> {
        let slot = if exact { &self.exact } else { &self.plain };
        slot.get_or_init(|| self.compile(exact)).as_ref().map_err(Clone::clone)
    }

    /// fancy-regex 의 정규식과 여는 차례의 묶음 이름.
    fn translate(&self, exact: bool) -> Result<(String, Vec<Option<String>>), String> {
        let on = Modes {
            ignore_case: self.flags.ignore_case,
            multiline: !self.flags.not_multiline,
            dot_all: self.flags.dot_all,
            extended: false,
        };
        let mut t = Translator { r: Reader { s: &self.pattern, at: 0 }, out: String::new(), names: Vec::new(), exact };
        t.translate(on)?;
        Ok((format!("{}{}(?:{})", if self.anchored { "\\G" } else { "" }, on.inline(), t.out), t.names))
    }

    fn compile(&self, exact: bool) -> Result<Compiled, String> {
        let (text, names) = self.translate(exact)?;
        let inner = RegexBuilder::new(&text)
            .backtrack_limit(BACKTRACK_LIMIT)
            .backref_fold(Some(go_lower_char))
            // `"{3}.*?"{3}` 을 `"{3}.+?"{3}|"{6}` 으로 바꿔 짧은 쪽을 놓친다(fancy-regex 0.22.0)
            .optimize(false)
            .build()
            .map_err(|e| format!("{e}: {text}"))?;
        let mut groups = vec![(None, 0)];
        groups.extend(names.iter().enumerate().filter(|(_, n)| n.is_none()).map(|(i, _)| (None, i + 1)));
        groups.extend(names.iter().enumerate().filter(|(_, n)| n.is_some()).map(|(i, n)| (n.clone(), i + 1)));
        Ok(Compiled { inner, groups })
    }

    /// 첫 글자만 보고 맞지 않는다고 할 수 있는가. 그러면 컴파일하지도 돌리지도 않는다.
    ///
    /// regexp2 도 이렇게 거른다(`getPrefix`). 거르지 않으면 `(?<!<.*?)\{` 처럼 뒤보기로 시작하는 규칙이 `{` 가 아닌
    /// 자리마다 앞의 글을 모두 훑어, 걸리는 시간이 글 길이의 제곱으로 는다.
    fn cannot_start(&self, rest: &str) -> bool {
        let first = self.first.get_or_init(|| {
            let (text, _) = self.translate(false).ok()?;
            match first_char(&Expr::parse_tree(&text).ok()?.expr) {
                First::Char(c) => Some(c),
                First::Empty | First::Unknown => None,
            }
        });
        first.is_some_and(|c| !rest.starts_with(c))
    }

    /// `at` 에서 시작하는 맞음. 되짚기 상한에 닿으면 맞지 않은 것이다. `exact` 는 글 전체의 [`has_odd_word`].
    pub fn match_at(&self, text: &str, at: usize, exact: bool) -> Result<Option<Spans>, String> {
        if self.cannot_start(&text[at..]) || (self.not_in_open_tag && in_open_tag(text, at)) {
            return Ok(None);
        }
        let c = self.compiled(exact)?;
        let Ok(Some(caps)) = c.inner.captures_from_pos(text, at) else { return Ok(None) };
        if caps.get(0).is_none_or(|m| m.start() != at) {
            return Ok(None);
        }
        Ok(Some(c.groups.iter().map(|(_, i)| caps.get(*i).map(|m| (m.start(), m.end()))).collect()))
    }

    pub fn is_match(&self, text: &str) -> Result<bool, String> {
        self.compiled(has_odd_word(text))?.inner.is_match(text).map_err(|e| e.to_string())
    }

    /// 묶음의 이름. 이름이 없으면 번호다(.NET 과 같다).
    pub fn group_name(&self, i: usize) -> String {
        match self.compiled(false).ok().and_then(|c| c.groups.get(i)) {
            Some((Some(name), _)) => name.clone(),
            Some(_) => i.to_string(),
            None => String::new(),
        }
    }

    #[cfg(test)]
    pub fn guarded(&self) -> bool {
        self.not_in_open_tag
    }

    /// 두 꼴 모두 컴파일되는지 본다.
    #[cfg(test)]
    pub fn check(&self) -> Result<(), String> {
        self.compile(false).and(self.compile(true)).map(|_| ())
    }
}

/// `{` 가 있는 자리 `at` 의 앞에 `<script`·`<style` 이 있고, 그 뒤에 `script>`·`style>` 이 없는가([`OPEN_TAG`] 의 안쪽).
pub(crate) fn in_open_tag(text: &str, at: usize) -> bool {
    for (start, _) in text[..at].rmatch_indices('s') {
        let Some(word) = ["script", "style"].into_iter().find(|w| text[start..at].starts_with(w)) else { continue };
        if text[..start].trim_end().ends_with('<') {
            return true;
        }
        if text[start + word.len()..].trim_start().starts_with('>') {
            return false;
        }
    }
    false
}

/// 맞은 글이 무엇으로 시작하는가.
enum First {
    /// 언제나 이 글자
    Char(char),
    /// 길이가 없다. 다음 것이 정한다
    Empty,
    Unknown,
}

fn first_char(e: &Expr) -> First {
    match e {
        Expr::Empty | Expr::Assertion(_) | Expr::LookAround(..) | Expr::ContinueFromPreviousMatchEnd => First::Empty,
        Expr::Literal { val, casei: false } => val.chars().next().map_or(First::Empty, First::Char),
        Expr::Concat(list) => list.iter().map(first_char).find(|f| !matches!(f, First::Empty)).unwrap_or(First::Empty),
        Expr::Group(e) => first_char(e),
        Expr::AtomicGroup(e) => first_char(e),
        Expr::Repeat { child, lo: 1.., .. } => first_char(child),
        _ => First::Unknown,
    }
}

#[derive(Clone, Copy)]
struct Modes {
    ignore_case: bool,
    multiline: bool,
    dot_all: bool,
    extended: bool,
}

impl Modes {
    /// fancy-regex 에 넘기는 깃발. `i` 와 `x` 는 여기서 풀어 쓴다.
    fn inline(self) -> &'static str {
        match (self.multiline, self.dot_all) {
            (true, true) => "(?ms)",
            (true, false) => "(?m-s)",
            (false, true) => "(?s-m)",
            (false, false) => "(?-ms)",
        }
    }
}

struct Reader<'a> {
    s: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }
    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }
    fn eat(&mut self, p: &str) -> bool {
        let found = self.rest().starts_with(p);
        if found {
            self.at += p.len();
        }
        found
    }
    /// `end` 앞까지 읽고 `end` 는 건너뛴다.
    fn until(&mut self, end: char) -> Result<&'a str, String> {
        let rest = self.rest();
        let n = rest.find(end).ok_or_else(|| format!("{end:?} 가 없다"))?;
        self.at += n + end.len_utf8();
        Ok(&rest[..n])
    }
    /// 여기가 `{n}`·`{n,}`·`{n,m}` 인가. 아니면 `{` 는 글자다.
    fn at_braces(&self) -> bool {
        let Some(rest) = self.rest().strip_prefix('{') else { return false };
        let Some((inside, _)) = rest.split_once('}') else { return false };
        let (min, max) = inside.split_once(',').unwrap_or((inside, ""));
        !min.is_empty() && [min, max].iter().all(|n| n.bytes().all(|b| b.is_ascii_digit()))
    }
}

/// 어디서든 그 글자 하나로 읽히는 꼴.
fn literal(out: &mut String, c: char) {
    if c.is_alphanumeric() || c == '_' || (!c.is_ascii() && !c.is_control()) {
        out.push(c);
    } else {
        out.push_str(&format!("\\x{{{:x}}}", c as u32));
    }
}

/// 글 전체를 그대로 찾는 정규식.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        literal(&mut out, c);
    }
    out
}

/// 소문자로 바꾸면 달라지는 글자와 그 소문자.
fn uppercase() -> &'static [(char, char)] {
    static MAP: OnceLock<Vec<(char, char)>> = OnceLock::new();
    MAP.get_or_init(|| (char::MIN..=char::MAX).map(|c| (c, go_lower_char(c))).filter(|(c, lower)| c != lower).collect())
}

struct Translator<'a> {
    r: Reader<'a>,
    out: String,
    /// 여는 차례의 묶음 이름
    names: Vec<Option<String>>,
    exact: bool,
}

/// 열려 있는 괄호.
struct Open {
    /// `out` 에서 시작하는 자리
    start: usize,
    /// 앞뒤 보기인가
    look: bool,
    /// 닫을 때 되돌릴 깃발
    modes: Modes,
    /// 바깥에서 보던 것
    empty: Empty,
}

/// 지금 묶음이 빈 글에도 맞는지 센다.
#[derive(Default)]
struct Empty {
    /// 끝난 갈래 가운데 빈 글에 맞는 것이 있다
    any: bool,
    /// 지금 갈래에 빈 글에 맞지 않는 것이 있다
    solid: bool,
    /// 바로 앞 것이 빈 글에 맞지 않는다. 되풀이가 붙으면 바뀔 수 있다
    last_solid: bool,
}

impl Empty {
    fn atom(&mut self, can_be_empty: bool) {
        self.solid |= self.last_solid;
        self.last_solid = !can_be_empty;
    }
    fn optional(&mut self) {
        self.last_solid = false;
    }
    fn or(&mut self) {
        self.any = self.finish();
        self.solid = false;
        self.last_solid = false;
    }
    fn finish(&self) -> bool {
        self.any || !(self.solid || self.last_solid)
    }
}

impl Translator<'_> {
    fn translate(&mut self, mut modes: Modes) -> Result<(), String> {
        let mut open: Vec<Open> = Vec::new();
        let mut empty = Empty::default();
        loop {
            if modes.extended {
                self.skip_blank();
            }
            if self.r.peek() == Some('{') && !self.r.at_braces() {
                self.r.next();
                self.out.push_str("\\{");
                empty.atom(false);
                continue;
            }
            let Some(c) = self.r.next() else { break };
            match c {
                '(' => {
                    let start = self.out.len();
                    let before = modes;
                    let look = ["?=", "?!", "?<=", "?<!"].iter().any(|p| self.r.rest().starts_with(p));
                    if self.group(&mut modes)? {
                        open.push(Open { start, look, modes: before, empty: std::mem::take(&mut empty) });
                    }
                }
                ')' => {
                    let o = open.pop().ok_or("남는 닫는 괄호")?;
                    modes = o.modes;
                    let can_be_empty = empty.finish();
                    empty = o.empty;
                    let repeated = matches!(self.r.peek(), Some('*' | '+')) || self.r.at_braces();
                    if can_be_empty && repeated && !o.look {
                        // 앞보기가 든 것은 regex 크레이트에 통째로 넘어가지 않는다
                        self.out.push_str("(?=)");
                    }
                    self.out.push(')');
                    empty.atom(o.look || can_be_empty);
                    if o.look {
                        self.repeated_look(o.start);
                    }
                }
                '\\' => {
                    let zero_width = matches!(self.r.peek(), Some('b' | 'B' | 'A' | 'G' | 'z' | 'Z'));
                    self.escape_outside(modes)?;
                    empty.atom(zero_width);
                }
                '[' => {
                    let set = self.class(modes.ignore_case)?;
                    self.out.push_str(&set);
                    empty.atom(false);
                }
                '^' | '$' => {
                    self.out.push_str(if c == '$' && !modes.multiline {
                        "(?=\\n?\\z)"
                    } else if c == '$' {
                        "$"
                    } else {
                        "^"
                    });
                    empty.atom(true);
                }
                '|' => {
                    self.out.push('|');
                    empty.or();
                }
                '*' | '?' => {
                    self.out.push(c);
                    empty.optional();
                }
                '+' => self.out.push('+'),
                '.' => {
                    self.out.push('.');
                    empty.atom(false);
                }
                '{' => {
                    let inside = self.r.until('}')?;
                    self.out.push_str(&format!("{{{inside}}}"));
                    if inside.split(',').next().is_some_and(|min| min.bytes().all(|b| b == b'0')) {
                        empty.optional();
                    }
                }
                c => {
                    self.char(c, modes.ignore_case);
                    empty.atom(false);
                }
            }
        }
        if open.is_empty() { Ok(()) } else { Err("닫지 않은 괄호".to_owned()) }
    }

    /// `(?x)` 에서 건너뛰는 빈칸과 `#` 뒤.
    fn skip_blank(&mut self) {
        while let Some(c) = self.r.peek() {
            if c == '#' {
                self.r.at += self.r.rest().find('\n').unwrap_or(self.r.rest().len());
            } else if c.is_ascii_whitespace() {
                self.r.next();
            } else {
                return;
            }
        }
    }

    /// 글자 하나.
    fn char(&mut self, c: char, ignore_case: bool) {
        if !ignore_case {
            return literal(&mut self.out, c);
        }
        let lower = go_lower_char(c);
        if !lower.is_alphabetic() {
            return literal(&mut self.out, lower);
        }
        self.out.push('[');
        literal(&mut self.out, lower);
        for (upper, _) in uppercase().iter().filter(|(_, l)| *l == lower) {
            literal(&mut self.out, *upper);
        }
        self.out.push(']');
    }

    /// `(` 다음을 읽는다. 닫는 괄호가 따로 있으면 참.
    fn group(&mut self, modes: &mut Modes) -> Result<bool, String> {
        if !self.r.eat("?") {
            self.names.push(None);
            self.out.push('(');
            return Ok(true);
        }
        if let Some(head) = [":", "=", "!", ">", "<=", "<!"].into_iter().find(|p| self.r.eat(p)) {
            self.out.push_str("(?");
            self.out.push_str(head);
            return Ok(true);
        }
        if self.r.eat("#") {
            self.r.until(')')?;
            return Ok(false);
        }
        if let Some(close) = [("<", '>'), ("'", '\'')].into_iter().find_map(|(p, c)| self.r.eat(p).then_some(c)) {
            let name = self.r.until(close)?;
            self.out.push_str(&format!("(?<{name}>"));
            self.names.push(Some(name.to_owned()));
            return Ok(true);
        }
        let mut on = true;
        loop {
            match self.r.next() {
                Some('-') => on = false,
                Some('+') => on = true,
                Some('i') => modes.ignore_case = on,
                Some('m') => modes.multiline = on,
                Some('s') => modes.dot_all = on,
                Some('x') => modes.extended = on,
                Some(')') => {
                    self.out.push_str(modes.inline());
                    return Ok(false);
                }
                Some(':') => {
                    self.out.push_str("(?:");
                    self.out.push_str(modes.inline());
                    return Ok(true);
                }
                c => return Err(format!("모르는 묶음 (?{}", c.map(String::from).unwrap_or_default())),
            }
        }
    }

    /// 앞뒤 보기에 붙은 되풀이. 길이가 없으니 한 번 보거나 안 봐도 되거나 둘 중 하나다.
    fn repeated_look(&mut self, start: usize) {
        let optional = match self.r.peek() {
            Some('?' | '*') => true,
            Some('+') => false,
            Some('{') if self.r.at_braces() => self.r.rest()[1..].starts_with(['0']),
            _ => return,
        };
        if self.r.next() == Some('{') {
            self.r.at += self.r.rest().find('}').map_or(0, |n| n + 1);
        }
        self.r.eat("?");
        if optional {
            self.out.insert_str(start, "(?:");
            self.out.push_str("|)");
        }
    }

    fn word(&self) -> &'static str {
        if self.exact { WORD } else { "\\w" }
    }

    fn escape_outside(&mut self, modes: Modes) -> Result<(), String> {
        let c = self.r.peek().ok_or("백슬래시로 끝난 정규식")?;
        match c {
            'b' | 'B' if self.exact => {
                self.r.next();
                let (after_word, after_other) = if c == 'b' { ('!', '=') } else { ('=', '!') };
                self.out.push_str(&format!("(?:(?<=[{WORD}])(?{after_word}[{WORD}])|(?<![{WORD}])(?{after_other}[{WORD}]))"));
            }
            'w' | 'W' => {
                self.r.next();
                let negate = if c == 'W' { "^" } else { "" };
                self.out.push_str(&format!("[{negate}{}]", self.word()));
            }
            'b' | 'B' | 'A' | 'G' | 'z' | 's' | 'S' | 'd' | 'D' => {
                self.r.next();
                self.out.push('\\');
                self.out.push(c);
            }
            'Z' => {
                self.r.next();
                self.out.push_str("(?=\\n?\\z)");
            }
            'p' | 'P' => {
                self.r.next();
                let set = self.property(c, modes.ignore_case)?;
                self.out.push_str(&set);
            }
            'k' | '1'..='9' => {
                self.r.next();
                self.out.push_str(if modes.ignore_case { "(?i:\\" } else { "(?:\\" });
                self.out.push(c);
                if c == 'k' {
                    let name = self.r.until('>')?;
                    self.out.push_str(name);
                    self.out.push('>');
                } else {
                    while let Some(d) = self.r.peek().filter(char::is_ascii_digit) {
                        self.r.next();
                        self.out.push(d);
                    }
                }
                self.out.push(')');
            }
            _ => {
                let c = char_escape(&mut self.r)?;
                self.char(c, modes.ignore_case);
            }
        }
        Ok(())
    }

    /// `\p` 다음.
    fn property(&mut self, p: char, ignore_case: bool) -> Result<String, String> {
        let name = if self.r.eat("{") { self.r.until('}')?.to_owned() } else { self.r.next().ok_or("모자란 \\p")?.into() };
        if ignore_case && matches!(name.as_str(), "Ll" | "Lu" | "Lt") {
            return Ok(if p == 'p' { "[\\p{Ll}\\p{Lu}\\p{Lt}]" } else { "[^\\p{Ll}\\p{Lu}\\p{Lt}]" }.to_owned());
        }
        Ok(format!("\\{p}{{{name}}}"))
    }

    /// `[` 다음부터 짝이 되는 `]` 까지.
    fn class(&mut self, ignore_case: bool) -> Result<String, String> {
        let negate = self.r.eat("^");
        let mut ranges: Vec<(char, char)> = Vec::new();
        let mut kinds = String::new();
        // 아닌 부류가 나온 뒤. 그 뒤의 부류는 보지 않는다
        let mut closed = false;
        // `[\w\W]` 처럼 서로 반대인 것이 있으면 모든 글자다
        let mut seen: Vec<String> = Vec::new();
        let mut all = false;
        let mut minus = None;
        let mut from: Option<char> = None;
        let mut first = true;
        loop {
            let mut c = self.r.next().ok_or("닫지 않은 글자 부류")?;
            let mut escaped = false;
            if c == ']' && !first {
                break;
            }
            let starts = first;
            first = false;
            if c == '\\' {
                let k = self.r.peek().ok_or("백슬래시로 끝난 정규식")?;
                if let 'd' | 'D' | 's' | 'S' | 'w' | 'W' | 'p' | 'P' = k {
                    if from.is_some() {
                        return Err("범위 안의 부류".to_owned());
                    }
                    self.r.next();
                    let set = match k {
                        'w' => self.word().to_owned(),
                        'W' => format!("[^{}]", self.word()),
                        'p' | 'P' => self.property(k, ignore_case)?,
                        k => format!("\\{k}"),
                    };
                    let id = if matches!(k, 'p' | 'P') { set[1..].to_owned() } else { k.to_string() };
                    all |= seen.iter().any(|s| *s != id && s.eq_ignore_ascii_case(&id));
                    seen.push(id);
                    if !closed {
                        kinds.push_str(&set);
                    }
                    closed |= k.is_ascii_uppercase();
                    continue;
                }
                if self.r.eat("-") {
                    ranges.push(('-', '-'));
                    continue;
                }
                c = char_escape(&mut self.r)?;
                escaped = true;
            }
            if let Some(lo) = from.take() {
                if c == '[' && !escaped && !starts {
                    ranges.push((lo, lo));
                    minus = Some(self.class(ignore_case)?);
                } else if lo > c {
                    return Err("거꾸로 된 범위".to_owned());
                } else {
                    ranges.push((lo, c));
                }
            } else if self.r.rest().starts_with('-') && !self.r.rest().starts_with("-]") {
                self.r.next();
                from = Some(c);
            } else if c == '-' && !escaped && !starts && self.r.eat("[") {
                minus = Some(self.class(ignore_case)?);
            } else {
                ranges.push((c, c));
            }
        }
        if all {
            return Ok(if negate { "[^\\x{0}-\\x{10ffff}]" } else { "[\\x{0}-\\x{10ffff}]" }.to_owned());
        }
        if ignore_case {
            ranges = fold(&ranges)?;
        }
        let mut out = String::from(if negate { "[^" } else { "[" });
        for (lo, hi) in ranges {
            literal(&mut out, lo);
            if lo != hi {
                out.push('-');
                literal(&mut out, hi);
            }
        }
        out.push_str(&kinds);
        out.push(']');
        Ok(match minus {
            Some(minus) => format!("[{out}--{minus}]"),
            None => out,
        })
    }
}

/// 소문자로 바꿨을 때 `ranges` 를 소문자로 바꾼 것에 드는 글자들(regexp2 `addLowercase`). regexp2 는 범위에 소문자를 더할 때
/// 유니코드와 조금 다른 표를 쓴다. 표와 유니코드가 같은 라틴·키릴 대문자만 받고, 그 밖의 대문자가 든 범위는 오류다.
fn fold(ranges: &[(char, char)]) -> Result<Vec<(char, char)>, String> {
    let mut set: Vec<(char, char)> = Vec::new();
    for &(lo, hi) in ranges {
        if lo == hi {
            let lower = go_lower_char(lo);
            set.push((lower, lower));
            continue;
        }
        set.push((lo, hi));
        for &(upper, lower) in uppercase().iter().filter(|(u, _)| lo <= *u && *u <= hi) {
            if !matches!(upper, 'A'..='Z' | 'Ё'..='Я') {
                return Err(format!("대소문자를 가리지 않는 범위 {lo:?}-{hi:?}"));
            }
            set.push((lower, lower));
        }
    }
    // 대문자는 소문자로 바뀌어 견주므로, 소문자가 들 때만 든다
    let mut out = Vec::new();
    for &(lo, hi) in &set {
        let mut from = Some(lo);
        for &(upper, _) in uppercase().iter().filter(|(u, _)| lo <= *u && *u <= hi) {
            if let Some(f) = from
                && f < upper
            {
                out.push((f, before(upper)));
            }
            from = (upper < hi).then(|| after(upper));
        }
        if let Some(f) = from {
            out.push((f, hi));
        }
    }
    out.extend(uppercase().iter().filter(|(_, l)| set.iter().any(|(lo, hi)| lo <= l && l <= hi)).map(|&(u, _)| (u, u)));
    Ok(out)
}

fn before(c: char) -> char {
    (char::MIN..c).next_back().unwrap_or(c)
}

fn after(c: char) -> char {
    (c..=char::MAX).nth(1).unwrap_or(c)
}

/// 글자 하나를 뜻하는 백슬래시(regexp2 `scanCharEscape`).
fn char_escape(r: &mut Reader) -> Result<char, String> {
    let c = r.next().ok_or("백슬래시로 끝난 정규식")?;
    let hex = |h: &str| u32::from_str_radix(h, 16).ok().and_then(char::from_u32).ok_or_else(|| format!("모르는 16진수 {h:?}"));
    let fixed = |r: &mut Reader, n: usize| {
        let h = r.rest().get(..n).ok_or("모자란 16진수")?;
        r.at += n;
        hex(h)
    };
    Ok(match c {
        '0'..='7' => {
            let mut v = c as u32 - '0' as u32;
            for _ in 0..2 {
                let Some(d) = r.peek().and_then(|c| c.to_digit(8)) else { break };
                v = v * 8 + d;
                r.next();
            }
            char::from_u32(v & 0xff).unwrap_or('\0')
        }
        'x' if r.eat("{") => hex(r.until('}')?)?,
        'x' => fixed(r, 2)?,
        'u' => fixed(r, 4)?,
        'a' => '\x07',
        'b' => '\x08',
        'e' => '\x1b',
        'f' => '\x0c',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'v' => '\x0b',
        c if c.is_alphanumeric() || c == '_' => return Err(format!("모르는 \\{c}")),
        c => c,
    })
}
