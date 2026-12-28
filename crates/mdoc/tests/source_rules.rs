//! 제품 소스(`crates/mdoc`·`crates/page`)를 글로 훑어 규칙 둘을 지킨다: 렌더러가 가려 다루는 컨테이너 이름은 문법 목록에 있고, 경고 코드는
//! `WARN_*` 상수로만 적는다. 문서 표와 코드 상수의 짝은 다른 시험이 보지만, 소스에 글자로 적은 것은 그 시험들을 비켜 간다.

use std::collections::{BTreeMap, BTreeSet};

use mdoc::CONTAINER_NAMES;
use testkit::{re, read, repo};

/// 시험을 뺀 소스(파일 이름, 글). `#[cfg(test)]` 모듈은 줄머리의 `}` 까지만 빼고 그 뒤에 남은 글은 본다. 줄 주석도 뺀다.
fn sources(krate: &str) -> BTreeMap<String, String> {
    let dir = format!("crates/{krate}/src");
    let lib = read(&format!("{dir}/lib.rs"));
    let test_files: BTreeSet<_> =
        re(r"#\[cfg\(test\)\]\nmod (\w+);").captures_iter(&lib).map(|m| format!("{}.rs", &m[1])).collect();
    assert!(!test_files.is_empty());
    let tests = re(r"(?ms)^#\[cfg\(test\)\]\n(?:pub\(crate\) )?mod \w+ \{$.*?^\}$");
    let comment = re(r"(?m)^\s*//.*$");
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(repo(&dir)).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".rs") && !test_files.contains(&name) {
            let src = read(&format!("{dir}/{name}")).replace("\r\n", "\n");
            out.insert(name, comment.replace_all(&tests.replace_all(&src, ""), "").into_owned());
        }
    }
    out
}

// ---- 컨테이너 이름

/// 코드의 이름 목록은 안내서의 컨테이너 표에서 뽑은 `mdsyntax/completions.json` 과 차례까지 같다(Go 의 `TestContainerNamesMatchGrammar`).
#[test]
fn container_names_match_grammar() {
    let all: serde_json::Value = serde_json::from_str(&read("mdsyntax/completions.json")).unwrap();
    let doc = all.as_array().unwrap().iter().filter(|c| c["kind"] == "container");
    let doc: Vec<_> = doc.map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(CONTAINER_NAMES.to_vec(), doc, "왼쪽이 코드, 오른쪽이 안내서 표");
}

/// 컨테이너의 이름·class 를 상수와 견주는 꼴. 첫 묶음이 이름이다.
const COMPARED: [&str; 4] = [
    r#"\bname (?:==|!=) b"([^"]*)""#,
    r#"\bcontains\(&&?b"([^"]+)""#,
    r#"\battrs\.has\("([^"]+)"\)"#,
    r#"(?:^|[^.\w])(?:has|named)\("([^"]+)"\)"#,
];

/// 이름을 상수와 견주지 않고 쓰는 줄이다. 이름으로 가려 다루는 줄이면 여기에 더하지 않고 `==`·`!=` 로 적는다.
const NO_DECISION: [(&str, &str); 6] = [
    ("containernames.rs", "let (open, end, names) = if n.name.is_empty() {"),
    ("containernames.rs", r#"(":::", "", vec![n.name.as_slice()])"#),
    ("nodes.rs", "let name = (!self.name.is_empty()).then_some(self.name.as_slice());"),
    ("nodes.rs", "if n.name.is_empty() || self.missed_speaker(n) {"),
    ("nodes.rs", "n.name.clone()"),
    // 새 Container 의 name 칸으로 바로 옮긴다 — 다른 이름의 변수에 담으면 그 변수를 견주는 것을 이 시험이 보지 못한다
    ("transform.rs", r#"name: std::mem::replace(&mut c.name, b"notes".to_vec()),"#),
];

/// 렌더러가 이름으로 가려 다루는 컨테이너는 모두 문법 목록에 있다 — 새 컨테이너를 렌더러에만 더하면 여기서 실패한다(Go 의
/// `TestRendererContainersInGrammar`).
#[test]
fn renderer_containers_in_grammar() {
    // 문서가 ::: {.page-break} 로 적을 수 있는 class 지만 컨테이너 이름은 아니다(transform.rs)
    const NOT_CONTAINERS: [&str; 2] = ["page-break", "footnotes"];
    let compared = COMPARED.map(re);
    // 필드 name 을 읽는 자리(메서드 name() 은 아니다)
    let field = re(r"\.name\b(?:[^(\w]|$)");
    let mut seen = BTreeMap::new();
    let mut unread = Vec::new();
    for (file, src) in sources("mdoc") {
        for line in src.lines().map(str::trim) {
            let names: Vec<_> = compared.iter().flat_map(|r| r.captures_iter(line)).map(|m| m[1].to_owned()).collect();
            // 차트의 name 은 열·계열의 이름이다
            let reads = field.is_match(line) && !file.starts_with("chart");
            // named 의 정의 — 부르는 쪽의 글자를 위에서 읽는다
            let helper = line.contains("c.name == name.as_bytes()");
            if names.is_empty() && reads && !helper && !NO_DECISION.contains(&(&*file, line)) {
                unread.push(format!("{file}: {line}"));
            }
            seen.extend(names.into_iter().map(|n| (n, file.clone())));
        }
    }
    assert!(unread.is_empty(), "이 시험이 읽지 못하는 꼴로 이름을 씀: {unread:#?}");
    for name in ["chart", "kpi", "todos", "column", "columns", "notes", "speaker"] {
        assert!(seen.contains_key(name), "컨테이너 {name} 을 가리는 자리를 찾지 못함 — 이 시험의 훑기가 깨졌다");
    }
    seen.retain(|n, _| !CONTAINER_NAMES.contains(&&**n) && !NOT_CONTAINERS.contains(&&**n));
    assert!(seen.is_empty(), "렌더러가 가려 다루는데 문법 목록(containernames.rs·spec/markdown.md 6장)에 없음: {seen:?}");
}

// ---- 경고 코드

/// 괄호 안 글을 맨 바깥 쉼표로 나눈다. `src` 는 여는 괄호 바로 뒤부터다.
fn arguments(src: &str) -> Vec<&str> {
    let (mut out, mut depth, mut from) = (Vec::new(), 0, 0);
    let mut it = src.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                out.push(src[from..i].trim());
                break;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(src[from..i].trim());
                from = i + 1;
            }
            // 글자열 안
            '"' => {
                while let Some((_, c)) = it.next().filter(|x| x.1 != '"') {
                    if c == '\\' {
                        it.next();
                    }
                }
            }
            '\\' => _ = it.next(),
            // 글자 하나 '('
            '\'' if src[i..].chars().nth(2) == Some('\'') => _ = it.nth(1),
            _ => {}
        }
    }
    out
}

