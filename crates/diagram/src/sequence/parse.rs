//! 순서도 읽기 — 줄마다 아래 허용 꼴 하나에 통째로 맞아야 그린다. 원본(mermaid)이 같은 뜻으로 읽는다고 확신할 수 있는 좁은 꼴만 모은
//! 것이라, 원본이 그리는 구석 꼴(공백·기호 든 이름, `;` 로 이은 문장, 예약어 이름 …)도 오류가 된다.
//!
//! ```text
//! 이름      [\p{L}_][\p{L}\p{N}_]* — 예약어와 「예약어 + ASCII 낱말 글자 아닌 것」으로 시작하는 이름은 뺀다
//! 머리 줄   sequenceDiagram
//! 참여자    (participant|actor) 이름 [as 라벨]
//! 메시지    이름 화살표 [+|-] 이름 : 라벨 — 화살표 -> --> ->> -->> <<->> <<-->> -x --x -) --)
//! 메모      note (left of|right of|over) 이름[, 이름] : 라벨 — `,` 는 over 에만
//! 활성      (activate|deactivate) 이름
//! 묶음      (loop|opt|alt|par|critical|break) [라벨] · (else|and|option) [라벨] · end · rect 색 · box [색] [이름]
//! 번호      autonumber · autonumber N · autonumber N N · autonumber off
//! 제목      title 라벨 · title: 라벨
//! 접근성    accTitle: 값 · accDescr: 값 · accDescr { … }
//! 무시      %%{…}%% · (links|link|properties|details) 이름 : … · rect·box 의 색
//! 라벨      `#`·`;`·`%%` 없음(엔티티 #…; 는 됨), wrap:/nowrap: 시작 없음
//! ```

use std::collections::HashMap;

use regex::Regex;

use super::{Actor, Arrow, Block, Chart, Event, Group, MAX_ACTORS, MAX_BLOCKS, MAX_BOXES, MAX_DEPTH, MAX_EVENTS, Place, Tip};
use crate::re::lazy_re;
use crate::reader::{BLANK, Reader, chop_cr, need_header, source, split_word};
use crate::{Error, Issue, clip, encode_entities, gate, one_line, quote};

const ID: &str = r"[\p{L}_][\p{L}\p{N}_]*";
/// 색 함수의 알파 값.
const ALPHA: &str = r"-?(?:\d+(?:\.\d+)?|\.\d+)%?";

// 지시자의 대소문자는 ASCII 만 접는다 — 식은 소문자로 적고 ASCII 만 소문자로 바꾼 줄에 맞춘다
lazy_re! {
    DECL = &format!(r"^(participant|actor)\s+({ID})(?:\s+as\s+(.+))?$");
    MSG = &format!(r"^({ID})\s*(->>|<<->>|-->>|<<-->>|->|-->|-x|--x|-\)|--\))\s*([+-]?)\s*({ID})\s*:(.*)$");
    NOTE = &format!(r"^note\s+(left of|right of|over)\s+({ID})(?:\s*,\s*({ID}))?\s*:(.*)$");
    ACTIVATE = &format!(r"^(activate|deactivate)\s+({ID})$");
    BLOCK = r"^(loop|opt|alt|par|critical|break)(?:\s+(.*))?$";
    SECTION = r"^(else|and|option)(?:\s+(.*))?$";
    RECT = r"^rect\s+(.+)$";
    BOX = r"^box(?:\s+(.*))?$";
    AUTO = r"^autonumber(?:\s+(off)|\s+(\d{1,6})(?: +(\d{1,6}))?)?$";
    TITLE = r"^title:?\s+(.+)$";
    LINK = &format!(r"^(links|link|properties|details)[ \t]+({ID})\s*:");
    ACC_TITLE = r"^acctitle\s*:\s*(.*)$";
    ACC_DESCR = r"^accdescr\s*:\s*(.*)$";
    ACC_BLOCK = r"^accdescr\s*\{(.*)$";
    BOX_HEAD = r"(?s)^((?:rgba?|hsla?)\s*\(.*\)|\w*)(.*)$";
    // rgb 는 세 값이 모두 정수이거나 모두 퍼센트, hsl 은 정수 + 퍼센트 둘. 알파는 넷 다 붙일 수 있다
    RGB = &format!(r"^rgba?\(\s*(?:-?\d+\s*,\s*-?\d+\s*,\s*-?\d+|-?\d+%\s*,\s*-?\d+%\s*,\s*-?\d+%)(?:\s*,\s*{ALPHA})?\s*\)$");
    HSL = &format!(r"^hsla?\(\s*-?\d+\s*,\s*-?\d+%\s*,\s*-?\d+%(?:\s*,\s*{ALPHA})?\s*\)$");
    WRAP = r"^:?(?:no)?wrap:";
}

