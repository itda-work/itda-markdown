use crate::re::Regex;
use crate::registry::registry;
use crate::rules::{Flags, Kind};
use crate::*;

/// 규칙의 정규식을 모두 컴파일한다. Go 판은 렉서를 처음 쓸 때 모두 컴파일한다.
#[test]
fn compile_all_rules() {
    let defs = &registry().defs;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                while let Some(def) = defs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    for state in &def.rules().unwrap().states {
                        for rule in state.rules.iter().flatten() {
                            if let Err(e) = rule.regex.check() {
                                failed.lock().unwrap().push(format!("{} {}: {e}", def.name, state.name));
                            }
                        }
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{}개\n{}", failed.len(), failed.join("\n"));
}

/// 코드에서 이름으로 부르는 종류가 규칙 파일의 표와 같다.
#[test]
fn token_types() {
    for (name, kind) in token::NAMED {
        assert_eq!(TokenType::from_name(name), Some(*kind), "{name}");
    }
}

/// 파일 이름 하나에 맞는 렉서가 12개를 넘지 않는다. 넘으면 Go 의 정렬이 차례를 지키지 않아 `best` 가 달라질 수 있다.
#[test]
fn few_candidates() {
    for def in &registry().defs {
        for pattern in def.filenames.iter().chain(&def.alias_filenames) {
            let name = pattern.replace('*', "a");
            assert!(registry().candidate_count(&name) <= 12, "{name}");
        }
    }
}

/// `text` 의 처음에서 맞은 묶음들.
fn groups(pattern: &str, flags: Flags, text: &str) -> Option<Vec<String>> {
    let exact = re::has_odd_word(text);
    let spans = Regex::new(pattern, flags).match_at(text, 0, exact).unwrap()?;
    Some(spans.iter().map(|s| s.map_or(String::new(), |(a, b)| text[a..b].to_owned())).collect())
}

/// fancy-regex 와 뜻이 갈리는 자리. 기대값은 regexp2 v1.11.5 가 낸 것이다.
#[test]
fn dotnet_meaning() {
    let none = Flags::default();
    let ignore_case = Flags { ignore_case: true, ..none };
    let single_line = Flags { not_multiline: true, ..none };
    for (pattern, flags, text, want) in [
        // 부정 부류 뒤의 부류는 보지 않는다
        (r"[^\W\d]+", none, "a1", Some(&["a1"][..])),
        (r"[^\d\W]+", none, "a1", Some(&["a"])),
        (r"[\w\W]", none, "-", Some(&["-"])),
        // 부류 안의 글자
        (r"[[a]+", none, "[a", Some(&["[a"])),
        (r"[a&&b]+", none, "&a", Some(&["&a"])),
        (r"[a-z-[b]]+", none, "acb", Some(&["ac"])),
        (r"\<a", none, "<a", Some(&["<a"])),
        (r"a{,3}", none, "a{,3}", Some(&["a{,3}"])),
        // 낱말 글자
        (r"\w+", none, "aⅧ", Some(&["a"])),
        (r"a\b", none, "aⓐ", Some(&["a"])),
        (r"가\b", none, "가나", None),
        // 대소문자
        (r"i", ignore_case, "İ", Some(&["İ"])),
        (r"[a-z]", ignore_case, "\u{212a}", Some(&["\u{212a}"])),
        (r"s", ignore_case, "ſ", None),
        (r"[a-z]", ignore_case, "ſ", None),
        (r"(?i)a(?-i)b", none, "Ab", Some(&["Ab"])),
        (r"(?i)a(?-i)b", none, "AB", None),
        // 대소문자를 가리지 않는 역참조
        (r"(\w+)-\1", ignore_case, "İa-iA", Some(&["İa-iA", "İa"])),
        (r"(\w+)-\1", ignore_case, "i-İ", Some(&["i-İ", "i"])),
        (r"(\w+)-\1", ignore_case, "\u{212a}-k", Some(&["\u{212a}-k", "\u{212a}"])),
        (r"(\w+)-\1", ignore_case, "ǅ-ǆ", Some(&["ǅ-ǆ", "ǅ"])),
        (r"(\w+)-\1", ignore_case, "ß-ẞ", Some(&["ß-ẞ", "ß"])),
        (r"(\w+)-\1", ignore_case, "Σ-σ", Some(&["Σ-σ", "Σ"])),
        (r"(\w+)-\1", ignore_case, "Σ-ς", None),
        (r"(\w+)-\1", ignore_case, "ſ-s", None),
        (r"(\w+)-\1", ignore_case, "s-ſ", None),
        (r"(\w+)-\1", none, "a-A", None),
        // 게으른 되풀이의 양쪽이 같다
        (r"a{2}.*?a{2}", none, "aaaaa", Some(&["aaaa"])),
        (r"a{2}.*?a{2}", none, "aabaaa", Some(&["aabaa"])),
        // 줄 끝
        (r"a$", single_line, "a\n", Some(&["a"])),
        (r"a$", single_line, "a\nb", None),
        (r"a$", none, "a\nb", Some(&["a"])),
        (r"a\z", none, "a\n", None),
        // 이름 없는 묶음이 먼저다
        (r"(?<x>a)(b)", none, "ab", Some(&["ab", "b", "a"])),
        // 빈칸을 무시하는 꼴
        ("(?x) a \\  b # c(\n c", none, "a bc", Some(&["a bc"])),
        // 되풀이가 붙은 앞보기, 빈 바퀴에서 끝나는 되풀이
        (r"a(?=c)?b", none, "ab", Some(&["ab"])),
        (r"/(?:(?:x)*|.)*/", none, "/a/b/", Some(&["/a/"])),
    ] {
        let want = want.map(|w| w.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(groups(pattern, flags, text), want, "{pattern} {text:?}");
    }
}

/// 정규식 대신 쓰는 `in_open_tag` 가 그 정규식과 같다. 규칙에 그 꼴이 남아 있는지도 본다 — chroma 가 규칙을 고치면 여기서
/// 드러난다.
#[test]
fn open_tag_is_the_same() {
    let svelte = registry().get("Svelte").unwrap().rules().unwrap();
    let guarded = |r: &std::sync::Arc<rules::Rule>| r.regex.guarded();
    assert!(svelte.states.iter().flat_map(|s| s.rules.iter().flatten()).any(guarded));

    let parts = ["<", "script", "style", ">", "/", " ", "\n", "s", "scr", "{", "{", "a", "가", "\u{a0}"];
    let behind = fancy_regex::Regex::new(&format!("(?s)\\G{}\\{{", re::OPEN_TAG)).unwrap();
    let mut seed = 1u64;
    let mut inside = 0;
    for _ in 0..3000 {
        let mut text = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            text.push_str(parts[(seed >> 33) as usize % parts.len()]);
        }
        for (at, _) in text.match_indices('{') {
            let got = re::in_open_tag(&text, at);
            let want = behind.find_from_pos(&text, at).unwrap().is_none();
            assert_eq!(got, want, "{text:?} {at}");
            inside += usize::from(got);
        }
    }
    assert!(inside > 100, "안에 있는 자리가 {inside}개뿐");
}

/// Go 판이 끝나지 않거나 panic 을 내는 글. 모두 오류로 끝난다.
#[test]
fn endless_and_panic_are_errors() {
    for (lang, code) in [
        ("jungle", "a {"),
        ("jsonata", "/* a"),
        ("squidconf", "::T"),
        ("raku", "=begin pod\na\n"),
        ("yang", "/* a /* b */ */"),
        ("sourcepawn", "가 f() {\n}\n"),
    ] {
        assert!(get(lang).unwrap().tokenise(code.as_bytes()).is_err(), "{lang} {code:?}");
    }
}

/// 본문까지 나누는 HTTP 렉서는 하나뿐이고 본문이 다시 HTTP 로 가는 MIME 은 없다(Go 판 mdoc 의 `TestHTTPLexerRegistered`).
#[test]
fn one_http_lexer() {
    let defs = &registry().defs;
    assert_eq!(defs.iter().filter(|d| d.name == "HTTP" || d.kind == Kind::Http).count(), 1);
    assert_eq!(registry().get("http").unwrap().kind, Kind::Http);
    assert!(registry().match_mime_type("message/http").is_none(), "안쪽이 다시 http 인 글을 시험에 더한다");
}

/// HTTP 본문의 렉서가 실패하면 글 전체가 오류다. 앞부분만 색칠한 채 본문을 잃지 않는다. 문서에서 어떻게 보이는지는 mdoc 의
/// `failing_lexer_keeps_the_document` 가 본다.
#[test]
fn http_body_failure_is_an_error() {
    static KEEPING: std::sync::LazyLock<Registry> = std::sync::LazyLock::new(|| Registry::without(&[])); // 본문까지 나누는 등록부
    let http = KEEPING.get("http").unwrap();
    let head = "HTTP/1.1 200 OK\nContent-Type: ";
    assert!(http.tokenise(format!("{head}application/json\n\n{{\"a\": 1}}\n").as_bytes()).is_ok());
    for (mime, body) in [("text/x-sourcepawn", "가 f() {\n}\n"), ("application/yang", "/* a /* b */ */\n")] {
        assert!(http.tokenise(format!("{head}{mime}\n\n{body}").as_bytes()).is_err(), "{mime}");
    }
}

/// 앞의 raku 글이 뒤의 raku 글을 바꾸지 않는다. Go 판은 바꾼다 — 알고 둔 차이다(`porting/lexers/README.md`).
#[test]
fn raku_does_not_leak() {
    let raku = get("raku").unwrap();
    for _ in 0..2 {
        let tokens = raku.tokenise(b"=begin c\n=end c>").unwrap();
        let last = tokens.last().unwrap();
        assert_eq!((last.kind.name(), last.text.as_str()), ("Operator", ">"));
        raku.tokenise(b"=begin t\n=end te\ns<+<R-$:").unwrap();
    }
}

/// 되짚기가 지수로 늘어나는 글도 끝난다.
#[test]
fn backtracking_is_bounded() {
    let text = "a".repeat(40);
    assert_eq!(groups(r"(?:(a+)+\1)+b", Flags::default(), &text), None);
}

/// 깊이 겹친 글에서 스택이 넘치지 않는다.
#[test]
fn deep_nesting() {
    let code = "$(".repeat(20_000);
    let tokens = get("bash").unwrap().tokenise(code.as_bytes()).unwrap();
    assert_eq!(tokens.iter().map(|t| t.text.len()).sum::<usize>(), code.len());
}

/// UTF-8 이 아닌 바이트는 하나마다 U+FFFD 다(Go 의 `[]rune(s)`).
#[test]
fn invalid_utf8() {
    let tokens = get("go").unwrap().tokenise(b"\"\xed\xa0\x80\xff\"").unwrap();
    assert_eq!(tokens[0].text.as_str(), "\"\u{fffd}\u{fffd}\u{fffd}\u{fffd}\"");
}
