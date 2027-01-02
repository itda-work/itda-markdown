//! 구문 강조 렉서는 모두 여기의 등록부에서 찾고 [`highlight_tokens`] 로 돌린다.
//!
//! Go 판은 렉서가 panic 하면 되돌리고 색 없이 그린다. `highlight` 크레이트는 chroma 가 panic 하는 자리(규칙에 없는 상태, 빈 더미에서
//! 내리기 등)와 제자리에서 끝없이 도는 자리에서 [`highlight::Error`] 를 돌려주므로, 여기서는 그 오류가 곧 되돌린 panic 이다.

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use highlight::{Lexer, Registry, Token, TokenType, go_lower};

use crate::gotext::{replace_all, rune_count};

pub(crate) const MAX_HIGHLIGHT_BLOCK_BYTES: usize = 64 << 10;
pub(crate) const MAX_HIGHLIGHT_BLOCK_LINES: usize = 1000;
pub(crate) const MAX_HIGHLIGHT_DOC_BYTES: usize = 256 << 10;
/// 블록 하나를 나누는 시간의 상한. 크기 상한 안에서도 걸리는 시간이 글 길이의 세제곱으로 느는 렉서가 있다 — `objectpascal` 은 `1`
/// 2,400자에 2초쯤 걸린다. 보통 코드는 64KiB 도 0.5초 안이다.
/// 정규식 하나를 도중에 끊지는 못한다 — 같은 글 65,000자는 3.9초에 그만둔다.
const HIGHLIGHT_TIMEOUT: Duration = Duration::from_secs(2);

/// 색칠하지 않는 chroma 렉서의 이름이다 — chroma v2.23.1 에서 짧은 글로 끝나지 않거나 panic 한다.
/// 이 언어의 코드 블록은 모르는 언어처럼 색 없이 그린다.
const HIGHLIGHT_OFF: [&str; 8] = [
    "Jungle",      // `a {` — 끝나지 않는다
    "JSONata",     // `/* a` — 끝나지 않는다
    "SquidConf",   // `::T` — 끝나지 않는다
    "Standard ML", // `exception` — 끝나지 않는다
    "Raku",        // `=begin pod` — panic
    "YANG",        // `/* a /* b */ */` — 규칙에 없는 상태로 가 panic
    "SourcePawn",  // `가 f() {` — 규칙에 없는 상태로 가 panic
    "PSL",         // `#WARN` — 규칙에 없는 상태로 가 panic
];

/// [`HIGHLIGHT_OFF`] 를 뺀 렉서 등록부다. 안쪽 언어도 여기서 찾으므로 rst·HTTP·markdown·org 의 안쪽 블록에서도 빠진다. HTTP 는 본문까지
/// 나눈다(chroma 의 것은 본문을 잃는다).
pub(crate) fn highlight_lexers() -> &'static Registry {
    #[cfg(test)]
    if tests::nothing_off() {
        return tests::all_lexers();
    }
    static REGISTRY: LazyLock<Registry> = LazyLock::new(|| Registry::without(&HIGHLIGHT_OFF));
    &REGISTRY
}

fn lower_names(lexers: impl Iterator<Item = Lexer>) -> HashSet<String> {
    lexers.flat_map(|l| std::iter::once(l.name()).chain(l.aliases().iter().copied())).map(go_lower).collect()
}

/// [`HIGHLIGHT_OFF`] 렉서의 이름·별칭(소문자)인지다. 판서가 이 이름을 받으면 다른 언어로 추정하지 않는다(wbformat.rs `wb_lexer`).
pub(crate) fn highlight_off_name(name: &str) -> bool {
    #[cfg(test)]
    if tests::nothing_off() {
        return false;
    }
    static NAMES: LazyLock<HashSet<String>> =
        LazyLock::new(|| lower_names(highlight::lexers().filter(|l| HIGHLIGHT_OFF.contains(&l.name()))));
    NAMES.contains(name)
}

/// 색칠하는 언어의 이름·별칭(소문자)인지다.
pub(crate) fn highlight_language(name: &str) -> bool {
    #[cfg(test)]
    if tests::nothing_off() {
        return tests::all_lexers().get(name).is_some();
    }
    static NAMES: LazyLock<HashSet<String>> = LazyLock::new(|| {
        let mut names = lower_names(highlight_lexers().lexers());
        names.insert("yml".to_owned()); // YAML 파일 확장자
        names
    });
    NAMES.contains(name)
}