/// 허용 꼴에 맞지 않은 줄의 머리 낱말별 안내.
fn hint(head: &str) -> Option<&'static str> {
    Some(match head {
        "participant" => {
            "참여자 선언은 `participant 이름` · `participant 이름 as 별명` 꼴(이름은 글자·숫자·_ — 공백·기호는 as 별명에)"
        }
        "actor" => "참여자 선언은 `actor 이름` · `actor 이름 as 별명` 꼴(이름은 글자·숫자·_ — 공백·기호는 as 별명에)",
        "note" => "메모는 `Note left of 이름: 글` · `Note right of 이름: 글` · `Note over 이름[,이름]: 글` 꼴",
        "activate" => "활성은 `activate 이름` 꼴",
        "deactivate" => "활성은 `deactivate 이름` 꼴",
        "autonumber" => {
            "번호는 `autonumber` · `autonumber 10` · `autonumber 10 5`(6 자리 이하 정수, 수 사이는 빈칸) · `autonumber off` 꼴"
        }
        "title" => "title 뒤에 제목이 없거나 꼴이 다름 — `title 제목` · `title: 제목`(콜론 뒤 빈칸)",
        "end" => "end 뒤에 글이 있음 — 원본도 읽지 못 한다",
        "rect" => "rect 뒤에 색이 없음 — `rect rgb(1,2,3)` 꼴",
        "create" => "create 참여자는 이 판이 그리지 않는다",
        "destroy" => "destroy 참여자는 이 판이 그리지 않는다",
        "par_over" => "par_over 묶음은 이 판이 그리지 않는다",
        "link" => "링크 메뉴는 `link 이름: …` 꼴(이 판은 쓰지 않고 넘어간다)",
        "links" => "링크 메뉴는 `links 이름: …` 꼴(이 판은 쓰지 않고 넘어간다)",
        "properties" => "`properties 이름: …` 꼴(이 판은 쓰지 않고 넘어간다)",
        "details" => "`details 이름: …` 꼴(이 판은 쓰지 않고 넘어간다)",
        _ => return None,
    })
}

/// 원본 lexer 가 참여자 이름보다 먼저 읽는 지시자 중 낱말 끝(ASCII `\b`)을 보는 것 — `end가` 도 지시자로 먼저 읽힌다.
const KEYWORDS: [&str; 24] = [
    "box",
    "participant",
    "actor",
    "create",
    "destroy",
    "loop",
    "rect",
    "opt",
    "alt",
    "else",
    "par",
    "par_over",
    "and",
    "critical",
    "option",
    "break",
    "end",
    "over",
    "note",
    "activate",
    "deactivate",
    "sequencediagram",
    "autonumber",
    "off",
];

/// 그 밖에 참여자 이름으로 받지 않는 낱말.
const RESERVED: [&str; 8] = ["title", "acctitle", "accdescr", "links", "link", "properties", "details", "as"];

/// CSS 의 color 값으로 쓰이는 낱말 — 명색, transparent·currentcolor, 모든 속성 공통 낱말, 시스템 색(폐기 예정인 것까지).
const CSS_COLORS: &str = "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue
blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan
darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon
darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey
dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey
honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan
lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray
lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid
mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream
mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen paleturquoise
palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon
sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan teal thistle
tomato turquoise violet wheat white whitesmoke yellow yellowgreen
transparent currentcolor inherit initial unset revert revert-layer
AccentColor AccentColorText ActiveText ButtonBorder ButtonFace ButtonText Canvas CanvasText Field FieldText GrayText Highlight
HighlightText LinkText Mark MarkText SelectedItem SelectedItemText VisitedText
ActiveBorder ActiveCaption AppWorkspace Background ButtonHighlight ButtonShadow CaptionText InactiveBorder InactiveCaption
InactiveCaptionText InfoBackground InfoText Menu MenuText Scrollbar ThreeDDarkShadow ThreeDFace ThreeDHighlight
ThreeDLightShadow ThreeDShadow Window WindowFrame WindowText";

