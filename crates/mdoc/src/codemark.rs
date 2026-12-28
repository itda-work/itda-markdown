//! 코드 블록 글자 강조: 펜스 줄에 mark="글자" 를 적으면 pre 에 data-mark 속성(JSON 문자열 배열)을 달고 화면이 블록 안의 같은 글자를
//! 칠한다. 줄 강조 {…}·흐리기 dim= 가 줄 단위라면 이것은 한 줄 안의 낱말 단위다.
//!
//! ```text
//! ```bash mark="tracker-5c8686c7b6-vcqvd"     ```log mark='ERROR' mark="timeout"     ```text mark=pod-1
//! ```
//!
//! 표기는 Expressive Code 의 펜스 속성 mark="…" 관례다. 따옴표 규칙은 title= 과 같다 — "…"·'…'(공백을 품을 수 있다)·따옴표 없는
//! 값(공백·따옴표 앞까지). 낱말 경계·다른 낱말의 따옴표 값 건너뛰기는 src= 와 같다. 여러 번 쓸 수 있고 적은 차례를 지키며 같은 값은 한 번만
//! 낸다. 값 안의 {…} 는 줄 강조가 아니고(`hl_protected`), 값 안의 title=… 은 파일명이 아니다(`title_word`).
//!
//! 상한: 블록당 `MAX_CODE_MARKS` 개, 값 하나 1~`MAX_CODE_MARK_LEN` 글자. 넘는 것·빈 값은 경고하고 버린다. 블록 코드 글자에 일치하는 곳이
//! 없는 값은 경고한다(오타 알림 — 값은 그래도 낸다). 그림이 된 mermaid·수식에는 내지 않고 경고한다.

use std::ops::Range;

use goldmark::ast::{NodeId, Tree};

use crate::codehl::is_fence;
use crate::codenonumber::{skip_space, skip_word};
use crate::codetitle::{CodeInfo, word_value};
use crate::gotext::{cat, clip_runes, contains, rune_count, runes};
use crate::mdoc::{
    WARN_CODE_MARK_EMPTY, WARN_CODE_MARK_IGNORED, WARN_CODE_MARK_MISSING, WARN_CODE_MARK_TOO_LONG, WARN_CODE_MARK_TOO_MANY,
};
use crate::state::State;

/// 펜스 낱말 이름(= 까지)이다.
const CODE_MARK_PREFIX: &str = "mark=";

/// 블록 하나의 mark= 값 상한이다(같은 값을 한 번으로 센 뒤). 화면(codelines.js MAX_MARKS)과 같은 값.
const MAX_CODE_MARKS: usize = 16;
/// mark= 값 하나의 길이 상한이다(글자). 화면(codelines.js MAX_MARK_LEN)과 같은 값.
const MAX_CODE_MARK_LEN: usize = 200;

/// info string 의 mark= 낱말 하나다.
struct CodeMarkWord<'a> {
    val: &'a [u8],
    /// 낱말 전체(mark= 부터 값 끝 — 닫는 따옴표 포함)의 원문 범위
    rng: Range<usize>,
}

/// info string 의 mark= 낱말을 원문 차례로 돌려준다. 따옴표가 닫히지 않으면 그 낱말은 빈 값이고 범위는 줄 끝까지다.
fn code_mark_words(s: &[u8]) -> Vec<CodeMarkWord<'_>> {
    let mut out = Vec::new();
    let mut i = skip_space(s, 0);
    while i < s.len() {
        let end = if s[i..].starts_with(CODE_MARK_PREFIX.as_bytes()) {
            let (val, end) = word_value(s, i + CODE_MARK_PREFIX.len());
            out.push(CodeMarkWord { val, rng: i..end });
            end
        } else {
            let Some(end) = skip_word(s, i) else { return out };
            end
        };
        i = skip_space(s, end);
    }
    out
}

/// info string 원문에서 mark= 낱말들의 범위(바이트)다 — 줄 강조 찾기가 그 안의 {…} 를, 파일명 찾기가 그 안의 title= 을 낱말로 보지 않게 한다.
pub(crate) fn code_mark_ranges(s: &[u8]) -> Vec<Range<usize>> {
    code_mark_words(s).into_iter().map(|w| w.rng).collect()
}