/// 경고 코드 자리에 글자를 바로 적은 곳. `code: &'static str` 을 받는 함수를 소스에서 찾아, 부르는 자리의 그 인자와 `code:` 칸을 본다.
/// 글자의 꼴은 가리지 않는다 — 그 인자에 따옴표가 있으면 글자로 적은 것이다.
fn literal_codes(files: &BTreeMap<String, String>) -> (Vec<String>, usize) {
    let decl = re(r"\b(pub(?:\(crate\))? )?fn (\w+)\(");
    let owner = re(r"(?m)^impl(?:<[^>]*>)? (?:[^{\n]* for )?(\w+)");
    // (부르는 꼴, 몇째 인자(self 도 센다), 비공개면 그 파일 — push 처럼 흔한 이름이 다른 타입의 것과 섞이지 않게)
    let mut takes = Vec::new();
    for (file, src) in files {
        for m in decl.captures_iter(src) {
            let whole = m.get(0).unwrap();
            let args = arguments(&src[whole.end()..]);
            if let Some(at) = args.iter().position(|a| a.starts_with("code: &'static str")) {
                let name = &m[2];
                let of = owner.captures_iter(&src[..whole.start()]).last().map(|o| o[1].to_owned());
                // self 가 없는 함수는 new 처럼 다른 타입에도 있는 이름이라 그 타입의 것만 본다
                let call = match (args[0].ends_with("self"), of) {
                    (true, _) => format!(r"(?:\.|::){name}\("),
                    (false, Some(of)) => format!(r"\b{of}::{name}\("),
                    (false, None) => format!(r"\b{name}\("),
                };
                takes.push((re(&call), at, m.get(1).is_none().then_some(file)));
            }
        }
    }
    let (mut bad, mut calls) = (Vec::new(), 0);
    let field = re(r#"\bcode: "[^"]*""#);
    for (file, src) in files {
        bad.extend(field.find_iter(src).map(|m| format!("{file}: {}", m.as_str())));
        for (call, at, only) in &takes {
            if only.is_some_and(|f| f != file) {
                continue;
            }
            for m in call.find_iter(src) {
                // `값.이름(…)` 이면 self 가 괄호 밖에 있다. `타입::이름(값, …)` 이면 첫 인자다
                let at = at - usize::from(m.as_str().starts_with('.'));
                if let Some(arg) = arguments(&src[m.end()..]).get(at) {
                    calls += usize::from(arg.contains("WARN_"));
                    if arg.contains('"') {
                        bad.push(format!("{file}: {}… {arg} …)", m.as_str()));
                    }
                }
            }
        }
    }
    (bad, calls)
}

/// 경고 코드를 글자로 쓰지 않는다 — `WARN_*` 상수가 안내서의 경고 코드 표와 묶인다(Go 의 `TestWarnCodesAreConstants`).
#[test]
fn warn_codes_are_constants() {
    let mut files = sources("mdoc");
    files.extend(sources("page").into_iter().map(|(name, src)| (format!("page/{name}"), src)));
    let (bad, calls) = literal_codes(&files);
    assert!(bad.is_empty(), "경고 코드를 글자로 씀 {bad:#?}");
    assert!(calls > 80, "상수로 적은 자리가 {calls}개뿐 — 이 시험의 훑기가 깨졌다");
}