fn color_word(s: &str) -> bool {
    CSS_COLORS.split_ascii_whitespace().any(|c| c.eq_ignore_ascii_case(s))
}

/// 이 판이 CSS 색으로 확신할 수 있는 꼴인지.
fn is_color(s: &str) -> bool {
    color_word(s) || RGB.is_match(s) || HSL.is_match(s)
}

/// 한 줄 — 앞뒤 공백을 지운 원래 글과, 길이가 같은 ASCII 소문자 글.
struct Line<'a> {
    t: &'a str,
    low: String,
}

impl<'a> Line<'a> {
    /// 소문자 글에 맞추고 값은 원래 글에서 자른다. 없는 갈래는 빈 글이다.
    fn get<const N: usize>(&self, re: &Regex) -> Option<[&'a str; N]> {
        let m = re.captures(&self.low)?;
        Some(std::array::from_fn(|i| m.get(i + 1).map_or("", |g| &self.t[g.range()])))
    }
}

#[derive(Default)]
struct Parser {
    r: Reader,
    c: Chart,
    header: bool,
    by_id: HashMap<String, usize>,
    /// 참여자별 열린 활성 수.
    active: HashMap<usize, usize>,
    /// 메시지·메모 합계.
    events: usize,
    /// 묶음 합계.
    blocks: usize,
    /// 열린 묶음과 그 줄.
    stack: Vec<(Block, usize)>,
    /// 열린 box.
    group: Option<usize>,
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
            self.r.no_odd(line, self.r.in_acc())?;
            if self.r.comment(line)? {
                continue;
            }
            if self.r.in_acc() {
                self.r.acc_body(&encode_entities(chop_cr(line).trim_start()))?; // 블록 글은 줄 끝 빈칸까지 값이다
                continue;
            }
            let t = line.trim();
            if !t.is_empty() {
                let trail = &line.trim_start()[t.len()..];
                self.statement(&encode_entities(t), trail, line)?;
            }
        }
        self.r.acc_end()?;
        if self.group.is_some() {
            return self.r.fail("box 가 end 로 닫히지 않음");
        }
        if let Some((block, line)) = self.stack.first() {
            return Err(Error::new(*line, format!("{} 가 end 로 닫히지 않음", block.name())));
        }
        need_header(self.header)?;
        if self.c.actors.is_empty() {
            return Err(Error::new(0, "그릴 참여자가 없음"));
        }
        for (i, g) in self.c.groups.iter().enumerate() {
            if !self.c.has_members(i) {
                self.r.issues.push(Issue { line: g.line, msg: format!("빈 box {} 는 그리지 않음", quote(&g.name)) });
            }
        }
        Ok(())
    }

    fn push(&mut self, e: Event) {
        self.c.events.push((e, self.r.line));
    }

    /// 줄 하나를 허용 꼴에 맞춰 읽는다. `trail` 은 지운 줄 끝 공백이다.
    fn statement(&mut self, t: &str, trail: &str, line: &str) -> Result<(), Error> {
        let l = Line { t, low: t.to_ascii_lowercase() };
        if !self.header {
            if l.low != "sequencediagram" {
                let head = quote(&clip(split_word(t).0));
                return self.r.fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 sequenceDiagram 이 아님({head})"));
            }
            self.header = true;
            return Ok(());
        }
        const ONLY_ACTORS: &str = "box 안에는 participant·actor 선언만 올 수 있다(원본도 같다)";
        // 접근성 — 값은 줄 끝까지(`;`·`#`·`%%` 포함)
        let title = l.get(&ACC_TITLE);
        if let Some([v]) = title.or_else(|| l.get(&ACC_DESCR)) {
            if self.group.is_some() {
                return self.r.fail(ONLY_ACTORS);
            }
            return if title.is_some() { self.r.acc_title(v) } else { self.r.acc_descr(v) };
        }
        if ACC_BLOCK.is_match(&l.low) {
            if self.group.is_some() {
                return self.r.fail(ONLY_ACTORS);
            }
            // { 뒤의 글은 줄 끝 빈칸까지 값이다 — 원래 줄에서 자른다
            let raw = encode_entities(chop_cr(line));
            return self.r.acc_start(raw.split_once('{').map_or("", |(_, rest)| rest));
        }
        // 라벨에 이 글자들이 있으면 원본은 그 자리에서 주석·다음 문장으로 넘어간다
        if t.contains('#') {
            return self.r.fail(
                "줄의 # 부터는 Mermaid 가 주석으로 버리는 자리다 — 이 판은 그리지 않는다(주석은 %%, 엔티티 표기는 #35; 꼴)",
            );
        }
        if t.contains(';') {
            return self
                .r
                .fail("`;` 로 문장을 잇지 못 함 — 이 판은 한 줄에 문장 하나만 읽는다(원본은 `;` 에서 다음 문장으로 넘어간다)");
        }
        if t.contains("%%") {
            return self.r.fail("줄 중간의 %% 는 쓰지 못 함 — 주석은 줄 머리에 둔다");
        }
        if let Some([kw, id, alias]) = l.get(&DECL) {
            return self.declare(kw, id, alias);
        }
        if self.group.is_some() {
            if l.low == "end" {
                self.group = None;
                return Ok(());
            }
            return self.r.fail(format!("{ONLY_ACTORS}: {}", clip(t)));
        }
        if let Some([place, a, b, text]) = l.get(&NOTE) {
            return self.note(place, a, b, text);
        }
        if let Some([kw, id]) = l.get(&ACTIVATE) {
            return self.activate(id, kw.eq_ignore_ascii_case("activate"));
        }
        if let Some([kw, cond]) = l.get(&BLOCK) {
            let block = match &*kw.to_ascii_lowercase() {
                "loop" => Block::Loop,
                "opt" => Block::Opt,
                "alt" => Block::Alt,
                "par" => Block::Par,
                "critical" => Block::Critical,
                _ => Block::Break,
            };
            return self.open_block(block, cond);
        }
        if let Some([kw, cond]) = l.get(&SECTION) {
            return self.section(&kw.to_ascii_lowercase(), cond);
        }
        if l.low == "end" {
            if self.stack.pop().is_none() {
                return self.r.fail("end 짝이 없음 — loop·alt·opt·par·critical·break·rect·box 를 닫는 end 만 쓴다");
            }
            self.push(Event::End);
            return Ok(());
        }
        if let Some([color]) = l.get(&RECT) {
            if !is_color(color) {
                return self.r.fail(format!(
                    "rect 의 색 {} 를 확신할 수 없음 — 색 이름 또는 rgb/rgba/hsl/hsla(…) 꼴만 쓴다(색은 테마가 정한다)",
                    clip(color)
                ));
            }
            self.open_block(Block::Rect, "")?;
            self.r.note("rectcolor", "rect 의 색은 쓰지 않음 — 색은 테마가 정한다");
            return Ok(());
        }
        if let Some([head]) = l.get(&BOX) {
            return self.open_group(head);
        }
        if let Some([off, start, step]) = l.get(&AUTO) {
            return self.autonumber(off, start, step, trail);
        }
        if let Some([v]) = l.get(&TITLE) {
            let v = self.label(v, "제목")?;
            self.r.head.title = self.r.text(self.r.at(one_line(&v, "제목"))?);
            return Ok(());
        }
        if let Some([kw, id]) = l.get(&LINK) {
            // 원본은 이 문장의 참여자를 먼저 더한다 — 같은 차례로 더한다
            self.id_ok(id)?;
            self.reference(id)?;
            let msg = format!("링크 메뉴({})는 내지 않는다 — 그림에서 링크를 걸지 않는다", kw.to_ascii_lowercase());
            self.r.note("linkmenu", msg);
            return Ok(());
        }
        if let Some([from, arrow, mark, to, text]) = l.get(&MSG) {
            return self.message(from, arrow, mark, to, text);
        }
        self.unknown(t)
    }

    /// 허용 꼴 어디에도 맞지 않은 줄 — 까닭을 짐작할 수 있으면 그 안내를 붙인다.
    fn unknown(&self, t: &str) -> Result<(), Error> {
        let head = split_word(t).0.to_ascii_lowercase();
        let head = if head.starts_with("title:") { "title" } else { &head };
        if t.contains("@{") {
            return self.r.fail("참여자 설정(@{ … })은 이 판이 그리지 않는다 — participant 이름·as 별명만 쓴다");
        }
        if t.contains("()") {
            return self.r.fail("가운데 연결(() 화살표는 이 판이 그리지 않는다");
        }
        if let Some(h) = hint(head) {
            return self.r.fail(format!("{h}({})", clip(t)));
        }
        if t.contains(['/', '\\']) && t.contains('-') {
            return self.r.fail("반쪽 화살표(-|\\ · -|/ · /|- … 16종)는 이 판이 그리지 않는다 — 고전 10종(-> --> ->> -->> <<->> <<-->> -x --x -) --))만 그린다");
        }
        if t.contains("->") || t.contains("-x") || t.contains("-)") {
            return self.r.fail(match t.split_once(':') {
                None => format!("메시지에 콜론(:)이 없음 — `A->>B: 글` 처럼 쓴다({})", clip(t)),
                Some((left, _)) => format!(
                    "메시지의 참여자 이름 {} 를 읽지 못 함 — 이름은 글자·숫자·_ 만(공백·기호는 participant … as 별명에)",
                    clip(left.trim())
                ),
            });
        }
        self.r.fail(format!("알 수 없는 문장({}) — 10장 지원 표의 꼴로 쓴다", clip(t)))
    }

    // ---- 참여자

    /// 원본 lexer 가 참여자 이름으로 읽는 이름인지. 선언에서도 같은 규칙으로 막는다(선언한 이름은 메시지·메모에서 다시 쓰인다).
    fn id_ok(&self, id: &str) -> Result<(), Error> {
        let low = id.to_ascii_lowercase();
        if RESERVED.contains(&&*low) || KEYWORDS.contains(&&*low) {
            return self.r.fail(format!(
                "참여자 이름 {} 는 예약어라 쓰지 못 함 — 원본 lexer 가 지시자로 먼저 읽는다(다른 이름 + as 별명으로)",
                quote(id)
            ));
        }
        let word = |b: u8| b == b'_' || b.is_ascii_alphanumeric();
        let starts = |w: &&&str| low.strip_prefix(**w).is_some_and(|r| r.bytes().next().is_some_and(|b| !word(b)));
        match KEYWORDS.iter().find(starts) {
            Some(w) => self.r.fail(format!(
                "참여자 이름 {} 는 예약어 {w} 로 시작해 원본 lexer 가 지시자로 먼저 읽는다 — 다른 이름 + as 별명으로",
                quote(id)
            )),
            None => Ok(()),
        }
    }

    fn add_actor(&mut self, id: &str, name: String, person: bool, group: Option<usize>) -> Result<usize, Error> {
        let i = self.c.actors.len();
        if i >= MAX_ACTORS {
            return self.r.fail(format!("참여자가 {MAX_ACTORS} 개를 넘음"));
        }
        let line = self.r.line;
        self.by_id.insert(id.to_owned(), i);
        self.c.actors.push(Actor { id: id.to_owned(), name, person, group, line, name_line: line });
        Ok(i)
    }

    /// participant·actor 선언. 별명 없는 다시 적기는 이름·모양을 바꾸지 않고, 별명 있는 다시 적기는 바꾼다.
    fn declare(&mut self, kw: &str, id: &str, alias: &str) -> Result<(), Error> {
        self.id_ok(id)?;
        let person = kw.eq_ignore_ascii_case("actor");
        let mut name = self.r.label(id)?;
        if !alias.is_empty() {
            name = self.label(alias, "참여자 별명")?;
        }
        let Some(&i) = self.by_id.get(id) else {
            return self.add_actor(id, name, person, self.group).map(|_| ());
        };
        let a = &mut self.c.actors[i];
        // box 는 별명 없는 다시 적기에서도 본다(원본의 차례)
        if a.group.is_some() && self.group.is_some() && a.group != self.group {
            return self.r.fail(format!(
                "참여자 {} 는 이미 다른 box 에 있다 — 원본도 같은 참여자를 두 box 에 두지 못 한다",
                quote(&a.name)
            ));
        }
        a.group = a.group.or(self.group);
        if !alias.is_empty() {
            (a.name, a.person, a.name_line) = (name, person, self.r.line);
        }
        Ok(())
    }

    /// 참여자를 찾고, 없으면 그 자리에 만든다(box 에는 들어가지 않는다).
    fn reference(&mut self, id: &str) -> Result<usize, Error> {
        match self.by_id.get(id) {
            Some(&i) => Ok(i),
            None if self.c.actors.len() >= MAX_ACTORS => self.r.fail(format!("참여자가 {MAX_ACTORS} 개를 넘음")),
            None => {
                let name = self.r.label(id)?;
                self.add_actor(id, name, false, None)
            }
        }
    }

    /// `box [색] [이름]`. 색은 쓰지 않는다.
    fn open_group(&mut self, head: &str) -> Result<(), Error> {
        if self.c.groups.len() >= MAX_BOXES {
            return self.r.fail(format!("box 가 {MAX_BOXES} 개를 넘음"));
        }
        let m = BOX_HEAD.captures(head);
        let (color, rest) = m.map_or(("", head), |m| (m.get(1).map_or("", |g| g.as_str()), m.get(2).map_or("", |g| g.as_str())));
        let apart = rest.is_empty() || rest.starts_with(BLANK);
        let word = |s: &str| s.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric());
        let colored = !color.is_empty() && is_color(color) && apart;
        // 색이 아닌 것이 분명할 때만 전체를 이름으로 읽는다. 색일 수도 있으면(rgb(1), red-team) 그리지 않는다
        if !colored && !color.is_empty() && !(word(color) && !color_word(color) && apart) {
            return self.r.fail(format!("box 머리 {} 의 색 경계를 확신할 수 없음 — 색 이름 또는 rgb/rgba/hsl/hsla(…) 꼴 뒤에 빈칸을 두고 이름을 쓴다(색은 테마가 정한다)", clip(head)));
        }
        let name = self.label(if colored { rest.trim() } else { head }, "box 이름")?;
        if colored {
            self.r.note("boxcolor", "box 의 색은 쓰지 않음 — 색은 테마가 정한다");
        }
        self.group = Some(self.c.groups.len());
        self.c.groups.push(Group { name, line: self.r.line });
        Ok(())
    }

    // ---- 묶음·활성·번호

    fn open_block(&mut self, block: Block, cond: &str) -> Result<(), Error> {
        if self.stack.len() >= MAX_DEPTH {
            return self.r.fail(format!("묶음 깊이가 {MAX_DEPTH} 을 넘음"));
        }
        if self.blocks >= MAX_BLOCKS {
            return self.r.fail(format!("묶음이 {MAX_BLOCKS} 개를 넘음"));
        }
        self.blocks += 1;
        let text = self.label(cond, "묶음 조건 글")?;
        self.push(Event::Open { block, text });
        self.stack.push((block, self.r.line));
        Ok(())
    }

    /// else 는 alt, and 는 par, option 은 critical 의 바로 안에만 온다.
    fn section(&mut self, kw: &str, cond: &str) -> Result<(), Error> {
        let want = match kw {
            "else" => Block::Alt,
            "and" => Block::Par,
            _ => Block::Critical,
        };
        match self.stack.last() {
            None => return self.r.fail(format!("{kw} 가 {} 묶음 밖에 있음", want.name())),
            Some((top, _)) if *top != want => {
                return self.r.fail(format!("{kw} 는 {} 안에 쓴다(지금 열려 있는 것은 {})", want.name(), top.name()));
            }
            _ => {}
        }
        let text = self.label(cond, "묶음 조건 글")?;
        self.push(Event::Section(text));
        Ok(())
    }

    fn activate(&mut self, id: &str, on: bool) -> Result<(), Error> {
        self.id_ok(id)?;
        let Some(&i) = self.by_id.get(id) else {
            return self.r.fail(format!("참여자 {} 가 없음 — participant 문장이나 메시지로 먼저 나와야 한다", quote(&clip(id))));
        };
        if on {
            self.start(i)
        } else {
            self.stop(i, id)?
        }
        Ok(())
    }

    fn start(&mut self, actor: usize) {
        *self.active.entry(actor).or_default() += 1;
        self.push(Event::Activate(actor));
    }

    fn stop(&mut self, actor: usize, id: &str) -> Result<(), Error> {
        match self.active.get_mut(&actor) {
            Some(n) if *n > 0 => *n -= 1,
            _ => {
                return self.r.fail(format!("활성되지 않은 참여자 {} 를 비활성함 — 원본도 오류로 돌린다", quote(&clip(id))));
            }
        }
        self.push(Event::Deactivate(actor));
        Ok(())
    }

    fn autonumber(&mut self, off: &str, start: &str, step: &str, trail: &str) -> Result<(), Error> {
        let num = |s: &str, none: f64| s.parse().unwrap_or(none);
        let e = if !off.is_empty() {
            Event::NumberOff
        } else if start.is_empty() {
            Event::Number { start: 0.0, step: 0.0 }
        } else if !trail.is_empty() && !trail.starts_with(' ') {
            return self.r.fail("autonumber 의 수 뒤에는 빈칸이나 줄 끝만 온다(원본 NUM 토큰) — 탭 등을 두지 않는다");
        } else {
            Event::Number { start: num(start, 0.0), step: num(step, 1.0) }
        };
        self.push(e);
        Ok(())
    }

    // ---- 메시지·메모

    fn count_event(&mut self) -> Result<(), Error> {
        if self.events >= MAX_EVENTS {
            return self.r.fail(format!("메시지·메모 합계가 {MAX_EVENTS} 개를 넘음"));
        }
        self.events += 1;
        Ok(())
    }

    fn note(&mut self, place: &str, a: &str, b: &str, text: &str) -> Result<(), Error> {
        let place = match &*place.to_ascii_lowercase() {
            "left of" => Place::Left,
            "right of" => Place::Right,
            _ => Place::Over,
        };
        if place != Place::Over && !b.is_empty() {
            return self.r.fail("left of·right of 메모는 참여자 하나만 둔다(원본도 같다)");
        }
        self.id_ok(a)?;
        if !b.is_empty() {
            self.id_ok(b)?;
        }
        let text = self.label(text, "메모 글")?;
        self.count_event()?;
        let actor = self.reference(a)?;
        let other = if b.is_empty() { None } else { Some(self.reference(b)?) };
        self.push(Event::Note { place, actor, other, text });
        Ok(())
    }

    /// 메시지. 끝의 `+` 는 받는이를 활성하고 `-` 는 보낸이의 활성을 닫는다.
    fn message(&mut self, from: &str, arrow: &str, mark: &str, to: &str, text: &str) -> Result<(), Error> {
        self.id_ok(from)?;
        self.id_ok(to)?;
        if mark == "-" && to.starts_with(['x', 'X']) {
            return self.r.fail(format!(
                "메시지 끝 - 바로 뒤의 x 로 시작하는 이름({})은 원본이 가위표 화살표로 읽는다 — 이름을 바꾸거나 별명을 쓴다",
                quote(to)
            ));
        }
        let text = self.label(text, "메시지 글")?;
        self.count_event()?;
        let (a, b) = (self.reference(from)?, self.reference(to)?);
        let tip = match arrow.as_bytes() {
            [.., b'>', b'>'] => Tip::Filled,
            [.., b'>'] => Tip::None,
            [.., b')'] => Tip::Open,
            _ => Tip::Cross,
        };
        let arrow = Arrow { dotted: arrow.contains("--"), tip, both: arrow.starts_with('<') };
        self.push(Event::Message { from: a, to: b, arrow, text });
        match mark {
            "+" => self.start(b),
            "-" => self.stop(a, from)?,
            _ => {}
        }
        Ok(())
    }

    /// 라벨. `wrap:`·`nowrap:` 앞말은 원본과 같은 뜻으로 읽을 수 없어 그리지 않는다.
    fn label(&self, s: &str, what: &str) -> Result<String, Error> {
        if WRAP.is_match(&s.trim().to_ascii_lowercase()) {
            return self.r.fail(format!(
                "{what}의 wrap:/nowrap: 앞말은 이 판이 그리지 않는다 — 원본과 같은 뜻으로 읽을 수 없다(줄바꿈은 글 폭에 따른다)"
            ));
        }
        self.r.label(s)
    }
}
