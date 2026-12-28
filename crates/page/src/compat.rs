//! 옛 WebKit 대응. macOS 의 앱은 WKWebView(시스템 WebKit)로 그리므로, 앱이 옛 macOS(예: 12)를 지원하면 Safari 를 올리지 않은 Mac 은 옛
//! 엔진이다. 테마가 쓰는 새 기능 둘:
//!
//! - 상대 색 `oklch(from var(--accent) …)` — Safari 18 부터. 내장 테마는 정적 값(tokens)을 기본으로 두고 식(derived)은 @supports 로 덮는다.
//!   정적 값 = 그 테마의 강조색으로 계산한 식의 값(시험이 맞춰 본다)이라 내장 테마는 어느 엔진에서나 같다. 회사 테마는 옛 엔진에서 바탕 테마의
//!   정적 색이 남는다(강조색과 바탕 색이 섞인다 — 안내서).
//! - @scope — Safari 17.4 부터. 모르는 엔진은 @scope 블록을 통째로 버려 테마 CSS 가 사라진다. 화면(JS)이 CSSScopeRule 로 판정해 알리면(앱의 몫)
//!   내장 테마는 가두지 않은 CSS 로 내고(내장은 우리 코드이고 @scope 는 우선순위를 바꾸지 않으니 모양이 같다), 사용자 테마는 그 엔진에서 쓰지
//!   않는다 — 가두지 못하는 남의 CSS 는 받지 않는다. 가두지 않은 꼴을 낼지는 테마가 내장인지 보고 여기서 정한다. 화면은 그것을 고를 수 없다.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use mdoc::gotext::quote;
use regex::bytes::Regex;

use crate::theme::Themes;
use crate::themecss::re;

/// 엔진에 맞춘 테마 CSS 의 꼴이다.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CssMode {
    /// @scope 를 모르는 엔진: 내장 테마를 가두지 않고 낸다
    pub unscoped: bool,
    /// 시험: 상대 색을 모르는 엔진처럼 파생 토큰을 끈다
    pub fake_no_rel_color: bool,
}

/// 상대 색과 채널 calc() 를 함께 가린다 — 상대 색을 일부만 아는 엔진(채널 calc 를 모름)도 정적 값으로 가게.
pub(crate) const REL_COLOR_SUPPORTS: &str = "(color: oklch(from red calc(l + 0.1) calc(c * 0.5) h))";
pub(crate) const FAKE_FALSE_SUPPORTS: &str = "(color: itda-old-webkit(0))";

/// 옛 WebKit 흉내 내기다(시험·검사용 숨은 환경변수). "scope"·"relcolor" 를 쉼표로, 또는 "all". 제품 동작에는 이 변수를 줄 때만 영향이 있다.
const OLD_WEBKIT_ENV: &str = "ITDA_MARKDOWN_OLD_WEBKIT";

/// 흉내 내는 옛 WebKit 의 모자란 기능이다.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OldWebKit {
    /// @scope 없음
    pub no_scope: bool,
    /// 상대 색 없음
    pub no_rel_color: bool,
}

/// 이 실행의 옛 WebKit 흉내 값이다(`ITDA_MARKDOWN_OLD_WEBKIT`).
pub fn fake_old_webkit() -> OldWebKit {
    let env = std::env::var_os(OLD_WEBKIT_ENV).unwrap_or_default();
    parse_old_webkit(cfg!(target_os = "macos"), &env.to_string_lossy())
}

/// 옛 WebKit 은 macOS 의 일이다 — Windows(WebView2, Chromium)에서는 뜻이 없어 무시한다.
pub(crate) fn parse_old_webkit(macos: bool, env: &str) -> OldWebKit {
    let mut o = OldWebKit::default();
    for f in env.split(',').filter(|_| macos) {
        let f = f.trim();
        o.no_scope |= matches!(f, "scope" | "all");
        o.no_rel_color |= matches!(f, "relcolor" | "all");
    }
    o
}