/// text 를 렉서 lx 로 나눈다. 토큰 글자를 이은 것이 text 와 다르거나(chroma 에는 글자를 빼거나 더하는 렉서가 있다) 렉서가 오류를 내거나
/// [`HIGHLIGHT_TIMEOUT`] 을 넘기거나 제자리걸음을 하면 `None` 이다 — 부르는 쪽은 색 없이 그린다.
///
/// 봐주는 차이는 chroma 가 설정대로 하는 둘뿐이다: CRLF·CR 을 LF 로 바꾸는 것, 줄바꿈으로 끝나지 않는 글의 끝에 줄바꿈 하나를 더하는 것.
/// 빈 토큰이 글자 수 + 1024 개보다 많이 잇달아 나오면 제자리걸음으로 본다.
pub(crate) fn highlight_tokens(lx: Lexer, text: &[u8]) -> Option<Vec<Token>> {
    // 깨진 바이트는 토큰에 U+FFFD 로 나와 원문과 늘 어긋난다
    std::str::from_utf8(text).ok()?;
    lx.tokenise_within(text, HIGHLIGHT_TIMEOUT).ok().filter(|tokens| keeps_text(tokens.iter().map(|t| t.text.as_str()), text))
}

/// 토큰 글자들을 이은 것이 원문 text 와 같고(위의 봐주는 차이 둘은 빼고) 제자리걸음이 아닌지다.
fn keeps_text<'a>(tokens: impl Iterator<Item = &'a str>, text: &[u8]) -> bool {
    let mut want = replace_all(&replace_all(text, "\r\n", "\n"), "\r", "\n");
    let added = !want.ends_with(b"\n"); // 렉서가 끝 줄바꿈을 더해도 된다
    if added {
        want.push(b'\n');
    }
    let mut rest = &want[..]; // 아직 토큰으로 나오지 않은 글자
    let max_empty = rune_count(text) + 1024;
    let mut empty = 0;
    for t in tokens {
        empty = if t.is_empty() { empty + 1 } else { 0 };
        match rest.strip_prefix(t.as_bytes()) {
            Some(r) if empty <= max_empty => rest = r,
            _ => return false,
        }
    }
    rest.is_empty() || added && rest == b"\n"
}

