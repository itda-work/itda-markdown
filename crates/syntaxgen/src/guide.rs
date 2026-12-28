//! 안내서에서 주제별 단일본을 모은다.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// 주제 이름이다. 차례는 "all" 로 이을 때의 차례다.
pub const TOPICS: [&str; 6] = ["index", "core", "charts", "math", "diagrams", "slides"];

/// 단일본을 모으는 안내서다(spec 아래). 이 차례로 읽고, 한 주제의 구간이 여럿이면 이 차례·문서 안 차례로 잇는다.
pub const SOURCES: [&str; 5] = ["markdown.md", "charts.md", "math.md", "diagrams.md", "slides.md"];

macro_rules! regexes {
    ($($vis:vis $name:ident = $pattern:expr;)*) => {
        $($vis static $name: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect($pattern));)*
    };
}
pub(crate) use regexes;

regexes! {
    pub REGION = "^<!-- syntax:([a-z]+):(begin|end) -->$";
    // 시험이 읽는 표지(<!-- chart-types:begin -->, <!-- chart-example warn="…" --> …)는 글로 읽는 쪽에 뜻이 없다. pagebreak 같은 문법 주석은
    // 코드 블록 안에만 있으므로 코드 블록 밖의 이 꼴만 뺀다
    MARKER = r#"^<!-- [a-z0-9-]+(:begin|:end| [a-z]+="[^"]*")? -->$"#;
    // 그림만 있는 줄 — 안내서의 화면 그림
    IMAGE_LINE = r"^!\[[^\]]*\]\([^)]*\)$";
    FENCE = "^ {0,3}(`{3,}|~{3,})";
}

/// 코드 블록 안팎을 따라간다. 여는 펜스와 같은 글자로 같거나 긴 줄이 닫는다(CommonMark).
#[derive(Default)]
pub struct Fence<'a>(&'a str);

impl<'a> Fence<'a> {
    pub fn outside(&self) -> bool {
        self.0.is_empty()
    }

    /// 다음 줄로 간다. 펜스 줄이면 참이다.
    pub fn step(&mut self, line: &'a str) -> bool {
        let Some(m) = FENCE.captures(line) else { return false };
        let mark = m.get(1).unwrap().as_str();
        if self.outside() {
            self.0 = mark;
        } else if mark.starts_with(&self.0[..1]) && mark.len() >= self.0.len() && line.trim() == mark {
            self.0 = "";
        }
        true
    }
}

/// 안내서 폴더와 그 바로 아래의 `.md` 들(이름, 줄 끝을 LF 로 맞춘 글).
pub struct Guides(PathBuf, BTreeMap<String, String>);

/// 경로를 글로만 정리한다(Go `filepath.Clean` — 심볼릭 링크를 따라가지 않고, 없는 폴더 뒤의 `..` 도 그 폴더를 지운다).
fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match (c, out.components().next_back()) {
            (Component::CurDir, _) | (Component::ParentDir, Some(Component::RootDir)) => {}
            (Component::ParentDir, Some(Component::Normal(_))) => _ = out.pop(),
            _ => out.push(c),
        }
    }
    out
}

/// 주제 하나에 모은 것.
#[derive(Default)]
struct Topic {
    body: String,
    from: Vec<&'static str>,
}

impl Guides {
    pub fn new(dir: &Path, files: impl IntoIterator<Item = (String, String)>) -> Self {
        Self(clean(dir), files.into_iter().map(|(name, text)| (name, text.replace("\r\n", "\n"))).collect())
    }

