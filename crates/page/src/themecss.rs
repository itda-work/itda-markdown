//! 테마 CSS 검사와 가두기. 테마 CSS 는 남이 쓴 파일이다(사용자 테마 폴더). 막는 것:
//!
//! - 밖으로 나가는 요청: @import, assets/ 밖·원격 url(), 글자로 주소를 받는 함수(image-set("…")·src("…") 등). 문서 창의 CSP 가 2차로 막지만,
//!   거부해야 테마를 쓴 사람이 고친다.
//! - 스크립트 흔적: `expression(`·`javascript:`·`behavior:`·`-moz-binding`.
//! - 창 틀 꾸미기: 테마 규칙은 @scope (.page) 안에 들어가 쪽 상자 안의 요소에만 맞는다. 그 밖을 노리는 선택자(html·body·:root·:host)와
//!   가두기를 벗어나는 표기(:scope·맨 위의 &)는 아무것도 바꾸지 못하지만, 거부해서 "창 틀은 꾸밀 수 없다" 를 알린다. 쪽 상자 밖에 둘 수밖에
//!   없는 @font-face 만 꺼내 따로 낸다.
//! - 전역 이름을 만드는 at 규칙(@page·@layer·@keyframes·@property·@counter-style·@namespace 등). @media·@supports 만 받는다.
//!
//! 해석은 CSS 를 문법대로 다 읽지 않는다. 글자열·주석·괄호를 따라 맨 위 블록을 가르는 데까지만 한다 — 가두기의 근거는 이 해석이 아니라
//! @scope 이고, 해석은 거부 이유를 알려 주는 몫이다.
//!
//! 정규식은 Go 의 것과 같은 글을 잡아야 한다. 다른 곳은 셋이다: Go 의 `\s` 에는 `\v` 가 없고, Go 의 `(?i)` 는 `s`·`k` 에 `ſ`·`K`(U+212A)도
//! 접으며, Go 는 글자 단위로 본다(깨진 바이트는 한 글자).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, OnceLock};

use mdoc::gotext::{clip_runes, contains, cut, fields, index, quote, to_lower, trim, trim_left, trim_space};
use regex::bytes::{Captures, Regex};

use crate::cat;
use crate::gopath::{base, ext};
use crate::theme::{ThemeAsset, theme_rel_path, theme_url, with_rev};

const MAX_THEME_CSS: usize = 256 << 10;

pub(crate) fn re(s: &str) -> Regex {
    Regex::new(s).unwrap_or_else(|e| panic!("정규식 {s}: {e}"))
}

static CSS_URL: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i-u)url\([\t\n\f\r ]*(?:"([^"]*)"|'([^']*)'|([^)\t\n\f\r ]*))[\t\n\f\r ]*\)"#));

/// 글자로 주소를 받는 함수: image-set("a.png" 1x), src("…"), image("…"), cross-fade(…) 등. url() 처럼 바꿔 줄 수 없어 거부한다.
static URL_LIKE_FUNC: LazyLock<Regex> = LazyLock::new(|| {
    re("(?:^|[^a-zA-Z0-9_\\-ſ\u{212A}])(?:-[wW][eE][bB][kK\u{212A}][iI][tT]-)?\
        (?:[iI][mM][aA][gG][eE]-[sSſ][eE][tT]|[iI][mM][aA][gG][eE]|[sSſ][rR][cC]|[cC][rR][oO][sSſ][sSſ]-[fF][aA][dD][eE]\
        |[eE][lL][eE][mM][eE][nN][tT]|[pP][aA][iI][nN][tT])\\(")
});

