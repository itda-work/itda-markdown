//! 아직 옮기지 않은 갈래의 자리다 — 차트·KPI(차트 갈래).
//!
//! 갈래가 합쳐지면 여기의 함수를 그 모듈의 것으로 바꾸고 이 파일을 지운다. 그때까지 그 길에 닿은 문서는 [`todo`] 로 까닭을 남긴다 —
//! 결과가 Go 판과 다를 수 있다는 뜻이고, 표본 시험은 그런 표본을 「아직」 으로 따로 센다.

use std::cell::RefCell;
use std::collections::BTreeSet;

use goldmark::ast::{NodeId, Tree};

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
