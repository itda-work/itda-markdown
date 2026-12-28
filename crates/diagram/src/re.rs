//! Go `regexp` 꼴의 정규식. `\s`·`\d`·`\w`·`\b` 는 Go 처럼 ASCII 만 보고, `\p{L}`·`\p{N}` 은 Go 와 같은 판의 표로 바꿔 넣는다.

use regex::Regex;

use crate::unicode;

/// Go 꼴의 정규식을 읽는다. 식은 모두 코드에 적힌 것이라 잘못되면 panic 한다.
pub(crate) fn re(pattern: &str) -> Regex {
    let mut out = String::with_capacity(pattern.len());
    let mut it = pattern.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('s') => out.push_str(r"[\t\n\f\r ]"),
            Some('S') => out.push_str(r"[^\t\n\f\r ]"),
            Some('d') => out.push_str("[0-9]"),
            Some('w') => out.push_str("[0-9A-Za-z_]"),
            Some('b') => out.push_str(r"(?-u:\b)"),
            Some('p') => {
                let name: String = it.by_ref().take(3).collect();
                let name = name.strip_prefix('{').and_then(|n| n.strip_suffix('}')).and_then(|n| n.chars().next());
                out.push_str(&format!("[{}]", unicode::class(name.expect("\\p{L}·\\p{N} 만 쓴다"))));
            }
            Some(c) => out.extend(['\\', c]),
            None => out.push('\\'),
        }
    }
    Regex::new(&out).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

/// 처음 쓸 때 읽는 정규식.
macro_rules! lazy_re {
    ($($vis:vis $name:ident = $pattern:expr;)*) => {
        $($vis static $name: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| $crate::re::re($pattern));)*
    };
}
pub(crate) use lazy_re;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_go() {
        assert!(!re(r"^\s$").is_match("\u{0B}") && re(r"^\S$").is_match("\u{A0}"));
        assert!(!re(r"^\w$").is_match("가") && !re(r"^\d$").is_match("٣"));
        assert!(re(r"^[\p{L}\p{N}_]+$").is_match("가Ⅷ½_") && !re(r"^\p{L}$").is_match("\u{0345}"));
        assert!(re(r"\bmany").is_match("가many") && !re(r"\bmany").is_match("_many"));
        assert!(re(r"^[^\s]$").is_match("a") && !re(r"^[^\s]$").is_match(" "));
        assert!(re("^.$").is_match("\r") && !re("^.$").is_match("\n"));
    }
}
