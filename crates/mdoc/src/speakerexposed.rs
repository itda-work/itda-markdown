//! 본문에 나가는 발표자 노트 — speaker-exposed, 심각도 error.
//!
//! 발표자 노트의 글은 컨테이너가 열려 있는 줄까지만 본문에서 빠진다(speaker.rs). 문법대로 읽은 결과가 저자의 뜻과 어긋나 글이 노트 밖에 놓이는
//! 자리를 찾아 알린다. 그런 자리가 있으면 `Options::speaker` 를 켜지 않은 렌더는 본문 대신 안내만 낸다(mdoc.rs `parse_limit`, nesting.rs
//! `withheld_doc`) — 글이 노트 밖에 놓일 수 없는 까닭(문서 끝까지 이어진 노트 — `to_doc_end`)만 있으면 본문을 낸다. speaker 를 켠 렌더(저자의
//! 창)는 본문을 그대로 낸다. 찾는 것:
//!
//! - 이름을 잘못 적은 노트: speaker 와 가까운 모르는 이름의 상자(:::speakr·:::Speaker·::: {.speakr}) — 보통 상자로 열려 글이 그대로 나간다
//!   (`missed_speaker`)
//! - 열리지 않은 노트: 여는 줄로 보이는데 발표자 노트로 열리지 않은 줄 — 문단 바로 다음 줄, 여는 줄에 붙은 글, 읽지 못한 속성, 4칸 들여쓰기 …
//! - 닫히지 않은 노트: 닫는 줄에 닿기 전에 감싼 목록 항목·인용이 끝나거나 문서가 끝났다
//! - 노트 안의 상자: 열리지 않았거나, 닫는 줄에 닿기 전에 감싼 블록과 함께 끝났다 — 그 상자의 닫는 줄이 노트를 닫는다
//! - 짝 없는 :::: 노트 뒤에 아무것도 닫지 않은 닫는 줄이 남았다 — 노트가 저자의 생각보다 일찍 닫혔다
//! - 코드가 된 노트: 닫는 펜스를 빠뜨려 닫힌 코드 블록 안에 든 여는 줄 — 문서의 펜스 짝이 어긋났을 때만(`odd_fence`)
//! - 제목·이미지의 .speaker: 노트가 아니다 — class 만 버리고(headings.rs·transform.rs `image`) 그대로 그린다
//!
//! 여는 줄로 보이는 줄은 까닭을 가려 찾지 않고, 제 몫을 한 줄(연 줄)과 보이려고 적은 줄(닫힌 코드 펜스·HTML 주석 안)만 뺀 나머지를 모두 알린다 —
//! 앞 블록의 종류마다 규칙을 적으면 빠지는 것이 생긴다. 인라인 코드 안의 줄 머리도 알린다(짝이 어긋난 ` 가 여는 줄을 코드로 삼킨다). 펜스를 둘
//! 빠뜨려 짝이 다시 맞는 문서에서는 닫힌 코드 안의 노트가 보이려고 적은 것과 같아 알리지 못한다.
//!
//! Go 판의 정규식 가운데 `\p{L}`·`\p{N}` 이 든 것은 손으로 훑고, `(?i)` 는 Go 처럼 ſ·K(U+212A)도 접게 글자 묶음으로 적는다.

use std::ops::Range;
use std::sync::LazyLock;

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree, Walk, WalkStatus};
use regex::Regex;

use crate::attrs::{is_class_rune, parse_attrs};
use crate::gotext::{
    contains, fields, fields_func, index_byte, is_letter, runes, to_lower, to_string, trim_left, trim_right, trim_space,
};
use crate::mdoc::{WARN_SPEAKER_EXPOSED, Warning};
use crate::nodes::{Container, container};
use crate::state::State;
use crate::typo::typo_suggest_in;

/// 콜론 묶음으로 시작하는 원문 줄이 무엇을 하려던 줄로 보이는지다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ColonKind {
    None,
    /// ::: 만
    Close,
    /// ::: 뒤에 이름이나 {…} — 컨테이너를 열려던 줄
    Open,
    /// :: 바로 뒤나 ::: 뒤 어느 낱말이든 speaker(가까운 이름 포함), 또는 speaker 가 든 {…} — 발표자 노트를 열려던 줄
    Speaker,
}

