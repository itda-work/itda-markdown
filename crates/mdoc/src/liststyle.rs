//! 목록 기호 사다리. 문서는 그냥 `-`·`1.` 목록으로 쓰고, 단계(중첩 깊이)마다의 기호는 테마 CSS 가 그린다 — 원문·HTML 은 보통 목록 그대로라
//! 다른 뷰어에서도 깨지지 않는다.
//!
//! ```text
//! gaejosik: 비순서 목록 □ → ○ → - → ·  (개조식 보고서)
//! gongmun : 순서 목록 1. → 가. → 1) → 가) → (1) → (가) → ① → ㉮  (공문 항목 구분 — 행정업무운영 편람)
//! plain   : 둘 다 끈다(테마 기본을 끄고 보통 목록으로)
//! ```
//!
//! 둘은 서로 다른 목록 종류에 걸리므로 함께 켤 수 있다. 값은 정규형 글자로 둔다: "" (정하지 않음 — 테마 기본), "plain", "gaejosik",
//! "gongmun", "gaejosik gongmun".

use diagram::unicode::{go_quote, lower_eq};
use yaml::{Kind, Node};

use crate::meta::scalar;

pub const LIST_GAEJOSIK: &str = "gaejosik";
pub const LIST_GONGMUN: &str = "gongmun";
pub const LIST_PLAIN: &str = "plain";

/// list-style 값 목록을 정규형으로 바꾼다. 같은 값이 거듭되면 하나로 본다. plain 은 다른 값과 함께 쓸 수 없다. 빈 목록은 오류다(값을 적지
/// 않으려면 키를 빼면 된다).
pub fn normalize_list_style(vals: &[&str]) -> Result<&'static str, String> {
    let (mut gae, mut gong, mut plain) = (false, false, false);
    for v in vals {
        let t = v.trim();
        if lower_eq(t, LIST_GAEJOSIK) {
            gae = true;
        } else if lower_eq(t, LIST_GONGMUN) {
            gong = true;
        } else if lower_eq(t, LIST_PLAIN) {
            plain = true;
        } else {
            return Err(format!("모르는 값 {}", go_quote(v)));
        }
    }
    match (plain, gae, gong) {
        (true, false, false) => Ok(LIST_PLAIN),
        (true, ..) => Err("plain 은 다른 값과 함께 쓰지 않는다".to_owned()),
        (_, true, true) => Ok("gaejosik gongmun"),
        (_, true, _) => Ok(LIST_GAEJOSIK),
        (_, _, true) => Ok(LIST_GONGMUN),
        _ => Err("값이 없음".to_owned()),
    }
}

/// 틀린 값 경고에 쓰는 받는 꼴.
pub(crate) const LIST_STYLE_WANT: &str = "gaejosik·gongmun·plain 중 하나 또는 [gaejosik, gongmun]";

/// 머리말 `list-style:` 의 글자 또는 글자 목록을 읽는다.
pub(crate) fn parse_list_style(nodes: &[Node], v: &Node) -> Option<&'static str> {
    let vals = match v.kind {
        Kind::Scalar => vec![scalar(v)?],
        Kind::Sequence => v.children.iter().map(|&c| scalar(&nodes[c])).collect::<Option<_>>()?,
        _ => return None,
    };
    normalize_list_style(&vals).ok()
}