/// 창 틀을 노리는 선택자(쪽 상자 안에서는 맞는 것이 없다).
static CHROME_SEL: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i-u)(?:^|[\t\n\f\r ,>+~(])(?:html|body)(?:$|[\t\n\f\r ,>+~.#:\[),])|:root\b|:ho(?:s|\xC5\xBF)t\b"));

/// `low`(소문자로 바꾼 글)에서 처음 만난 글자로 주소를 받는 함수. 앞 글자 하나가 함께 온다.
pub(crate) fn url_like_func(low: &[u8]) -> Option<&[u8]> {
    URL_LIKE_FUNC.find(low).map(|m| m.as_bytes())
}

/// url(…) 안의 주소.
fn url_of<'a>(m: &Captures<'a>) -> &'a [u8] {
    (1..=3).find_map(|i| m.get(i)).map_or(b"", |g| g.as_bytes())
}

/// 가둘 규칙과 꺼낸 @font-face 를 낸다.
pub(crate) fn check_theme_css(
    css: &[u8],
    theme: &str,
    files: &BTreeMap<Vec<u8>, ThemeAsset>,
    rev: i64,
) -> Result<(Vec<u8>, Vec<u8>), Vec<u8>> {
    if css.len() > MAX_THEME_CSS {
        return Err(format!("너무 큼({}KB 넘음)", MAX_THEME_CSS >> 10).into());
    }
    if css.contains(&0) {
        return Err("NUL 글자가 있음".into());
    }
    let css = strip_css_comments(css);
    let low = to_lower(&css);
    for bad in ["@import", "expression(", "javascript:", "behavior:", "-moz-binding", "</style", ":scope"] {
        if contains(&low, bad) {
            return Err(match bad {
                ":scope" => ":scope 는 쓸 수 없음 — 테마 규칙은 이미 쪽(.page) 안에서만 맞는다".into(),
                _ => cat![bad, " 는 쓸 수 없음"],
            });
        }
    }
    if let Some(m) = url_like_func(&low) {
        return Err(cat![trim_left(m, b" \t\n,:;("), " 는 쓸 수 없음 — 그림·글꼴은 url(assets/…) 로만"]);
    }
    let mut bad = None; // 마지막 것이 남는다
    let css = CSS_URL.replace_all(&css, |m: &Captures| {
        let u = url_of(m);
        let full = match theme_rel_path(u) {
            Ok(p) => theme_url(theme, &p),
            Err(e) => {
                bad = Some(cat!["url(", u, "): ", e]);
                return m[0].to_vec();
            }
        };
        if !files.contains_key(&full) {
            bad = Some(cat!["url(", u, "): assets 에 없는 파일"]);
            return m[0].to_vec();
        }
        cat!["url(\"", with_rev(full, rev), "\")"]
    });
    if let Some(e) = bad {
        return Err(e);
    }
    let (mut scoped, mut fonts) = (Vec::new(), Vec::new());
    walk_css_blocks(split_css_blocks(&css)?, &mut scoped, &mut fonts)?;
    Ok((scoped, fonts))
}

/// 겹친 묶음(`@media`·`@supports`)은 스택으로 들른다 — 256KB 안에 3만 겹을 적을 수 있어, 재귀하면(Go 판) 호출 스택이 넘친다.
fn walk_css_blocks(blocks: Vec<CssBlock>, sb: &mut Vec<u8>, fb: &mut Vec<u8>) -> Result<(), Vec<u8>> {
    let mut open = vec![blocks.into_iter()];
    while let Some(blocks) = open.last_mut() {
        let Some(b) = blocks.next() else {
            open.pop();
            if !open.is_empty() {
                sb.extend(b"}\n");
            }
            continue;
        };
        let depth = open.len() - 1;
        let pre = trim_space(b.prelude);
        if pre.starts_with(b"@") {
            let name = at_name(pre).to_ascii_lowercase();
            match name.as_slice() {
                b"font-face" if depth == 0 => {
                    let ff = check_font_face(b.body).map_err(|e| cat!["@font-face: ", e])?;
                    fb.extend(cat!["@font-face {", ff, "}\n"]);
                }
                b"media" | b"supports" if !b.statement => {
                    open.push(split_css_blocks(b.body)?.into_iter());
                    sb.extend(cat![pre, " {\n"]);
                }
                b"font-face" => return Err("@font-face 는 맨 위에만 쓴다".into()),
                _ => return Err(cat!["@", name, " 는 쓸 수 없음(@media·@supports·@font-face 만)"]),
            }
            continue;
        }
        if b.statement {
            return Err(cat!["규칙 ", quote(&shorten(pre)), " 에 { } 가 없음"]);
        }
        if let Some(m) = CHROME_SEL.find(pre) {
            let what = trim(m.as_bytes(), b" \t\n,>+~().#:[]");
            return Err(cat![
                "선택자 ",
                quote(&shorten(pre)),
                ": ",
                what,
                " 는 창 틀이라 테마가 꾸밀 수 없음 — 테마 규칙은 쪽(.page) 안에만 걸린다"
            ]);
        }
        if pre.contains(&b'&') {
            let sel = quote(&shorten(pre));
            return Err(cat!["선택자 ", sel, ": 맨 위 규칙에는 & 를 쓰지 않는다(쪽 상자 자신을 고르게 된다)"]);
        }
        sb.extend(cat![pre, " {", b.body, "}\n"]);
    }
    Ok(())
}

/// @font-face 에 받는 서술자. src 는 assets 의 woff2 만(url 은 이미 앱 주소로 바뀌어 있다).
const FONT_DESCRIPTORS: [&[u8]; 11] = [
    b"font-family",
    b"src",
    b"font-weight",
    b"font-style",
    b"font-display",
    b"unicode-range",
    b"font-stretch",
    b"size-adjust",
    b"ascent-override",
    b"descent-override",
    b"line-gap-override",
];

fn check_font_face(body: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
    let mut out = Vec::new();
    let (mut family, mut has_src) = (&b""[..], false);
    for decl in split_decls(body) {
        let Some((k, v)) = cut(decl, ":") else {
            return Err(cat!["서술 ", quote(&shorten(decl)), " 를 읽지 못함"]);
        };
        let k = to_lower(trim_space(k));
        let v = trim_space(v);
        if !FONT_DESCRIPTORS.contains(&k.as_slice()) {
            return Err(cat![k, " 는 쓸 수 없음"]);
        }
        if k == b"font-family" {
            family = trim(v, b"\"' ");
            if reserved_font_families().contains(&to_lower(family)) {
                let why = " 는 앱(창 틀·기본 글꼴)이 쓰는 이름이라 쓸 수 없음 — 다른 이름을 지어라";
                return Err(cat!["글꼴 이름 ", quote(family), why]);
            }
        }
        if k == b"src" {
            has_src = true;
            let mut any = false;
            for m in CSS_URL.captures_iter(v) {
                any = true;
                let u = url_of(&m);
                let u = cut(u, "?").map_or(u, |(u, _)| u);
                if to_lower(ext::<false>(u)) != b".woff2" {
                    return Err(cat!["글꼴 ", base::<false>(u), " 는 woff2 여야 함"]);
                }
            }
            if !any {
                return Err("src 에 url(assets/….woff2) 가 없음".into());
            }
        }
        out.push(cat![k, ": ", v]);
    }
    if family.is_empty() || !has_src {
        return Err("font-family 와 src 가 있어야 함".into());
    }
    Ok(cat![" ", out.join(&b"; "[..]), "; "])
}

/// 맨 위의 규칙 하나다: `prelude { body }` 또는 `prelude;`(statement).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CssBlock<'a> {
    pub prelude: &'a [u8],
    pub body: &'a [u8],
    pub statement: bool,
}