/// info string(줄 강조 {…} 를 뗀 나머지)의 mark= 값을 적은 차례로 돌려준다(정리 전 — 빈 값·상한은 `code_marks` 가 본다).
pub(crate) fn code_mark_values(info: &[u8]) -> Vec<Vec<u8>> {
    code_mark_words(info).into_iter().map(|w| w.val.to_vec()).collect()
}

impl State {
    /// 펜스 코드 블록의 data-mark 값(JSON 문자열 배열, 없으면 빈 글)이다. 빈 값·길이 상한·개수 상한은 경고하고 버리고, 코드 글자 text 에
    /// 없는 값은 경고만 한다. 펜스 줄 번호로 경고한다.
    pub(crate) fn code_marks(&mut self, tree: &Tree, node: NodeId, info: &CodeInfo, text: &[u8]) -> Vec<u8> {
        if !is_fence(tree, node) || info.marks.is_empty() {
            return Vec::new();
        }
        let line = self.lines.line(tree.pos(node));
        let mut out: Vec<&[u8]> = Vec::new();
        let mut long = Vec::new();
        let (mut empty, mut over) = (0, 0);
        for v in &info.marks {
            if v.is_empty() {
                empty += 1;
            } else if rune_count(v) > MAX_CODE_MARK_LEN {
                long.push(short_mark(v));
            } else if out.contains(&&v[..]) {
            } else if out.len() >= MAX_CODE_MARKS {
                over += 1;
            } else {
                out.push(v);
            }
        }
        if empty > 0 {
            let msg =
                format!("코드 글자 강조 mark= 의 빈 값 {empty}개를 버림 — 칠할 글자를 따옴표 안에 적습니다(`mark=\"글자\"`)");
            self.warn(line, WARN_CODE_MARK_EMPTY, msg);
        }
        for v in long {
            let msg = format!("코드 글자 강조 `{v}` 가 {MAX_CODE_MARK_LEN}글자를 넘어 버림");
            self.warn(line, WARN_CODE_MARK_TOO_LONG, msg);
        }
        if over > 0 {
            let msg = format!("코드 글자 강조 mark= 가 블록당 {MAX_CODE_MARKS}개를 넘어 뒤의 {over}개를 버림");
            self.warn(line, WARN_CODE_MARK_TOO_MANY, msg);
        }
        for v in out.iter().filter(|v| !contains(text, v)) {
            let msg =
                format!("코드 글자 강조 `{}` 가 블록 안에 없음 — 대소문자·공백까지 코드 글자와 같게 적습니다", short_mark(v));
            self.warn(line, WARN_CODE_MARK_MISSING, msg);
        }
        if out.is_empty() { Vec::new() } else { cat!["[", out.iter().map(|v| json_string(v)).collect::<Vec<_>>().join(","), "]"] }
    }

    /// 그림이 된 mermaid·수식 블록의 mark= 를 경고한다(data-mark 는 내지 않는다).
    pub(crate) fn code_mark_ignored(&mut self, tree: &Tree, fc: NodeId, info: &CodeInfo) {
        if !info.marks.is_empty() {
            let msg = cat![info.lang, " 블록은 그림으로 그려 mark= 를 쓰지 않음"];
            self.warn(self.lines.line(tree.pos(fc)), WARN_CODE_MARK_IGNORED, msg);
        }
    }
}

/// Go `encoding/json` 이 HTML 이스케이프 없이 적는 문자열이다. 깨진 바이트는 하나마다 U+FFFD 글자로 적는다.
fn json_string(s: &[u8]) -> String {
    let mut out = String::from("\"");
    for part in s.utf8_chunks() {
        for c in part.valid().chars() {
            match c {
                '"' | '\\' => out.extend(['\\', c]),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\0'..='\x1f' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                _ => out.push(c),
            }
        }
        out.push_str(&"\u{fffd}".repeat(part.invalid().len()));
    }
    out.push('"');
    out
}

/// 경고 문구에 넣을 mark= 값이다 — 40글자를 넘으면 앞 40글자와 「…」, 제어 문자·` 는 공백·' 로 바꾼다(문구의 `…` 짝을 깨지 않게).
pub(crate) fn short_mark(v: &[u8]) -> String {
    let clean = |c: char| match c {
        '`' => '\'',
        c if c.is_control() => ' ',
        c => c,
    };
    let v: String = runes(v).map(|(_, c, _)| clean(c)).collect();
    clip_runes(v.as_bytes(), 40).map_or(v, |c| c + "…")
}
