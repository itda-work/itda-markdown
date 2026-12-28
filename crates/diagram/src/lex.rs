//! 원본 lexer 와 글자 판정이 갈리는 곳을 막는 도구 — 허용 목록 문법을 쓰는 그림 종류가 함께 쓴다.

/// 줄에서 ASCII 밖 공백·서식 문자를 찾는다 — 원본 JS `\s` 나 유니코드 White_Space 가 공백으로 보는 글자와, 공백처럼 보이는
/// U+200B–200D·U+2060·U+FEFF.
pub fn odd_space(s: &str) -> Option<char> {
    s.chars().find(|&r| r > '\x7f' && (r.is_whitespace() || matches!(r, '\u{FEFF}' | '\u{200B}'..='\u{200D}' | '\u{2060}')))
}

/// 설정 지시 `%%{…}%%` 가 든 줄(앞뒤 공백을 지운 것)을 그리지 않는 까닭. 지시가 없거나 줄 전체가 지시 하나면 빈 글이다.
/// `inside` 는 블록 안이라 지시 하나짜리 줄도 받지 않는 자리다.
pub fn directive_problem(t: &str, inside: bool) -> &'static str {
    if !t.contains("%%{") {
        return "";
    }
    let (open, close) = (t.starts_with("%%{"), t.ends_with("}%%"));
    if open && !close && t.matches("%%").count() == 1 {
        return "설정 지시(%%{…}%%)는 한 줄로 닫아야 함 — 이 판은 여러 줄 지시를 읽지 않는다";
    }
    let whole = open && close && t.len() >= "%%{}%%".len() && !t[2..t.len() - 2].contains("%%");
    match (whole, inside) {
        (true, false) => "",
        (true, true) => "설정 지시(%%{…}%%)는 블록 안에 두지 못 함 — 이 판은 그 줄을 그리지 않는다",
        _ => "설정 지시(%%{…}%%)는 한 줄에 하나만 따로 — 이 판은 그 줄을 그리지 않는다",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `char::is_whitespace` 가 Go `unicode.IsSpace`(Unicode 17.0.0 의 White_Space)와 같은지 — 이 크레이트의 공백 판정이 모두 기댄다.
    #[test]
    fn white_space() {
        let all: Vec<char> = ('\0'..=char::MAX).filter(|c| c.is_whitespace()).collect();
        let want: Vec<char> = ('\t'..='\r')
            .chain([' ', '\u{85}', '\u{A0}', '\u{1680}'])
            .chain('\u{2000}'..='\u{200A}')
            .chain(['\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}', '\u{3000}'])
            .collect();
        assert_eq!(all, want);
    }

    #[test]
    fn odd() {
        for c in ['\u{85}', '\u{A0}', '\u{200D}', '\u{2060}', '\u{FEFF}', '\u{3000}'] {
            assert_eq!(odd_space(&format!("a \t{c}")), Some(c));
        }
        assert_eq!(odd_space("a\u{AD}\u{200E}\x0b"), None);
    }
}