/// 줄 l 이 무엇을 하려던 줄로 보이는지다. 콜론 묶음 앞에는 글자(letter)와 ` 가 없어야 한다 — 들여쓰기·인용과 목록 표시·표의
/// 칸막이·강조 표시는 지나가고, 글 가운데나 인라인 코드의 ::: 는 보지 않는다. 전각 콜론(：)도 콜론으로 친다.
pub(crate) fn colon_kind_of(l: &[u8]) -> ColonKind {
    let mut n = 0;
    let mut rest = l.len();
    for (at, c, _) in runes(l) {
        if matches!(c, ':' | '：') {
            n += 1;
        } else if n >= 2 {
            rest = at;
            break;
        } else if c == '`' || is_letter(c) {
            return ColonKind::None;
        } else {
            n = 0;
        }
    }
    if n < 2 {
        return ColonKind::None;
    }
    let l = &l[rest..];
    let start = runes(l).find(|&(_, c, _)| is_class_rune(c) || c == '`').map_or(l.len(), |(at, ..)| at);
    let word = &l[start..];
    let word = &word[..runes(word).find(|&(_, c, _)| !is_class_rune(c)).map_or(word.len(), |(at, ..)| at)];
    let brace = index_byte(l, b'{');
    if speaker_word(word)
        || brace.is_some_and(|b| speaker_attr(&l[b..]))
        || n >= 3 && names_speaker(&l[..brace.unwrap_or(l.len())])
    {
        ColonKind::Speaker
    } else if n >= 3 && trim_space(l).is_empty() {
        ColonKind::Close
    } else if n >= 3 && (!word.is_empty() || brace.is_some()) {
        ColonKind::Open
    } else {
        ColonKind::None
    }
}

/// ::: 뒤의 글 l({…} 앞까지)의 낱말 가운데 speaker 가 있는지다 — :::notes speaker·:::box,speaker 처럼 두 이름을
/// 늘어놓은 줄은 컨테이너로 열리지 않는다. 인라인 코드로 적은 이름(`speaker`)은 글로 본다.
fn names_speaker(l: &[u8]) -> bool {
    fields_func(l, |c| !is_class_rune(c) && c != '`').into_iter().any(speaker_word)
}

/// 이름 w 가 speaker 이거나 그것을 잘못 적은 것인지다(대소문자·뒤에 붙은 글자, 오타 갈래의 기준으로 가까운 이름). 그 기준은 ASCII 아닌 글자가
/// 든 이름을 견주지 않으므로 먼저 바꾼다 — 전각 글자는 같은 ASCII 글자로, 나머지(ㄴpeaker·speakér)는 어느 글자와도 다른 한 글자(?)로. 문법의
/// 이름 가운데 여기 드는 것은 speaker 하나다.
pub(crate) fn speaker_word(w: &[u8]) -> bool {
    const NAME: &str = "speaker";
    let ascii = |(_, c, _): (usize, char, usize)| match c {
        '！'..='～' => (u32::from(c) - u32::from('！') + u32::from('!')) as u8,
        c if c.is_ascii() => c as u8,
        _ => b'?',
    };
    let w: String = runes(w).map(|r| char::from(ascii(r))).collect();
    if w.len() < NAME.len() - 1 {
        return false;
    }
    w.get(..NAME.len()).is_some_and(|w| w.eq_ignore_ascii_case(NAME)) || typo_suggest_in(&[NAME], str::to_owned, &w).is_some()
}

/// `[\p{L}\p{N}_-]+` 의 매치들이다.
fn class_words(s: &[u8]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (at, _, n) in runes(s).filter(|&(_, c, _)| is_class_rune(c)) {
        match out.last_mut() {
            Some(r) if r.end == at => r.end = at + n,
            _ => out.push(at..at + n),
        }
    }
    out
}

fn re(s: &str) -> Regex {
    Regex::new(s).expect("정규식")
}

