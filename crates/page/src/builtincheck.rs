//! 내장 테마의 검사. 앱은 자기 내장 테마를 더한 묶음으로 부를 수 있다.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use mdoc::gotext::{contains, count, cut, equal_fold, fields, index, to_lower, trim_space};
use regex::bytes::Regex;

use crate::cat;
use crate::compat::{CssMode, eval_rel_color};
use crate::theme::{Theme, Themes};
use crate::themecss::{CssBlock, at_name, re, split_css_blocks, strip_css_comments};

/// 내장(또는 내장 꼴로 불러온) 테마 묶음 `ts` 를 이름 순으로 검사해 문제 문장 "<테마>: <무엇>" 을 모은다. 빈 목록이면 통과다. 보는 것은 다섯이다 —
/// 옛 엔진과 새 엔진의 PDF 가 같도록 (1) derived 식의 값이 같은 이름의 정적 값(tokens)과 같고 (2) tokens 에 상대 색 식(from )이 없으며, 테마 규칙이 쪽
/// 밖을 고르지 않도록 (3) 테마 CSS 가 @scope (.page) 안에 있고, 슬라이드 배율이 먹도록 (4) 슬라이드 전용 규칙의 font-size 가 --slide-scale 허용
/// 꼴이다. 또 (5) theme.json 의 group 이 어휘 밖이면([`Theme::group_warning`]) 문제다 — 사용자 테마에서는 경고일 뿐이지만 내장 테마는 고쳐서 낸다.
/// group 이 없는 것은 문제가 아니다.
pub fn builtin_theme_problems(ts: &Themes) -> Vec<Vec<u8>> {
    problems(ts).into_iter().map(|(_, msg)| msg).collect()
}

/// 검사의 갈래다 — 시험이 갈래별로 나눠 보려고 둔다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ThemeCheck {
    /// 테마를 쓸 수 없음
    Theme,
    /// (1)·(2) 파생 색·from 금지
    Derived,
    /// (3) @scope
    Scope,
    /// (4) 슬라이드 글자 크기
    Slide,
    /// (5) 어휘 밖 group
    Group,
}

pub(crate) fn problems(ts: &Themes) -> Vec<(ThemeCheck, Vec<u8>)> {
    let mut names: Vec<Vec<u8>> = ts.list().into_iter().map(|i| i.name).collect();
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let Some(th) = std::str::from_utf8(&name).ok().and_then(|n| ts.get(n)) else {
            let why = ts.broken(&name).unwrap_or_default();
            out.push((ThemeCheck::Theme, cat![name, ": 쓸 수 없는 테마 — ", why]));
            continue;
        };
        if !th.group_warning().is_empty() {
            out.push((ThemeCheck::Group, cat![name, ": ", th.group_warning()]));
        }
        out.extend(derived_problems(th).into_iter().map(|p| (ThemeCheck::Derived, p.into_bytes())));
        if !contains(&th.style_sheet(CssMode::default()), "@scope (.page) {\n/* ---- ") {
            out.push((ThemeCheck::Scope, cat![name, ": 테마 CSS 가 @scope 안에 있지 않음"]));
        }
        // th.css 는 불러올 때 거른 꼴이고 물려받은 테마의 규칙도 든다 — 줄 번호는 th.css 안의 위치다. theme.css 가 없는 테마는 슬라이드 규칙도 없다
        if !th.css.is_empty() {
            out.extend(slide_guard_problems(&th.css).into_iter().map(|p| (ThemeCheck::Slide, cat![name, ": ", p])));
        }
    }
    out
}

/// 옛 WebKit 은 상대 색을 모른다. 내장 테마는 정적 값(tokens)을 쓰고, 지원하는 엔진만 식(derived)으로 덮는다. 내장 테마의 강조색은 고정이므로 정적
/// 값은 그 강조색으로 계산한 식의 값과 같아야 한다(어느 엔진에서나 같은 PDF). tokens 에는 상대 색 식이 없어야 한다(옛 엔진에서 무효가 된다).
fn derived_problems(th: &Theme) -> Vec<String> {
    let vals: BTreeMap<String, String> = th.tokens.iter().cloned().collect();
    let mut out = Vec::new();
    for (k, expr) in &th.derived {
        let have = vals.get(k).map_or("", String::as_str);
        match eval_rel_color(expr, &vals) {
            Err(e) => out.push(format!("{}: {k}: {e}", th.name)),
            Ok(got) if !equal_fold(got.as_bytes(), have) => {
                out.push(format!("{}: {k} 의 정적 값 {have} ≠ 식의 값 {got} ({expr})", th.name));
            }
            Ok(_) => {}
        }
    }
    for (k, _) in th.tokens.iter().filter(|(_, v)| v.contains("from ")) {
        out.push(format!("{}: tokens 의 {k} 에 상대 색 식 — derived 로 옮겨라", th.name));
    }
    out
}

