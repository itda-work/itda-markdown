//! 상태도 읽기 — 줄마다 아래 허용 꼴 하나에 통째로 맞아야 그린다. 원본(mermaid)이 같은 뜻으로 읽는다고 확신할 수 있는 좁은 꼴만 모은
//! 것이다.
//!
//! ```text
//! 이름      [\p{L}_][\p{L}\p{N}_]* — 키워드로 시작하는 이름·as·root·_start·_end 로 끝나는 이름·BMP 밖 글자를 뺀다(id_ok)
//! 머리 줄   stateDiagram · stateDiagram-v2
//! 상태      이름 · 이름 : 설명 · state "설명" as 이름 · 이름 뒤 :::이름(무시)
//! 특수 상태 state 이름 <<choice>> · <<fork>> · <<join>>
//! 전이      끝 --> 끝 [: 라벨] — 끝은 이름(:::이름) 또는 [*]
//! 복합 상태 state 이름 { · state "설명" as 이름 { … } 한 줄 — 한 단계
//! 방향      direction TB|BT|LR|RL — 뿌리에서만
//! 접근성    accTitle: 값 · accDescr: 값 · accDescr { … } — 뿌리에서만
//! 무시      %%{…}%% · style · classDef · class · ::: · click · hide empty description
//! 라벨      마크다운·HTML·lexer 가 다르게 읽는 글자 없음(label_ok), 안쪽 빈칸은 한 칸씩
//! ```

use std::collections::HashMap;

use super::{Chart, Composite, Kind, MAX_COMPOSITES, MAX_DESCRS, MAX_STATES, MAX_TRANSITIONS, State, Transition};
use crate::re::lazy_re;
use crate::reader::{BLANK, Line, Reader, need_header, source, split_word};
use crate::strict::{BARE_IN_ACC, alnum, underscore_ok};
use crate::{Error, MAX_LABEL, clip, gate, label, quote};

/// class·style 문장의 이름 수 상한(쓰지 않는 줄이라 짧게 묶는다).
const MAX_CLASS_NAMES: usize = 20;

const ID: &str = r"[\p{L}_][\p{L}\p{N}_]*";
/// 쓰지 않는 줄의 이름 — 원본은 ASCII 로 읽는다.
const ASCII_ID: &str = "[a-z0-9_]+";
const STYLE_TEXT: &str = r"[a-z0-9_:#.-]+(?:[ \t]+[a-z0-9_:#.-]+)*";

