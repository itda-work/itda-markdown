//! 슬라이드 장·코드 블록 배율과 맞춤.
//!
//! ```text
//! ## 제목 {scale=0.75}      이 장(과 그 「(계속)」 장)의 본문 배율 — slides.font-scale 을 대신하는 절대값, 0.6~1.5
//! ## 제목 {.fit}            본문이 한 장에 다 들어가는 가장 큰 배율(상한 = 그 장의 배율, 하한 0.6)
//! ```python scale=0.8      그 블록의 코드 글자 배율 — 놓인 자리의 코드 크기에 곱하는 값, 0.55~1.5
//! ```python fit            가장 긴 줄이 폭에 들어가게, 슬라이드에서는 높이도 놓인 자리에 맞게 줄인다(하한 0.55, 상한 = scale= 또는 1)
//! ```
//!
//! 여기서는 값 검사만 한다 — 제목의 scale·class fit 은 Pandoc 속성 그대로 data-scale·class="fit" 으로 나가고(틀린 scale 값은 경고하고
//! 뗀다), 코드 블록은 pre 에 data-scale(검사를 마친 값)·data-fit="on" 을 단다(render.rs `code_block`). 줄이는 것은 화면이다 —
//! web/slides.js makeGroup(장 배율·장 맞춤)·web/pager.js(코드 배율·코드 맞춤)·web/base.css(--slide-body-scale·--code-scale).
//! 장 속성은 슬라이드를 여는 제목(맨 위 블록이면서 슬라이드 단계인 제목)에만 뜻이 있다 — 그 밖의 제목에 적으면 경고하고 화면이 무시한다.
//! 문서(A4)·이어보기·docx·hwpx 는 장 속성을 무시한다(그림 .fit 과 같은 규칙).

use goldmark::ast::{NodeId, Tree};

use crate::diagramsize::fence_attr_words;
use crate::gotext::{cat, clip_runes};
use crate::headings::HeadingInfo;
use crate::mdoc::{WARN_BAD_ATTRIBUTE, slide_level};
use crate::state::State;
use crate::todos::heading_level;

/// 장 배율 — slides.font-scale 과 같은 범위
pub const SLIDE_SCALE: (f64, f64) = (0.6, 1.5);
/// 코드 배율 — 하한은 WebKit 최소 글자 크기 9px(코드 기본 14pt × 0.9 ≈ 16.8px × 0.55 ≈ 9.2px)
const CODE_SCALE: (f64, f64) = (0.55, 1.5);
pub(crate) const CODE_FIT_WORD: &str = "fit";

/// v 가 [lo, hi] 안의 배율 숫자면 그 값을 돌려준다. 꼴은 따옴표·단위·부호 없는 십진수(0.75·.8·1)다.
pub(crate) fn parse_scale_value(v: &[u8], (lo, hi): (f64, f64)) -> Option<f64> {
    let s = std::str::from_utf8(v).ok()?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let ok = match s.split_once('.') {
        Some((a, b)) => digits(b) && (a.is_empty() || digits(a)),
        None => digits(s),
    };
    if !ok {
        return None;
    }
    s.parse().ok().filter(|f| (lo..=hi).contains(f))
}

/// 경고 문구에 넣을 값을 50자로 줄인다.
pub(crate) fn clip_value(v: &[u8]) -> Vec<u8> {
    clip_runes(v, 50).map_or_else(|| v.to_vec(), |c| cat![c, "…"])
}

impl State {
    /// 제목 속성의 scale·.fit 을 검사한다(`process_headings` 가 속성을 뗀 뒤 부른다). 틀린 scale 값은 경고하고
    /// data 에서 뗀다. 슬라이드를 여는 제목이 아닌 곳의 scale·.fit 은 경고만 한다(값·class 는 그대로 나가고 화면이 무시한다).
    /// 노트 안 제목은 슬라이드가 아니므로 같은 경고다.
    pub(crate) fn slide_heading_attrs(&mut self, tree: &Tree, doc: NodeId, hs: &[NodeId], infos: &mut [HeadingInfo]) {
        let mut lvl = slide_level(tree, doc);
        if let Some(l) = self.meta.slides.as_ref().map(|s| s.level).filter(|&l| l > 0) {
            lvl = l as usize;
        }
        for (&h, info) in hs.iter().zip(infos) {
            let line = self.lines.line(tree.pos(h));
            let scale = info.data.iter().find(|(k, _)| k == "scale").map(|(_, v)| v.clone());
            let mut has_scale = scale.is_some();
            if let Some(v) = scale.filter(|v| parse_scale_value(v, SLIDE_SCALE).is_none()) {
                let msg = cat!["장 배율 scale=", clip_value(&v), " 값이 틀려 무시함(따옴표 없이 0.6~1.5 의 숫자)"];
                self.warn(line, WARN_BAD_ATTRIBUTE, msg);
                info.data.retain(|(k, _)| k != "scale");
                has_scale = false;
            }
            if !has_scale && !info.classes.iter().any(|c| c == CODE_FIT_WORD) {
                continue;
            }
            let level = heading_level(tree, h);
            if tree.parent(h) != Some(doc) || lvl == 0 || level != lvl {
                let mark = slide_level_mark(lvl);
                let msg = format!("장 배율 scale=·.fit 은 슬라이드를 여는 제목(맨 위의 {mark} 제목)에만 — 이 제목에서는 무시함");
                self.warn(line, WARN_BAD_ATTRIBUTE, msg);
            }
        }
    }
}

/// 슬라이드 단계 제목 표기(## 등)다. 단계가 없으면(제목 없는 문서) "슬라이드 단계" 다.
fn slide_level_mark(lvl: usize) -> &'static str {
    if (1..=6).contains(&lvl) { &"######"[..lvl] } else { "슬라이드 단계" }
}

/// 펜스 info string 에서 코드 배율(scale=)과 경고 문구를 돌려준다. 낱말 규칙은 cols= 와
/// 같다 — 따옴표 없는 낱말만, 다른 속성의 따옴표 값 안은 후보가 아니고, 같은 낱말이 여럿이면 앞의 것이 이긴다. 범위 밖·틀린 꼴은
/// 경고하고 무시한다. 값은 원문 그대로(검사를 마친 십진수) 돌려준다.
pub(crate) fn parse_code_scale(info: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let words = fence_attr_words(info, &["scale="]);
    let Some(v) = words.first().map(|w| &w["scale=".len()..]) else { return (None, None) };
    if parse_scale_value(v, CODE_SCALE).is_some() {
        return (Some(v.to_vec()), None);
    }
    let msg = cat!["코드 블록 배율: scale=", clip_value(v), " 값이 틀려 무시함(따옴표 없이 0.55~1.5 의 숫자)"];
    (None, Some(msg))
}
