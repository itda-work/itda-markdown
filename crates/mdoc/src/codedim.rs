//! 코드 블록 줄 흐리기: 펜스 줄에 흐릴 줄을 적으면 pre 에 data-dim 속성(정규화한 목록 "2-5,8")을 달고 화면이 그 줄을 연하게 그린다.
//!
//! ```text
//! ```bash dim=2-5     ```bash dim={2-5,8}     ```bash {1} dim=3-9     ```dim=2-     (마지막은 틀린 값 — 경고)
//! ```
//!
//! 값은 줄 강조 {…}(codehl.rs)와 같은 번호·범위 목록이고 정규화도 같다(`normalize_hl`). 낱말 규칙은 cols= 와 같다 — 따옴표 없는 낱말만,
//! 다른 속성의 따옴표 값 안은 낱말이 아니다. 감싼 {} 는 벗긴다. 같은 낱말이 여럿이면 앞의 것이 이긴다. 빈 값(dim=·dim={})은 흐리기
//! 없음이고 경고하지 않는다. dim= 낱말 안의 {…}(dim=1{2})는 줄 강조 낱말이 아니라 흐리기 값 글자다(`hl_protected`). 같은 줄이 강조에도
//! 있으면 강조가 이긴다.

use std::ops::Range;

use goldmark::ast::{NodeId, Tree};

use crate::codehl::{MAX_CODE_HL_LINE, hl_range, hl_ranges, is_fence, normalize_hl};
use crate::codenonumber::{skip_space, skip_word};
use crate::codetitle::CodeInfo;
use crate::diagramsize::fence_attr_words;
use crate::gotext::{cat, runes};
use crate::mdoc::WARN_BAD_ATTRIBUTE;
use crate::state::State;

/// 펜스 낱말 이름(= 까지)이다.
const CODE_DIM_PREFIX: &str = "dim=";

/// info string(줄 강조 {…} 를 뗀 나머지)의 첫 dim= 낱말 값(감싼 {} 를 벗긴 것)이다. 낱말이 없으면 `None`.
pub(crate) fn code_dim_word(info: &[u8]) -> Option<&[u8]> {
    let v = &fence_attr_words(info, &[CODE_DIM_PREFIX]).first()?[CODE_DIM_PREFIX.len()..];
    Some(v.strip_prefix(b"{").and_then(|v| v.strip_suffix(b"}")).unwrap_or(v))
}

/// info string 원문에서 dim= 낱말들의 범위(바이트)다 — 줄 강조 찾기(codehl.rs `hl_protected`)가 그 안의 {…} 를 떼지 않게 한다.
/// 낱말 경계·따옴표 건너뛰기는 `fence_attr_words` 와 같다(dim= 낱말은 다음 공백까지).
pub(crate) fn code_dim_ranges(s: &[u8]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = skip_space(s, 0);
    while i < s.len() {
        let end = if s[i..].starts_with(CODE_DIM_PREFIX.as_bytes()) {
            let end = runes(&s[i..]).find(|(_, c, _)| c.is_whitespace()).map_or(s.len(), |(n, ..)| i + n);
            out.push(i..end);
            end
        } else {
            let Some(end) = skip_word(s, i) else { return out };
            end
        };
        i = skip_space(s, end);
    }
    out
}

impl State {
    /// 펜스 코드 블록의 줄 흐리기 목록(정규화한 "2-5,8", 없으면 "")이다. hl 은 같은 블록의 정규화한 강조 목록 —
    /// 겹친 줄은 뺀다. 읽지 못한 낱말은 경고하고 버린다. n 은 블록의 내용 줄 수다(src 블록은 불러온 파일의 줄 수).
    pub(crate) fn code_dim(&mut self, tree: &Tree, node: NodeId, info: &CodeInfo, n: usize, hl: &str) -> String {
        let Some(spec) = info.dim.as_ref().filter(|_| is_fence(tree, node)) else { return String::new() };
        let (out, bad) = normalize_hl(spec, n, false);
        if !bad.is_empty() {
            let msg = cat![
                "코드 줄 흐리기 ",
                bad.join(&b' '),
                " 를 읽지 못해 버림(번호 또는 a-b 범위, a ≤ b — 쉼표로 가르고 공백 없이)"
            ];
            self.warn(self.lines.line(tree.pos(node)), WARN_BAD_ATTRIBUTE, msg);
        }
        if out.is_empty() || hl.is_empty() {
            return out;
        }
        let limit = n.min(MAX_CODE_HL_LINE);
        let mut dim = marks_of(&out, limit);
        for (k, _) in marks_of(hl, limit).iter().enumerate().filter(|(_, on)| **on) {
            dim[k] = false;
        }
        hl_ranges(&dim)
    }
}

/// 정규화한 목록("1,3-5")을 1부터의 표시로 되돌린다.
fn marks_of(list: &str, limit: usize) -> Vec<bool> {
    let mut marks = vec![false; limit + 1];
    for (a, b) in list.split(',').filter_map(|w| hl_range(w.as_bytes())) {
        (a..=b.min(limit)).for_each(|k| marks[k] = true);
    }
    marks
}