// 모두 소문자로 바꾼 줄에 맞춘다
lazy_re! {
    // 끝마다 묶음 셋: [*]·이름 전체, 이름, ::: 이름
    TRANSITION = &format!(
        r"^(\[\*\]|({ID})(?::::({ID}))?)[ \t]*-->[ \t]*(\[\*\]|({ID})(?::::({ID}))?)(?:[ \t]*:(.*))?$"
    );
    DECL = &format!(r"^({ID})(?::::({ID}))?(?:[ \t]*:(.*))?$");
    SPECIAL = &format!(r"^state[ \t]+({ID})[ \t]*<<(choice|fork|join)>>$");
    AS_STATE = &format!(r#"^state[ \t]+"([^"]*)"[ \t]+as[ \t]+({ID})([ \t]*\{{)?$"#);
    COMPOSITE = &format!(r"^state[ \t]+({ID})[ \t]*\{{$");
    STYLE = &format!(r"^style[ \t]+({ASCII_ID}(?:,{ASCII_ID})*)[ \t]+({STYLE_TEXT}(?:[ \t]*,[ \t]*{STYLE_TEXT})*)$");
    CLASS_DEF = &format!(r"^classdef[ \t]+({ASCII_ID})[ \t]+({STYLE_TEXT}(?:[ \t]*,[ \t]*{STYLE_TEXT})*)$");
    CLASS = &format!(r"^class[ \t]+({ASCII_ID}(?:,[ \t]*{ASCII_ID})*)[ \t]+({ASCII_ID})$");
    CLICK = &format!(r#"^click[ \t]+({ID})[ \t]+(?:"[^"]*"[ \t]+"[^"]*"|href[ \t]+"[^"]*")$"#);
    // 줄 머리가 마크다운 목록·구분선이 되는 글
    MD_START = r"^(?:[-+=]|\d{1,9}[.)](?:[ \t]|$))";
}

/// 원본 lexer 가 이름보다 먼저 읽는 낱말 — 이 낱말로 시작하는 이름은 받지 않는다(대소문자 무시).
const KEYWORDS: [&str; 12] =
    ["click", "href", "default", "direction", "scale", "acctitle", "accdescr", "class", "style", "state", "note", "hide"];

const CLASS_NOTE: &str = "class·::: 지정은 쓰지 않음 — 색·선은 테마가 정한다";

#[derive(Default)]
struct Parser {
    r: Reader,
    c: Chart,
    header: bool,
    by_id: HashMap<String, usize>,
    composite_by_id: HashMap<String, usize>,
    /// 열린 복합 상태.
    open: Option<usize>,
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

/// 복합 상태를 상태 자리에 쓴 것의 안내.
fn composite_as_state(id: &str) -> String {
    format!(
        "복합 상태 {} 를 전이 끝점·상태 선언으로 쓰지 못 함 — 이 판은 묶음을 끝점으로 그리지 않는다(안의 상태로 잇는다)",
        quote(&clip(id))
    )
}

impl Parser {
    fn read(&mut self, src: &str) -> Result<(), Error> {
        let lines: Vec<&str> = src.split('\n').collect();
        let start = self.r.frontmatter(&lines)?;
        for (i, line) in lines.iter().enumerate().skip(start) {
            self.r.line = i + 1;
            let bare = if self.r.in_acc() { BARE_IN_ACC } else { "" };
            if let Some(t) = self.r.strict_line(line, self.open.is_some(), bare)? {
                self.statement(&t, line)?;
            }
        }
        self.r.acc_end()?;
        if let Some(k) = self.open {
            let c = &self.c.composites[k];
            return Err(Error::new(c.line, format!("복합 상태 {} 의 {{ 가 }} 로 닫히지 않음", quote(&clip(&c.id)))));
        }
        need_header(self.header)?;
        if self.c.states.is_empty() {
            return Err(Error::new(0, "그릴 상태가 없음"));
        }
        Ok(())
    }

    /// 뿌리나 복합 상태 안의 줄 하나.
    fn statement(&mut self, t: &str, line: &str) -> Result<(), Error> {
        if !self.header {
            if t != "stateDiagram" && t != "stateDiagram-v2" {
                let head = quote(&clip(split_word(t).0));
                return self
                    .r
                    .fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 stateDiagram·stateDiagram-v2 가 아님({head})"));
            }
            self.header = true;
            return Ok(());
        }
        if t == "}"
            && let Some(k) = self.open.take()
        {
            let c = &self.c.composites[k];
            if c.members == 0 {
                let msg = format!("빈 복합 상태 {} — 이 판은 그리지 않는다(안에 상태를 하나 이상 둔다)", quote(&clip(&c.id)));
                return Err(Error::new(c.line, msg));
            }
            return Ok(());
        }
        let inside = self.open.is_some();
        if let Some(dir) = self.r.direction(t, true)? {
            if inside {
                return self.r.fail(
                    "복합 상태 안의 direction 은 원본에서 그 묶음 안의 방향만 바꾼다 — 이 판은 그리지 않는다(방향은 뿌리에 한 줄로)",
                );
            }
            self.c.dir = dir;
            return Ok(());
        }
        if t.contains("%%") {
            return self.r.fail("줄 중간의 %% 는 쓰지 못 함 — 주석은 줄 머리에 둔다(원본은 그 자리에서 이름을 자른다)");
        }
        if self.r.acc_stmt(t, line, true, if inside { "복합 상태" } else { "" })? {
            return Ok(());
        }
        let l = Line::new(t);
        if self.ignored(&l, inside)? {
            return Ok(());
        }
        if let Some([id, kind]) = l.get(&SPECIAL) {
            return self.special(id, if kind.eq_ignore_ascii_case("choice") { Kind::Choice } else { Kind::Bar });
        }
        if let Some([descr, id, open]) = l.get(&AS_STATE) {
            return if open.is_empty() { self.declare(id, None, Some(descr)) } else { self.open_composite(id, Some(descr)) };
        }
        if let Some([id]) = l.get(&COMPOSITE) {
            return self.open_composite(id, None);
        }
        if let Some([from, from_id, from_class, to, to_id, to_class, label]) = l.groups(&TRANSITION) {
            return self.transition([from, from_id, from_class], [to, to_id, to_class], label);
        }
        if let Some([id, class, descr]) = l.groups(&DECL) {
            return self.declare(id.unwrap_or_default(), class, descr);
        }
        self.r.fail(unknown(&l))
    }

    /// 쓰지 않는 줄이면 경고하고 참이다.
    fn ignored(&mut self, l: &Line, inside: bool) -> Result<bool, Error> {
        if let Some([ids]) = l.get(&STYLE) {
            self.name_count(ids)?;
            self.r.note("style", "style 줄은 쓰지 않음 — 색·선은 테마가 정한다");
            return Ok(true);
        }
        if let Some([name]) = l.get(&CLASS_DEF) {
            if name.eq_ignore_ascii_case("default") {
                return self.r.fail("classDef default 는 원본 문법 오류다 — 원본 lexer 가 default 를 따로 읽는데 문법이 받지 않는다(다른 클래스 이름으로)");
            }
            self.r.note("classDef", "classDef 줄은 쓰지 않음 — 색·선은 테마가 정한다");
            return Ok(true);
        }
        if let Some([ids]) = l.get(&CLASS) {
            self.name_count(ids)?;
            self.r.note("class", CLASS_NOTE);
            return Ok(true);
        }
        if matches!(split_word(&l.low).0, "style" | "classdef" | "class") {
            return self.r.fail(format!(
                "style·classDef·class 줄을 확신할 수 없음 — `style 이름 fill:#f9f,stroke:#333`·`classDef 이름 fill:#f00`·`class 이름 클래스` 꼴(이름은 영문·숫자·_, 값은 영문·숫자·-·_·:·#·.)만 받는다({})",
                clip(l.t)
            ));
        }
        if let Some([id]) = l.get(&CLICK) {
            if inside {
                return self.r.fail("복합 상태 안의 click 은 원본이 읽지 못 한다");
            }
            self.id_ok(id, "이름")?;
            self.r.note("click", "click 줄은 쓰지 않음 — 문서의 그림은 누를 수 없다");
            return Ok(true);
        }
        if l.low == "hide empty description" {
            if inside {
                return self.r.fail("복합 상태 안의 hide empty description 은 원본이 읽지 못 한다");
            }
            self.r.note("hide", "hide empty description 줄은 쓰지 않음 — 원본 v3 렌더도 쓰지 않는다");
            return Ok(true);
        }
        Ok(false)
    }

    fn name_count(&self, s: &str) -> Result<(), Error> {
        if s.split(',').count() > MAX_CLASS_NAMES {
            return self.r.fail(format!("이름 목록이 {MAX_CLASS_NAMES} 개를 넘음"));
        }
        Ok(())
    }

    fn id_ok(&self, id: &str, what: &str) -> Result<(), Error> {
        let name = quote(&clip(id));
        if let Some(r) = id.chars().find(|&r| r > '\u{FFFF}') {
            return self.r.fail(format!("{what} {name} 에 BMP 밖 글자(U+{:04X})가 있음 — 이 판은 그리지 않는다", r as u32));
        }
        if id.chars().count() > MAX_LABEL {
            return self.r.fail(format!("{what} {name} 가 {MAX_LABEL} 자를 넘음"));
        }
        if !underscore_ok(id, alnum) {
            return self
                .r
                .fail(format!("{what} {name} 의 _ 가 글자 사이가 아님 — 원본은 이름을 마크다운으로 그려 기울임이 될 수 있다"));
        }
        let low = id.to_ascii_lowercase();
        if low == "as" {
            return self.r.fail(format!("{what} {name} 는 쓰지 못 함 — state … as 의 낱말이다"));
        }
        if id == "root" {
            return self
                .r
                .fail(format!("{what} {name} 는 쓰지 못 함 — 원본은 root 를 뿌리 문서의 id 로 써서 상태로 그리지 않는다"));
        }
        if id.ends_with("_start") || id.ends_with("_end") {
            return self.r.fail(format!(
                "{what} {name} 는 _start·_end 로 끝나 원본이 [*] 에 붙이는 id(root_start·묶음_end)와 겹칠 수 있다 — 다른 이름으로"
            ));
        }
        if let Some(w) = KEYWORDS.iter().find(|w| low.starts_with(*w)) {
            return self.r.fail(format!(
                "{what} {name} 는 키워드 {w} 로 시작해 원본 lexer 가 다른 토큰으로 먼저 읽을 수 있다 — 다른 이름 + 설명(이름 : {})으로",
                clip(id)
            ));
        }
        Ok(())
    }

    fn label_ok(&self, s: &str, what: &str) -> Result<(), Error> {
        if s.is_empty() {
            return self.r.fail(format!("{what}이 비어 있음"));
        }
        for r in s.chars() {
            if r < ' ' && r != '\t' || r == '\x7f' {
                return self.r.fail(format!("{what}에 제어 문자가 있음"));
            }
            if "#;\"`%\\<>&*~$[]{}".contains(r) {
                return self.r.fail(format!(
                    "{what}에 {} 를 쓰지 못 함 — 원본은 라벨을 마크다운·HTML 로 그리거나 주석·기호로 읽는다(글자는 엔티티 #35; 꼴로)",
                    quote(&r.to_string())
                ));
            }
        }
        if s.contains("::") || s.starts_with(':') || s.ends_with(':') {
            return self.r.fail(format!(
                "{what}의 : 는 글 사이에 하나씩만 — 원본은 ::·끝 : 를 설명으로 읽지 못 하거나 다른 값으로 읽는다"
            ));
        }
        if !underscore_ok(s, alnum) {
            return self.r.fail(format!("{what}의 _ 가 글자 사이가 아님 — 원본은 마크다운으로 그려 기울임이 될 수 있다"));
        }
        if MD_START.is_match(s) {
            return self.r.fail(format!("{what}이 -·+·= 나 「수.」로 시작함 — 원본은 마크다운 목록·구분선으로 그린다"));
        }
        Ok(())
    }

    fn label(&self, s: &str, what: &str) -> Result<String, Error> {
        let s = s.trim_matches(BLANK);
        self.label_ok(s, what)?;
        self.r.at(label(s, what, false))
    }

    /// 상태를 찾아 없으면 더한다. 복합 상태 안에서 나온 상태는 그 묶음의 구성원이 된다(뿌리에서 먼저 나왔어도).
    fn mention(&mut self, id: &str, kind: Kind) -> Result<usize, Error> {
        if self.composite_by_id.contains_key(id) {
            return self.r.fail(composite_as_state(id));
        }
        let known = self.by_id.get(id).copied();
        if let (Some(k), None) = (known, self.open) {
            return Ok(k);
        }
        if let (Some(k), Some(open)) = (known, self.open) {
            match self.c.states[k].composite {
                Some(old) if old == open => {}
                Some(old) => {
                    let name = |c: usize| quote(&clip(&self.c.composites[c].id));
                    return self.r.fail(format!(
                        "상태 {} 가 두 복합 상태({}·{})에 나옴 — 이 판은 그리지 않는다",
                        quote(&clip(id)),
                        name(old),
                        name(open)
                    ));
                }
                None => {
                    self.c.states[k].composite = Some(open);
                    self.c.composites[open].members += 1;
                }
            }
            return Ok(k);
        }
        let k = self.c.states.len();
        if k >= MAX_STATES {
            return self.r.fail(format!("상태가 {MAX_STATES} 개를 넘음"));
        }
        self.by_id.insert(id.to_owned(), k);
        self.c.states.push(State { id: id.to_owned(), kind, descr: Vec::new(), composite: self.open, line: self.r.line });
        if let Some(open) = self.open {
            self.c.composites[open].members += 1;
        }
        Ok(k)
    }

    /// 상태 이름과 `:::` 이름을 본다.
    fn names_ok(&self, id: &str, class: Option<&str>) -> Result<(), Error> {
        self.id_ok(id, "상태 이름")?;
        class.map_or(Ok(()), |c| self.id_ok(c, "::: 이름"))
    }

    /// 전이의 한 끝. `[*]` 는 왼끝이면 그 범위의 시작, 오른끝이면 끝 상태다.
    fn end(&mut self, [whole, id, class]: [Option<&str>; 3], first: bool) -> Result<usize, Error> {
        if whole == Some("[*]") {
            let scope = self.open.map_or("root", |k| &self.c.composites[k].id);
            return if first {
                self.mention(&format!("{scope}_start"), Kind::Start)
            } else {
                self.mention(&format!("{scope}_end"), Kind::End)
            };
        }
        let id = id.unwrap_or_default();
        self.names_ok(id, class)?;
        let k = self.mention(id, Kind::Normal)?;
        if class.is_some() {
            self.r.note("class", CLASS_NOTE);
        }
        Ok(k)
    }

    fn transition(&mut self, from: [Option<&str>; 3], to: [Option<&str>; 3], label: Option<&str>) -> Result<(), Error> {
        let label = label.map_or(Ok(String::new()), |v| self.label(v, "전이 라벨"))?;
        if self.c.transitions.len() >= MAX_TRANSITIONS {
            return self.r.fail(format!("전이가 {MAX_TRANSITIONS} 개를 넘음"));
        }
        let from = self.end(from, true)?;
        let to = self.end(to, false)?;
        self.c.transitions.push(Transition { from, to, label, line: self.r.line });
        Ok(())
    }

    fn declare(&mut self, id: &str, class: Option<&str>, descr: Option<&str>) -> Result<(), Error> {
        self.names_ok(id, class)?;
        let descr = descr.map(|d| self.label(d, "상태 설명")).transpose()?;
        if descr.is_some() && self.by_id.get(id).is_some_and(|&k| self.c.states[k].kind != Kind::Normal) {
            return self.r.fail(format!(
                "선택·갈래·합류 상태 {} 에 설명을 붙이지 못 함 — 원본은 모양이 보통 상태로 바뀐다",
                quote(&clip(id))
            ));
        }
        let k = self.mention(id, Kind::Normal)?;
        if class.is_some() {
            self.r.note("class", CLASS_NOTE);
        }
        if let Some(d) = descr {
            if self.c.states[k].descr.len() >= MAX_DESCRS {
                return self.r.fail(format!("상태 {} 의 설명이 {MAX_DESCRS} 줄을 넘음", quote(&clip(id))));
            }
            self.c.states[k].descr.push(self.r.text(d));
        }
        Ok(())
    }

    /// `state 이름 <<choice>>` 꼴. 원본은 상태를 처음 만들 때만 모양을 정해, 처음 쓰기 전에 선언해야 한다.
    fn special(&mut self, id: &str, kind: Kind) -> Result<(), Error> {
        self.id_ok(id, "상태 이름")?;
        if self.by_id.contains_key(id) {
            return self.r.fail(format!(
                "특수 상태 {} 는 처음 쓰기 전에 선언한다 — 원본은 먼저 나온 상태의 모양을 바꾸지 않는다",
                quote(&clip(id))
            ));
        }
        self.mention(id, kind)?;
        Ok(())
    }

    fn open_composite(&mut self, id: &str, descr: Option<&str>) -> Result<(), Error> {
        self.id_ok(id, "복합 상태 이름")?;
        let title = match descr {
            Some(d) if d != d.trim_matches(BLANK) => {
                return self.r.fail("복합 상태 설명의 앞뒤에 빈칸을 두지 못 함 — 원본은 이 꼴의 설명을 다듬지 않는다");
            }
            Some(d) => self.label(d, "복합 상태 설명")?,
            None => id.to_owned(),
        };
        if self.open.is_some() {
            return self.r.fail("복합 상태 안의 복합 상태(중첩)는 이 판이 그리지 않는다");
        }
        if self.composite_by_id.contains_key(id) {
            return self.r.fail(format!("복합 상태 {} 를 두 번 열었음 — 이 판은 그리지 않는다", quote(&clip(id))));
        }
        if let Some(&k) = self.by_id.get(id) {
            return Err(Error::new(self.c.states[k].line, composite_as_state(id)));
        }
        let k = self.c.composites.len();
        if k >= MAX_COMPOSITES {
            return self.r.fail(format!("복합 상태가 {MAX_COMPOSITES} 개를 넘음"));
        }
        self.composite_by_id.insert(id.to_owned(), k);
        self.c.composites.push(Composite { id: id.to_owned(), title, line: self.r.line, members: 0 });
        self.open = Some(k);
        Ok(())
    }
}

/// 허용 꼴 어디에도 맞지 않은 줄의 안내.
fn unknown(l: &Line) -> String {
    let t = l.t;
    let head = split_word(&l.low).0;
    let line = clip(t);
    let has = |s: &str| t.contains(s);
    if head == "note" || head == "end" && l.low.starts_with("end note") {
        "메모(note)는 이 판이 그리지 않는다".into()
    } else if head == "state" {
        if has("[[") || has("<<") {
            format!(
                "특수 상태는 `state 이름 <<choice>>`·`<<fork>>`·`<<join>>` 꼴만 그린다([[fork]] 꼴은 이 판이 그리지 않는다)({line})"
            )
        } else if t.ends_with('{') {
            format!("복합 상태는 `state 이름 {{`·`state \"설명\" as 이름 {{` 꼴로 연다 — 이름은 한 낱말({line})")
        } else {
            format!(
                "state 문장은 `state \"설명\" as 이름`·`state 이름 <<choice>>`·`state 이름 {{` 꼴만 그린다 — `state 이름` 한 줄은 원본이 상태를 만들지 않는다({line})"
            )
        }
    } else if head == "scale" {
        "scale 은 이 판이 그리지 않는다".into()
    } else if t == "--" {
        "동시 영역(--)은 이 판이 그리지 않는다".into()
    } else if t == "}" {
        "짝 없는 } — 복합 상태는 `state 이름 {` 로 열고 } 한 줄로 닫는다".into()
    } else if t.contains(['{', '}']) {
        format!("{{ … }} 는 복합 상태(`state 이름 {{` 한 줄 … }} 한 줄)로만 쓴다({line})")
    } else if has(";") {
        format!("; 로 이은 여러 문장·맨 ; 는 쓰지 못 함 — 한 줄에 문장 하나({line})")
    } else if has("#") {
        "맨 # 는 쓰지 못 함 — 원본 lexer 는 # 부터 줄 끝을 주석으로 지운다(주석은 줄 머리 %%, 글자 #은 엔티티 #35;)".into()
    } else if t.starts_with('"') {
        format!("따옴표 상태 이름은 이 판이 그리지 않는다 — `state \"보이는 이름\" as 이름` 으로 쓴다({line})")
    } else if has("-->") {
        format!("전이 꼴이 다름 — `이름 --> 이름`·`이름 --> 이름 : 라벨`(끝은 이름 또는 [*], 한 줄에 전이 하나)({line})")
    } else if has("--") || has("->") {
        format!("전이는 --> 만 그린다({line})")
    } else {
        format!("알 수 없는 문장({line}) — 12장 지원 표의 꼴로 쓴다")
    }
}
