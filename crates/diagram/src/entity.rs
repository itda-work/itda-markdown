//! 원본 엔티티 전처리(mermaid@12.2.0 `encodeEntities`·`decodeEntities`). 원본은 읽기 전에 엔티티 `#…;` 를 내부 표식(정수 `ﬂ°°N¶ß`,
//! 이름 `ﬂ°N¶ß`)으로 바꿔 lexer 가 `#` 을 주석으로 잘라도 버려지지 않게 하고, 그린 뒤에 되돌린다.

use std::borrow::Cow;

use regex::Captures;

use crate::re::lazy_re;

lazy_re! {
    RE_STYLE_HASH = r"style.*:\S*#.*;";
    RE_CLASS_HASH = r"classDef.*:\S*#.*;";
    RE_ENTITY = r"#\w+;";
    RE_ENT_MARK = r"ﬂ°°?(\w+)¶ß";
}

/// 원본 전처리를 한 줄에 재현한다.
pub fn encode_entities(line: &str) -> Cow<'_, str> {
    if !line.contains('#') {
        return line.into(); // 세 정규식 모두 # 이 있어야 맞는다
    }
    let cut = |c: &Captures| c[0][..c[0].len() - 1].to_owned();
    let line = RE_STYLE_HASH.replace_all(line, cut);
    let line = RE_CLASS_HASH.replace_all(&line, cut);
    let line = RE_ENTITY.replace_all(&line, |c: &Captures| {
        let inner = &c[0][1..c[0].len() - 1];
        let int = inner.bytes().all(|b| b.is_ascii_digit());
        format!("ﬂ°{}{inner}¶ß", if int { "°" } else { "" })
    });
    line.into_owned().into()
}

/// 원본 전처리의 첫 두 정규식이 줄에 맞는지 — 맞으면 원본은 그 줄의 마지막 `;` 하나를 지운 뒤 엔티티를 지킨다.
pub fn style_cut(line: &str) -> bool {
    line.contains('#') && (RE_STYLE_HASH.is_match(line) || RE_CLASS_HASH.is_match(line))
}

/// 글 안의 엔티티 토큰(`#\w+;`) 수.
pub fn entity_tokens(s: &str) -> usize {
    RE_ENTITY.find_iter(s).count()
}

/// 표식을 엔티티 글 `#…;` 로 되돌린다.
pub fn decode_entities(s: &str) -> Cow<'_, str> {
    RE_ENT_MARK.replace_all(s, "#$1;")
}

/// 원문 줄에 Mermaid 내부 표식 문자가 이미 들어 있는지. 들어 있으면 이 판은 그 줄을 그리지 않는다.
pub fn has_marker(line: &str) -> bool {
    line.contains("ﬂ°") || line.contains("¶ß")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        for (s, m) in [("a#35;b", "aﬂ°°35¶ßb"), ("#quot;#+1;", "ﬂ°quot¶ß#+1;"), ("#1a;", "ﬂ°1a¶ß")] {
            assert_eq!(encode_entities(s), m);
            assert_eq!(decode_entities(m), s);
        }
        assert_eq!(encode_entities("style a fill:#fff;"), "style a fill:#fff");
        assert!(style_cut("style x:#35;") && !style_cut("style x: #35;") && !style_cut("style x;"));
        assert_eq!(entity_tokens("#a;#b;#;#가;"), 2);
        assert!(has_marker("xﬂ°") && has_marker("¶ß") && !has_marker("ﬂ¶"));
    }
}
