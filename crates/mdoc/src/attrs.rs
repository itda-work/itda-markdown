//! Pandoc 속성 `{#id .class key=value}`(1.3·1.5·1.7).

use crate::gotext::{index_byte, is_letter, is_number, quote, runes, trim_space};

/// 속성 하나.
///
/// key=value 는 어디서든 data-key 로만 나간다 — style·onclick 같은 실제 속성이 될 수 없다. 다만 line 은 HTML 로 나가지
/// 않는다 — data-line 은 렌더러의 원문 줄 자리다(render.rs `user_data`). 파싱한 값은 남아 차트 같은 쓰임이 읽는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attrs {
    pub id: String,
    pub classes: Vec<String>,
    /// 적힌 순서. 키는 소문자
    pub data: Vec<(String, Vec<u8>)>,
    /// `{-}` 또는 `{.unnumbered}`
    pub unnumbered: bool,
}

impl Attrs {
    pub fn has(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }

    /// key=value 의 값을 찾는다.
    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.data.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_slice())
    }

    /// key 를 뺀 data 목록이다. width 처럼 따로 쓰는 키를 data-* 로 두 번 내지 않으려고 쓴다.
    pub fn without(&self, key: &str) -> Vec<(String, Vec<u8>)> {
        self.data.iter().filter(|(k, _)| k != key).cloned().collect()
    }
}

fn is_blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t')
}

/// 중괄호 안쪽 글자를 읽는다. 하나라도 알아보지 못하면 통째로 실패한다 —
/// 반쯤 읽은 속성을 내보내는 것보다 글자로 보여 주는 편이 틀린 곳을 찾기 쉽다.
pub fn parse_attrs(s: &[u8]) -> Result<Attrs, String> {
    let mut a = Attrs::default();
    let mut i = 0;
    loop {
        while i < s.len() && is_blank(s[i]) {
            i += 1;
        }
        if i >= s.len() {
            return Ok(a);
        }
        match s[i] {
            b'#' => {
                let name = read_name(&s[i + 1..], is_id_rune);
                if name.is_empty() {
                    return Err("id 가 비었거나 쓸 수 없는 글자가 있음".into());
                }
                i += 1 + name.len();
                a.id = name;
            }
            b'.' => {
                let name = read_name(&s[i + 1..], is_class_rune);
                if name.is_empty() {
                    return Err("class 가 비었거나 쓸 수 없는 글자가 있음".into());
                }
                a.unnumbered |= name == "unnumbered";
                i += 1 + name.len();
                a.classes.push(name);
            }
            b'-' if s.get(i + 1).is_none_or(|&c| is_blank(c)) => {
                a.unnumbered = true;
                a.classes.push("unnumbered".into());
                i += 1;
            }
            _ => {
                let key = read_name(&s[i..], is_key_rune);
                let n = key.len();
                if !key.starts_with(|c: char| c.is_ascii_alphabetic()) || s.get(i + n) != Some(&b'=') {
                    return Err(unknown(&s[i..]));
                }
                i += n + 1;
                let (val, m) = read_value(&s[i..])?;
                a.data.push((key.to_ascii_lowercase(), val.to_vec()));
                i += m;
            }
        }
        // 다음 토큰과는 공백으로 떨어져야 한다(#a.b 같은 붙여 쓰기는 받지 않는다)
        if i < s.len() && !is_blank(s[i]) {
            return Err(unknown(&s[i..]));
        }
    }
}

fn unknown(s: &[u8]) -> String {
    format!("알아보지 못한 속성 {}", quote(token_at(s)))
}

/// 받는 글자가 이어지는 머리. 깨진 바이트(U+FFFD)는 어느 이름에도 들지 않는다.
fn read_name(s: &[u8], ok: fn(char) -> bool) -> String {
    runes(s).map(|(_, c, _)| c).take_while(|&c| ok(c)).collect()
}

fn read_value(s: &[u8]) -> Result<(&[u8], usize), String> {
    if let Some(&q @ (b'"' | b'\'')) = s.first() {
        let end = index_byte(&s[1..], q).ok_or("따옴표가 닫히지 않음")?;
        return Ok((&s[1..1 + end], end + 2));
    }
    let v = token_at(s);
    Ok((v, v.len()))
}

pub fn token_at(s: &[u8]) -> &[u8] {
    &s[..s.iter().position(|&c| is_blank(c)).unwrap_or(s.len())]
}

/// id 는 글자·숫자와 - _ . : 만 받는다. 따옴표·꺾쇠가 섞인 id 는 속성 전체를 버린다.
fn is_id_rune(c: char) -> bool {
    is_letter(c) || is_number(c) || matches!(c, '-' | '_' | '.' | ':')
}