/// CSS 를 맨 위 규칙으로 가른다. 글자열("…"·'…')·괄호 안의 { } ; 는 세지 않는다.
pub(crate) fn split_css_blocks(css: &[u8]) -> Result<Vec<CssBlock<'_>>, &'static str> {
    let mut out = Vec::new();
    let statement = |s| {
        let p = trim_space(s);
        (!p.is_empty()).then_some(CssBlock { prelude: p, body: b"", statement: true })
    };
    let (mut i, mut start) = (0, 0);
    while i < css.len() {
        match css[i] {
            b'"' | b'\'' => i = skip_string(css, i)?,
            b'(' => i = skip_parens(css, i)?,
            b';' => {
                out.extend(statement(&css[start..i]));
                i += 1;
                start = i;
            }
            b'{' => {
                let end = match_brace(css, i)?;
                out.push(CssBlock { prelude: &css[start..i], body: &css[i + 1..end], statement: false });
                i = end + 1;
                start = i;
            }
            b'}' => return Err("짝이 없는 } 가 있음"),
            _ => i += 1,
        }
    }
    out.extend(statement(&css[start..]));
    Ok(out)
}

fn match_brace(s: &[u8], open: usize) -> Result<usize, &'static str> {
    let mut depth = 0;
    let mut i = open;
    while i < s.len() {
        match s[i] {
            b'"' | b'\'' => {
                i = skip_string(s, i)?;
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err("닫히지 않은 { 가 있음")
}

fn skip_string(s: &[u8], i: usize) -> Result<usize, &'static str> {
    let mut j = i + 1;
    while j < s.len() {
        match s[j] {
            b'\\' => j += 1,
            c if c == s[i] => return Ok(j + 1),
            b'\n' => break,
            _ => {}
        }
        j += 1;
    }
    Err("닫히지 않은 글자열이 있음")
}

fn skip_parens(s: &[u8], i: usize) -> Result<usize, &'static str> {
    let mut depth = 0;
    let mut j = i;
    while j < s.len() {
        match s[j] {
            b'"' | b'\'' => {
                j = skip_string(s, j)?;
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(j + 1);
                }
            }
            b'{' | b'}' | b';' => break,
            _ => {}
        }
        j += 1;
    }
    Err("괄호 ( ) 가 닫히지 않음")
}

