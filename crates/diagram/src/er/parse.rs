//! ER 읽기 — 줄마다 아래 허용 꼴 하나에 통째로 맞아야 그린다. 원본(mermaid)이 같은 뜻으로 읽는다고 확신할 수 있는 좁은 꼴만 모은 것이다.
//!
//! ```text
//! 이름      [\p{L}_][\p{L}\p{N}_-]* — 키워드로 시작하는 이름·-로 끝나는 이름·BMP 밖 글자를 뺀다(id_ok)
//! 머리 줄   erDiagram
//! 엔티티    이름 · 이름[별칭] · 둘 + ` {`(블록 열기) · 이름 {} · 모두 + :::이름[,이름…](무시)
//! 속성      타입[?] 이름[ 키[, 키…]][ "설명"] — 블록 안 한 줄에 하나, 블록 닫기는 } 한 줄
//! 관계      이름 왼기호선오른기호 이름 : 역할 — 왼 |o || }o }|, 선 -- .., 오른 o| || o{ |{
//! 방향      direction TB|BT|LR|RL
//! 접근성    accTitle: 값 · accDescr: 값 · accDescr { … }
//! 무시      %%{…}%% · style · classDef · class · :::
//! ```

use std::collections::HashMap;

use super::{Attribute, Card, Chart, Entity, MAX_ATTRS, MAX_ATTRS_PER_ENTITY, MAX_ENTITIES, MAX_RELATIONS, Relation};
use crate::re::lazy_re;
use crate::reader::{BLANK, Line, Reader, groups, need_header, source, split_word};
use crate::strict::{alnum, underscore_ok};
use crate::{Error, clip, gate, label, quote};

/// `:::`·class 문장의 이름 수 상한(쓰지 않는 줄이라 짧게 묶는다).
const MAX_CLASS_NAMES: usize = 20;

const ID: &str = r"[\p{L}_][\p{L}\p{N}_-]*";
const WORD: &str = r"[A-Za-z_\p{L}][A-Za-z0-9_\p{L}()\[\].,-]*";
const KEY: &str = "(?:PK|FK|UK)";
const STYLE_TEXT: &str = r"[A-Za-z0-9_:#-]+(?:[ \t]+[A-Za-z0-9_:#-]+)*";

