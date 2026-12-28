//! 안내서의 표지 표에서 편집기 자동 완성 후보를 뽑는다 — 이름·뜻을 손으로 따로 적지 않는다.

use gostd::json::{Object, string};

use crate::guide::{Fence, Guides, REGION, regexes};

/// 후보 하나. 칸의 뜻은 `mdsyntax::Completion` 과 같다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completion {
    pub kind: &'static str,
    pub name: String,
    pub detail: String,
    pub example: String,
    pub topic: String,
    pub section: String,
}

/// 후보를 뽑는 표 하나다: 안내서·표지·종류와, 표 한 줄(칸 목록)에서 후보를 만드는 법.
struct Source {
    file: &'static str,
    mark: &'static str,
    kind: &'static str,
    row: fn(&[&str]) -> Row,
}

/// 표 한 줄에서 읽은 것.
enum Row {
    /// 이름·뜻·예
    Item(String, String, String),
    /// 후보가 아닌 줄
    Skip,
    Bad,
}

const SOURCES: [Source; 5] = [
    Source {
        file: "markdown.md",
        mark: "containers",
        kind: "container",
        row: |c| match c {
            [name, detail, ..] => Row::Item(code(name), plain(detail), String::new()),
            _ => Row::Bad,
        },
    },
    Source {
        file: "markdown.md",
        mark: "alerts",
        kind: "alert",
        row: |c| match c {
            [name, title, _, detail, ..] => Row::Item(code(name), format!("{title} — {}", plain(detail)), String::new()),
            _ => Row::Bad,
        },
    },
    Source {
        file: "markdown.md",
        mark: "fm-keys",
        kind: "fm-key",
        row: |c| match c {
            [name, value, default, detail, ..] => {
                Row::Item(code(name), plain(detail), format!("값: {} · 기본: {}", plain(value), plain(default)))
            }
            _ => Row::Bad,
        },
    },
    Source {
        file: "charts.md",
        mark: "chart-attrs",
        kind: "chart-attr",
        row: |c| match c {
            // #id·.class 는 이름이 아니라 꼴이다
            [name, ..] if code(name).starts_with(['#', '.']) => Row::Skip,
            [name, detail, example, ..] => Row::Item(code(name), plain(detail), code(example)),
            _ => Row::Bad,
        },
    },
    Source {
        file: "charts.md",
        mark: "chart-types",
        kind: "chart-type",
        row: |c| match c {
            [name, detail, shape, ..] => Row::Item(code(name), format!("{} — {}", plain(detail), plain(shape)), String::new()),
            _ => Row::Bad,
        },
    },
];

regexes! {
    ROW = r"^\| `[^`]+` \|";
    HEADING = "^(#{1,6}) (.+)$";
    MD_LINK = r"\[([^\]]*)\]\(([^)\t\n\f\r ]+)\)";
    BACKTICK = "`([^`]*)`";
}

/// 칸의 첫 `…` 안 글자다(없으면 칸 그대로).
fn code(cell: &str) -> String {
    BACKTICK.captures(cell).map_or(cell, |m| m.get(1).unwrap().as_str()).to_owned()
}

/// 칸의 마크다운 링크·백틱을 글자만 남긴다.
fn plain(cell: &str) -> String {
    BACKTICK.replace_all(&MD_LINK.replace_all(cell, "$1"), "$1").trim().to_owned()
}

/// 안내서 한 줄과 그 자리의 제목·syntax 주제다(코드 블록 밖에서만 센다).
struct DocLine<'a> {
    text: &'a str,
    section: String,
    topic: &'a str,
}

fn scan(text: &str) -> Vec<DocLine<'_>> {
    let (mut section, mut topic, mut fence) = (String::new(), "", Fence::default());
    let line = |text| {
        if !fence.step(text) && fence.outside() {
            if let Some(m) = REGION.captures(text) {
                topic = if &m[2] == "begin" { m.get(1).unwrap().as_str() } else { "" };
            } else if let Some(m) = HEADING.captures(text)
                && m[1].len() >= 2
            {
                section = BACKTICK.replace_all(&m[2], "$1").trim().to_owned();
            }
        }
        DocLine { text, section: section.clone(), topic }
    };
    text.split('\n').map(line).collect()
}

/// `| a | b |` 를 칸으로 나눈다(칸 안의 \| 는 없다고 본다 — 표지 표는 그렇게 쓴다).
fn split_row(line: &str) -> Vec<&str> {
    line.trim().trim_matches('|').split('|').map(str::trim).collect()
}

