//! 문서 창 마크다운 문법의 단일본(Go 판 `mdsyntax` 를 옮긴 것).
//!
//! 정본은 사람이 읽는 안내서(`spec/*.md`)다. 안내서의 `<!-- syntax:주제:begin -->` … `end` 구간을 Go 판의 `mdsyntax/extract` 와 `crates/syntaxgen` 이
//! 모아 `mdsyntax/topics/<주제>.md` 와 `completions.json` 으로 쓴다(`just syntax`, `just rs-syntax` — 같은 파일이 나온다). 여기는 그 파일을 그대로 끼워 넣는다 — 사본을 두지 않는다.
//! 받는 쪽은 지금 실행 중인 판의 문법을 받는다 — 판과 [`hash`] 가 함께 간다.

use diagram::unicode::go_quote;
use gostd::json::{Raw, scan};
use gostd::sha256::Sha256;

const COMPLETIONS_JSON: &str = include_str!("../../../mdsyntax/completions.json");

/// 편집기 자동 완성 후보 하나다. 없는 칸은 빈 글이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completion {
    /// 후보가 뜨는 자리: container(줄 첫머리 `:::` 다음)·chart-attr(`:::chart{` 안)·chart-type(`type=` 다음)·alert(`> [!` 다음)·
    /// fm-key(frontmatter 의 줄 첫머리).
    pub kind: String,
    pub name: String,
    /// 한 줄 뜻(표의 뜻 칸 — 마크다운 링크·백틱은 글자만 남긴다)
    pub detail: String,
    /// 짧은 예(표의 대표 표기 칸 등)
    pub example: String,
    /// 도움말 주제([`TOPICS`] 가운데 하나)
    pub topic: String,
    /// 그 주제 안의 제목 글(백틱을 뺀 글자)
    pub section: String,
}

/// 넣은 자동 완성 후보다(안내서 표 차례).
pub fn completions() -> Vec<Completion> {
    let all = scan(COMPLETIONS_JSON.as_bytes()).expect("mdsyntax: 넣은 후보를 풀지 못함");
    all.elements().into_iter().map(completion).collect()
}

fn completion(v: Raw) -> Completion {
    let mut c = Completion::default();
    for (key, v) in v.members() {
        let text = || v.string().expect("mdsyntax: 넣은 후보의 값이 글이 아님");
        match key.as_str() {
            "kind" => c.kind = text(),
            "name" => c.name = text(),
            "detail" => c.detail = text(),
            "example" => c.example = text(),
            "topic" => c.topic = text(),
            "section" => c.section = text(),
            _ => panic!("mdsyntax: 넣은 후보에 모르는 칸 {key}"),
        }
    }
    c
}

/// 주제 이름이다. 차례는 [`TOPIC_ALL`] 로 이을 때의 차례다.
pub const TOPICS: [&str; 6] = ["index", "core", "charts", "math", "diagrams", "slides"];

/// 모든 주제를 이은 것이다.
pub const TOPIC_ALL: &str = "all";

const FILES: [&str; 6] = [
    include_str!("../../../mdsyntax/topics/index.md"),
    include_str!("../../../mdsyntax/topics/core.md"),
    include_str!("../../../mdsyntax/topics/charts.md"),
    include_str!("../../../mdsyntax/topics/math.md"),
    include_str!("../../../mdsyntax/topics/diagrams.md"),
    include_str!("../../../mdsyntax/topics/slides.md"),
];

/// 주제 하나의 글이다. 모르는 주제는 오류다(받는 이름을 함께 알린다).
pub fn topic(name: &str) -> Result<String, String> {
    let name: String = name.trim().chars().map(lower).collect();
    let name = if name.is_empty() { "index" } else { &name };
    if name == TOPIC_ALL {
        return Ok(FILES.map(text).join("\n"));
    }
    match TOPICS.iter().position(|t| *t == name) {
        Some(i) => Ok(text(FILES[i])),
        None => Err(format!("모르는 주제 {} — {} 또는 {TOPIC_ALL}", go_quote(name), TOPICS.join("·"))),
    }
}

/// `unicode.ToLower`.
fn lower(c: char) -> char {
    if c == 'İ' { 'i' } else { c.to_lowercase().next().unwrap_or(c) }
}

/// Windows 체크아웃(autocrlf)에서 CRLF 로 들어와도 같은 글·같은 [`hash`] 가 되게 줄 끝을 맞춘다(.gitattributes 도 LF 로 묶는다).
fn text(file: &str) -> String {
    file.replace("\r\n", "\n")
}

/// 넣은 문법 전체의 해시(sha256 앞 12자리)다. 주제 차례대로 이름과 글을 이어 잰다 — 같은 판이라도 문법이 바뀌면 바뀐다.
pub fn hash() -> String {
    let mut h = Sha256::default();
    for (name, file) in TOPICS.iter().zip(FILES) {
        for s in [name, "\0", &text(file), "\0"] {
            h.write(s.as_bytes());
        }
    }
    h.hex()[..12].to_owned()
}

#[cfg(test)]
mod tests {
    use port_samples::{Value, check, json, text as sample_text};

    use super::*;

    #[test]
    fn samples() {
        check("mdsyntax.Topic", |s| match topic(&sample_text(&s.args[0]).expect("주제")) {
            Ok(t) => json!([t, null]),
            Err(e) => json!(["", { "$error": e }]),
        });
        check("mdsyntax.Hash", |_| json!([hash()]));
        let value = |c: &Completion| {
            let texts = [
                ("Kind", &c.kind),
                ("Name", &c.name),
                ("Detail", &c.detail),
                ("Example", &c.example),
                ("Topic", &c.topic),
                ("Section", &c.section),
            ];
            let filled = texts.into_iter().filter(|(_, v)| !v.is_empty());
            Value::Object(filled.map(|(k, v)| (k.to_owned(), json!(v))).collect())
        };
        check("mdsyntax.Completions", |_| json!([completions().iter().map(value).collect::<Vec<_>>()]));
    }

    /// 넣은 주제가 폴더의 파일과 하나씩 맞는다 — 주제를 더하고 표를 잊으면 실패한다.
    #[test]
    fn every_topic_file_is_embedded() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../mdsyntax/topics");
        let mut files: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        files.sort();
        let mut want = TOPICS.map(|t| format!("{t}.md"));
        want.sort();
        assert_eq!(files, want);
    }

    #[test]
    fn topics() {
        assert!(topic("").unwrap().contains("주제 index"));
        let all = topic("ALL").unwrap();
        for name in TOPICS {
            let s = topic(name).unwrap();
            assert!(all.contains(&s), "all 에 {name} 가 없음");
            // 시험이 읽는 표지·화면 그림은 빠진다
            for bad in ["<!-- syntax:", "<!-- chart-example", "<!-- md-example", ":begin -->", "](images/charts-"] {
                assert!(!s.contains(bad), "{name} 에 {bad:?} 가 남음");
            }
        }
        assert!(topic("tables").unwrap_err().contains("core"));
        assert_eq!(hash().len(), 12);
        // 코드 블록 안의 주석은 문법이라 남는다
        let core = topic("core").unwrap();
        for want in ["<!-- pagebreak -->", "## 9. 경고 코드", "`list-marker`"] {
            assert!(core.contains(want), "core 에 {want} 가 없음");
        }
    }
}