// 지시자(style·class)는 소문자로 바꾼 줄에, 나머지는 원래 줄에 맞춘다 — 관계 기호의 o 는 소문자만 받는다
lazy_re! {
    REL = &format!(
        r#"^({ID})(?::::({ID}(?:,{ID})*))?[ \t]+(\|o|\|\||\}}o|\}}\|)(--|\.\.)(o\||\|\||o\{{|\|\{{)[ \t]+({ID})(?::::({ID}(?:,{ID})*))?[ \t]*:[ \t]*(?:"([^"]*)"|({ID}))$"#
    );
    ENT = &format!(r#"^({ID})(?:\[(?:"([^"]*)"|({ID}))\])?(?::::({ID}(?:,{ID})*))?(?:[ \t]*(\{{)(?:[ \t]*(\}}))?)?$"#);
    ATTR = &format!(r#"^({WORD})(\?)?[ \t]+({WORD})(?:[ \t]+({KEY}(?:[ \t]*,[ \t]*{KEY})*))?(?:[ \t]+"([^"]*)")?$"#);
    STYLE = &format!(r"^(style|classdef)[ \t]+({ID}(?:,{ID})*)[ \t]+({STYLE_TEXT}(?:[ \t]*,[ \t]*{STYLE_TEXT})*)$");
    CLASS = &format!(r"^class[ \t]+({ID}(?:,{ID})*)[ \t]+({ID}(?:,{ID})*)$");
    WORD_CARD = r" (?:one|zero|only|many|optionally|to)(?:[ (]|$)| [01]\+ |\bmany\([01]\)";
    // 줄 머리가 마크다운 목록·구분선이 되는 글
    MD_START = r"^(?:[-+=]|\d{1,9}[.)](?:[ \t]|$))";
}

/// 원본 lexer 가 이름보다 먼저 읽는 낱말 — 이 낱말로 시작하는 이름은 받지 않는다(대소문자 무시).
const KEYWORDS: [&str; 11] =
    ["accdescr", "acctitle", "direction", "erdiagram", "style", "class", "subgraph", "end", "one", "many", "to"];

const CLASS_NOTE: &str = "class·::: 지정은 쓰지 않음 — 색·선은 테마가 정한다";

fn card(symbol: &str) -> Card {
    match symbol {
        "|o" | "o|" => Card::ZeroOrOne,
        "||" => Card::ExactlyOne,
        "}o" | "o{" => Card::ZeroOrMore,
        _ => Card::OneOrMore,
    }
}

/// 열린 속성 블록. 속성은 닫을 때 엔티티에 붙인다.
struct Block {
    entity: usize,
    attrs: Vec<Attribute>,
    line: usize,
}

#[derive(Default)]
struct Parser {
    r: Reader,
    c: Chart,
    header: bool,
    by_id: HashMap<String, usize>,
    block: Option<Block>,
    /// 속성 합계.
    attrs: usize,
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
            const BARE: &str = "글 없는 %% 줄 — 원본은 주석으로 지우지 않아 읽지 못 한다(%% 뒤에 글을 둔다)";
            let Some(t) = self.r.strict_line(line, self.block.is_some(), BARE)? else { continue };
            match self.block.take() {
                Some(b) => self.block_line(b, &t)?,
                None => self.statement(&t, line)?,
            }
        }
        self.r.acc_end()?;
        if let Some(b) = &self.block {
            return Err(Error::new(b.line, "속성 블록 { 가 } 로 닫히지 않음"));
        }
        need_header(self.header)?;
        if self.c.entities.is_empty() {
            return Err(Error::new(0, "그릴 엔티티가 없음"));
        }
        Ok(())
    }

    /// 블록 밖의 줄 하나.
    fn statement(&mut self, t: &str, line: &str) -> Result<(), Error> {
        if !self.header {
            if t != "erDiagram" {
                let head = quote(&clip(split_word(t).0));
                return self.r.fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 erDiagram 이 아님({head})"));
            }
            self.header = true;
            return Ok(());
        }
        if self.r.acc_stmt(t, line, true, "")? {
            return Ok(());
        }
        if let Some(dir) = self.r.direction(t, true)? {
            self.c.dir = dir;
            return Ok(());
        }
        let l = Line::new(t);
        if let Some([_, ids]) = l.get(&STYLE) {
            self.id_list(ids)?;
            let kw = if l.low.starts_with("style") { "style" } else { "classDef" };
            self.r.note(kw, format!("{kw} 줄은 쓰지 않음 — 색·선은 테마가 정한다"));
            return Ok(());
        }
        if l.low.starts_with("style") || l.low.starts_with("classdef") {
            return self.r.fail(format!(
                "style·classDef 줄을 확신할 수 없음 — `style 이름 fill:#f9f,stroke:#333` 꼴(이름은 글자·숫자·_·-, 값은 영문·숫자·-·_·:·#)만 받는다({})",
                clip(t)
            ));
        }
        if let Some([ids, classes]) = l.get(&CLASS) {
            self.id_list(ids)?;
            self.id_list(classes)?;
            self.r.note("class", CLASS_NOTE);
            return Ok(());
        }
        if let Some(m) = groups(&REL, t) {
            return self.relation(m);
        }
        if let Some(m) = groups(&ENT, t) {
            return self.entity(m);
        }
        self.r.fail(unknown(&l))
    }

    fn id_ok(&self, id: &str, what: &str) -> Result<(), Error> {
        let name = quote(&clip(id));
        if let Some(r) = id.chars().find(|&r| r > '\u{FFFF}') {
            return self.r.fail(format!("{what} {name} 에 BMP 밖 글자(U+{:04X})가 있음 — 이 판은 그리지 않는다", r as u32));
        }
        if id.ends_with('-') || id.contains("--") {
            return self.r.fail(format!("{what} {name} 가 -로 끝나거나 --를 담음 — 관계 선과 헷갈리는 이름은 받지 않는다"));
        }
        if !underscore_ok(id, alnum) {
            return self
                .r
                .fail(format!("{what} {name} 의 _ 가 글자 사이가 아님 — 원본은 이름을 마크다운으로 그려 기울임이 될 수 있다"));
        }
        let low = id.to_ascii_lowercase();
        if matches!(&*low, "title" | "pk" | "fk" | "uk") {
            return self
                .r
                .fail(format!("{what} {name} 는 쓰지 못 함 — title 은 원본 ER 의 문장이 아니고 PK·FK·UK 는 키 낱말이다"));
        }
        if low.starts_with("u-") {
            return self.r.fail(format!(
                "{what} {name} 는 u- 로 시작해 원본 lexer 가 u 를 MD_PARENT 기호로 먼저 읽는다 — 다른 이름 + 별칭으로"
            ));
        }
        if let Some(w) = KEYWORDS.iter().find(|w| low.starts_with(*w)) {
            return self.r.fail(format!(
                "{what} {name} 는 키워드 {w} 로 시작해 원본 lexer 가 다른 토큰으로 먼저 읽을 수 있다 — 다른 이름 + 별칭(이름[\"{}\"])으로",
                clip(id)
            ));
        }
        Ok(())
    }

    fn id_list(&self, s: &str) -> Result<(), Error> {
        if s.split(',').count() > MAX_CLASS_NAMES {
            return self.r.fail(format!("이름 목록이 {MAX_CLASS_NAMES} 개를 넘음"));
        }
        s.split(',').try_for_each(|id| self.id_ok(id, "이름"))
    }

    /// 따옴표 글(별칭·역할·설명) — 원본이 글자 그대로 그리는 글만 받는다.
    fn label_ok(&self, s: &str, what: &str) -> Result<(), Error> {
        for r in s.chars() {
            if r < ' ' && r != '\t' || r == '\x7f' {
                return self.r.fail(format!("{what}에 제어 문자가 있음"));
            }
            if "#;\"`%\\<>&*~$".contains(r) {
                return self.r.fail(format!(
                    "{what}에 {} 를 쓰지 못 함 — 원본은 라벨을 마크다운·HTML 로 그리거나 주석·기호로 읽는다(글자는 엔티티 #35; 꼴로)",
                    quote(&r.to_string())
                ));
            }
        }
        if !underscore_ok(s, alnum) {
            return self.r.fail(format!("{what}의 _ 가 글자 사이가 아님 — 원본은 마크다운으로 그려 기울임이 될 수 있다"));
        }
        if MD_START.is_match(s.trim_start_matches(BLANK)) {
            return self.r.fail(format!("{what}가 -·+·= 나 「수.」로 시작함 — 원본은 마크다운 목록·구분선으로 그린다"));
        }
        Ok(())
    }

    /// 라벨 글. ER 라벨은 `<br>` 을 줄바꿈으로 받지 않는다.
    fn text(&self, s: &str) -> Result<String, Error> {
        self.r.at(label(s, "라벨", false))
    }

    /// 엔티티를 찾아 없으면 더한다. 별칭은 비어 있을 때만 채운다.
    fn add_entity(&mut self, id: &str, alias: String) -> Result<usize, Error> {
        if let Some(&k) = self.by_id.get(id) {
            let e = &mut self.c.entities[k];
            if e.alias.text.is_empty() && !alias.is_empty() {
                e.alias = self.r.text(alias);
            }
            return Ok(k);
        }
        let k = self.c.entities.len();
        if k >= MAX_ENTITIES {
            return self.r.fail(format!("엔티티가 {MAX_ENTITIES} 개를 넘음"));
        }
        let name = self.text(id)?;
        self.by_id.insert(id.to_owned(), k);
        self.c.entities.push(Entity { id: id.to_owned(), name, alias: self.r.text(alias), attrs: Vec::new(), line: self.r.line });
        Ok(k)
    }

    fn entity(&mut self, [id, quoted, bare, classes, open, close]: [Option<&str>; 6]) -> Result<(), Error> {
        let id = id.unwrap_or_default();
        self.id_ok(id, "엔티티 이름")?;
        let mut alias = String::new();
        if let Some(s) = quoted {
            if s.is_empty() {
                return self.r.fail("빈 별칭 [\"\"] 은 원본이 읽지 못 한다");
            }
            self.label_ok(s, "별칭")?;
            alias = self.text(s)?;
            if alias.is_empty() {
                return self.r.fail("별칭이 비어 있음");
            }
        } else if let Some(s) = bare {
            self.id_ok(s, "별칭")?;
            alias = self.text(s)?;
        }
        if let Some(s) = classes {
            self.id_list(s)?;
        }
        let entity = self.add_entity(id, alias)?;
        if classes.is_some() {
            self.r.note("class", CLASS_NOTE);
        }
        if open.is_some() && close.is_none() {
            self.block = Some(Block { entity, attrs: Vec::new(), line: self.r.line });
        }
        Ok(())
    }

    fn relation(&mut self, m: [Option<&str>; 9]) -> Result<(), Error> {
        let classes = [m[1], m[6]];
        let [a, _, left, line, right, b, _, quoted, bare] = m.map(Option::unwrap_or_default);
        self.id_ok(a, "엔티티 이름")?;
        self.id_ok(b, "엔티티 이름")?;
        for list in classes.into_iter().flatten() {
            self.id_list(list)?;
        }
        let role = if bare.is_empty() {
            self.label_ok(quoted, "역할")?; // 빈 "" 는 라벨 없는 선이다
            quoted
        } else {
            self.id_ok(bare, "역할")?;
            bare
        };
        let role = self.text(role)?;
        if self.c.relations.len() >= MAX_RELATIONS {
            return self.r.fail(format!("관계가 {MAX_RELATIONS} 개를 넘음"));
        }
        let a = self.add_entity(a, String::new())?;
        let b = self.add_entity(b, String::new())?;
        if classes != [None, None] {
            self.r.note("class", CLASS_NOTE);
        }
        let (left, right) = (card(left), card(right));
        self.c.relations.push(Relation { a, b, left, right, identifying: line == "--", role, line: self.r.line });
        Ok(())
    }

    /// 속성 블록 안의 줄 하나 — 속성이거나 닫는 `}` 다.
    fn block_line(&mut self, mut b: Block, t: &str) -> Result<(), Error> {
        if t == "}" {
            let e = &mut self.c.entities[b.entity];
            if e.attrs.len() + b.attrs.len() > MAX_ATTRS_PER_ENTITY {
                let msg = format!("엔티티 {} 의 속성이 {MAX_ATTRS_PER_ENTITY} 개를 넘음", quote(&clip(&e.id)));
                return Err(Error::new(b.line, msg));
            }
            e.attrs.append(&mut b.attrs);
            return Ok(());
        }
        let Some(m) = groups::<5>(&ATTR, t) else {
            let t2 = clip(t);
            return self.r.fail(if t.contains(['~', '`', '*']) {
                format!("속성의 ~·`·* (제네릭 ~T~·백틱 이름·별표)는 이 판이 그리지 않는다({t2})")
            } else if t.ends_with('}') {
                format!("블록 닫기 }} 는 한 줄에 따로 둔다({t2})")
            } else {
                format!("속성은 `타입 이름 [PK, FK] [\"설명\"]` 꼴로 한 줄에 하나(키는 대문자 PK·FK·UK)({t2})")
            });
        };
        let [ty, optional, name, keys, comment] = m.map(Option::unwrap_or_default);
        self.word_ok(ty)?;
        self.word_ok(name)?;
        let ty = self.text(&format!("{ty}{optional}"))?;
        let name = self.text(name)?;
        let mut text = String::new();
        if !comment.is_empty() {
            self.label_ok(comment, "속성 설명")?;
            text = self.text(comment)?;
        }
        if self.attrs >= MAX_ATTRS {
            return self.r.fail(format!("속성 합계가 {MAX_ATTRS} 개를 넘음"));
        }
        self.attrs += 1;
        if b.attrs.len() >= MAX_ATTRS_PER_ENTITY {
            return self.r.fail(format!("엔티티의 속성이 {MAX_ATTRS_PER_ENTITY} 개를 넘음"));
        }
        b.attrs.push(Attribute { ty, name, keys: keys.replace(BLANK, ""), comment: text, line: self.r.line });
        self.block = Some(b);
        Ok(())
    }

    /// 속성 타입·이름이 원본의 한 낱말이고 키 낱말로 먼저 읽히지 않는지.
    fn word_ok(&self, w: &str) -> Result<(), Error> {
        let name = quote(&clip(w));
        if let Some(r) = w.chars().find(|&r| r > '\x7f' && !('\u{C0}'..='\u{FFFF}').contains(&r)) {
            return self
                .r
                .fail(format!("속성 {name} 에 받지 않는 글자(U+{:04X})가 있음 — ASCII 밖은 U+00C0–U+FFFF 의 글자만", r as u32));
        }
        let low = w.to_ascii_lowercase();
        for k in ["pk", "fk", "uk"] {
            let end = |rest: &str| !rest.bytes().next().is_some_and(|c| c == b'_' || c.is_ascii_alphanumeric());
            if low.strip_prefix(k).is_some_and(end) {
                return self.r.fail(format!(
                    "속성 {name} 는 키 낱말 {} 로 시작해 원본 lexer 가 키로 먼저 읽는다 — 다른 이름으로",
                    k.to_ascii_uppercase()
                ));
            }
        }
        if !underscore_ok(w, alnum) {
            return self.r.fail(format!("속성 {name} 의 _ 가 글자 사이가 아님 — 원본은 마크다운으로 그려 기울임이 될 수 있다"));
        }
        if w.contains("](") {
            return self.r.fail(format!("속성 {name} 의 ](…) 는 원본이 마크다운 링크로 그린다"));
        }
        Ok(())
    }
}