pub fn is_class_rune(c: char) -> bool {
    is_letter(c) || is_number(c) || matches!(c, '-' | '_')
}

/// 키는 data-* 이름이 되므로 ASCII 로 좁힌다.
fn is_key_rune(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
}

const LENGTH_UNITS: [&str; 10] = ["%", "mm", "cm", "in", "pt", "pc", "px", "em", "rem", "ch"];

/// 길이 형식이면 CSS 값을 돌려준다. 단위 없는 숫자는 Pandoc 처럼 px 로 본다.
///
/// 받는 것은 숫자 + 단위 하나만이다 — 세미콜론·괄호가 들어갈 틈이 없다
/// (Go 의 `^(?:\d+(?:\.\d+)?|\.\d+)(?:%|mm|cm|in|pt|pc|px|em|rem|ch)?$`).
pub fn css_length(v: &[u8]) -> Option<String> {
    let v = std::str::from_utf8(trim_space(v)).ok()?;
    let unit = v.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let num = &v[..v.len() - unit.len()];
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let ok = match num.split_once('.') {
        Some((a, b)) => digits(b) && (a.is_empty() || digits(a)),
        None => digits(num),
    };
    match unit {
        _ if !ok => None,
        "" => Some(format!("{v}px")),
        _ => LENGTH_UNITS.contains(&unit).then(|| v.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length() {
        for (s, want) in [
            ("50%", Some("50%")),
            (" 3 ", Some("3px")),
            (".5rem", Some(".5rem")),
            ("1.5", Some("1.5px")),
            ("1.", None),
            ("1..2", None),
            ("", None),
            ("px", None),
            ("1PX", None),
            ("1vw", None),
            ("1;x", None),
        ] {
            assert_eq!(css_length(s.as_bytes()).as_deref(), want, "{s}");
        }
    }

    /// 편집기의 토큰 찾기와 함께 쓰는 표(`mdoc/testdata/attr-tokens.json`)가 이 파서와 맞는다.
    #[test]
    fn token_table() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../mdoc/testdata/attr-tokens.json")).unwrap();
        assert!(cases.len() >= 40, "표가 너무 짧다: {}", cases.len());
        for c in &cases {
            let field = |k: &str| c[k].as_str().unwrap_or_default();
            let (src, text, key) = (field("in"), field("text"), field("key").to_lowercase());
            let parse = |tail: &str| parse_attrs(format!("{src}{tail}").as_bytes());
            let last = |a: &Attrs| a.data.last().cloned().unwrap_or_default();
            let pair = |k: &str, v: &str| (k.to_owned(), v.as_bytes().to_vec());
            match field("kind") {
                "boundary" => {
                    let (a, b) = (parse("").unwrap(), parse("zz=1").unwrap());
                    assert_eq!((b.data.len(), last(&b)), (a.data.len() + 1, pair("zz", "1")), "{c}");
                }
                "name" => {
                    assert!(src.ends_with(text), "{c}");
                    assert_eq!(last(&parse("=1").unwrap()), pair(&text.to_lowercase(), "1"), "{c}");
                }
                "value" => {
                    assert_eq!(last(&parse("").unwrap()), pair(&key, text), "{c}");
                    assert_eq!(last(&parse("z").unwrap()), pair(&key, &format!("{text}z")), "{c}");
                }
                "qvalue" => {
                    assert!(parse("").is_err(), "{c}");
                    assert_eq!(last(&parse(field("q")).unwrap()), pair(&key, text), "{c}");
                }
                "closed" => assert!(parse("").is_ok() && parse("x").is_err(), "{c}"),
                "id" => assert_eq!(parse("x").unwrap().id, format!("{text}x"), "{c}"),
                "class" => assert_eq!(parse("x").unwrap().classes.last(), Some(&format!("{text}x")), "{c}"),
                "flag" => assert!(parse("").unwrap().unnumbered && parse("x").is_err(), "{c}"),
                "invalid" => {
                    for tail in ["", "=1", "\"", "'", "x"] {
                        assert!(parse(tail).is_err(), "{c} + {tail:?}");
                    }
                }
                kind => panic!("모르는 kind {kind}"),
            }
        }
    }

    #[test]
    fn broken_bytes_end_a_name() {
        assert!(parse_attrs(b"#a\xff").is_err() && parse_attrs(b".\xff").is_err());
        assert_eq!(parse_attrs(b"k=\"\xff\"").unwrap().get("k"), Some(&b"\xff"[..]));
        assert_eq!(parse_attrs(b"a\xff=1"), Err(r#"알아보지 못한 속성 "a\xff=1""#.into()));
    }
}
