//! 그림 자리 지정: ```` ```mermaid ```` 펜스 줄의 ratio=W:H(또는 수 하나 R)·width=N%·height=N% 으로 그림이 차지할 상자를 정한다.
//! 그림(SVG)은 상자 안에 비율을 지켜 최대한 크게·가운데 그린다(contain) — 배치를 다시 짜지는 않는다.
//! 다른 뷰어(GitHub 등)는 이 속성을 무시하고 그림을 그대로 그리므로 원문 호환은 지켜진다.
//!
//! 여기서는 검사를 마친 값만 data-diagram-* 속성으로 내고, 화면(pager.js sizeDiagrams)이 값을 다시 검사해
//! CSSOM 으로 상자를 건다 — 문서 창의 CSP(style-src 'self') 가 style 속성을 막기 때문이다.
//! 틀린 값은 그 펜스 줄 번호로 diagram 경고를 남기고 그 값만 무시한다. 그림을 그리지 못해 코드 블록으로
//! 남으면 속성도 경고도 쓰지 않는다 — `parse_diagram_size` 는 그림이 성공한 뒤에만 부른다(render.rs `code_block`).
//!
//! 크기 속성은 따옴표 없는 낱말만 받는다.
//! info string 을 낱말로 훑는데 낱말 경계는 맨 앞과 공백 뒤뿐이다:
//!   - 경계에서 ratio=·width=·height= 로 시작하는 낱말은 다음 공백까지 통째로 후보로 삼는다 — 값에 따옴표가
//!     든 낱말(ratio="16:9"·width=50%"junk")은 아래 엄격한 값 꼴에 걸려 경고 후 무시된다.
//!   - 그 밖의 낱말은 건너뛴다 — 낱말 안의 따옴표 구간("…"·'…')은 닫는 따옴표까지(없으면 줄 끝까지) 한 덩어리로
//!     지나가므로 다른 속성의 따옴표 값 안(title="a width=50%")의 크기 꼴은 후보가 되지 않는다.
//!
//! title= 파일명 띠와는 나누기·계약을 섞지 않는다.

use goldmark::util::decode_char;

use crate::gotext::{cat, cut, index_byte};
use crate::render::attr;
use crate::slidescale::clip_value;

/// 펜스 줄에서 가린 그림 상자 값이다. 0 은 없음.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DiagramSize {
    /// ratio=W:H — 상자의 가로:세로 비율. 100 배 정수(1.91 → 191, 16 → 1600 — 소수 둘째 자리까지라 오차가 없다)
    ratio: (u32, u32),
    /// 그림이 놓인 자리 너비의 백분율(10~100. 기준은 화면이 정한다)
    width: u32,
    /// 본문 높이의 백분율
    height: u32,
}

/// ratio 값 꼴이 틀렸을 때 경고에 다는 「원하는 꼴」 안내다.
const DIAGRAM_RATIO_WANT: &str = "W:H 또는 수 하나 — 따옴표 없이 0 초과 99.99 이하, 소수 둘째 자리까지";

/// ratio 의 수 하나를 100 배 정수로 바꾼다(부동소수를 거치지 않는다). 정수부 0~99(앞자리 0 은 「0」 하나만), 소수부는 없거나 1~2자리다.
fn parse_ratio_value(v: &[u8]) -> Option<u32> {
    let num = |s: &[u8]| s.iter().try_fold(0, |n, c| c.is_ascii_digit().then(|| n * 10 + u32::from(c - b'0')));
    let (int, frac) = cut(v, ".").map_or((v, None), |(a, b)| (a, Some(b)));
    if !matches!(int, [_] | [b'1'..=b'9', _]) {
        return None;
    }
    let f = match frac {
        None => 0,
        Some(f @ [_]) => num(f)? * 10,
        Some(f @ [_, _]) => num(f)?,
        Some(_) => return None,
    };
    Some(num(int)? * 100 + f)
}

/// ratio 의 두 값. 수 하나 R 은 R:1 이다.
fn parse_ratio(v: &[u8]) -> Option<(u32, u32)> {
    match cut(v, ":") {
        Some((w, h)) => Some((parse_ratio_value(w)?, parse_ratio_value(h)?)),
        None => Some((parse_ratio_value(v)?, 100)),
    }
}

/// 100 배 정수를 글자로 되돌린다 — 정수는 「16」, 소수는 뒤 0 을 뗀 「1.5」·「1.91」.
fn format_ratio_value(n: u32) -> String {
    match n % 100 {
        0 => (n / 100).to_string(),
        f if f % 10 == 0 => format!("{}.{}", n / 100, f / 10),
        f => format!("{}.{f:02}", n / 100),
    }
}