/// @scope 를 모르는 엔진에서 사용자 테마를 쓰지 않는 까닭이다(목록에 보인다).
pub const NO_SCOPE_REASON: &str =
    "이 macOS 의 WebKit 이 오래돼(@scope 없음) 회사 테마를 쓸 수 없음 — macOS 또는 Safari 를 올리면 된다(Safari 17.4 이상)";

impl Themes {
    /// 사용자 테마를 모두 "쓸 수 없음" 으로 돌린 묶음이다(@scope 를 모르는 엔진). 내장 테마는 그대로다.
    pub fn without_user(&self, why: &str) -> Themes {
        let mut out = Themes::new(self.rev);
        out.broken = self.broken.clone();
        for n in &self.order {
            let t = &self.by_name[n];
            if t.user {
                out.broken.insert(n.clone().into_bytes(), why.into());
                continue;
            }
            out.by_name.insert(n.clone(), t.clone());
            out.order.push(n.clone());
            for a in t.aliases.iter().flatten() {
                out.alias.insert(a.clone(), n.clone());
            }
        }
        out
    }
}

// ---- 상대 색 계산(CSS Color 4 의 OKLab, sRGB 로 자르기). WebKit 이 그린 값과 같다(Go 판에서 내장 8개 실측).
// "회사 테마 만들기" 가 바탕 테마의 파생 식을 새 강조색으로 미리 계산해 정적 값으로 적을 때와, 내장 테마의 정적 값이 식의 값과 같은지 볼 때 쓴다.

static REL_COLOR: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?-u)^oklch\(from var\((--[a-z0-9-]+)\) (l|[0-9.]+|calc\(l ([+-]) ([0-9.]+)\)) (c|calc\(c \* ([0-9.]+)\)) h\)$")
});

/// `#rrggbb` 인지.
pub(crate) fn is_accent(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// 내장 테마가 쓰는 꼴(`oklch(from var(--x) L C h)`, L = l·수·calc(l ± n), C = c·calc(c * n))만 계산한다.
pub(crate) fn eval_rel_color(expr: &str, vals: &BTreeMap<String, String>) -> Result<String, String> {
    let Some(m) = REL_COLOR.captures(expr.as_bytes()) else {
        return Err(format!("계산하지 못하는 식 {}", quote(expr.as_bytes())));
    };
    let text = |i: usize| m.get(i).map(|g| &expr[g.range()]);
    // 수가 아닌 글("1.2.3")은 0 이다(Go 판이 오류를 버린다)
    let num = |i: usize| text(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let name = text(1).unwrap_or_default();
    let base = vals.get(name).map_or("", String::as_str);
    if !is_accent(base) {
        return Err(format!("{name} 의 정적 값 {} 가 #rrggbb 가 아님", quote(base.as_bytes())));
    }
    let (mut l, mut c, h) = hex_to_oklch(base);
    match (text(2), text(3)) {
        (Some("l"), _) => {}
        (_, Some("+")) => l += num(4),
        (_, Some(_)) => l -= num(4),
        _ => l = num(2),
    }
    if m.get(6).is_some() {
        c *= num(6);
    }
    Ok(oklch_to_hex(l, c, h))
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0); // NaN 은 그대로다
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn hex_to_oklch(h: &str) -> (f64, f64, f64) {
    let v = u32::from_str_radix(&h[1..], 16).unwrap_or(0);
    let part = |shift: u32| srgb_to_linear(f64::from(v >> shift & 255) / 255.0);
    let (r, g, b) = (part(16), part(8), part(0));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let light = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    (light, a.hypot(b), b.atan2(a))
}

fn oklch_to_hex(light: f64, chroma: f64, hue: f64) -> String {
    let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
    let l = (light + 0.3963377774 * a + 0.2158037573 * b).powf(3.0);
    let m = (light - 0.1055613458 * a - 0.0638541728 * b).powf(3.0);
    let s = (light - 0.0894841775 * a - 1.2914855480 * b).powf(3.0);
    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
    let ch = |x: f64| (linear_to_srgb(x) * 255.0).round() as i64;
    format!("#{:02x}{:02x}{:02x}", ch(r), ch(g), ch(b))
}