    pub fn read(dir: &Path) -> Result<Self, String> {
        let fail = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).map_err(|e| fail(dir, e))? {
            let path = entry.map_err(|e| fail(dir, e))?.path();
            if path.extension().is_some_and(|e| e == "md") {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                files.push((name, std::fs::read_to_string(&path).map_err(|e| fail(&path, e))?));
            }
        }
        Ok(Self::new(dir, files))
    }

    pub fn get(&self, name: &str) -> Result<&str, String> {
        self.1.get(name).map(String::as_str).ok_or_else(|| format!("안내서 {name} 가 없음"))
    }

    /// 안내서가 링크한 파일의 글이다. 주소는 안내서 폴더에서 잰 경로로 보고 [`clean`] 으로 정리한다(`/` 로 시작해도 그 폴더 아래다).
    /// 주소 조각(`#절`)은 떼지 않으므로 그런 이름의 파일이 없으면 `None` 이다.
    pub fn linked(&self, href: &str) -> Option<Cow<'_, str>> {
        let path = clean(Path::new(&format!("{}/{href}", self.0.display())));
        let name = path.strip_prefix(&self.0).ok().and_then(Path::to_str);
        if let Some(text) = name.and_then(|n| self.1.get(n)) {
            return Some(text.into());
        }
        let text = std::fs::read(path).ok()?;
        Some(String::from_utf8_lossy(&text).replace("\r\n", "\n").into())
    }

    /// 주제별 단일본(주제, 글)을 [`TOPICS`] 차례로 만든다. 주제마다 머리(출처·손으로 고치지 말 것)를 붙인다. 구간이 닫히지 않았거나 겹치거나, 모르는
    /// 주제이거나, 주제에 글이 없으면 오류다.
    pub fn build(&self) -> Result<Vec<(&'static str, String)>, String> {
        let mut topics: [Topic; TOPICS.len()] = Default::default();
        for src in SOURCES {
            collect(src, self.get(src)?, &mut topics)?;
        }
        // SOURCES 밖의 안내서에 syntax 표지가 있으면 조용히 빠지지 않게 멈춘다
        let stray = self.1.iter().find(|(name, text)| !SOURCES.contains(&name.as_str()) && text.contains("<!-- syntax:"));
        if let Some((name, _)) = stray {
            return Err(format!("{name} 에 syntax 표지가 있으나 SOURCES 에 없음"));
        }
        let finish = |(name, t): (&'static str, Topic)| {
            if t.body.trim().is_empty() {
                return Err(format!("주제 {name} 의 구간이 없음"));
            }
            let head = format!(
                "<!-- Itda Markdown 마크다운 문법 · 주제 {name} · 자동 생성(spec/{}) — 손으로 고치지 않는다. 장 번호(\"3장\")는 이 주제 안의 번호다 -->\n\n",
                t.from.join("·spec/")
            );
            Ok((name, head + &collapse_blank(&t.body)))
        };
        TOPICS.into_iter().zip(topics).map(finish).collect()
    }
}

/// 안내서 하나의 구간을 `topics` 에 잇는다.
fn collect(src: &'static str, text: &str, topics: &mut [Topic]) -> Result<(), String> {
    // 연 주제의 번호와 연 줄
    let mut open: Option<(usize, usize)> = None;
    let mut fence = Fence::default();
    for (i, line) in text.split('\n').enumerate() {
        let n = i + 1;
        if fence.outside() && line.contains("<!-- syntax:") {
            let Some(m) = REGION.captures(line) else {
                return Err(format!(
                    "{src}:{n}: syntax 표지 꼴이 틀림(줄 하나에 `<!-- syntax:주제:begin -->` 만, 소문자): {line:?}"
                ));
            };
            let Some(t) = TOPICS.iter().position(|t| *t == &m[1]) else {
                return Err(format!("{src}:{n}: 모르는 주제 {:?}", &m[1]));
            };
            open = match (&m[2], open) {
                ("begin", Some((o, at))) => {
                    return Err(format!("{src}:{n}: {} 구간 안에서 {} 구간을 엶({at}줄)", TOPICS[o], TOPICS[t]));
                }
                ("begin", None) => {
                    let topic = &mut topics[t];
                    if !topic.from.is_empty() {
                        topic.body.push('\n');
                    }
                    if topic.from.last() != Some(&src) {
                        topic.from.push(src);
                    }
                    Some((t, n))
                }
                (_, Some((o, _))) if o == t => None,
                _ => return Err(format!("{src}:{n}: 열리지 않은 {} 구간을 닫음", TOPICS[t])),
            };
            continue;
        }
        if !fence.step(line) && fence.outside() && (MARKER.is_match(line) || IMAGE_LINE.is_match(line)) {
            continue;
        }
        if let Some((t, _)) = open {
            topics[t].body.extend([line, "\n"]);
        }
    }
    match open {
        Some((t, at)) => Err(format!("{src}:{at}: {} 구간이 닫히지 않음", TOPICS[t])),
        None => Ok(()),
    }
}

/// 뺀 줄 때문에 생긴 빈 줄 여럿을 하나로 줄이고 앞뒤 빈 줄을 없앤다(코드 블록 안은 그대로).
fn collapse_blank(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut fence = Fence::default();
    let mut blank = false;
    for line in s.trim_matches('\n').split('\n') {
        fence.step(line);
        if fence.outside() && line.trim().is_empty() {
            blank = true;
            continue;
        }
        if std::mem::take(&mut blank) && !out.is_empty() {
            out.push('\n');
        }
        out.extend([line, "\n"]);
    }
    out
}
