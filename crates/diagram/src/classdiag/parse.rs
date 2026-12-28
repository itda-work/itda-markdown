//! 클래스도 읽기 — 줄마다 아래 허용 꼴 하나에 통째로 맞아야 그린다. 원본(mermaid)이 같은 뜻으로 읽는다고 확신할 수 있는 좁은 꼴만 모은
//! 것이다. 원본 lexer 가 대소문자를 가리므로 지시자도 원문 그대로 맞춘다.
//!
//! ```text
//! 이름      ASCII [A-Za-z0-9_] 와 names 의 글자 — 키워드로 먼저 읽히는 이름을 뺀다(name_ok). 뒤에 제네릭 한 겹 ~인자~
//! 머리 줄   classDiagram · classDiagram-v2
//! 클래스    class 이름 · class 이름 { … } · class 이름 {} · class 이름 { 멤버 } · class 이름 <<주석>> · class 이름:::css(무시)
//! 주석      <<주석>> 이름(이미 있는 클래스) · 몸 안 <<주석>>
//! 멤버      이름 : 멤버 · 몸 안의 줄 하나(member)
//! 관계      이름 ["수"] [모양]--|..[모양] ["수"] 이름 [: 라벨] — 모양 <| |> * o < >
//! 방향      direction TB|BT|LR|RL — 뿌리에서만
//! 접근성    accTitle: 값 · accDescr: 값 · accDescr { … }
//! 무시      %%{…}%% · classDef · cssClass · style · ::: · click · link · callback
//! ```

use std::collections::HashMap;
use std::ops::Range;

use regex::Captures;

use super::member::{ENTITY, NUMBERED};
use super::names::UNICODE_TEXT;
use super::{Chart, Class, End, MAX_CARD, MAX_CLASSES, MAX_MEMBERS, MAX_RELATIONS, Member, Relation, generic, member};
use crate::re::lazy_re;
use crate::reader::{BLANK, Reader, need_header, source, split_word};
use crate::strict::{BARE_IN_ACC, alnum, has_direction, underscore_ok};
use crate::{Error, MAX_LABEL, clip, gate, label, quote, unicode};

/// classDef·cssClass 의 이름 수 상한(쓰지 않는 줄이라 짧게 묶는다).
const MAX_NAMES: usize = 20;

const NAME: &str = r"[A-Za-z0-9_\p{L}]+";
/// 제네릭이 붙을 수 있는 이름.
const GNAME: &str = r"[A-Za-z0-9_\p{L}]+(?:~[^~]*~)?";
const END: &str = r"<\||\|>|\*|o|<|>";
const WORD: &str = "[A-Za-z0-9_]+";
const STYLE: &str = "[A-Za-z]+:[A-Za-z0-9#%.]+(?:,[A-Za-z]+:[A-Za-z0-9#%.]+)*";