/// 10~100 정수 + %
fn parse_percent(v: &[u8]) -> Option<u32> {
    match v {
        b"100%" => Some(100),
        [a @ b'1'..=b'9', b @ b'0'..=b'9', b'%'] => Some(u32::from(a - b'0') * 10 + u32::from(b - b'0')),
        _ => None,
    }
}

/// info string 에서 경계에서 prefixes 중 하나로 시작하는 낱말 전체를 차례로 낸다(위 낱말 규칙).
/// 코드 블록 단 나누기 cols= 도 같은 규칙을 쓴다.
pub(crate) fn fence_attr_words<'a>(s: &'a [u8], prefixes: &[&str]) -> Vec<&'a [u8]> {
    let space = |i: usize| {
        let (c, n) = decode_char(&s[i..]);
        (c.is_whitespace(), n)
    };
    let mut words = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let (sp, n) = space(i);
        if sp {
            i += n;
            continue;
        }
        let wanted = prefixes.iter().any(|p| s[i..].starts_with(p.as_bytes()));
        let from = i;
        while i < s.len() {
            if !wanted && matches!(s[i], b'"' | b'\'') {
                // 그 밖의 낱말 — 따옴표 구간을 통째로 지나간다
                match index_byte(&s[i + 1..], s[i]) {
                    Some(j) => i += j + 2,
                    None => return words, // 닫히지 않은 따옴표 — 줄 끝까지가 그 속성의 값이라 뒤는 안 읽는다
                }
                continue;
            }
            let (sp, n) = space(i);
            if sp {
                break;
            }
            i += n;
        }
        if wanted {
            words.push(&s[from..i]);
        }
    }
    words
}

/// 펜스 info string 에서 그림 상자 값을 가린다. 같은 속성이 여럿이면 앞의 것이 이긴다(틀린 값도 자리를 잡아 뒤의 것을 밀어낸다).
/// 돌려주는 경고 문구는 펜스 줄에 달 것이다(줄 번호는 부르는 쪽이 안다).
/// ratio·width·height 를 모두 적으면 ratio 를 쓰지 않는다(경고 한 번).
pub(crate) fn parse_diagram_size(info: &[u8]) -> (DiagramSize, Vec<Vec<u8>>) {
    let words = fence_attr_words(info, &["ratio=", "width=", "height="]);
    let find = |name: &str| words.iter().find_map(|w| w.strip_prefix(name.as_bytes())?.strip_prefix(b"="));
    let mut sz = DiagramSize::default();
    let mut warns = Vec::new();
    let bad = |name: &str, val: &[u8], want: &str| {
        cat!["mermaid 그림 자리: ", name, "=", clip_value(val), " 값이 틀려 무시함(", want, ")"]
    };
    if let Some(v) = find("ratio") {
        match parse_ratio(v) {
            None | Some((0, _) | (_, 0)) => warns.push(bad("ratio", v, DIAGRAM_RATIO_WANT)),
            Some((w, h)) if w * 10 >= h && h * 10 >= w => sz.ratio = (w, h),
            Some(_) => warns.push(bad("ratio", v, "비율 1/10~10")),
        }
    }
    for name in ["width", "height"] {
        let Some(v) = find(name) else { continue };
        match parse_percent(v) {
            None => warns.push(bad(name, v, "따옴표 없이 퍼센트 정수 10~100 — % 필수")),
            Some(n) if name == "width" => sz.width = n,
            Some(n) => sz.height = n,
        }
    }
    if sz.ratio.0 != 0 && sz.width != 0 && sz.height != 0 {
        sz.ratio = (0, 0);
        warns.push(cat!["mermaid 그림 자리: ratio·width·height 를 모두 적어 ratio 를 안 씀(width·height 상자를 그대로 씀)"]);
    }
    (sz, warns)
}

impl DiagramSize {
    /// 검사한 값을 data-diagram-* 속성으로 쓴다(값이 있는 것만). ratio 는 늘 W:H 꼴이다.
    pub fn attrs(&self, out: &mut Vec<u8>) {
        if self.ratio.0 != 0 {
            let v = format!("{}:{}", format_ratio_value(self.ratio.0), format_ratio_value(self.ratio.1));
            attr(out, "data-diagram-ratio", v);
        }
        if self.width != 0 {
            attr(out, "data-diagram-width", format!("{}%", self.width));
        }
        if self.height != 0 {
            attr(out, "data-diagram-height", format!("{}%", self.height));
        }
    }
}
