//! 렉서를 이름·파일 이름·MIME·내용으로 찾는다(chroma `registry.go`).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::Error;
use crate::glob;
use crate::rules::{self, Analyse, Def, Kind};

/// 파일 이름 끝에 붙어도 무시하는 것.
const IGNORED_SUFFIXES: [&str; 13] = [
    "~",
    ".bak",
    ".old",
    ".orig",
    ".dpkg-dist",
    ".dpkg-old",
    ".ucf-dist",
    ".ucf-new",
    ".ucf-old",
    ".rpmnew",
    ".rpmorig",
    ".rpmsave",
    ".in",
];

pub(crate) struct Registry {
    pub defs: Vec<&'static Def>,
    by_name: HashMap<String, usize>,
    by_alias: HashMap<String, usize>,
    /// HTTP 렉서가 본문까지 나눈다. 거짓이면 chroma 처럼 본문을 잃는다(`Session::http_body`)
    pub keep_http_body: bool,
}

/// chroma 의 등록부 그대로.
pub(crate) fn registry() -> &'static Registry {
    static DEFS: OnceLock<Vec<Def>> = OnceLock::new();
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| Registry::new(DEFS.get_or_init(rules::defs).iter().collect(), false))
}

/// Go `strings.ToLower`: 글자마다 하나로 바꾼다.
pub fn go_lower(s: &str) -> String {
    s.chars().map(go_lower_char).collect()
}

/// Go `unicode.ToLower`
pub(crate) fn go_lower_char(c: char) -> char {
    match c {
        'İ' => 'i',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// 우선순위가 높은 것, 같으면 앞의 것. Go 의 `sort.Sort` 는 12개까지 차례를 지키는 삽입 정렬이고, 한 이름에 맞는 렉서는
/// 그보다 적다(`tests::few_candidates`).
fn best(defs: &[&'static Def], found: &[usize]) -> Option<&'static Def> {
    let priority = |i: usize| if defs[i].priority == 0.0 { 1.0 } else { defs[i].priority };
    found.iter().copied().reduce(|a, b| if priority(b) > priority(a) { b } else { a }).map(|i| defs[i])
}

impl Registry {
    /// 앞에서부터 등록한다. 이름이 겹치면 뒤의 것이 이긴다.
    pub fn new(defs: Vec<&'static Def>, keep_http_body: bool) -> Registry {
        let (mut by_name, mut by_alias) = (HashMap::new(), HashMap::new());
        for (i, d) in defs.iter().enumerate() {
            by_name.insert(d.name.to_owned(), i);
            by_name.insert(go_lower(d.name), i);
            for a in &d.aliases {
                by_alias.insert((*a).to_owned(), i);
                by_alias.insert(go_lower(a), i);
            }
        }
        Registry { defs, by_name, by_alias, keep_http_body }
    }

    /// 위임하는 렉서의 바탕. chroma 는 등록부에서 찾지 않고 정해 둔 것을 쓴다.
    pub fn html() -> Result<&'static Def, Error> {
        registry().get("HTML").ok_or_else(|| Error::new("HTML 렉서가 없다"))
    }

    /// 이름, 별칭, 파일 확장자, 파일 이름의 차례로 찾는다.
    pub fn get(&self, name: &str) -> Option<&'static Def> {
        let lower = go_lower(name);
        let known = self
            .by_name
            .get(name)
            .or_else(|| self.by_alias.get(name))
            .or_else(|| self.by_name.get(&lower))
            .or_else(|| self.by_alias.get(&lower));
        if let Some(&i) = known {
            return self.defs.get(i).copied();
        }
        let found: Vec<&'static Def> =
            [self.match_filename(&format!("filename.{name}")), self.match_filename(name)].into_iter().flatten().collect();
        best(&found, &(0..found.len()).collect::<Vec<_>>())
    }

    pub fn match_mime_type(&self, mime: &str) -> Option<&'static Def> {
        let found: Vec<usize> = (0..self.defs.len()).filter(|&i| self.defs[i].mime_types.contains(&mime)).collect();
        best(&self.defs, &found)
    }

    /// 파일 이름으로 찾는다.
    pub fn match_filename(&self, name: &str) -> Option<&'static Def> {
        let name = base(name);
        let first = self.candidates(name, |d| &d.filenames);
        let found = if first.is_empty() { self.candidates(name, |d| &d.alias_filenames) } else { first };
        best(&self.defs, &found)
    }

    fn candidates(&self, name: &str, globs: impl Fn(&Def) -> &Vec<&'static str>) -> Vec<usize> {
        let mut found = Vec::new();
        for (i, d) in self.defs.iter().enumerate() {
            for pattern in globs(d) {
                if glob::matches(pattern, name)
                    || IGNORED_SUFFIXES.iter().any(|s| name.ends_with(s) && glob::matches(&format!("{pattern}{s}"), name))
                {
                    found.push(i);
                }
            }
        }
        found
    }

    #[cfg(test)]
    pub fn candidate_count(&self, name: &str) -> usize {
        self.candidates(base(name), |d| &d.filenames).len().max(self.candidates(base(name), |d| &d.alias_filenames).len())
    }

    /// 내용으로 짐작한다. 점수가 가장 높은 것, 같으면 앞의 것. 모두 0 이면 `None`.
    pub fn analyse(&self, text: &str) -> Option<&'static Def> {
        let mut picked = None;
        let mut highest = 0.0;
        for &d in &self.defs {
            let weight = Self::score(d, text);
            if weight > highest {
                picked = Some(d);
                highest = weight;
            }
        }
        picked
    }

    fn score(d: &'static Def, text: &str) -> f32 {
        // 위임하는 렉서는 자기 것이 아니라 바탕(HTML)의 짐작을 쓴다
        let d = if d.kind == Kind::Html { Registry::html().unwrap_or(d) } else { d };
        match &d.analyse {
            Analyse::None => 0.0,
            Analyse::Code => analyse_code(d.name, text),
            Analyse::Regexes { first, list } => {
                let mut score = 0.0f32;
                for (regex, points) in list {
                    let Ok(ok) = regex.is_match(text) else { return 0.0 };
                    if ok && *first {
                        return points.min(1.0);
                    }
                    if ok {
                        score += points;
                    }
                }
                score.min(1.0)
            }
        }
    }
}