/// Go 의 `(?i)class\s*=[^}]*` — {…} 안의 class= 와 그 뒤다. 따옴표를 빠뜨렸거나 닫지 않았을 수 있어 값의 끝을 가리지 않는다.
static CLASS_VALUE: LazyLock<Regex> = LazyLock::new(|| re(r"[cC][lL][aA][sSſ][sSſ][\t\n\f\r ]*=[^}]*"));
/// Go 의 `(?i)speaker`
static SPEAKER: LazyLock<Regex> = LazyLock::new(|| re(r"[sSſ][pP][eE][aA][kK\x{212A}][eE][rR]"));
/// `speaker_class_match` 에서 speaker 앞의 글
static CLASS_BEFORE: LazyLock<Regex> =
    LazyLock::new(|| re(r#"[cC][lL][aA][sSſ][sSſ][\t\n\f\r ]*=[\t\n\f\r ]*["']?(?:[^"'}]*[\t\n\f\r ])?$"#));

/// Go 의 `\s`
fn is_re_space(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

/// {…} 글 s 에서 class 말고의 key="값"(`([\p{L}\p{N}_-]+)\s*=\s*(?:"[^"]*"|'[^']*')`)을 뺀 것이다. class 말고는 값의 speaker 가 노트를 뜻하지
/// 않는다(title="smart speaker").
fn without_values(s: &[u8]) -> Vec<u8> {
    let skip = |mut i: usize| {
        while s.get(i).copied().is_some_and(is_re_space) {
            i += 1;
        }
        i
    };
    // 이름이 끝난 자리 end 에서 값의 끝까지
    let value_end = |end: usize| {
        let eq = skip(end);
        s.get(eq).filter(|c| **c == b'=')?;
        let open = skip(eq + 1);
        let q = *s.get(open).filter(|c| matches!(c, b'"' | b'\''))?;
        Some(open + 2 + index_byte(&s[open + 1..], q)?)
    };
    let mut out = Vec::with_capacity(s.len());
    let mut at = 0;
    for r in class_words(s) {
        if r.start < at {
            continue;
        }
        if let Some(end) = value_end(r.end) {
            let keep = s[r.start..end].get(..5).is_some_and(|w| w.eq_ignore_ascii_case(b"class"));
            out.extend_from_slice(&s[at..if keep { end } else { r.start }]);
            at = end;
        }
    }
    out.extend_from_slice(&s[at..]);
    out
}

/// {…} 로 시작하는 글 s 가 speaker(가까운 이름 포함)를 class 로 붙이려던 것인지다 — {.speaker}·{class="speaker"}·점을 빠뜨린 {speaker}.
pub(crate) fn speaker_attr(s: &[u8]) -> bool {
    let s = without_values(s);
    // .class 와 점을 빠뜨린 낱말
    let bare = |r: Range<usize>| {
        r.start > 0 && (matches!(s[r.start - 1], b'{' | b'.') || is_re_space(s[r.start - 1])) && speaker_word(&s[r])
    };
    if class_words(&s).into_iter().any(bare) {
        return true;
    }
    let text = to_string(&s);
    CLASS_VALUE.find_iter(&text).any(|m| {
        let v = m.as_str();
        // 앞의 class 는 speaker 가 아니다
        SPEAKER.is_match(v) || class_words(v.as_bytes()).into_iter().any(|r| speaker_word(&v.as_bytes()[r]))
    })
}

/// 읽지 못한 {…} 안의 class speaker 다: `(?i)(?:\.|class\s*=\s*["']?(?:[^"'}]*\s)?)speaker(?:[^\p{L}\p{N}_-]|$)`
fn speaker_class_match(s: &[u8]) -> bool {
    let s = to_string(s);
    SPEAKER.find_iter(&s).any(|m| {
        !s[m.end()..].starts_with(is_class_rune) && (s[..m.start()].ends_with('.') || CLASS_BEFORE.is_match(&s[..m.start()]))
    })
}

/// 제목·이미지의 {…} 안쪽 글 s 가 class speaker 를 붙이려던 것인지다 — .speaker 와 class="speaker", 앞에 붙여 적은 #id.speaker.
/// 대소문자는 가리지 않는다. 가까운 이름(.speakers)은 아니다 — 제목·이미지의 class 는 테마의 것일 수 있다.
fn speaker_class(s: &[u8]) -> bool {
    let Ok(a) = parse_attrs(s) else { return speaker_class_match(&without_values(s)) };
    let is = |c: &[u8]| crate::gotext::equal_fold(c, "speaker");
    fields(a.get("class").unwrap_or_default()).into_iter().any(is)
        || a.classes.iter().any(|c| is(c.as_bytes()))
        || speaker_class_match(a.id.as_bytes())
}

/// 제목 끝의 {…}: `(?:^|[^\\])\{([^{}]*)\}[ \t]*$`. 속성으로 읽히는 자리(headings.rs `heading_attr`)보다 넓다 — 제목에 붙여 적은 것은
/// 글자로 보이지만 노트로 적으려던 것이다. 이스케이프(\{)한 것은 글자로 적은 것이라 보지 않는다.
fn heading_brace(l: &[u8]) -> Option<&[u8]> {
    let l = trim_right(l, b" \t").strip_suffix(b"}")?;
    let open = l.iter().rposition(|c| matches!(c, b'{' | b'}')).filter(|&i| l[i] == b'{')?;
    (open == 0 || l[open - 1] != b'\\').then(|| &l[open + 1..])
}

/// 이미지 바로 뒤의 {…}: `^[ \t]*\{([^{}\n]*)\}`. 띄어 적은 것도 본다.
fn image_brace(l: &[u8]) -> Option<&[u8]> {
    let l = trim_left(l, b" \t").strip_prefix(b"{")?;
    let end = l.iter().position(|c| matches!(c, b'{' | b'}' | b'\n')).filter(|&i| l[i] == b'}')?;
    Some(&l[..end])
}

// 원문 줄의 쓰임(`line_uses`) — 겹칠 수 있다.
/// 컨테이너를 열거나 닫은 줄(노트를 뜻한 보통 상자는 `missed_speaker` 가 알린다), HTML 주석 안의 줄
const LINE_DONE: u8 = 1;
/// 들여쓴 코드나 닫히지 않은 코드 펜스 안의 줄 — 노트를 여는 줄이 저자의 뜻과 달리 들 수 있는 코드다
const LINE_CODE: u8 = 1 << 1;
/// 닫힌 코드 펜스 안의 줄 — 문서의 펜스 짝이 맞으면(`odd_fence`) 보이려고 적은 줄이다
const LINE_FENCE: u8 = 1 << 2;

/// 코드 블록 안의 줄이 정보 글(언어 등)이 있는 여는 펜스로 보이는지다 — 목록 표시는 지나간다. 정보 글이 없는 펜스는 닫는 줄이라 안에 없다.
static FENCE_OPEN: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(r"(?-u)^( *(?:(?:[-*+]|[0-9][.)]) +)?)(`{3,}|~{3,})[ \t]*([^ \t\r\n].*)").expect("정규식")
});
static FENCE_RUN: LazyLock<regex::bytes::Regex> =
    LazyLock::new(|| regex::bytes::Regex::new(r"(?-u)`{3,}|~{3,}").expect("정규식"));

/// 본문에 나가는 발표자 노트의 경고와, 그 가운데 글이 노트 밖에 놓였을 수 있는 것이 있는지(leaks)다.
#[derive(Default)]
struct Exposed {
    warns: Vec<Warning>,
    leaks: bool,
}

impl Exposed {
    fn warn(&mut self, line: usize, leak: bool, msg: impl Into<Vec<u8>>) {
        self.warns.push(Warning::new(line, WARN_SPEAKER_EXPOSED, msg));
        self.leaks |= leak;
    }
}

impl State {
    /// 이름 w 가 부르는 쪽이 넘긴 아는 이름(`Options::container_names`)인지다 — 테마 CSS 의 .speakers 는 저자가 뜻한 상자이지 speaker 의
    /// 오타가 아니다. 없으면 문법의 이름만 아는 이름이다.
    fn theme_word(&self, w: &[u8]) -> bool {
        w != b"speaker" && self.opts.container_names.iter().flatten().any(|n| n.as_bytes() == w)
    }

    /// 컨테이너에 적은 이름 w 가 발표자 노트를 뜻한 것인지다.
    fn means_speaker(&self, w: &[u8]) -> bool {
        speaker_word(w) && !self.theme_word(w)
    }

    /// 원문 줄 l 의 [`colon_kind_of`] 다. speaker 와 가까운 테마의 이름은 다른 상자의 이름으로 읽는다.
    fn line_kind(&self, l: &[u8]) -> ColonKind {
        let k = colon_kind_of(l);
        if k != ColonKind::Speaker {
            return k;
        }
        let mut out = Vec::with_capacity(l.len());
        let mut at = 0;
        for r in class_words(l).into_iter().filter(|r| speaker_word(&l[r.clone()]) && self.theme_word(&l[r.clone()])) {
            out.extend_from_slice(&l[at..r.start]);
            out.extend_from_slice(b"box");
            at = r.end;
        }
        out.extend_from_slice(&l[at..]);
        colon_kind_of(&out)
    }

    /// 보통 상자로 열린 컨테이너 n 이 발표자 노트로 적으려던 것인지다 — 이름이나 class 가 speaker 의 오타이거나(`means_speaker`), 속성이
    /// 틀렸다: class="speaker" 는 class 가 아니라 data-class 로 나가고, {#id.speaker} 는 통째로 id 다. class= 의 값은 낱말마다
    /// 본다(class=“speakr”·class=.speakr).
    pub(crate) fn missed_speaker(&self, n: &Container) -> bool {
        if n.speaker {
            return false;
        }
        let class = n.attrs.get("class").unwrap_or_default();
        n.classes().into_iter().any(|c| self.means_speaker(c))
            || n.attrs.id.split('.').skip(1).any(|c| self.means_speaker(c.as_bytes()))
            || class_words(class)
                .into_iter()
                .map(|r| &class[r])
                .any(|c| self.means_speaker(c) || contains(&to_lower(c), "speaker") && !self.theme_word(c))
    }

    /// 본문에 나가는 발표자 노트의 경고와, 그 가운데 글이 노트 밖에 놓였을 수 있는 것이 있는지다. doc 은 노트의 글을 지우기 전
    /// 원문을 파싱한 것이고(mdoc.rs `parse_limit`), 변환 전에 부른다. 문구에 원문 조각을 넣지 않는다.
    pub(crate) fn speaker_exposed(&self, tree: &Tree, doc: NodeId) -> (Vec<Warning>, bool) {
        let mut out = self.exposed_notes(tree, doc);
        for (line, msg) in self.exposed_attrs(tree, doc) {
            out.warn(line, true, msg);
        }
        (out.warns, out.leaks)
    }

    /// 발표자 노트 n 이 닫히지 않고 문서 끝까지 이어졌는지다 — 여는 줄 뒤가 모두 노트라 본문에 나갈 글이 없다.
    fn to_doc_end(&self, n: &Container) -> bool {
        !n.closed && self.lines.next(n.inner_end).is_none_or(|at| trim_space(&self.src[at..]).is_empty())
    }

    /// `speaker_exposed` 가운데 ::: 줄에서 찾는 것이다.
    fn exposed_notes(&self, tree: &Tree, doc: NodeId) -> Exposed {
        let mut out = Exposed::default();
        let line_of = |n: NodeId| self.lines.line(tree.pos(n));
        for &node in &self.speakers {
            let Some(n) = container(tree, node).filter(|n| !n.closed) else { continue };
            if self.to_doc_end(n) {
                out.warn(line_of(node), false, "발표자 노트가 닫히지 않아 문서 끝까지 노트로 읽힘 — 닫는 ::: 줄을 넣는다");
            } else {
                out.warn(
                    line_of(node),
                    true,
                    "발표자 노트가 닫는 ::: 에 닿기 전에 감싼 블록과 함께 끝나 뒤의 글이 본문에 나감 — 안쪽 줄과 닫는 ::: 를 여는 줄과 같은 칸까지 들여쓴다(인용 안이면 줄마다 >)",
                );
            }
        }
        for &node in &self.opened {
            let Some(c) = container(tree, node) else { continue };
            let line = line_of(node);
            match self.speaker_before(tree, line).filter(|(_, note)| line <= note.inner_end) {
                None if self.missed_speaker(c) => out.warn(
                    line,
                    true,
                    "발표자 노트의 이름이나 속성을 잘못 적어 보통 상자로 열림 — 글이 본문에 나간다. 여는 줄에 :::speaker 만 적는다(발표자 노트가 아니면 speaker 와 더 다른 이름을 쓴다)",
                ),
                Some((at, note)) if !c.closed && note.closed => {
                    let (open, end) = (line_of(at), note.end_line);
                    out.warn(line, true, format!("발표자 노트({open}줄) 안의 ::: 상자가 닫는 ::: 에 닿기 전에 감싼 블록과 함께 끝남 — 노트를 닫은 {end}줄의 ::: 가 이 상자의 것이면 그 뒤의 글이 본문에 나간다. 상자의 닫는 ::: 를 여는 줄과 같은 칸에 둔다"));
                }
                _ => {}
            }
        }
        let mut cands = Vec::new();
        for line in 1..=self.lines.count() {
            let l = &self.src[self.lines.start(line)..self.lines.next(line).unwrap_or(self.src.len())];
            if !contains(l, "::") && !contains(l, "：") {
                continue;
            }
            let k = self.line_kind(l);
            if k == ColonKind::Speaker || k != ColonKind::None && !self.speakers.is_empty() {
                cands.push((line, k));
            }
        }
        if cands.is_empty() {
            return out;
        }
        let (uses, odd) = self.line_uses(tree, doc);
        let mut stray = 0;
        for (line, kind) in cands {
            let before = self.speaker_before(tree, line);
            let inside = before.filter(|(_, note)| line <= note.inner_end);
            let u = uses[line];
            let code = u & (LINE_CODE | LINE_FENCE) != 0;
            if u & LINE_DONE != 0 || u & LINE_FENCE != 0 && odd == 0 {
                continue;
            }
            if let Some((at, note)) = inside {
                if kind != ColonKind::Close && !code {
                    let open = line_of(at);
                    out.warn(line, !self.to_doc_end(note), format!("발표자 노트({open}줄) 안에서 ::: 상자가 열리지 않음 — 그 상자의 닫는 ::: 가 노트를 먼저 닫아 뒤의 글이 본문에 나갈 수 있다. 상자 앞에 빈 줄을 두고 여는 줄에는 이름과 {{…}} 만 적는다"));
                }
            } else if kind == ColonKind::Speaker && u & LINE_FENCE != 0 {
                out.warn(line, true, format!("발표자 노트를 여는 줄이 코드 블록 안에 있고 문서의 코드 펜스 짝이 {odd}줄에서 어긋남 — 앞에서 닫는 펜스를 빠뜨렸으면 노트의 글이 코드로 본문에 나간다. 빠진 닫는 펜스를 넣는다(펜스까지 보이려는 코드 블록이면 바깥 펜스를 안의 것보다 길게 적는다)"));
            } else if kind == ColonKind::Speaker {
                out.warn(line, true, "발표자 노트로 열리지 않아 글이 본문에 나감 — 앞에 빈 줄을 두고, 4칸 이상 들여쓰지 않고, 한 줄에 :::speaker 만 적는다(문법을 보이려는 줄이면 ``` 코드 블록에 넣는다)");
            } else if kind == ColonKind::Close && !code && stray == 0 && before.is_some() {
                stray = line;
            }
        }
        // 까닭을 짚은 것이 있으면 짝 없는 줄은 그 결과다. 여럿이면 첫 줄만 — 고친 뒤 다시 그리면 남은 것이 드러난다
        if let Some((at, note)) = self.speaker_before(tree, stray).filter(|_| out.warns.is_empty()) {
            let (open, end) = (line_of(at), note.end_line);
            out.warn(stray, true, format!("짝 없는 ::: — 앞의 발표자 노트({open}줄)가 {end}줄에서 닫혔다. 이 줄에서 닫으려던 것이면 그 사이의 글이 본문에 나간다"));
        }
        out
    }

    /// 발표자 노트 밖의 제목·이미지에 붙은 {.speaker} 의 경고다(줄마다 하나).
    fn exposed_attrs(&self, tree: &Tree, doc: NodeId) -> Vec<(usize, &'static str)> {
        let mut out: Vec<(usize, &'static str)> = Vec::new();
        if !contains(&to_lower(&self.src), "speaker") {
            return out;
        }
        let mut w = Walk::new(doc);
        while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
            if !entering {
                continue;
            }
            let (found, msg) = match tree.kind(n) {
                NodeKind::HEADING => (
                    tree[n].lines.last().is_some_and(|seg| heading_brace(&seg.value(&self.src)).is_some_and(speaker_class)),
                    "제목의 .speaker 는 발표자 노트가 아니라 제목과 뒤의 글이 본문에 나감 — 글을 :::speaker 와 ::: 로 감싼다",
                ),
                NodeKind::IMAGE => (
                    tree.next_sibling(n)
                        .and_then(|t| tree[t].text())
                        .and_then(|t| image_brace(&self.src[t.segment.start as usize..]))
                        .is_some_and(speaker_class),
                    "이미지의 .speaker 는 발표자 노트가 아니라 그림이 본문에 나감 — 그림을 :::speaker 와 ::: 로 감싼다",
                ),
                _ => continue,
            };
            let line = self.lines.line(tree.pos(n));
            if found && out.last().map_or(0, |l| l.0) != line && !self.in_speaker_lines(tree, line) {
                out.push((line, msg));
            }
        }
        out
    }

    /// 코드 펜스 n 에서 드러난, 문서의 펜스 짝이 어긋난 줄이다(없으면 0). 닫히지 않았으면 그 여는 줄이고, 닫혔으면 안에 있는 여는 펜스 —
    /// 제 닫는 줄이 n 을 닫을 만큼 길고 덜 들여쓴 것 — 의 줄이다. 어느 쪽이든 앞의 어디선가 닫는 줄이 빠져 여는 줄과 닫는 줄이 뒤바뀌었을 수
    /// 있다.
    fn odd_fence(&self, tree: &Tree, n: NodeId) -> usize {
        let line = self.lines.line(tree.pos(n));
        if !self.fence_closes.contains_key(&n) {
            return line;
        }
        let Some(open) = FENCE_RUN.find(&self.src[self.lines.start(line)..]).map(|m| m.as_bytes()) else { return 0 };
        let inner = tree[n].lines.iter().find(|seg| {
            FENCE_OPEN.captures(&seg.value(&self.src)).is_some_and(|m| {
                m[1].len() <= 3 && m[2][0] == open[0] && m[2].len() >= open.len() && (open[0] != b'`' || !m[3].contains(&b'`'))
            })
        });
        inner.map_or(0, |seg| self.lines.line(seg.start))
    }

    /// 원문 줄(1부터)마다의 쓰임과, 코드 펜스의 짝이 어긋난 첫 줄(`odd_fence`, 없으면 0)이다.
    fn line_uses(&self, tree: &Tree, doc: NodeId) -> (Vec<u8>, usize) {
        let mut uses = vec![0; self.lines.count() + 2];
        let mut odd = 0;
        for &c in &self.opened {
            uses[self.lines.line(tree.pos(c))] |= LINE_DONE;
            uses[container(tree, c).map_or(0, |c| c.end_line)] |= LINE_DONE; // 닫는 줄이 없으면 0 — 쓰지 않는 자리다
        }
        let mut w = Walk::new(doc);
        while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
            if !entering {
                continue;
            }
            let (segs, u) = match (tree.kind(n), &tree[n].data) {
                (NodeKind::FENCED_CODE_BLOCK, _) => {
                    let l = self.odd_fence(tree, n);
                    if l > 0 && (odd == 0 || l < odd) {
                        odd = l;
                    }
                    (&tree[n].lines[..], if self.fence_closes.contains_key(&n) { LINE_FENCE } else { LINE_CODE })
                }
                (NodeKind::CODE_BLOCK, _) => (&tree[n].lines[..], LINE_CODE),
                // <!-- … --> — 닫지 않으면 문서 끝까지다. 어느 쪽이든 그려지지 않는다
                (_, NodeData::HtmlBlock(h)) if h.block_type == 2 => (&tree[n].lines[..], LINE_DONE),
                // 첫 줄은 주석 앞의 글이 있다
                (_, NodeData::RawHtml(segs)) if self.raw_value(tree, n).starts_with(b"<!--") => (&segs[1..], LINE_DONE),
                _ => continue,
            };
            for seg in segs {
                uses[self.lines.line(seg.start)] |= u;
            }
        }
        (uses, odd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 문법의 컨테이너 이름 가운데 speaker 를 뜻한 것으로 읽는 것은 speaker 하나다 — 이름을 새로 넣어 그 이름의 문서가 노트를 드러낸 것으로
    /// 읽히면 실패한다(Go 의 `TestGrammarNamesNotNearSpeaker`).
    #[test]
    fn grammar_names_are_not_near_speaker() {
        let near: Vec<_> = crate::CONTAINER_NAMES.iter().filter(|n| speaker_word(n.as_bytes())).collect();
        assert_eq!(near, [&"speaker"]);
    }
}