// 이름 꼴은 넓게 잡은 뒤 name_ok 가 다시 본다
lazy_re! {
    CLASS_DEF = &format!(r"^classDef[ \t]+({WORD}(?:,{WORD})*)[ \t]+{STYLE}$");
    STYLE_LINE = &format!(r"^style[ \t]+({WORD})[ \t]+{STYLE}$");
    CSS_CLASS = &format!(r#"^cssClass[ \t]+"({NAME}(?:,{NAME})*)"[ \t]*({WORD})$"#);
    CLICK_HREF = &format!(r#"^click[ \t]+({NAME})[ \t]+href[ \t]+"[^"]+"$"#);
    CLICK_CALL = &format!(r"^click[ \t]+({NAME})[ \t]+call[ \t]+[A-Za-z_][A-Za-z0-9_]*\(\)$");
    LINK = &format!(r#"^(?:link|callback)[ \t]+({NAME})[ \t]+"[^"]+"$"#);
    CLASS = &format!(
        r"^class[ \t]+({GNAME})(?:[ \t]*(\{{)(?:[ \t]*(\}}))?|[ \t]*<<({WORD})>>|[ \t]*:::[ \t]*({WORD}))?$"
    );
    CLASS_LINE = &format!(r"^class[ \t]+({GNAME})[ \t]*\{{(.*)\}}$");
    ANNOTATION = &format!(r"^<<({WORD})>>[ \t]*({GNAME})$");
    // 왼 이름, 왼 수량, 왼 모양, 선, 오른 모양, 오른 수량, 오른 이름, 라벨
    REL = &format!(
        r#"^({GNAME})[ \t]*(?:"([^"]*)"[ \t]*)?({END})?(--|\.\.)({END})?[ \t]*(?:"([^"]*)"[ \t]*)?({GNAME})(?:[ \t]*:(.*))?$"#
    );
    MEMBER = &format!(r"^({GNAME})[ \t]*:(.*)$");
    ONE_WORD = &format!("^{WORD}$");
    // 글이 있어야 하는 자리가 빈 따옴표뿐인 줄
    EMPTY_ARG = r#"^(?:(?:link|callback)[ \t]+[^ \t"]+|click[ \t]+[^ \t"]+[ \t]+href)[ \t]+""$"#;
}

/// 원본 lexer 가 이름보다 먼저 읽는 낱말(대소문자 구분).
const KEYWORDS: [&str; 19] = [
    "accTitle",
    "accDescr",
    "classDiagram",
    "call",
    "style",
    "classDef",
    "namespace",
    "class",
    "cssClass",
    "callback",
    "link",
    "click",
    "note",
    "href",
    "_self",
    "_blank",
    "_parent",
    "_top",
    "o",
];

const CSS_NOTE: &str = "cssClass·::: 지정은 쓰지 않음 — 색·선은 테마가 정한다";

fn word_byte(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphanumeric()
}

/// 글이 키워드로 시작하고 거기서 ASCII 낱말이 끝나는지.
pub(super) fn starts_keyword(b: &[u8], kw: &str) -> bool {
    b.strip_prefix(kw.as_bytes()).is_some_and(|rest| !rest.first().is_some_and(|&c| word_byte(c)))
}

/// 원본 lexer 가 이름 토큰으로 읽는 글자.
pub(super) fn name_char(c: char) -> bool {
    if c.is_ascii() {
        return word_byte(c as u8);
    }
    let r = c as u32;
    let i = UNICODE_TEXT.partition_point(|&(_, end)| end < r);
    unicode::is_letter(c) && i < UNICODE_TEXT.len() && UNICODE_TEXT[i].0 <= r
}

/// `_` 의 이웃이 될 수 있는 글자(엔티티 자리표도 글자로 센다).
pub(super) fn word(c: char) -> bool {
    c == ENTITY || alnum(c)
}

fn end_of(shape: &str) -> End {
    match shape {
        "<|" | "|>" => End::Extension,
        "*" => End::Composition,
        "o" => End::Aggregation,
        "<" | ">" => End::Dependency,
        _ => End::None,
    }
}

/// 묶음 `k` 의 자리. 맞은 묶음에만 쓴다.
fn range(m: &Captures, k: usize) -> Range<usize> {
    m.get(k).map_or(0..0, |g| g.range())
}

fn group<'a>(m: &Captures<'a>, k: usize) -> Option<&'a str> {
    m.get(k).map(|g| g.as_str())
}

#[derive(Default)]
struct Parser {
    r: Reader,
    c: Chart,
    header: bool,
    by_name: HashMap<String, usize>,
    /// 열린 클래스 몸과 그 줄.
    body: Option<(usize, usize)>,
}

pub(super) fn parse(src: &[u8]) -> Result<(Chart, Reader), Error> {
    let mut p = Parser::default();
    p.read(&source(src)?)?;
    // 출력 관문 — 본문 오류가 먼저다
    gate(|f| {
        p.r.head.each_text(f)?;
        p.c.each_text(f)
    })?;
    Ok((p.c, p.r))
}

impl Parser {
    fn read(&mut self, src: &str) -> Result<(), Error> {
        let lines: Vec<&str> = src.split('\n').collect();
        let start = self.r.frontmatter(&lines)?;
        for (i, line) in lines.iter().enumerate().skip(start) {
            self.r.line = i + 1;
            let bare = if self.r.in_acc() {
                BARE_IN_ACC
            } else if self.body.is_some() {
                "클래스 몸 안의 글 없는 %% 줄 — 원본은 멤버로 읽는다(이 판은 그리지 않는다)"
            } else {
                ""
            };
            if let Some(t) = self.r.strict_line(line, self.body.is_some(), bare)? {
                self.statement(&t, line)?;
            }
        }
        self.r.acc_end()?;
        if let Some((k, line)) = self.body {
            let name = quote(&clip(&self.c.classes[k].name));
            return Err(Error::new(line, format!("클래스 {name} 의 {{ 가 }} 로 닫히지 않음")));
        }
        need_header(self.header)?;
        if self.c.classes.is_empty() {
            return Err(Error::new(0, "그릴 클래스가 없음"));
        }
        Ok(())
    }

    fn statement(&mut self, t: &str, line: &str) -> Result<(), Error> {
        if !self.header {
            if t != "classDiagram" && t != "classDiagram-v2" {
                let head = quote(&clip(split_word(t).0));
                return self
                    .r
                    .fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 classDiagram·classDiagram-v2 가 아님({head})"));
            }
            self.header = true;
            return Ok(());
        }
        if let Some((k, _)) = self.body {
            if t == "}" {
                self.body = None;
                return Ok(());
            }
            if has_direction(t) {
                return self
                    .r
                    .fail("클래스 몸 안에 direction 낱말이 든 줄은 쓰지 못 함 — 원본은 멤버로 읽는다(방향은 뿌리에 한 줄로)");
            }
            return self.body_line(t, k);
        }
        if let Some(dir) = self.r.direction(t, false)? {
            self.c.dir = dir;
            return Ok(());
        }
        if t.contains("%%") {
            return self.r.fail(
                "줄 중간의 %% 는 쓰지 못 함 — 주석은 줄 머리에 둔다(원본은 그 자리부터 줄바꿈까지 지워 다음 줄을 이어 읽는다)",
            );
        }
        if self.r.acc_stmt(t, line, false, "")? {
            return Ok(());
        }
        if t.contains(';') {
            return self.r.fail(format!("; 는 쓰지 못 함 — 한 줄에 문장 하나(글자 ;은 엔티티 #59;)({})", clip(t)));
        }
        if self.ignored(t)? {
            return Ok(());
        }
        if t.starts_with("class ") || t.starts_with("class\t") {
            return self.class_stmt(t);
        }
        if let Some(m) = ANNOTATION.captures(t) {
            self.name_ok(t, range(&m, 1), "주석 이름")?;
            let (name, _) = self.class_name(t, range(&m, 2))?;
            // 원본은 클래스를 만들지 않아 없는 클래스면 그리기가 멈춘다
            let Some(&k) = self.by_name.get(name) else {
                return self.r.fail(format!(
                    "주석 {} 을 붙일 클래스 {} 가 아직 없음 — 클래스를 먼저 선언한다",
                    quote(&m[1]),
                    quote(&clip(name))
                ));
            };
            return self.annotate(k, &m[1]);
        }
        if let Some(m) = REL.captures(t) {
            return self.relation(t, &m);
        }
        if let Some(m) = MEMBER.captures(t) {
            let (name, arg) = self.class_name(t, range(&m, 1))?;
            if m[2].contains(':') {
                return self.r.fail("멤버 줄 `이름 : 멤버` 의 멤버에는 : 를 쓰지 못 함 — 원본은 : 에서 끊어 읽는다(:: · ::: 포함, 반환형은 `foo() int`)");
            }
            let k = self.add_class(name, arg)?;
            return self.member(k, m[2].trim_matches(BLANK), false);
        }
        self.r.fail(unknown(t))
    }

    /// 쓰지 않는 줄이면 경고하고 참이다.
    fn ignored(&mut self, t: &str) -> Result<bool, Error> {
        let style = STYLE_LINE.captures(t);
        if let Some(m) = CLASS_DEF.captures(t).or(style) {
            let names = range(&m, 1);
            self.word_list(t, names.clone())?;
            self.style_key(t, names.end)?;
            if t.starts_with("style") {
                self.r.note("style", "style 줄은 쓰지 않음 — 색·선은 테마가 정한다");
            } else {
                self.r.note("classDef", "classDef 줄은 쓰지 않음 — 색·선은 테마가 정한다");
            }
            return Ok(true);
        }
        if let Some(m) = CSS_CLASS.captures(t) {
            self.name_count(&m[1])?;
            self.word_list(t, range(&m, 2))?;
            self.r.note("css", CSS_NOTE);
            return Ok(true);
        }
        for re in [&CLICK_HREF, &CLICK_CALL, &LINK] {
            if let Some(m) = re.captures(t) {
                self.name_ok(t, range(&m, 1), "클래스 이름")?;
                self.r.note("click", "click·link·callback 줄은 쓰지 않음 — 문서의 그림은 누를 수 없다");
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn name_count(&self, s: &str) -> Result<(), Error> {
        if s.split(',').count() > MAX_NAMES {
            return self.r.fail(format!("이름 목록이 {MAX_NAMES} 개를 넘음"));
        }
        Ok(())
    }

    /// 줄 `t` 의 `at` 이 원본 lexer 에서 이름 토큰으로만 읽히는지 본다. 이름 뒤 글자가 키워드의 낱말 끝을 정해 줄째 받는다.
    fn name_ok(&self, t: &str, at: Range<usize>, what: &str) -> Result<(), Error> {
        let name = &t[at.clone()];
        if name.is_empty() {
            return self.r.fail(format!("{what}이 비어 있음"));
        }
        let shown = quote(&clip(name));
        if let Some(r) = name.chars().find(|&c| !name_char(c)) {
            return self.r.fail(if r > '\u{FFFF}' {
                format!("{what} {shown} 에 BMP 밖 글자(U+{:04X})가 있음 — 원본 lexer 가 읽지 못 한다", r as u32)
            } else {
                format!("{what} {shown} 에 원본 lexer 가 이름으로 읽지 않는 글자(U+{:04X})가 있음", r as u32)
            });
        }
        if name.chars().count() > MAX_LABEL {
            return self.r.fail(format!("{what} {shown} 가 {MAX_LABEL} 자를 넘음"));
        }
        if !underscore_ok(name, word) {
            return self
                .r
                .fail(format!("{what} {shown} 의 _ 가 글자 사이가 아님 — 원본은 이름을 마크다운으로 그려 기울임이 될 수 있다"));
        }
        let low = name.to_ascii_lowercase();
        if low.starts_with("acctitle") || low.starts_with("accdescr") {
            return self.r.fail(format!("{what} {shown} 는 accTitle·accDescr 로 시작해 쓰지 못 함 — 접근성 문장과 헷갈린다"));
        }
        let b = t.as_bytes();
        for i in at.clone() {
            // 토큰은 이름 머리와 ASCII 밖 글자 바로 뒤에서 시작한다
            if b[i] >= 0x80 || i > at.start && b[i - 1] < 0x80 {
                continue;
            }
            if let Some(k) = KEYWORDS.iter().find(|k| i + k.len() <= at.end && starts_keyword(&b[i..], k)) {
                return self
                    .r
                    .fail(format!("{what} {shown} 는 원본 lexer 가 키워드 {} 로 먼저 읽는다 — 다른 이름으로", quote(k)));
            }
        }
        Ok(())
    }

    /// 이름과 제네릭 인자.
    fn class_name<'a>(&self, t: &'a str, at: Range<usize>) -> Result<(&'a str, &'a str), Error> {
        const WHAT: &str = "클래스 이름";
        let Some(i) = t[at.clone()].find('~') else {
            self.name_ok(t, at.clone(), WHAT)?;
            return Ok((&t[at], ""));
        };
        let open = at.start + i;
        self.name_ok(t, at.start..open, WHAT)?;
        let (name, arg) = (&t[at.start..open], &t[open + 1..at.end - 1]);
        if let Some(msg) = generic::arg_problem(arg) {
            return self.r.fail(format!("클래스 {} 의 제네릭 인자 {} {msg}", quote(&clip(name)), quote(&clip(arg))));
        }
        if name.chars().count() + arg.chars().count() + 2 > MAX_LABEL {
            return self.r.fail(format!("클래스 제목 {}<…> 가 {MAX_LABEL} 자를 넘음", quote(&clip(name))));
        }
        Ok((name, arg))
    }

    /// 쉼표로 이은 ASCII 낱말들.
    fn word_list(&self, t: &str, at: Range<usize>) -> Result<(), Error> {
        self.name_count(&t[at.clone()])?;
        let mut i = at.start;
        for w in t[at].split(',') {
            self.name_ok(t, i..i + w.len(), "이름")?;
            i += w.len() + 1;
        }
        Ok(())
    }

    /// classDef·style 값의 첫 속성. `from` 은 이름 목록의 끝이다.
    fn style_key(&self, t: &str, from: usize) -> Result<(), Error> {
        let rest = t[from..].trim_start_matches(BLANK);
        let start = t.len() - rest.len();
        self.name_ok(t, start..start + rest.find(':').unwrap_or(rest.len()), "style 속성")
    }

    /// 클래스를 찾아 없으면 더한다. 제네릭 인자는 처음 만든 자리의 것만 남는다.
    fn add_class(&mut self, name: &str, generic: &str) -> Result<usize, Error> {
        if let Some(&k) = self.by_name.get(name) {
            return Ok(k);
        }
        let k = self.c.classes.len();
        if k >= MAX_CLASSES {
            return self.r.fail(format!("클래스가 {MAX_CLASSES} 개를 넘음"));
        }
        self.by_name.insert(name.to_owned(), k);
        self.c.classes.push(Class {
            name: name.to_owned(),
            generic: generic.to_owned(),
            annotation: None,
            attrs: Vec::new(),
            methods: Vec::new(),
            line: self.r.line,
        });
        Ok(k)
    }

    fn annotate(&mut self, k: usize, name: &str) -> Result<(), Error> {
        let c = &mut self.c.classes[k];
        if c.annotation.is_some() {
            return self.r.fail(format!(
                "클래스 {} 에 주석을 두 번 붙였음 — 원본은 첫 주석만 그린다(이 판은 하나만 받는다)",
                quote(&clip(&c.name))
            ));
        }
        c.annotation = Some(self.r.text(name.to_owned()));
        Ok(())
    }

    fn class_stmt(&mut self, t: &str) -> Result<(), Error> {
        if let Some(m) = CLASS.captures(t) {
            let (name, arg) = self.class_name(t, range(&m, 1))?;
            let (annotation, css) = (group(&m, 4), group(&m, 5));
            if annotation.is_some() {
                self.name_ok(t, range(&m, 4), "주석 이름")?;
            }
            if css.is_some() {
                self.name_ok(t, range(&m, 5), "css 이름")?;
            }
            let k = self.add_class(name, arg)?;
            if let Some(a) = annotation {
                return self.annotate(k, a);
            }
            if css.is_some() {
                self.r.note("css", CSS_NOTE);
            } else if group(&m, 2).is_some() && group(&m, 3).is_none() {
                self.body = Some((k, self.r.line));
            }
            return Ok(());
        }
        if let Some(m) = CLASS_LINE.captures(t) {
            let (name, arg) = self.class_name(t, range(&m, 1))?;
            if m[2].contains(['{', '}']) {
                return self.r.fail("한 줄 몸 `class 이름 { 멤버 }` 안에 { } 를 쓰지 못 함");
            }
            let k = self.add_class(name, arg)?;
            return self.body_line(m[2].trim_matches(BLANK), k);
        }
        self.r.fail(format!(
            "class 문장은 `class 이름`·`class 이름 {{`·`class 이름 <<주석>>`·`class 이름:::css` 꼴만 그린다 — 이름은 한 낱말 + 제네릭 한 겹 `~T~` 까지(라벨 [\"…\"] 은 그리지 않는다)({})",
            clip(t)
        ))
    }

    /// 클래스 몸의 한 줄 — `<<주석>>` 이거나 멤버다.
    fn body_line(&mut self, t: &str, k: usize) -> Result<(), Error> {
        if t.is_empty() {
            return Ok(());
        }
        if t.contains(['{', '}']) {
            return self.r.fail(format!("클래스 몸 안의 {{ }} 는 쓰지 못 함 — }} 는 한 줄에 혼자 둔다({})", clip(t)));
        }
        if t.contains(';') {
            return self.r.fail(format!("클래스 몸 안의 ; 는 쓰지 못 함(글자 ;은 엔티티 #59;)({})", clip(t)));
        }
        if t.len() >= 4 && t.starts_with("<<") && t.ends_with(">>") {
            let at = 2..t.len() - 2;
            if !ONE_WORD.is_match(&t[at.clone()]) {
                return self.r.fail(format!("주석 이름은 영문·숫자·_ 한 낱말만 받는다({})", clip(t)));
            }
            self.name_ok(t, at.clone(), "주석 이름")?;
            return self.annotate(k, &t[at]);
        }
        self.member(k, t, true)
    }

    fn member(&mut self, k: usize, s: &str, body: bool) -> Result<(), Error> {
        if s.is_empty() {
            return self.r.fail("멤버이 비어 있음");
        }
        let c = &mut self.c.classes[k];
        if c.attrs.len() + c.methods.len() >= MAX_MEMBERS {
            return self.r.fail(format!("클래스 {} 의 멤버가 {MAX_MEMBERS} 개를 넘음", quote(&clip(&c.name))));
        }
        let m = self.r.at(member::read(s, body))?;
        let list = if m.method { &mut c.methods } else { &mut c.attrs };
        list.push(Member { text: m.text, classifier: m.classifier, line: self.r.line });
        Ok(())
    }

    /// 관계 라벨이나 수량 글(`card`)이 원본에서 글자 그대로 그려지는지.
    fn label_ok(&self, s: &str, what: &str, card: bool) -> Result<(), Error> {
        if s.is_empty() {
            return self.r.fail(format!("{what}이 비어 있음"));
        }
        // 수량 글은 마크다운으로 그리지 않아 * 를 받는다
        if let Some(r) = s.chars().find(|&r| "#;\"`%\\<>&~$[]{}:|".contains(r) || r == '*' && !card) {
            return self.r.fail(format!(
                "{what}에 {} 를 쓰지 못 함 — 원본은 라벨을 마크다운·HTML 로 그리거나 다른 토큰으로 읽는다(글자는 엔티티 #35; 꼴로)",
                quote(&r.to_string())
            ));
        }
        if card {
            return Ok(());
        }
        if !underscore_ok(s, word) {
            return self.r.fail(format!("{what}의 _ 가 글자 사이가 아님 — 원본은 마크다운으로 그려 기울임이 될 수 있다"));
        }
        if s.starts_with(['-', '+', '=']) || NUMBERED.is_match(s) {
            return self.r.fail(format!("{what}이 -·+·= 나 「수.」로 시작함 — 원본은 마크다운 목록·구분선으로 그린다"));
        }
        Ok(())
    }

    fn label(&self, s: &str, what: &str, card: bool) -> Result<String, Error> {
        let s = s.trim_matches(BLANK);
        self.label_ok(s, what, card)?;
        self.r.at(label(s, what, false))
    }

    /// 양끝 수량 글(없으면 빈 글).
    fn card(&self, s: Option<&str>, what: &str) -> Result<String, Error> {
        let Some(s) = s else { return Ok(String::new()) };
        let v = self.label(s, what, true)?;
        if v.chars().count() > MAX_CARD {
            return self.r.fail(format!("{what}이 {MAX_CARD} 자를 넘음"));
        }
        if v == "none" {
            return self.r.fail(format!("{what} none 은 원본이 「수량 없음」으로 읽는다 — 다른 글로"));
        }
        Ok(v)
    }

    fn relation(&mut self, t: &str, m: &Captures) -> Result<(), Error> {
        let (a, a_arg) = self.class_name(t, range(m, 1))?;
        let (b, b_arg) = self.class_name(t, range(m, 7))?;
        let ends = [3, 5].map(|k| end_of(group(m, k).unwrap_or_default()));
        if ends[1] == End::Aggregation && t.as_bytes().get(range(m, 5).end).is_some_and(|&c| word_byte(c)) {
            return self.r.fail(format!(
                "관계 모양 o 바로 뒤에 이름을 붙여 쓰지 못 함 — 원본은 o 를 이름 머리로 읽는다(빈칸을 둔다)({})",
                clip(t)
            ));
        }
        let cards = [self.card(group(m, 2), "왼쪽 수량 글")?, self.card(group(m, 6), "오른쪽 수량 글")?];
        let label = match group(m, 8) {
            Some(v) if v.contains(':') => {
                return self.r.fail("관계 라벨에 : 를 쓰지 못 함 — 원본 LABEL(\":\"[^:\\n;]+)은 : 에서 끊는다(::·::: 포함)");
            }
            Some(v) => self.label(v, "관계 라벨", false)?,
            None => String::new(),
        };
        if self.c.relations.len() >= MAX_RELATIONS {
            return self.r.fail(format!("관계가 {MAX_RELATIONS} 개를 넘음"));
        }
        let from = self.add_class(a, a_arg)?;
        let to = self.add_class(b, b_arg)?;
        if from == to && cards.iter().any(|c| !c.is_empty()) {
            return self.r.fail("자기 관계에 양끝 수량 글을 붙이지 못 함 — 이 판은 고리의 끝에 수량 글을 두지 않는다");
        }
        let dotted = &m[4] == "..";
        self.c.relations.push(Relation { from, to, ends, dotted, label, cards, line: self.r.line });
        Ok(())
    }
}

/// 따옴표 구간을 지운 글. 닫히지 않은 따옴표는 그 뒤를 모두 지운다.
fn unquoted(t: &str) -> String {
    t.split('"').step_by(2).collect()
}

/// 안 글이 빈 따옴표 짝이 있는지.
fn has_empty_quote(t: &str) -> bool {
    let parts: Vec<&str> = t.split('"').collect();
    // 홀수 차례가 따옴표 안이다 — 마지막 조각은 닫히지 않은 것이라 뺀다
    parts[..parts.len() - 1].iter().skip(1).step_by(2).any(|p| p.is_empty())
}

/// 허용 꼴 어디에도 맞지 않은 줄의 안내.
fn unknown(t: &str) -> String {
    let head = split_word(t).0;
    let u = unquoted(t);
    let line = clip(t);
    let click = matches!(head, "click" | "link" | "callback");
    if head == "namespace" || t.starts_with("namespace{") {
        "namespace 는 이 판이 그리지 않는다".into()
    } else if head == "note" {
        "메모(note)는 이 판이 그리지 않는다".into()
    } else if u.contains('~') {
        format!(
            "이 자리의 제네릭(~…~)은 이 판이 그리지 않는다 — 클래스 이름 바로 뒤의 한 겹 `이름~T~` 와 멤버 안의 짝이 맞는 ~…~ 만 받는다({line})"
        )
    } else if t.contains("[\"") {
        format!("클래스 라벨([\"…\"])은 이 판이 그리지 않는다({line})")
    } else if u.contains("()") && (u.contains("--") || u.contains("..")) {
        format!("lollipop 관계(())는 이 판이 그리지 않는다({line})")
    } else if u.contains("[*]") {
        "[*] 는 이 판이 그리지 않는다".into()
    } else if u.contains('`') {
        format!("백틱 이름은 이 판이 그리지 않는다({line})")
    } else if t.starts_with('"') {
        format!("따옴표 이름은 이 판이 그리지 않는다({line})")
    } else if matches!(head, "classDef" | "style" | "cssClass") {
        format!(
            "classDef·style·cssClass 줄을 확신할 수 없음 — `classDef 이름 fill:#f96`·`style 이름 fill:#f96,stroke:#333`·`cssClass \"이름,이름\" css` 꼴(값은 영문 속성:영문·숫자·#·%·.)만 받는다({line})"
        )
    } else if EMPTY_ARG.is_match(t) {
        format!(
            "click·link·callback 줄의 빈 따옴표 \"\" 는 쓰지 못 함 — 원본 lexer 가 빈 따옴표에서 글 토큰(STR)을 내지 않아 주소·함수 자리가 비므로 원본도 문법 오류다({line})"
        )
    } else if click && has_empty_quote(t) {
        format!(
            "빈 따옴표 \"\" 가 든 click·link·callback 줄은 이 판이 받지 않는다(지원 꼴 밖) — `click 이름 href \"주소\"`·`click 이름 call 함수()`·`link 이름 \"주소\"`·`callback 이름 \"함수\"` 꼴로 쓴다({line})"
        )
    } else if click {
        format!(
            "click·link·callback 줄은 `click 이름 href \"주소\"`·`click 이름 call 함수()`·`link 이름 \"주소\"`·`callback 이름 \"함수\"` 꼴만 받는다({line})"
        )
    } else if u.contains(":::") {
        format!("::: 지정은 `class 이름:::css` 꼴만 받는다 — 원본 문법에 `이름:::css` 문장·관계 안의 ::: 가 없다({line})")
    } else if t == "}" {
        "짝 없는 } — 클래스 몸은 `class 이름 {` 로 열고 } 한 줄로 닫는다".into()
    } else if u.contains(['{', '}']) {
        format!("{{ … }} 는 클래스 몸(`class 이름 {{` 한 줄 … }} 한 줄, 또는 `class 이름 {{ 멤버 }}`)으로만 쓴다({line})")
    } else if u.contains("--") || u.contains("..") {
        format!(
            "관계 꼴이 다름 — `이름 관계 이름`·`이름 관계 이름 : 라벨`·`이름 \"수\" 관계 \"수\" 이름`(관계는 --·.. 양쪽에 모양 <|·|>·*·o·<·> 하나씩까지)({line})"
        )
    } else if u.contains('.') {
        format!(". 이 든 이름은 이 판이 받지 않는다({line})")
    } else {
        format!("알 수 없는 문장({line}) — 13장 지원 표의 꼴로 쓴다")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes() {
        for (s, out, empty) in [
            ("a", "a", false),
            ("a \"b\" c", "a  c", false),
            ("a \"\"", "a ", true),
            ("\"x\"\"y\"", "", false),
            ("a \"", "a ", false),
            ("\"a\" \"\"b", " b", true),
        ] {
            assert_eq!((&*unquoted(s), has_empty_quote(s)), (out, empty), "{s}");
        }
    }
}