/// Go `filepath.Base`(유닉스).
fn base(path: &str) -> &str {
    if path.is_empty() {
        return ".";
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Go 코드로 적힌 짐작.
fn analyse_code(name: &str, text: &str) -> f32 {
    match name {
        "Go" => match (text.contains("package "), text.contains("fmt.")) {
            (true, true) => 0.5,
            (true, false) => 0.1,
            _ => 0.0,
        },
        "dns" => {
            if has_soa(text) {
                1.0
            } else {
                0.0
            }
        }
        "Zed" => {
            let has = |w: &str| text.contains(w);
            match (has("definition "), has("relation "), has("permission ")) {
                (true, true, true) => 0.9,
                (true, ..) | (_, true, _) => 0.5,
                (_, _, true) => 0.25,
                _ => 0.0,
            }
        }
        "MySQL" => {
            let backtick = quoted_names(text, '`', '`');
            let bracket = quoted_names(text, '[', ']');
            if backtick + bracket >= 1 && backtick >= 2 * bracket {
                0.5
            } else if backtick > bracket {
                0.2
            } else if backtick > 0 {
                0.1
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

/// `(?m)^@\s+IN\s+SOA\s+`. 공백은 RE2 의 `\s`(ASCII)다.
fn has_soa(text: &str) -> bool {
    let spaces = |s: &str| s.bytes().take_while(|b| matches!(b, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')).count();
    let mut starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1));
    starts.any(|at| {
        let mut rest = &text[at..];
        for word in ["@", "IN", "SOA"] {
            let Some(tail) = rest.strip_prefix(word) else { return false };
            let n = spaces(tail);
            if n == 0 {
                return false;
            }
            rest = &tail[n..];
        }
        true
    })
}

/// `여는글자[a-zA-Z_]\w*닫는글자` 의 수(겹치지 않게).
fn quoted_names(text: &str, open: char, close: char) -> usize {
    let mut count = 0;
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        rest = &rest[at + 1..];
        let n = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
        if n > 0 && !rest.as_bytes()[0].is_ascii_digit() && rest[n..].starts_with(close) {
            count += 1;
            rest = &rest[n + 1..];
        }
    }
    count
}