/// 허용 꼴 어디에도 맞지 않은 줄의 안내.
fn unknown(l: &Line) -> String {
    let (t, low) = (l.t, &*l.low);
    let head = split_word(low).0;
    let line = clip(t);
    let has = |s: &str| t.contains(s);
    if head == "title" || head.starts_with("title:") {
        "title 문장은 원본 ER 문법에 없다(원본은 엔티티 이름으로 읽는다) — 그림 제목은 맨 앞 --- 의 title(캡션)로 쓴다".into()
    } else if head == "subgraph" || head == "end" {
        "subgraph 묶음은 이 판이 그리지 않는다".into()
    } else if head == "}" {
        "짝 없는 } — 속성 블록은 `이름 {` 로 열고 } 한 줄로 닫는다".into()
    } else if t.starts_with('"') {
        format!("따옴표 엔티티 이름은 이 판이 그리지 않는다 — 이름[\"보이는 이름\"] 꼴의 별칭으로 쓴다({line})")
    } else if WORD_CARD.is_match(&format!(" {low} ")) {
        format!(
            "낱말 기수·관계(one or more·zero or many·to·1+ …)는 이 판이 그리지 않는다 — 기호(|o || }}o }}| o| o{{ |{{)로 쓴다({line})"
        )
    } else if has(".-") || has("-.") {
        format!("관계 선은 -- (식별)·.. (비식별)만 그린다 — .- · -. 는 이 판이 그리지 않는다({line})")
    } else if has("{") && !t.ends_with('{') && !has("--") && !has("..") {
        format!("한 줄 블록(`이름 {{ 타입 이름 }}`)은 이 판이 그리지 않는다 — 속성은 블록 안에 한 줄에 하나({line})")
    } else if t.contains(['#', ';', '%']) {
        "맨 #·;·% 는 쓰지 못 함 — 원본 lexer 가 기호 토큰으로 읽어 문법 오류다(주석은 줄 머리 %%, 엔티티 표기는 #35; 꼴)".into()
    } else if has("--") || has("..") {
        if has(":") {
            format!(
                "관계 꼴이 다름 — `이름 왼기호선오른기호 이름 : 역할`(기호와 선은 붙이고 이름과는 빈칸, 왼기호 |o || }}o }}|, 오른기호 o| || o{{ |{{)({line})"
            )
        } else {
            "관계에 콜론(:)과 역할이 없음 — `A ||--o{ B : 역할` 처럼 쓴다(원본 문법도 역할을 요구한다)".into()
        }
    } else {
        format!("알 수 없는 문장({line}) — 11장 지원 표의 꼴로 쓴다")
    }
}
