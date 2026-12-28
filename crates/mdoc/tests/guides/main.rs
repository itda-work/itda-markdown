//! 명세(`spec/`)의 표·예제·링크를 지금 코드와 맞춘다. 표본(`porting/samples`)은 뜰 때의 입력만 견주므로 명세를 고쳐 어긋나는 것은 여기서 본다.
//! Go 판의 `chartguide`·`mathguide`·`guidemd`·`diagramguide`·`diagramsize`·`profile`·`pitfall`·`liststyle` 시험 가운데 명세를 읽는 것이다.

mod charts;
mod diagrams;
mod entry;
mod math;
mod repo_docs;

use std::collections::{BTreeMap, BTreeSet};

use mdoc::Options;
use testkit::{marked, re};

struct Out {
    html: String,
    /// (줄, 코드, 문구)
    warnings: Vec<(usize, &'static str, String)>,
}

impl Out {
    fn has(&self, s: &str) -> bool {
        self.html.contains(s)
    }

    /// 겹침을 뺀 경고 코드.
    fn codes(&self) -> BTreeSet<&str> {
        self.warnings.iter().map(|w| w.1).collect()
    }
}

fn render_with(src: &str, opts: &Options) -> Out {
    let r = mdoc::render(src.as_bytes(), opts).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    Out { html: text(r.html), warnings: r.warnings.into_iter().map(|w| (w.line, w.code, text(w.message))).collect() }
}

fn render(src: &str) -> Out {
    render_with(src, &Options::default())
}

fn spec(name: &str) -> String {
    testkit::read(&format!("spec/{name}"))
}

/// `| 이름 | 수 |` 꼴의 상한 표가 코드의 상한과 같다.
#[track_caller]
fn assert_limits(guide: &str, mark: &str, code: &[(&str, usize)]) {
    let row = re(r"(?m)^\| ([^|]+?) \| (\d+) \|");
    let doc: BTreeMap<_, usize> =
        row.captures_iter(marked(guide, mark)).map(|m| (m.get(1).unwrap().as_str(), m[2].parse().unwrap())).collect();
    assert_eq!(doc, code.iter().copied().collect(), "{mark}: 왼쪽이 명세, 오른쪽이 코드");
}

/// 표의 이름들이 코드의 이름들과 같고 겹치지 않는다.
#[track_caller]
fn assert_names<'a>(what: &str, doc: &[&'a str], code: impl IntoIterator<Item = &'a str>) {
    let names: BTreeSet<_> = doc.iter().copied().collect();
    assert_eq!(names.len(), doc.len(), "{what}: 명세의 표에 같은 이름이 둘 {doc:?}");
    assert_eq!(names, code.into_iter().collect(), "{what}: 왼쪽이 명세, 오른쪽이 코드");
}

/// 표 줄의 칸들. 칸 안의 `\|` 에서는 나누지 않는다.
fn cells(line: &str) -> Vec<&str> {
    re(r"[^\\]\|").split(&line[1..]).collect()
}

/// 글 안의 `` `코드` `` 와 ``` ``코드`` ```.
fn backticked(text: &str) -> Vec<&str> {
    let code = re("``(.+?)``|`([^`]+)`");
    code.captures_iter(text).map(|m| m.get(1).or(m.get(2)).unwrap().as_str()).collect()
}
