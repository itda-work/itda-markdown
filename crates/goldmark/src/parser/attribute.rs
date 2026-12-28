//! 속성(`{#id .class 이름=값}`).

use crate::ast::{AttrValue, Attribute};
use crate::text::{EOF, Reader};
use crate::util;

/// 값 안에 값을 넣을 수 있는 깊이. 원본에는 없는 상한이다 — 재귀라서 깊은 입력에 스택이 넘친다.
const MAX_DEPTH: usize = 128;

/// 지금 자리의 속성을 읽는다. 속성이 아니면 자리를 되돌리고 `None` 을 낸다.
pub fn parse_attributes<'a>(reader: &mut (impl Reader<'a> + ?Sized)) -> Option<Vec<Attribute>> {
    attributes(reader, 0)
}

fn attributes<'a>(reader: &mut (impl Reader<'a> + ?Sized), depth: usize) -> Option<Vec<Attribute>> {
    let (line, pos) = reader.position();
    let ret = attribute_list(reader, depth);
    if ret.is_none() {
        reader.set_position(line, pos);
    }
    ret
}

fn attribute_list<'a>(reader: &mut (impl Reader<'a> + ?Sized), depth: usize) -> Option<Vec<Attribute>> {
    reader.skip_spaces();
    if reader.peek() != b'{' || depth > MAX_DEPTH {
        return None;
    }
    reader.advance(1);
    let mut list: Vec<Attribute> = Vec::new();
    loop {
        if reader.peek() == b'}' {
            reader.advance(1);
            return Some(list);
        }
        let attr = attribute(reader, depth)?;
        // 클래스는 하나로 모은다
        let class = if *attr.name == *b"class" { list.iter_mut().find(|a| *a.name == *b"class") } else { None };
        match (class.map(|a| &mut a.value), &attr.value) {
            (Some(AttrValue::Bytes(old)), AttrValue::Bytes(new)) => {
                old.push(b' ');
                old.extend_from_slice(new);
            }
            _ => list.push(attr),
        }
        reader.skip_spaces();
        if reader.peek() == b',' {
            reader.advance(1);
            reader.skip_spaces();
        }
    }
}

/// 이름이나 따옴표 없는 값의 길이. 이름이 아니면 `None`.
fn word_length(line: &[u8]) -> Option<usize> {
    let first = *line.first()?;
    if !(first.is_ascii_alphabetic() || matches!(first, b'_' | b':')) {
        return None;
    }
    Some(line.iter().take_while(|&&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b':' | b'.' | b'-')).count())
}

fn attribute<'a>(reader: &mut (impl Reader<'a> + ?Sized), depth: usize) -> Option<Attribute> {
    reader.skip_spaces();
    let c = reader.peek();
    if matches!(c, b'#' | b'.') {
        reader.advance(1);
        let line = reader.peek_line().0.unwrap_or_default();
        // XHTML 의 id 에 쓸 수 있는 글자만 받는다
        let ok = |c: u8| !util::is_space(c) && (!util::is_punct(c) || matches!(c, b'_' | b'-' | b':' | b'.'));
        let n = line.iter().take_while(|&&c| ok(c)).count();
        reader.advance(n as isize);
        let name: &'static [u8] = if c == b'#' { b"id" } else { b"class" };
        return Some(Attribute { name: name.into(), value: line[..n].to_vec().into() });
    }
    let line = reader.peek_line().0?;
    let n = word_length(&line)?;
    let name = line[..n].to_vec();
    reader.advance(n as isize);
    reader.skip_spaces();
    if reader.peek() != b'=' {
        return None;
    }
    reader.advance(1);
    reader.skip_spaces();
    let value = value(reader, depth)?;
    if name == b"class" && value.as_bytes().is_none() {
        return None;
    }
    Some(Attribute { name: name.into(), value })
}

fn value<'a>(reader: &mut (impl Reader<'a> + ?Sized), depth: usize) -> Option<AttrValue> {
    reader.skip_spaces();
    match reader.peek() {
        EOF => None,
        b'{' => attributes(reader, depth + 1).map(AttrValue::Attributes),
        b'[' => array(reader, depth + 1).map(AttrValue::Array),
        b'"' => string(reader).map(AttrValue::Bytes),
        b'-' | b'+' | b'0'..=b'9' => number(reader).map(AttrValue::Number),
        _ => other(reader),
    }
}

