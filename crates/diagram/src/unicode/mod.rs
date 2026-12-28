//! Go `unicode`·`strings` 와 같은 글자 판정. Rust 표준 라이브러리의 `is_alphabetic`·`is_numeric` 은 뜻이 달라 쓰지 않는다.

mod tables;

pub use tables::VERSION;

use std::borrow::Cow;

fn inside(c: char, t: &[(u32, u32)]) -> bool {
    let r = c as u32;
    let i = t.partition_point(|&(_, b)| b < r);
    i < t.len() && t[i].0 <= r
}

/// 범주 L(Go `unicode.IsLetter`).
pub fn is_letter(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_alphabetic() } else { inside(c, &tables::LETTER) }
}

/// 범주 Nd(Go `unicode.IsDigit`).
pub fn is_digit(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_digit() } else { inside(c, &tables::DIGIT) }
}

/// 범주 N(Go `unicode.IsNumber`).
pub fn is_number(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_digit() } else { inside(c, &tables::NUMBER) }
}

/// 범주 Cf.
pub fn is_format(c: char) -> bool {
    inside(c, &tables::FORMAT)
}

/// 문자 체계 Hangul·Han·Hiragana·Katakana.
pub fn is_wide_script(c: char) -> bool {
    inside(c, &tables::WIDE_SCRIPTS)
}

/// 속성 Noncharacter_Code_Point.
pub fn is_noncharacter(c: char) -> bool {
    let r = c as u32;
    (0xFDD0..=0xFDEF).contains(&r) || r & 0xFFFE == 0xFFFE
}

/// Go `strconv.Quote`(`%q`).
pub fn go_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if inside(c, &tables::PRINT) => out.push(c),
            '\x07' => out.push_str("\\a"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x0B' => out.push_str("\\v"),
            '\0'..=' ' | '\x7F' => out.push_str(&format!("\\x{:02x}", c as u32)),
            '\u{80}'..='\u{FFFF}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    out.push('"');
    out
}

/// 정규식 문자 클래스 안에 넣을 범위 글 — `L` 이나 `N`.
pub(crate) fn class(name: char) -> String {
    let t: &[(u32, u32)] = if name == 'L' { &tables::LETTER } else { &tables::NUMBER };
    t.iter().map(|(a, b)| format!("\\x{{{a:X}}}-\\x{{{b:X}}}")).collect()
}

/// Go `strings.EqualFold(s, t)` — `t` 는 ASCII. ASCII 밖에서 ASCII 로 접히는 글자는 `ſ`(s)·`K`(k)뿐이다.
pub fn equal_fold(s: &str, t: &str) -> bool {
    let fold = |c: char| match c {
        'ſ' => 's',
        '\u{212A}' => 'k',
        _ => c.to_ascii_lowercase(),
    };
    s.chars().map(fold).eq(t.chars().map(fold))
}

/// Go `strings.ToLower(s) == t` — `t` 는 ASCII 소문자. ASCII 밖에서 ASCII 소문자가 되는 글자는 `İ`(i)·`K`(k)뿐이다.
pub fn lower_eq(s: &str, t: &str) -> bool {
    let lower = |c: char| match c {
        'İ' => 'i',
        '\u{212A}' => 'k',
        _ => c.to_ascii_lowercase(),
    };
    s.chars().map(lower).eq(t.chars())
}

/// Go `strings.ToValidUTF8(s, "\u{FFFD}")` — 이어진 잘못된 바이트를 모두 묶어 U+FFFD 하나로 바꾼다.
pub fn to_valid(s: &[u8]) -> Cow<'_, str> {
    if let Ok(s) = std::str::from_utf8(s) {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut bad = false;
    for c in s.utf8_chunks() {
        bad &= c.valid().is_empty();
        out.push_str(c.valid());
        if !c.invalid().is_empty() && !bad {
            out.push('\u{FFFD}');
            bad = true;
        }
    }
    out.into()
}

/// Go `strings.TrimSpace` — UTF-8 이 아닐 수 있는 글. 잘못된 바이트는 공백이 아니다.
pub fn trim_space(mut s: &[u8]) -> &[u8] {
    let space = |b: &[u8]| std::str::from_utf8(b).is_ok_and(|s| s.chars().all(char::is_whitespace));
    while let Some(n) = (1..=s.len().min(3)).find(|&n| space(&s[..n])) {
        s = &s[n..];
    }
    while let Some(n) = (1..=s.len().min(3)).find(|&n| space(&s[s.len() - n..])) {
        s = &s[..s.len() - n];
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        assert_eq!(VERSION, "17.0.0");
        assert!(is_letter('가') && is_letter('ª') && !is_letter('\u{0345}') && !is_letter('Ⅷ'));
        assert!(is_number('Ⅷ') && !is_digit('Ⅷ') && is_digit('٣') && is_number('½'));
        assert!(is_format('\u{200B}') && is_format('\u{AD}') && !is_format('a'));
        assert!(is_noncharacter('\u{FDD0}') && is_noncharacter('\u{10FFFF}') && !is_noncharacter('\u{FFFD}'));
    }

    #[test]
    fn quotes() {
        assert_eq!(
            go_quote("a\"\\\n\t\x01\x7f 가\u{85}\u{ad}\u{E000}\u{10FFFF}é😀"),
            r#""a\"\\\n\t\x01\x7f 가\u0085\u00ad\ue000\U0010ffffé😀""#
        );
    }

    #[test]
    fn folds() {
        assert!(equal_fold("ſECTION", "section") && equal_fold("wee\u{212A}ends", "weekends") && !equal_fold("İ", "i"));
        assert!(lower_eq("FRİDAY", "friday") && !lower_eq("ſunday", "sunday"));
    }

    #[test]
    fn valid_utf8() {
        for (s, w) in [
            (&b"a\xff\xfeb"[..], "a\u{FFFD}b"),
            (b"\xe2\x82A", "\u{FFFD}A"),
            (b"\xff\xe2\x82\xff", "\u{FFFD}"),
            (b"\xffa\xff", "\u{FFFD}a\u{FFFD}"),
            ("\u{FFFD}".as_bytes(), "\u{FFFD}"),
            (b"\xef\xbf\xbd\xff", "\u{FFFD}\u{FFFD}"),
            (b"\xed\xa0\x80x", "\u{FFFD}x"),
        ] {
            assert_eq!(to_valid(s), w, "{s:?}");
        }
    }

    #[test]
    fn trims() {
        assert_eq!(trim_space(" \u{A0}\u{3000}a b\u{85}\n".as_bytes()), b"a b");
        assert_eq!(trim_space(b" \xff \xa0"), b"\xff \xa0");
        assert_eq!(trim_space(b" \t"), b"");
    }
}
