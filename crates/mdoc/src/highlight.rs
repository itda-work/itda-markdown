//! 구문 강조 렉서는 모두 여기의 등록부에서 찾고 [`highlight_tokens`] 로 돌린다.
//!
//! Go 판은 렉서가 panic 하면 되돌리고 색 없이 그린다. `highlight` 크레이트는 chroma 가 panic 하는 자리(규칙에 없는 상태, 빈 더미에서
//! 내리기 등)와 제자리에서 끝없이 도는 자리에서 [`highlight::Error`] 를 돌려주므로, 여기서는 그 오류가 곧 되돌린 panic 이다.

use std::collections::HashSet;
use std::sync::LazyLock;

use highlight::{Lexer, Registry, Token, TokenType, go_lower};

use crate::gotext::{replace_all, rune_count};

pub(crate) const MAX_HIGHLIGHT_BLOCK_BYTES: usize = 64 << 10;
pub(crate) const MAX_HIGHLIGHT_BLOCK_LINES: usize = 1000;
pub(crate) const MAX_HIGHLIGHT_DOC_BYTES: usize = 256 << 10;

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
    static REGISTRY: LazyLock<Registry> = LazyLock::new(|| Registry::without(&HIGHLIGHT_OFF));
    &REGISTRY
}

fn lower_names(lexers: impl Iterator<Item = Lexer>) -> HashSet<String> {
    lexers.flat_map(|l| std::iter::once(l.name()).chain(l.aliases().iter().copied())).map(go_lower).collect()
}

/// [`HIGHLIGHT_OFF`] 렉서의 이름·별칭(소문자)인지다. 판서가 이 이름을 받으면 다른 언어로 추정하지 않는다(wbformat.rs `wb_lexer`).
pub(crate) fn highlight_off_name(name: &str) -> bool {
    static NAMES: LazyLock<HashSet<String>> =
        LazyLock::new(|| lower_names(highlight::lexers().filter(|l| HIGHLIGHT_OFF.contains(&l.name()))));
    NAMES.contains(name)
}

/// 색칠하는 언어의 이름·별칭(소문자)인지다.
pub(crate) fn highlight_language(name: &str) -> bool {
    static NAMES: LazyLock<HashSet<String>> = LazyLock::new(|| {
        let mut names = lower_names(highlight_lexers().lexers());
        names.insert("yml".to_owned()); // YAML 파일 확장자
        names
    });
    NAMES.contains(name)
}

/// text 를 렉서 lx 로 나눈다. 토큰 글자를 이은 것이 text 와 다르거나(chroma 에는 글자를 빼거나 더하는 렉서가 있다) 렉서가 오류를 내거나
/// 제자리걸음을 하면 `None` 이다 — 부르는 쪽은 색 없이 그린다.
///
/// 봐주는 차이는 chroma 가 설정대로 하는 둘뿐이다: CRLF·CR 을 LF 로 바꾸는 것, 줄바꿈으로 끝나지 않는 글의 끝에 줄바꿈 하나를 더하는 것.
/// 빈 토큰이 글자 수 + 1024 개보다 많이 잇달아 나오면 제자리걸음으로 본다.
pub(crate) fn highlight_tokens(lx: Lexer, text: &[u8]) -> Option<Vec<Token>> {
    // 깨진 바이트는 토큰에 U+FFFD 로 나와 원문과 늘 어긋난다
    std::str::from_utf8(text).ok()?;
    let tokens = lx.tokenise(text).ok()?;
    let mut want = replace_all(&replace_all(text, "\r\n", "\n"), "\r", "\n");
    let added = !want.ends_with(b"\n"); // 렉서가 끝 줄바꿈을 더해도 된다
    if added {
        want.push(b'\n');
    }
    let mut rest = &want[..]; // 아직 토큰으로 나오지 않은 글자
    let max_empty = rune_count(text) + 1024;
    let mut empty = 0;
    for t in &tokens {
        empty = if t.text.is_empty() { empty + 1 } else { 0 };
        rest = rest.strip_prefix(t.text.as_bytes()).filter(|_| empty <= max_empty)?;
    }
    (rest.is_empty() || added && rest == b"\n").then_some(tokens)
}

/// 토큰 종류의 짧은 분류(`hl-` 를 뗀 것)다. 색이 없는 종류면 빈 글, 분류가 없으면 `None`.
pub(crate) fn editor_token_kind(t: TokenType) -> Option<&'static str> {
    t.class()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn line_ends_and_bytes() {
        assert_eq!(joined("go", "a\r\nb\rc").as_deref(), Some("a\nb\nc")); // Go 판의 답
        assert!(highlight_tokens(highlight_lexers().get("go").unwrap(), b"a\xff").is_none());
    }
}
