//! Go 판의 시험을 옮긴 것들이 함께 쓰는 도우미. 제품 코드는 이 크레이트를 쓰지 않는다.
//!
//! 파일은 시험을 돌릴 때 저장소에서 읽는다(빌드에 넣은 것이 아니다).

mod node;

use std::path::{Path, PathBuf};

pub use node::{Node, node};
pub use regex::Regex;

/// 씨를 고정한 난수(xorshift64*). Go 시험의 난수와는 다르다 — 같은 생성기를 옮겨도 나오는 글은 Go 시험의 것이 아니다.
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    pub fn pick<'a, T: ?Sized>(&mut self, of: &[&'a T]) -> &'a T {
        of[self.below(of.len())]
    }

    /// n 번에 한 번쯤 참.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    /// `of` 에서 아무렇게나 고른 조각 `n` 개를 이은 글.
    pub fn join(&mut self, of: &[&str], n: usize) -> String {
        (0..n).map(|_| self.pick(of)).collect()
    }
}

/// 지어내는 글의 수 — 릴리스 빌드(`just rs-props`)는 Go 시험과 같은 `full` 개, 개발 빌드는 `dev` 개.
pub const fn cases(dev: usize, full: usize) -> usize {
    if cfg!(debug_assertions) { dev } else { full }
}

/// 저장소 안의 파일.
pub fn repo(p: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(p)
}

/// 저장소 안의 글.
pub fn read(p: &str) -> String {
    std::fs::read_to_string(repo(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// Go `regexp` 꼴의 정규식. `\s`·`\d`·`\w`·`\b`·`(?i)` 는 ASCII 만 본다(Go 의 `(?i)` 는 `s`·`k` 에 `ſ`·`K`(U+212A)도 접는다 — 시험이 보는
/// 파일에는 없다).
pub fn re(pattern: &str) -> Regex {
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
            Some(c) => out.extend(['\\', c]),
            None => out.push('\\'),
        }
    }
    let out = out.replace("(?i)", "(?i-u)");
    Regex::new(&out).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

/// 주석을 뺀 CSS.
pub fn strip_css_comments(css: &str) -> String {
    re(r"(?s)/\*.*?\*/").replace_all(css, "").into_owned()
}

/// CSS 규칙 하나 — 가장 안쪽의 `선택자 { 선언 }`.
#[derive(Clone, Copy, Debug)]
pub struct Rule<'a> {
    /// 글 안의 자리
    pub at: usize,
    pub sel: &'a str,
    pub decls: &'a str,
}

/// 주석을 뺀 CSS 의 규칙을 차례로 모은다.
pub fn css_rules(css: &str) -> Vec<Rule<'_>> {
    let rule = |m: regex::Captures<'_>| {
        let part = |i: usize| m.get(i).unwrap().range();
        Rule { at: part(0).start, sel: css[part(1)].trim(), decls: &css[part(2)] }
    };
    re(r"([^{}]+)\{([^{}]*)\}").captures_iter(css).map(rule).collect()
}

/// `text` 에 모든 글이 있다. 없는 것을 한꺼번에 보인다.
#[track_caller]
pub fn assert_has(name: &str, text: &str, want: &[&str]) {
    let missing: Vec<_> = want.iter().filter(|w| !text.contains(**w)).collect();
    assert!(missing.is_empty(), "{name} 에 없음: {missing:#?}");
}

/// `text` 에 어떤 글도 없다.
#[track_caller]
pub fn assert_lacks(name: &str, text: &str, bad: &[&str]) {
    let found: Vec<_> = bad.iter().filter(|w| text.contains(**w)).collect();
    assert!(found.is_empty(), "{name} 에 있으면 안 됨: {found:#?}");
}

/// `text` 에서 `want` 의 자리. 없으면 실패한다.
#[track_caller]
pub fn at(text: &str, want: &str) -> usize {
    text.find(want).unwrap_or_else(|| panic!("없음: {want}"))
}

/// `text` 에서 `from` 부터 그 뒤 첫 `to` 앞까지. 소스에서 함수·선언을 그대로 떼어 돌릴 때 쓴다.
#[track_caller]
pub fn cut<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let rest = &text[at(text, from)..];
    &rest[..at(rest, to)]
}

/// [`cut`] 이고 `to` 까지 넣는다.
#[track_caller]
pub fn cut_with<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let rest = &text[at(text, from)..];
    &rest[..at(rest, to) + to.len()]
}

/// 글들이 `text` 에 모두 있고 처음 나온 자리가 이 차례다.
#[track_caller]
pub fn assert_order(name: &str, text: &str, want: &[&str]) {
    let at: Vec<_> = want.iter().map(|w| at(text, w)).collect();
    assert!(at.is_sorted_by(|a, b| a < b), "{name}: 차례가 다름 {want:#?} {at:?}");
}

/// 줄 처음에서 시작하는 규칙 `선택자 {` 부터 닫는 괄호 앞까지.
#[track_caller]
pub fn css_rule<'a>(css: &'a str, sel: &str) -> &'a str {
    cut(css, &format!("\n{sel} {{"), "}")
}

/// `<!-- 이름:begin -->` 과 `<!-- 이름:end -->` 사이.
#[track_caller]
pub fn marked<'a>(text: &'a str, name: &str) -> &'a str {
    let between = || text.split_once(&format!("<!-- {name}:begin -->"))?.1.split_once(&format!("<!-- {name}:end -->"));
    between().unwrap_or_else(|| panic!("{name} 표지가 없음")).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_go() {
        assert!(!re(r"^\s$").is_match("\u{0B}") && re(r"^\S$").is_match("\u{A0}"));
        assert!(!re(r"^\w$").is_match("가") && !re(r"^\d$").is_match("٣"));
        assert!(re(r"\bmany").is_match("가many") && !re(r"\bmany").is_match("_many"));
        assert!(re(r"^[\w-]+$").is_match("a-b") && !re(r"^[^\s;]$").is_match(";"));
        assert!(re("(?i)wails").is_match("WAILS") && !re("wails").is_match("WAILS"));
    }

    #[test]
    fn rules() {
        let css = strip_css_comments("a, b { x: 1; } /* c { } */\n@media print { d { y: 2; } }");
        let got: Vec<_> = css_rules(&css).into_iter().map(|r| (r.at, r.sel, r.decls)).collect();
        assert_eq!(got, [(0, "a, b", " x: 1; "), (30, "d", " y: 2; ")]);
    }
}
