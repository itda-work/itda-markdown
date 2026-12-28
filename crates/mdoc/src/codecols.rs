//! 코드 블록 단 나누기: 펜스 줄의 cols=2·cols=3 으로 코드 블록 하나를 N단으로 흘려 그린다.
//!
//! ```text
//! ```python title="app.py" cols=2
//! ```
//!
//! 여기서는 검사를 마친 값만 pre 의 data-cols 속성으로 낸다(render.rs `code_block`). 단 나눔은 화면이 한다.
//!
//! 낱말 규칙은 그림 자리(diagramsize.rs `fence_attr_words`)와 같다. 같은 낱말이 여럿이면 앞의 것이 이긴다(틀린 값도 자리를 잡는다).
//! cols=1 은 단 없음과 같아 속성도 경고도 없다. 그 밖의 값은 펜스 줄 번호로 경고를 남기고 무시한다.
//! 그림이 된 mermaid·수식에는 부르지 않는다 — 그리지 못해 코드 블록으로 남으면 보통 코드 블록처럼 적용한다.

use crate::diagramsize::fence_attr_words;
use crate::gotext::cat;
use crate::slidescale::clip_value;

/// 펜스 info string 에서 단 수(2·3, 없으면 0)와 경고 문구를 돌려준다.
pub(crate) fn parse_code_cols(info: &[u8]) -> (usize, Option<Vec<u8>>) {
    let words = fence_attr_words(info, &["cols="]);
    match words.first().map(|w| &w["cols=".len()..]) {
        None | Some(b"1") => (0, None),
        Some(b"2") => (2, None),
        Some(b"3") => (3, None),
        Some(v) => (0, Some(cat!["코드 블록 단: cols=", clip_value(v), " 값이 틀려 무시함(따옴표 없이 2 또는 3)"])),
    }
}