fn array<'a>(reader: &mut (impl Reader<'a> + ?Sized), depth: usize) -> Option<Vec<AttrValue>> {
    if depth > MAX_DEPTH {
        return None;
    }
    reader.advance(1); // [
    let mut ret = Vec::new();
    loop {
        let c = reader.peek();
        if !ret.is_empty() && c == b',' {
            reader.advance(1);
        }
        if c == b']' {
            reader.advance(1);
            return Some(ret);
        }
        reader.skip_spaces();
        ret.push(value(reader, depth)?);
        reader.skip_spaces();
    }
}

fn string<'a>(reader: &mut (impl Reader<'a> + ?Sized)) -> Option<Vec<u8>> {
    reader.advance(1); // "
    let line = reader.peek_line().0?;
    let mut ret = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        if c == b'\\' && i + 1 != line.len() {
            let unescaped = match line[i + 1] {
                n @ (b'"' | b'/' | b'\\') => Some(n),
                b'b' => Some(0x08),
                b'f' => Some(0x0c),
                b'n' => Some(b'\n'),
                b'r' => Some(b'\r'),
                b't' => Some(b'\t'),
                _ => None,
            };
            ret.push(unescaped.unwrap_or(b'\\'));
            i += if unescaped.is_some() { 2 } else { 1 };
            continue;
        }
        if c == b'"' {
            reader.advance(i as isize + 1);
            return Some(ret);
        }
        ret.push(c);
        i += 1;
    }
    None
}

fn number<'a>(reader: &mut (impl Reader<'a> + ?Sized)) -> Option<f64> {
    fn digits<'a>(reader: &mut (impl Reader<'a> + ?Sized), out: &mut String) {
        while util::is_numeric(reader.peek()) {
            out.push(reader.peek() as char);
            reader.advance(1);
        }
    }
    let negative = reader.peek() == b'-';
    if matches!(reader.peek(), b'-' | b'+') {
        reader.advance(1);
    }
    let mut s = String::new();
    digits(reader, &mut s);
    if s.is_empty() {
        return None;
    }
    if reader.peek() == b'.' {
        s.push('.');
        reader.advance(1);
        digits(reader, &mut s);
    }
    if matches!(reader.peek(), b'e' | b'E') {
        s.push('e');
        reader.advance(1);
        let sign = reader.peek();
        if matches!(sign, b'-' | b'+') {
            s.push(sign as char);
            reader.advance(1);
        }
        digits(reader, &mut s);
    }
    let v: f64 = s.parse().ok()?;
    v.is_finite().then_some(if negative { -v } else { v })
}

fn other<'a>(reader: &mut (impl Reader<'a> + ?Sized)) -> Option<AttrValue> {
    let line = reader.peek_line().0?;
    let n = word_length(&line)?;
    reader.advance(n as isize);
    Some(match &line[..n] {
        b"true" => AttrValue::Bool(true),
        b"false" => AttrValue::Bool(false),
        b"null" => AttrValue::Null,
        v => AttrValue::Bytes(v.to_vec()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::SourceReader;

    fn parse(s: &str) -> Option<Vec<Attribute>> {
        parse_attributes(&mut SourceReader::new(s.as_bytes()))
    }

    #[test]
    fn values() {
        let a = parse(r#"{#i .a class=b n=-1.5e1 t=true z=null s="x\"\q" l=[1,"b" c] o={k=v}}"#).unwrap();
        let get = |n: &str| a.iter().find(|a| *a.name == *n.as_bytes()).unwrap().value.clone();
        assert_eq!(get("id"), "i".into());
        assert_eq!(get("class"), "a b".into());
        assert_eq!(get("n"), AttrValue::Number(-15.0));
        assert_eq!(get("t"), AttrValue::Bool(true));
        assert_eq!(get("z"), AttrValue::Null);
        assert_eq!(get("s"), "x\"\\q".into());
        assert_eq!(get("l"), AttrValue::Array(vec![AttrValue::Number(1.0), "b".into(), "c".into()]));
        assert!(matches!(get("o"), AttrValue::Attributes(v) if v.len() == 1));
        assert!(parse("{a=1e}").is_none());
        assert!(parse("{a=1e999}").is_none());
        assert!(parse("{a}").is_none());
    }

    #[test]
    fn deep_values_do_not_overflow() {
        let deep = |n: usize| format!("{{a={}1{}}}", "[".repeat(n), "]".repeat(n));
        // README 에 적은 상한이다. 128 겹까지 원본과 같은 것은 samples.tsv 의 edge:attribute-depth-* 가 본다
        assert!(parse(&deep(128)).is_some());
        assert!(parse(&deep(129)).is_none());
        assert!(parse(&deep(1_000_000)).is_none());
        assert!(parse(&"{a=".repeat(1_000_000)).is_none());
    }
}