impl Guides {
    /// 안내서의 첫 syntax 주제다 — 표의 뜻 칸이 다른 안내서로 링크하면 그 후보의 도움말은 그 주제다.
    fn first_topic(&self, href: &str) -> Option<String> {
        scan(&self.linked(href)?).into_iter().map(|l| l.topic).find(|t| !t.is_empty()).map(str::to_owned)
    }

    /// 표지 표에서 후보를 뽑는다. 표지가 없거나, 표지가 syntax 구간 밖이거나(도움말에 없는 글), 줄을 읽지 못하거나, 표가 비었으면 오류다 — 안내서를 고쳐
    /// 후보가 조용히 빠지지 않게.
    pub fn completions(&self) -> Result<Vec<Completion>, String> {
        let mut out = Vec::new();
        for src in &SOURCES {
            let before = out.len();
            self.table(src, &mut out)?;
            if out.len() == before {
                return Err(format!("{} 의 {} 표에 후보가 없음", src.file, src.mark));
            }
        }
        Ok(out)
    }

    fn table(&self, src: &Source, out: &mut Vec<Completion>) -> Result<(), String> {
        let Source { file, mark, kind, row } = src;
        let lines = scan(self.get(file)?);
        let (begin, end) = (format!("<!-- {mark}:begin -->"), format!("<!-- {mark}:end -->"));
        let (mut inside, mut found) = (false, false);
        for l in &lines {
            if l.text == begin {
                (inside, found) = (true, true);
            } else if l.text == end {
                inside = false;
            }
            // 머리 줄에는 백틱이 없다
            if !inside || !ROW.is_match(l.text) {
                continue;
            }
            if l.topic.is_empty() {
                return Err(format!("{file} 의 {mark} 표가 syntax 구간 밖에 있음(도움말에 없는 글)"));
            }
            let cells = split_row(l.text);
            let (name, detail, example) = match row(&cells) {
                Row::Item(name, detail, example) => (name, detail, example),
                Row::Skip => continue,
                Row::Bad => return Err(format!("{file} 의 {mark} 표 줄을 읽지 못함: {}", l.text)),
            };
            let mut c = Completion { kind, name, detail, example, topic: l.topic.to_owned(), section: l.section.clone() };
            // 뜻 칸이 다른 주제의 안내서로 링크하면(차트·발표) 도움말은 그 주제의 처음이다
            let joined = cells.join(" ");
            let linked = MD_LINK.captures_iter(&joined).filter_map(|m| self.first_topic(&m[2])).find(|t| *t != c.topic);
            if let Some(t) = linked {
                (c.topic, c.section) = (t, String::new());
            }
            // 차트 종류는 종류마다 절이 있다(### 3.1 `bar` — 세로 막대)
            if *kind == "chart-type" {
                let quoted = format!("`{}`", c.name);
                let own = |h: &&DocLine| h.topic == c.topic && HEADING.captures(h.text).is_some_and(|m| m[2].contains(&quoted));
                if let Some(h) = lines.iter().find(own) {
                    c.section = h.section.clone();
                }
            }
            out.push(c);
        }
        if !found || inside {
            return Err(format!("{file} 에 {mark} 표지가 없거나 닫히지 않음"));
        }
        Ok(())
    }
}

/// 후보 파일의 글이다(줄마다 후보 하나 — 차이가 읽히게). `<` `>` `&` 는 글자 그대로 적는다.
pub fn to_json(all: &[Completion]) -> String {
    let line = |c: &Completion| {
        let mut out = Vec::new();
        let mut o = Object::new(&mut out);
        for (name, v, always) in [
            ("kind", c.kind, true),
            ("name", &c.name, true),
            ("detail", &c.detail, true),
            ("example", &c.example, false),
            ("topic", &c.topic, true),
            ("section", &c.section, false),
        ] {
            if always || !v.is_empty() {
                raw_html(o.key(name), v);
            }
        }
        o.end();
        String::from_utf8(out).unwrap()
    };
    format!("[\n{}\n]\n", all.iter().map(line).collect::<Vec<_>>().join(",\n"))
}

/// `<` `>` `&` 만 이스케이프하지 않는 글자열.
fn raw_html(out: &mut Vec<u8>, s: &str) {
    out.push(b'"');
    for piece in s.split_inclusive(['<', '>', '&']) {
        let text = piece.trim_end_matches(['<', '>', '&']);
        let mut quoted = Vec::new();
        string(&mut quoted, text.as_bytes());
        out.extend(&quoted[1..quoted.len() - 1]);
        out.extend(piece[text.len()..].bytes());
    }
    out.push(b'"');
}
