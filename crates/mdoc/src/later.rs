//! 아직 옮기지 않은 갈래의 자리다 — 차트·KPI(차트 갈래), 코드 블록 낱말·색칠(코드 블록 갈래).
//!
//! 갈래가 합쳐지면 여기의 함수를 그 모듈의 것으로 바꾸고 이 파일을 지운다. 그때까지 그 길에 닿은 문서는 [`todo`] 로 까닭을 남긴다 —
//! 결과가 Go 판과 다를 수 있다는 뜻이고, 표본 시험은 그런 표본을 「아직」 으로 따로 센다.

use std::cell::RefCell;
use std::collections::BTreeSet;

use goldmark::ast::{NodeId, Tree};

use crate::gotext::{contains, fields};

thread_local! {
    static TODO: RefCell<BTreeSet<&'static str>> = const { RefCell::new(BTreeSet::new()) };
}

/// 아직 옮기지 않은 길에 닿았다고 적는다.
pub(crate) fn todo(what: &'static str) {
    TODO.with_borrow_mut(|t| t.insert(what));
}

/// 이 스레드에서 그동안 닿은, 아직 옮기지 않은 길을 꺼내 비운다. 시험이 쓴다.
#[cfg(test)]
pub(crate) fn take_todo() -> BTreeSet<&'static str> {
    TODO.take()
}

// ---- 차트·KPI(차트 갈래)

/// `:::chart` 컨테이너를 차트로 바꾼다.
pub(crate) fn chart(_tree: &mut Tree, _c: NodeId) {
    todo("차트");
}

/// `:::kpi` 컨테이너를 KPI 묶음으로 바꾼다.
pub(crate) fn kpi(_tree: &mut Tree, _c: NodeId) {
    todo("KPI");
}

// ---- 코드 블록(코드 블록 갈래)

/// info string 을 가른 결과다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CodeInfo {
    pub lang: Vec<u8>,
}

/// 펜스 info string 을 가른다. 지금은 언어 하나만 읽고, 다른 낱말이 있으면 「아직」 이다.
pub(crate) fn parse_code_info(info: &[u8]) -> CodeInfo {
    let words = fields(info);
    let first = words.first().copied().unwrap_or_default();
    let marks = ["{", "title=", "src=", "dim=", "mark=", "cols"];
    if first.iter().any(|c| matches!(c, b':' | b'='))
        || marks.iter().any(|m| contains(info, m))
        || words.iter().any(|w| matches!(*w, b"nonumber" | b"fit"))
    {
        todo("코드 블록 낱말");
    }
    let lang = first.split(|&c| c == b':').next().filter(|_| !first.contains(&b'=')).unwrap_or_default();
    CodeInfo { lang: lang.to_vec() }
}

/// 색칠할 언어인지 본다. 상한은 보지 않는다 — 넘는 블록도 「아직」 으로 센다.
pub(crate) fn highlight(lang: &str) {
    if !matches!(lang, "" | "math" | "mermaid") && lang.len() <= 64 && highlight::get(lang).is_some() {
        todo("코드 색칠");
    }
}

/// 펜스 바로 앞 Deckset 줄 강조 지시어 문단(`[.code-highlight: …]`)을 펜스에 건다.
pub(crate) fn code_hl_directives(tree: &Tree, fc: NodeId, src: &[u8]) {
    let before = tree.previous_sibling(fc).and_then(|p| tree[p].lines.first()).map(|l| l.value(src).to_ascii_lowercase());
    if before.is_some_and(|l| contains(&l, "[.code-highlight:")) {
        todo("코드 줄 강조 지시어");
    }
}