// ---- 슬라이드 글자 배율 가드 ----
// base.css 와 내장 테마의 슬라이드 전용 요소(표지 .sc-*·구역 .ss-*·슬라이드 머리/바닥 .slide-*)는 font-size 가 --slide-scale 배율을 받아야 한다.
// 테마의 고정 pt 선언이 calc 를 덮쳐 누락이 거듭 나왔으므로(grep 은 여러 줄 선언을 놓쳤다) 규칙 단위로 읽어 막는다. 해석을 줄이고 **허용 꼴만
// 통과**시킨다(거짓 통과를 없애고 거짓 실패를 감수 — 대상은 우리가 관리하는 내장 CSS 다). 쪽 문서와 함께 쓰는 본문 서식(:::result·절차
// 번호·결재란·서명 — 선택자에 슬라이드 전용 표식이 없다)는 배율 약속 밖이다.

/// CSS 한 벌의 가드 결과다. 파싱 실패는 곧 문제, 검사한 슬라이드 규칙이 0개여도 문제다(파서가 규칙을 통째로 놓쳤는지 보인다). 문장은 "<줄>행
/// <선택자> { … } — …" 꼴이다(줄은 css 안의 근사 위치). 이 검사는 내장 테마·base.css 에서 흔히 쓰는 꼴의 회귀를 잡는다(완전한 CSS 해석기가 아니다).
pub(crate) fn slide_guard_problems(css: &[u8]) -> Vec<Vec<u8>> {
    let stripped = strip_css_comments(css);
    let rules = match slide_css_rules(&stripped) {
        Ok(r) => r,
        Err(e) => return vec![cat!["CSS 파싱 실패: ", e]],
    };
    let mut out = Vec::new();
    let mut n = 0;
    for r in rules {
        if let Some(msg) = slide_guard_rule_err(&r) {
            let first = trim_space(cut(r.prelude, ",").map_or(r.prelude, |(a, _)| a));
            let line = 1 + index(css, first).map_or(0, |at| count(&css[..at], "\n")); // 원본 줄 근사
            out.push(cat![format!("{line}행 "), msg]);
        }
        n += usize::from(slide_selector_pieces(r.prelude).into_iter().any(slide_guard_checked));
    }
    if n == 0 {
        out.push("검사한 슬라이드 규칙이 0개 — 파서가 규칙을 놓쳤을 수 있다".into());
    }
    out
}

/// 배율 검사에서 빼는 관리 표시. 조각 전체가 정확히 일치해야 예외다(부분 일치로 두면 :not(.sc-class) 같은 반례가 새어 들어간다). 지금 내장 CSS 가
/// 실제로 고르는 선택자: 표지 분류 표시(대외비 등), 슬라이드 바닥글, 바닥글 쪽번호·왼쪽 칸(조직명·로고)·로고.
const SLIDE_SCALE_FIXED_SEL: [&[u8]; 5] = [b".sc-class", b".slide-foot", b".sf-num", b".sf-left", b".sf-logo"];

/// 슬라이드에만 있는 요소 표식. 이 조각의 font-size 는 배율과 곱해져야 한다.
const SLIDE_SEL_MARK: [&str; 4] = [".sc-", ".ss-", ".slide-", ".page.slide"];

/// 안으로 들어가는 @묶음 이름(소문자). 안에 규칙을 담는 @묶음 중 이 목록에 없는 이름은 파싱 실패로 본다(조용히 건너뛰지 않는다). 리프
/// @규칙(@font-face·@counter-style 등)은 이 목록과 무관하게 선언 블록으로 검사한다.
const NEST_AT_RULES: [&[u8]; 6] = [b"media", b"supports", b"scope", b"layer", b"container", b"keyframes"];