/// 토큰 종류의 짧은 분류(`hl-` 를 뗀 것)다. 색이 없는 종류면 빈 글, 분류가 없으면 `None`.
pub(crate) fn editor_token_kind(t: TokenType) -> Option<&'static str> {
    t.class()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::mdoc::{Options, render};
    use crate::wbformat::wb_format;

    thread_local!(static NOTHING_OFF: Cell<bool> = const { Cell::new(false) });

    /// 살아 있는 동안 이 스레드의 렌더와 판서가 [`HIGHLIGHT_OFF`] 의 렉서까지 돌린다 — 실패하는 렉서를 문서에 넣어 보는 길이다.
    struct NothingOff;

    impl NothingOff {
        fn new() -> Self {
            NOTHING_OFF.set(true);
            Self
        }
    }

    impl Drop for NothingOff {
        fn drop(&mut self) {
            NOTHING_OFF.set(false);
        }
    }

    pub(super) fn nothing_off() -> bool {
        NOTHING_OFF.get()
    }

    pub(super) fn all_lexers() -> &'static Registry {
        static REGISTRY: LazyLock<Registry> = LazyLock::new(|| Registry::without(&[]));
        &REGISTRY
    }

    /// 렉서가 실패하면 그 블록만 모르는 언어처럼 색 없이 그린다 — 원문이 그대로 있고, 다음 블록은 색칠한다. 편집기 토큰과 판서도 같다.
    /// HTTP 본문의 렉서가 실패할 때도 그 블록 전체가 그렇다(Go 의 `TestHighlightGuardKeepsDocument`·`TestHTTPBodyGuard`).
    #[test]
    fn failing_lexer_keeps_the_document() {
        const NEXT: &str = "```go\nvar a = 1\n```\n";
        const HEAD: &str = "HTTP/1.1 200 OK\nContent-Type: ";
        let _on = NothingOff::new();
        let draw = |src: &str| {
            let r = render(src.as_bytes(), &Options::default()).unwrap();
            (String::from_utf8(r.html).unwrap(), r.editor_tokens)
        };
        let next = draw(NEXT).0;
        let colored = &next[next.find("<code").unwrap()..];
        assert!(colored.contains("class=\"hl-"), "{colored}");
        for (lang, bad) in [
            ("sourcepawn", "가 f() {\n  <b> & \"둘째\"\n}\n".to_owned()),
            ("yang", "/* a /* b */ */\n<b> 둘째\n".to_owned()),
            ("psl", "#WARN\n<b> 둘째\n".to_owned()),
            ("http", format!("{HEAD}text/x-sourcepawn\n\n가 f() {{\n  <b> 둘째\n}}\n")),
            ("http", format!("{HEAD}application/yang\n\n/* a /* b */ */\n<b> 둘째\n")),
        ] {
            assert!(highlight_lexers().get(lang).unwrap().tokenise(bad.as_bytes()).is_err(), "{lang}: 실패하는 글이 아님");
            let page = |lang: &str| draw(&format!("```{lang} {{2}}\n{bad}```\n\n{NEXT}"));
            let (html, blocks) = page(lang);
            assert_eq!(html, page("no-such-lang").0.replace("no-such-lang", lang), "{lang}: 모르는 언어와 다름");

            let (first, rest) = html.split_once("</code>").unwrap();
            assert!(!first.contains("class=\"hl-") && rest.ends_with(colored), "{lang}: {html}");
            let shown = testkit::re("<[^>]*>").replace_all(first, "");
            let shown = shown.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
            assert_eq!(shown, bad, "{lang}: 원문이 그대로 있지 않음");

            assert_eq!(blocks.len(), 2, "{lang}");
            assert!(blocks[0].tokens.is_empty() && !blocks[1].tokens.is_empty(), "{lang}: {blocks:?}");
            assert_eq!(wb_format("code", lang.as_bytes(), bad.as_bytes()).unwrap().spans, [], "{lang}: 판서");
        }
    }

    /// 시간 상한을 넘는 블록은 색 없이 그리고, 다음 블록은 색칠한다(itda-docs#121 결정 8).
    #[test]
    fn slow_block_is_plain() {
        let bad = "1".repeat(6000);
        let start = std::time::Instant::now();
        let r =
            render(format!("```objectpascal\n{bad}\n```\n\n```go\nvar a = 1\n```\n").as_bytes(), &Options::default()).unwrap();
        let took = start.elapsed();
        assert!(took >= HIGHLIGHT_TIMEOUT && took < 5 * HIGHLIGHT_TIMEOUT, "{took:?}");
        let html = String::from_utf8(r.html).unwrap();
        let (first, rest) = html.split_once("</code>").unwrap();
        assert!(first.contains(&bad) && !first.contains("class=\"hl-") && rest.contains("class=\"hl-"), "{html}");
    }

    #[test]
    fn off_languages_are_unknown() {
        for name in HIGHLIGHT_OFF {
            let lx = highlight::lexers().find(|l| l.name() == name).expect(name);
            for n in std::iter::once(name).chain(lx.aliases().iter().copied()) {
                let n = go_lower(n);
                assert!(highlight_off_name(&n) && !highlight_language(&n), "{n}");
                assert_eq!(highlight_lexers().get(&n), None, "{n}");
            }
        }
        assert!(highlight_language("yml") && highlight_language("go") && !highlight_off_name("go"));
    }

    fn joined(name: &str, text: &str) -> Option<String> {
        let tokens = highlight_tokens(highlight_lexers().get(name).expect(name), text.as_bytes())?;
        Some(tokens.iter().map(|t| t.text.as_str()).collect())
    }

    /// 다른 언어로 넘어가는 렉서의 안쪽에서도 뺀 언어는 돌지 않는다. HTTP 는 본문까지 나온다.
    #[test]
    fn inner_languages() {
        for text in ["```jungle\na {\n```\n", "```raku\n=begin pod\n```\n", "```yang\n/* a /* b */ */\n```\n"] {
            assert_eq!(joined("markdown", text).as_deref(), Some(text));
        }
        let http = "HTTP/1.1 200 OK\nContent-Type: application/json\n\n{\"a\": 1}\n";
        assert_eq!(joined("http", http).as_deref(), Some(http));
    }

    /// Go 의 `TestHighlightTokensText`. 봐주는 차이는 줄바꿈 꼴과, 줄바꿈으로 끝나지 않는 글에 더한 끝 줄바꿈뿐이다.
    #[test]
    fn tokens_keep_the_text() {
        let cases: [(&[u8], &[&str], bool); 17] = [
            ("가 😀\n".as_bytes(), &["가 ", "", "😀\n"], true),
            (b"a\r\nb\rc\r\n", &["a\nb", "\nc\n"], true),
            (b"a", &["a"], true),
            (b"a", &["a\n"], true),
            (b"a", &["a", "\n"], true),
            (b"", &[], true),
            (b"", &["\n"], true),
            (b"a", &["a\n\n"], false),
            (b"a", &["a", "\n", "\n"], false),
            (b"a\n", &["a"], false),     // 원문의 끝 줄바꿈이 사라졌다
            (b"a\n", &["a\n\n"], false), // 이미 줄바꿈으로 끝난다
            (b"a\r\n", &["a\r\n"], false),
            (b"ab", &["a"], false),
            (b"ab", &[], false),
            (b"ab", &["b", "a"], false),
            (b"a b\n", &["a\n", " b\n"], false),
            (b"a\xffb\n", &["a\u{fffd}b\n"], false), // 깨진 UTF-8 을 바꾼 것도 봐주지 않는다
        ];
        for (text, tokens, ok) in cases {
            assert_eq!(keeps_text(tokens.iter().copied(), text), ok, "{text:?} → {tokens:?}");
        }
        // 제자리걸음으로 보는 기준의 바로 안쪽과 바깥쪽: 빈 토큰 글자 수 + 1024 개
        let empties = |n| keeps_text(std::iter::repeat_n("", n).chain(["가나다"]), "가나다".as_bytes());
        assert!(empties(1024 + 3) && !empties(1024 + 4));
    }

    /// Go 의 `TestHighlightLexersShortText`. 남은 렉서 모두가 짧은 깨진 글을 끝까지 나눈다.
    #[test]
    fn every_lexer_takes_short_text() {
        let texts = [
            "a {",
            "/* a",
            "::T",
            "=begin pod\n",
            "/* a /* b */ */",
            "가 f() {\n",
            "exception\n",
            "#WARN\n",
            "'",
            "\"a",
            "`",
            "{",
            "}",
            "(",
            ")",
            "[",
            "]",
            "<",
            "<a b=\"",
            "<?php $a = \"{$",
            "<%",
            "{{",
            "{%",
            "${",
            "#{",
            "\\",
            "/",
            "/a",
            "//",
            "#",
            "#if a\n",
            "--",
            "(*",
            "{-",
            "|",
            "<<E\n",
            "\"\"\"",
            "'''",
            "```a\n",
            "$",
            "@",
            "%",
            "&",
            "~",
            ":",
            ";",
            "=",
            "!",
            "?",
            "*",
            "0x",
            "1.",
            "a:b",
            "a = b\n",
            "[a]\n",
            "a\n\n  b",
            "\n",
            "\t",
            "\x00",
            "\x1a",
            "\u{2028}",
            "가",
            "😀",
            "İ",
            "if a then",
            "end",
            "begin",
            "function f(",
            "class A",
            "import a",
            "let x =",
            "fun f",
            "sig",
            "type a =",
        ];
        for lx in highlight_lexers().lexers() {
            for text in texts {
                assert!(highlight_tokens(lx, text.as_bytes()).is_some(), "{lx:?}: {text:?}");
            }
        }
    }

    #[test]
    fn line_ends_and_bytes() {
        assert_eq!(joined("go", "a\r\nb\rc").as_deref(), Some("a\nb\nc")); // Go 판의 답
        assert!(highlight_tokens(highlight_lexers().get("go").unwrap(), b"a\xff").is_none());
    }
}
