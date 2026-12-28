//! 제네릭 `~…~` — 클래스 이름의 인자(`이름~T~`)와 멤버 글 안의 `~…~` → `<…>`. 원본의 `parseGenericTypes` 와 값이 같은 꼴만 받는다.

use super::member::ENTITY;
use super::parse::{name_char, starts_keyword, word};
use crate::quote;
use crate::strict::{alnum, underscore_ok};

/// 원본 lexer 가 generic 상태에서도 먼저 읽는 낱말.
const KEYWORDS: [&str; 6] = ["cssClass", "callback", "link", "click", "note", "href"];

/// 클래스 이름의 제네릭 인자를 받지 않는 까닭(「인자 …」 뒤에 붙는 글).
pub(super) fn arg_problem(arg: &str) -> Option<String> {
    if arg.is_empty() {
        return Some("가 비어 있음 — 빈 ~~ 는 받지 않는다(원본은 인자 없는 이름으로 읽는다)".into());
    }
    if let Some(kw) = KEYWORDS.iter().find(|kw| starts_keyword(arg.as_bytes(), kw)) {
        return Some(format!("가 키워드 {} 로 시작함 — 원본 lexer 는 generic 상태에서도 이 낱말을 먼저 읽는다", quote(kw)));
    }
    for (k, item) in arg.split(',').enumerate() {
        let item = if k > 0 { item.strip_prefix(' ').unwrap_or(item) } else { item };
        if item.is_empty() {
            return Some("의 꼴이 다름 — 이름 글자 낱말을 쉼표로 잇는다(`T`·`K, V`, 쉼표 뒤 빈칸 한 칸까지)".into());
        }
        if let Some(r) = item.chars().find(|&r| !name_char(r)) {
            return Some(format!(
                "에 받지 않는 글자 {} 가 있음 — 이름 글자 낱말을 쉼표로 잇는다(`T`·`K, V`, 한 겹만)",
                quote(&r.to_string())
            ));
        }
        if !underscore_ok(item, word) {
            return Some("의 _ 가 글자 사이가 아님 — 원본은 상자 제목을 마크다운으로 그려 기울임이 될 수 있다".into());
        }
    }
    None
}

/// 멤버 글 조각의 짝이 맞는 `~…~` 를 `<…>` 로 바꾼다. 받지 않는 꼴이면 `None` 이다.
pub(super) fn text(part: &str) -> Option<String> {
    if !part.contains('~') {
        return Some(part.to_owned());
    }
    let name = |c: &char| *c == ENTITY || *c == '_' || alnum(*c);
    let mut out = String::with_capacity(part.len());
    let mut depth = 0;
    let mut prev = None;
    let mut it = part.chars().peekable();
    while let Some(c) = it.next() {
        let next = it.peek();
        out.push(if c != '~' {
            c
        } else if prev.as_ref().is_some_and(name) && next.is_some_and(name) {
            depth += 1;
            '<'
        } else if prev.is_some_and(|p| p == '~' || name(&p)) && next.is_none_or(|n| matches!(n, '~' | ',' | ' ')) && depth > 0 {
            depth -= 1;
            '>'
        } else {
            return None;
        });
        prev = Some(c);
    }
    (depth == 0 && parse_generic_types(part) == out).then_some(out)
}

/// 원본 `parseGenericTypes`.
fn parse_generic_types(input: &str) -> String {
    let count = |s: &str| s.matches('~').count();
    let mut sets = Vec::new();
    for (k, s) in input.split(',').enumerate() {
        if k > 0 {
            sets.push(",");
        }
        sets.push(s);
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sets.len() {
        let mut this = sets[i].to_owned();
        if this == "," && i > 0 && i + 1 < sets.len() {
            let (prev, next) = (sets[i - 1], sets[i + 1]);
            if count(prev) == 1 && count(next) == 1 {
                this = format!("{prev},{next}");
                i += 1;
                out.pop();
            }
        }
        out.push(process_set(&this));
        i += 1;
    }
    out.concat()
}

/// 원본 `processSet` — 바깥 짝부터 `<`·`>` 로.
fn process_set(input: &str) -> String {
    let tildes: Vec<usize> = input.match_indices('~').map(|(i, _)| i).collect();
    if tildes.len() <= 1 {
        return input.to_owned();
    }
    // 홀수이고 ~ 로 시작하면 그 하나는 가시성이다
    let skip = usize::from(tildes.len() % 2 == 1 && input.starts_with('~'));
    let tildes = &tildes[skip..];
    let mut b = input.to_owned();
    for k in 0..tildes.len() / 2 {
        b.replace_range(tildes[k]..=tildes[k], "<");
        let last = tildes[tildes.len() - 1 - k];
        b.replace_range(last..=last, ">");
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generics() {
        for (s, want) in [
            ("a", Some("a")),
            ("List~int~", Some("List<int>")),
            ("Map~K, V~", Some("Map<K, V>")),
            ("Array~Array~T~~", Some("Array<Array<T>>")),
            ("a~b", None),
            ("~a~", None),
            ("a~~", None),
        ] {
            assert_eq!(text(s).as_deref(), want, "{s}");
        }
        assert_eq!(process_set("~a~b~"), "~a<b>");
        assert_eq!(process_set("a~b~c~d"), "a<b~c>d");
    }
}