/// 리프 규칙(선언 블록)만 남긴다. 주석은 미리 지운 것을 받는다. @묶음은 [`at_name`] 이 뽑은 이름(소문자)으로 식별한다 — " @media\nprint"·"@MEDIA"·
/// "@supports(…" 같은 표기 변형을 ASCII 공백 자르기로는 못 얻는다. 겹친 묶음은 스택으로 들른다.
pub(crate) fn slide_css_rules(css: &[u8]) -> Result<Vec<CssBlock<'_>>, Vec<u8>> {
    let mut out = Vec::new();
    let mut open = vec![split_css_blocks(css)?.into_iter()];
    while let Some(blocks) = open.last_mut() {
        let Some(b) = blocks.next() else {
            open.pop();
            continue;
        };
        if b.statement {
            continue;
        }
        let pre = trim_space(b.prelude);
        if pre.starts_with(b"@") {
            let name = at_name(pre).to_ascii_lowercase();
            if NEST_AT_RULES.contains(&name.as_slice()) {
                open.push(split_css_blocks(b.body)?.into_iter());
                continue;
            }
            if has_rule_blocks(b.body) {
                return Err(cat!["지원하지 않는 @묶음 @", name]);
            }
        }
        out.push(b);
    }
    Ok(out)
}

/// css 안에 리프가 아닌 규칙 블록이 하나라도 있는지(@font-face 같은 리프 선언과 가른다). 못 가르는 것도 규칙이 있는 것으로 본다 — 조용히 통과시키지
/// 않는다.
fn has_rule_blocks(css: &[u8]) -> bool {
    split_css_blocks(css).map_or(true, |bs| bs.iter().any(|b| !b.statement))
}

/// 선택자 목록을 괄호 바깥(깊이 0)의 쉼표로만 나눈다 — :is(a, b)·[a=b, c] 안의 쉼표는 조각을 가르지 않는다.
pub(crate) fn slide_selector_pieces(sel: &[u8]) -> Vec<&[u8]> {
    let mut depth = 0;
    let comma = |&c: &u8| {
        depth += i32::from(matches!(c, b'(' | b'[')) - i32::from(matches!(c, b')' | b']'));
        c == b',' && depth == 0
    };
    sel.split(comma).map(trim_space).collect()
}

/// 선택자 조각이 검사 대상인지 — 슬라이드 전용 표식이 있고 관리 표시 예외(정확 일치)가 아니다.
fn slide_guard_checked(piece: &[u8]) -> bool {
    SLIDE_SEL_MARK.iter().any(|m| contains(piece, m)) && !SLIDE_SCALE_FIXED_SEL.contains(&piece)
}

macro_rules! num {
    () => {
        r"-?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)"
    };
}

static FS_SIMPLE: LazyLock<Regex> = LazyLock::new(|| re(concat!("^(?:", num!(), "em|", num!(), "%|inherit)$")));
static FS_LENGTH: LazyLock<Regex> = LazyLock::new(|| re(concat!("^(?:", num!(), r"pt|var\(--slide-[a-z0-9-]+-size\))$")));
static FS_BARE: LazyLock<Regex> = LazyLock::new(|| re(concat!("^", num!(), "$")));

/// font-size 값이 배율 허용 꼴인지. !important 떼고 공백을 없애 정규화한 뒤, 이 꼴만 통과한다(rem·var 단독·덧셈 calc 등 알 수 없는 꼴은 전부 실패):
///
/// ```text
/// calc(<수>pt * var(--slide-scale))                        calc(104pt * var(--slide-scale))
/// calc(var(--slide-*-size) * <수…> * var(--slide-scale))   calc(var(--slide-title-size) * 0.86 * var(--slide-scale))
/// <수>em · <수>% · inherit
/// ```
///
/// 배율 자리에는 본문 배율 꼴 `var(--slide-body-scale, var(--slide-scale))`(장 배율이 있으면 그것, 없으면 문서 배율 — 본문 안 요소용)도 받는다. 대체값
/// 없는 `var(--slide-body-scale)` 는 받지 않는다(장 배율이 없는 장에서 값이 비어 font-size 가 통째로 무효가 된다). calc 의 곱셈 인수는 길이(pt
/// 수·size 토큰) 정확히 하나, 배율 정확히 하나, 나머지는 무차원 수만 — 길이가 없으면(단위 없는 font-size)·길이가 둘이면·배율이 중복되면(제곱)
/// 실패. 사용자 정의 속성은 대소문자를 가린다.
fn slide_font_size_ok(v: &[u8]) -> bool {
    let v = fields(v).concat();
    let v = v.strip_suffix(b"!important").unwrap_or(&v);
    if FS_SIMPLE.is_match(v) {
        return true;
    }
    let Some(inner) = v.strip_prefix(b"calc(").and_then(|v| v.strip_suffix(b")")).filter(|i| !i.is_empty()) else {
        return false;
    };
    let (mut length, mut scale) = (0, 0);
    for term in inner.split(|&c| c == b'*') {
        match term {
            b"var(--slide-scale)" | b"var(--slide-body-scale,var(--slide-scale))" => scale += 1,
            _ if FS_LENGTH.is_match(term) => length += 1,
            _ if FS_BARE.is_match(term) => {} // 무차원 수(0.86 같은 보정) — 개수 제한 없음
            _ => return false,
        }
    }
    length == 1 && scale == 1
}