/// 선언 블록을 ; 로 가른다(글자열·괄호 안의 ; 는 빼고).
fn split_decls(body: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let (mut start, mut depth, mut i) = (0, 0, 0);
    while i < body.len() {
        match body[i] {
            b'"' | b'\'' => {
                if let Ok(j) = skip_string(body, i) {
                    i = j;
                    continue;
                }
            }
            b'(' => depth += 1,
            b')' => depth -= 1,
            b';' if depth == 0 => {
                out.push(trim_space(&body[start..i]));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(trim_space(&body[start..]));
    out.retain(|d| !d.is_empty());
    out
}

/// 주석을 빈칸 하나로 지운다(글자열 안의 `/*` 는 그대로 둔다). 닫히지 않은 주석이면 그 뒤를 버린다.
pub(crate) fn strip_css_comments(css: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(css.len());
    let mut i = 0;
    while i < css.len() {
        match css[i] {
            b'"' | b'\'' => {
                let Ok(j) = skip_string(css, i) else {
                    b.extend_from_slice(&css[i..]);
                    break;
                };
                b.extend_from_slice(&css[i..j]);
                i = j;
            }
            b'/' if css.get(i + 1) == Some(&b'*') => {
                let Some(end) = index(&css[i + 2..], "*/") else { break };
                i += end + 4;
                b.push(b' ');
            }
            c => {
                b.push(c);
                i += 1;
            }
        }
    }
    b
}

/// @규칙 머리에서 이름(@ 뒤의 영숫자·-)을 뽑는다.
pub(crate) fn at_name(prelude: &[u8]) -> &[u8] {
    let s = prelude.strip_prefix(b"@").unwrap_or(prelude);
    let n = s.iter().position(|&c| c != b'-' && !c.is_ascii_alphanumeric()).unwrap_or(s.len());
    &s[..n]
}

fn shorten(s: &[u8]) -> Vec<u8> {
    let s = fields(s).join(&b' ');
    match clip_runes(&s, 60) {
        Some(head) => cat![head, "…"],
        None => s,
    }
}

// ---- 창 틀이 쓰는 이름(호스트 앱 창 틀 CSS 에서 모은다 — 목록을 손으로 두면 창 틀을 고칠 때 어긋난다)

static SHELL_CSS: OnceLock<Vec<u8>> = OnceLock::new();

/// 문서를 둘러싼 앱 창 틀의 CSS 를 정한다. 거기서 쓰는 토큰·글꼴 이름은 사용자 테마가 쓰지 못한다. 정하지 않으면 창 틀이 없는 것이다. 막는
/// 이름은 처음 한 번만 모으므로 앱은 첫 테마 검사 전에 정해야 한다 — 그 뒤에 정하거나 두 번째로 정하면 듣지 않고 거짓을 돌려준다. 창 틀과
/// 무관하게 문서 층(web/base.css)의 `--font-*` 글꼴 이름과 CSS 일반 이름은 늘 막는다.
pub fn set_shell_css(css: Vec<u8>) -> bool {
    RESERVED.get().is_none() && SHELL_CSS.set(css).is_ok()
}

struct Reserved {
    tokens: BTreeSet<Vec<u8>>,
    families: BTreeSet<Vec<u8>>,
}

static RESERVED: OnceLock<Reserved> = OnceLock::new();

fn reserved() -> &'static Reserved {
    RESERVED.get_or_init(|| load_reserved(SHELL_CSS.get().map_or(b"", Vec::as_slice)))
}

fn load_reserved(shell: &[u8]) -> Reserved {
    let css = strip_css_comments(shell);
    let token = re(r"(?-u)(--[a-zA-Z0-9-]+)[\t\n\f\r ]*:");
    let tokens = token.captures_iter(&css).map(|m| m[1].to_vec()).collect();
    let mut families: BTreeSet<Vec<u8>> = [
        "pretendard",
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "ui-serif",
        "ui-sans-serif",
        "ui-monospace",
        "ui-rounded",
        "math",
        "emoji",
        "fangsong",
    ]
    .map(|f| f.as_bytes().to_vec())
    .into();
    let mut add = |css: &[u8], pattern: &str| {
        for m in re(pattern).captures_iter(css) {
            for f in m[1].split(|&c| c == b',') {
                let f = to_lower(trim(trim_space(f), b"\"'"));
                if !f.is_empty() && !f.starts_with(b"var(") && f != b"inherit" {
                    families.insert(f);
                }
            }
        }
    };
    // 창 틀의 글꼴 이름(--ui-font·font-family). 테마 @font-face 가 같은 이름을 쓰면 창 틀 글꼴이 바뀐다.
    add(&css, r"(?-u)(?:font-family|--ui-font)[\t\n\f\r ]*:[\t\n\f\r ]*([^;}]+)");
    // 문서 기본 글꼴(base.css 의 --font-* 값)과 CSS 의 일반 이름도 막는다 — 같은 이름으로 덮으면 내장 테마 모양이 몰래 바뀐다. base.css 는 창 틀이
    // 아니라 문서 층이라 창 틀 CSS 와 무관하게 늘 읽는다.
    add(&strip_css_comments(web::BASE_CSS), r"(?-u)--font-[a-z0-9-]+[\t\n\f\r ]*:[\t\n\f\r ]*([^;}]+)");
    Reserved { tokens, families }
}

pub(crate) fn reserved_tokens() -> &'static BTreeSet<Vec<u8>> {
    &reserved().tokens
}

pub(crate) fn reserved_font_families() -> &'static BTreeSet<Vec<u8>> {
    &reserved().families
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 창 틀 CSS 가 쓰는 토큰·글꼴 이름을 모은다.
    #[test]
    fn shell_names() {
        let r = load_reserved(
            b"/* --no: 1 */ :root { --bar-h : 1px; --ui-font: \"SF Pro\", Inter } .a { font-family: var(--x), 'My Font' }",
        );
        let texts = |s: &BTreeSet<Vec<u8>>| s.iter().map(|b| String::from_utf8(b.clone()).unwrap()).collect::<Vec<_>>();
        assert_eq!(texts(&r.tokens), ["--bar-h", "--ui-font"]);
        for f in ["sf pro", "inter", "my font", "pretendard", "menlo"] {
            assert!(texts(&r.families).iter().any(|g| g == f), "{f}");
        }
    }

    /// 막는 글꼴 이름을 고정한다 — 사용자 테마의 @font-face 가 같은 이름으로 기본 글꼴을 몰래 바꾸지 못한다.
    #[test]
    fn doc_font_families_reserved() {
        let want = [
            "apple sd gothic neo",
            "cambria math",
            "consolas",
            "cursive",
            "emoji",
            "fangsong",
            "fantasy",
            "malgun gothic",
            "math",
            "menlo",
            "monospace",
            "pretendard",
            "sans-serif",
            "serif",
            "sf mono",
            "stix two math",
            "system-ui",
            "ui-monospace",
            "ui-rounded",
            "ui-sans-serif",
            "ui-serif",
        ];
        assert!(load_reserved(b"").families.iter().map(Vec::as_slice).eq(want.map(str::as_bytes)));
    }

    /// Go 의 `(?i)` 는 `ſ` 와 `K` 도 접는다. 앞 글자가 이름의 이어짐이면 함수로 보지 않는다.
    #[test]
    fn folded_function_names() {
        for (s, want) in [
            ("a ſrc(", true),
            ("croſs-fade(", true),
            ("ſimage(", false),
            ("-src(", false),
            ("가src(", true),
            ("x,-webkit-image-set(", true),
            ("a-webkit-image-set(", false),
            ("src (", false),
        ] {
            assert_eq!(url_like_func(s.as_bytes()).is_some(), want, "{s}");
        }
        assert!(CHROME_SEL.is_match(":hoſt .x".as_bytes()));
        assert!(!CHROME_SEL.is_match(b":hosted"));
        assert!(!CHROME_SEL.is_match(b".x\x0bbody\x0b"));
    }
}