/// 규칙 하나의 검사 결과. font 단축 속성은 슬라이드 규칙에서 금지한다.
fn slide_guard_rule_err(r: &CssBlock) -> Option<Vec<u8>> {
    for piece in slide_selector_pieces(r.prelude).into_iter().filter(|p| slide_guard_checked(p)) {
        for decl in r.body.split(|&c| c == b';') {
            let Some((k, v)) = cut(decl, ":") else { continue };
            let shown = trim_space(v);
            match to_lower(trim_space(k)).as_slice() {
                b"font" => return Some(cat![piece, " { font: ", shown, " } — font 단축 속성은 금지(font-size 를 따로)"]),
                b"font-size" if !slide_font_size_ok(v) => {
                    let why = " } — calc(Npt * var(--slide-scale))·em·퍼센트·inherit 꼴만";
                    return Some(cat![piece, " { font-size: ", shown, why]);
                }
                _ => {}
            }
        }
    }
    None
}

/// 테마 CSS 한 벌에서 .page 로 시작하는 규칙을 찾는다. 테마 CSS 는 @scope (.page) 안에 들어가고, 그 안의 선택자는 :scope 뿌리의 자손으로 읽히므로
/// .page.slide .x 는 「.page 안의 또 다른 .page.slide」 를 찾아 아무것도 고르지 못한다. 꼴마다 다른 모양은 그 안 요소(.slide-head·.page-body …)로 시작해
/// 고른다. [`builtin_theme_problems`] 에는 넣지 않았다 — 앱이 더한 테마에 같은 꼴이 있어 그 판단은 따로 한다.
#[cfg(test)]
fn page_root_problems(css: &[u8]) -> Vec<String> {
    let stripped = strip_css_comments(css);
    let rules = match slide_css_rules(&stripped) {
        Ok(r) => r,
        Err(e) => return vec![format!("CSS 파싱 실패: {}", String::from_utf8_lossy(&e))],
    };
    // 쪽 상자(.page) 자신으로 시작하는가(.page-body 같은 다른 이름은 아니다)
    let root = |p: &&[u8]| {
        p.strip_prefix(b".page")
            .is_some_and(|r| r.first().is_none_or(|&c| !matches!(c, b'-' | b'_') && !c.is_ascii_alphanumeric()))
    };
    let rules = rules.iter().filter(|r| !trim_space(r.prelude).starts_with(b"@")); // @font-face 같은 리프 @규칙
    rules
        .flat_map(|r| slide_selector_pieces(r.prelude).into_iter().filter(root))
        .map(|p| {
            let why = "@scope (.page) 안에서 .page 로 시작하는 선택자는 아무것도 고르지 못한다";
            format!("{} — {why}", String::from_utf8_lossy(p))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_size_values() {
        for ok in [
            "calc(104pt * var(--slide-scale))",
            "calc(13pt*var(--slide-scale))",
            "calc(var(--slide-title-size) * 0.86 * var(--slide-scale))",
            "calc(var(--slide-cover-size)*var(--slide-scale))",
            "calc(var(--slide-section-size) * 1.5 * var(--slide-scale))",
            "0.88em",
            "1em",
            ".5em",
            "50%",
            "inherit",
            "calc(13pt * var(--slide-scale)) !important",
            "calc(13pt * var(--slide-body-scale, var(--slide-scale)))",
            "calc(var(--slide-table-size) * 1.3 * var(--slide-body-scale,var(--slide-scale)))",
        ] {
            assert!(slide_font_size_ok(ok.as_bytes()), "{ok}");
        }
        for bad in [
            "44pt",
            "44PT",
            "3rem",
            "1.2rem",
            "14px",
            // var 하나뿐이면 참조한 값이 고정일 수 있다
            "var(--fixed-size)",
            "var(--slide-section-size)",
            "calc(44pt + 0pt * var(--slide-scale))",
            "calc(44pt * 2)",
            "calc(var(--slide-scale))",
            "calc(44pt * var(--slide-scale) * var(--slide-scale))",
            "calc(2 * var(--slide-scale))",
            "calc(44pt * 2pt * var(--slide-scale))",
            "44pt !important",
            "larger",
            "",
            "calc(13pt * var(--slide-body-scale))",
            "calc(13pt * var(--slide-body-scale, 0.9))",
            "calc(13pt * var(--slide-body-scale, var(--slide-scale)) * var(--slide-scale))",
        ] {
            assert!(!slide_font_size_ok(bad.as_bytes()), "{bad}");
        }
    }

    #[test]
    fn checked_selectors() {
        // 예외는 정확히 일치할 때만이다
        for s in [".sc-class", ".slide-foot", ".sf-num", ".sf-left", ".sf-logo", ".result", "p"] {
            assert!(!slide_guard_checked(s.as_bytes()), "{s}");
        }
        for s in [
            ".ss-num:not(.sc-class)",
            ".slide-foot + .slide-head",
            ".ss-num:is(.sc-class, .other)",
            ".sc-class .sc-title",
            ".ss-num",
            ".sc-title",
            ".slide-title",
        ] {
            assert!(slide_guard_checked(s.as_bytes()), "{s}");
        }
    }

    #[test]
    fn guarded_rules() {
        let bad = |css: &str| slide_css_rules(css.as_bytes()).unwrap().iter().any(|r| slide_guard_rule_err(r).is_some());
        for css in [
            ".ss-num { font: 700 44pt sans-serif; }",
            ".ss-num { FONT-SIZE: 44pt; }",
            ".ss-num { font-size: 44pt; }",
            // 글자열의 { 를 중첩으로 보면 통째로 놓친다
            r#".ss-num::before { content: "{"; font-size: 44pt; }"#,
            "@media print { .sc-title { font-size: 40pt; } }",
            ".ss-num:not(.sc-class) { font-size: 44pt; }",
            ".slide-foot + .slide-head { font-size: 44pt; }",
        ] {
            assert!(bad(css), "{css}");
        }
        for css in [
            ".page-body .ss-num { color: var(--ink); font-size: calc(104pt * var(--slide-scale)); }",
            ".sc-class { margin-left: auto; font-size: 10pt; }",
            ".slide-foot { position: absolute; font-size: 11pt; }",
            ".slide-title .slide-cont { font-size: 0.55em; }",
            ".result { font-size: 9.6pt; }",
            ":where(.page.slide .page-body ul ul) { font-size: 0.88em; }",
            "@MEDIA print { .ss-num { font-size: calc(44pt * var(--slide-scale)); } }",
            "@media\nprint { .ss-num { font-size: calc(44pt * var(--slide-scale)); } }",
            "@supports(display: grid) { .sc-title { font-size: calc(40pt * var(--slide-scale)); } }",
            "@keyframes demo-x { from { opacity: 0; } }",
        ] {
            assert!(!bad(css), "{css}");
        }
        // 깨진 CSS 와, 안에 규칙이 있는 모르는 @묶음
        assert!(slide_css_rules(b".ss-num { font-size: 44pt;").is_err());
        assert!(slide_css_rules(b"@document url(x) { .ss-num { font-size: 44pt; } }").is_err());
    }

    /// 내장 테마의 규칙은 `.page` 로 시작하지 않는다 — `@scope (.page)` 안에서는 그런 선택자가 죽는다.
    #[test]
    fn no_page_root() {
        for t in crate::builtin_themes().unwrap().by_name.values() {
            assert_eq!(page_root_problems(&t.css), [""; 0], "{}", t.name);
        }
        for (css, want) in [
            (".page.slide .x { color: red }", 1),
            ("@media print { .page .x, .y { color: red } }", 1),
            (".page { color: red }", 1),
            (".page-body .x, .slide-head .x { color: red }", 0),
            (".pages .x { color: red } .slide-deco::before { }", 0),
            ("@font-face { font-family: x; src: url(a.woff2) }", 0),
            // 맨 앞이 아니면 자손의 뜻이 다르다 — 검사 밖
            (".x :is(.page.slide, .y) { color: red }", 0),
        ] {
            assert_eq!(page_root_problems(css.as_bytes()).len(), want, "{css}");
        }
    }
}
