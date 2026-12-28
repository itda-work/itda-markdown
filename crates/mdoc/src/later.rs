//! 아직 옮기지 않은 갈래의 자리다 — 머리말(메타 갈래), 차트·KPI(차트 갈래), 코드 블록 낱말·색칠(코드 블록 갈래).
//!
//! 갈래가 합쳐지면 여기의 함수를 그 모듈의 것으로 바꾸고 이 파일을 지운다. 그때까지 그 길에 닿은 문서는 [`todo`] 로 까닭을 남긴다 —
//! 결과가 Go 판과 다를 수 있다는 뜻이고, 표본 시험은 그런 표본을 「아직」 으로 따로 센다. 자료형과 함수의 꼴은 메타 갈래의
//! `meta.rs`·`inherit.rs`·`severity.rs`·`typo.rs` 와 같게 두었다.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;

use goldmark::ast::{NodeId, Tree};

use crate::gotext::{contains, fields};
use crate::mdoc::{WARN_SPEAKER_EXPOSED, WARN_TODO_LEFT, WARN_UNKNOWN_CONTAINER, Warning};

thread_local! {
    static TODO: RefCell<BTreeSet<&'static str>> = const { RefCell::new(BTreeSet::new()) };
}

/// 아직 옮기지 않은 길에 닿았다고 적는다.
pub(crate) fn todo(what: &'static str) {
    TODO.with_borrow_mut(|t| t.insert(what));
}

/// 이 스레드에서 그동안 닿은, 아직 옮기지 않은 길을 꺼내 비운다. 시험이 쓴다.
#[cfg(test)]
pub(crate) fn take_todo() -> BTreeSet<&'static str> {
    TODO.take()
}

// ---- 머리말(메타 갈래)

/// 머리말이 정한 문서 정보다. 메타 갈래의 `meta::Meta` 와 같은 꼴이다.
#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    /// 머리말 블록이 있었고 읽혔는지.
    pub present: bool,
    pub title: String,
    pub subtitle: String,
    pub author: Vec<String>,
    pub date: String,
    pub lang: String,
    pub toc: bool,
    /// 기본 3.
    pub toc_depth: i64,
    pub number_sections: bool,
    /// a4(기본) · a4-landscape.
    pub paper_size: String,
    pub theme: String,
    pub cover: bool,
    pub doc_no: String,
    pub version: String,
    pub classification: String,
    pub organization: String,
    pub list_style: String,
    pub image_margin: String,
    pub image_padding: String,
    pub slides: Option<SlidesMeta>,
    pub code: Option<CodeMeta>,
    /// 모르는 키.
    pub extra: Vec<MetaField>,
}

/// 발표 설정(`slides:`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlidesMeta {
    pub ratio: String,
    /// 슬라이드를 여는 제목 단계(1~6). 0 이면 문서에서 정한다.
    pub level: i64,
    pub transition: String,
    pub incremental: bool,
    pub font_scale: f64,
    pub text_size: f64,
}

/// 코드 블록 표시 설정(`code:`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeMeta {
    pub line_numbers: Option<bool>,
}

/// 모르는 키 하나.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetaField {
    pub key: String,
    pub value: String,
    pub list: Option<Vec<String>>,
}

impl Default for Meta {
    fn default() -> Meta {
        Meta {
            present: false,
            title: String::new(),
            subtitle: String::new(),
            author: Vec::new(),
            date: String::new(),
            lang: String::new(),
            toc: false,
            toc_depth: 3,
            number_sections: false,
            paper_size: "a4".to_owned(),
            theme: String::new(),
            cover: false,
            doc_no: String::new(),
            version: String::new(),
            classification: String::new(),
            organization: String::new(),
            list_style: String::new(),
            image_margin: String::new(),
            image_padding: String::new(),
            slides: None,
            code: None,
            extra: Vec::new(),
        }
    }
}

/// 문서 위 폴더의 `_metadata.yml` 하나.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderMeta {
    pub rel: String,
    pub yaml: Vec<u8>,
    pub err: String,
}

/// 머리말을 읽는다. 지금은 읽지 않고 머리말이 없는 문서로 본다.
pub(crate) fn parse_frontmatter<'a>(src: &'a [u8], folder: &[FolderMeta]) -> (Meta, Cow<'a, [u8]>, Vec<Warning>, Vec<String>) {
    if !folder.is_empty() || split_frontmatter(src).is_some() {
        todo("머리말");
    }
    (Meta::default(), src.into(), Vec::new(), Vec::new())
}

/// 첫 줄이 `---` 이고 뒤에 `---` 또는 `...` 줄이 있을 때 그 사이의 글과, 닫는 줄 다음의 자리.
pub(crate) fn split_frontmatter(src: &[u8]) -> Option<(&[u8], usize)> {
    let mut lines = src.split_inclusive(|&b| b == b'\n').map(|line| {
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        let blank = text.iter().rev().take_while(|b| matches!(b, b' ' | b'\t')).count();
        (line.len(), &text[..text.len() - blank])
    });
    let (start, first) = lines.next()?;
    if first != b"---" || src[start - 1] != b'\n' {
        return None;
    }
    let mut at = start;
    for (n, text) in lines {
        if matches!(text, b"---" | b"...") {
            return Some((&src[start..at], at + n));
        }
        at += n;
    }
    None
}

/// 경고마다 심각도를 채운다.
pub(crate) fn with_severity(mut ws: Vec<Warning>) -> Vec<Warning> {
    for w in &mut ws {
        w.severity = match w.code {
            WARN_UNKNOWN_CONTAINER | WARN_SPEAKER_EXPOSED => "error",
            WARN_TODO_LEFT => "info",
            _ => "warning",
        };
    }
    ws
}

/// `names` 가운데 `key` 와 가까운 이름의 정본(`canon`).
pub(crate) fn typo_suggest_in(names: &[impl AsRef<str>], canon: impl Fn(&str) -> String, key: &str) -> Option<String> {
    if !key.is_ascii() {
        return None;
    }
    let norm = |s: &str| -> String {
        let lower = |c: char| if c == 'İ' { 'i' } else { c.to_lowercase().next().unwrap_or(c) };
        s.chars().map(lower).filter(|c| !matches!(c, '_' | '-')).collect()
    };
    let nk = norm(key);
    if nk.is_empty() {
        return None;
    }
    let mut best: Option<(&str, usize)> = None;
    for name in names.iter().map(AsRef::as_ref) {
        let nn = norm(name);
        let limit = match nk.len().min(nn.len()) {
            0..=3 => 0,
            4..=7 => 1,
            _ => 2,
        };
        if nk.len().abs_diff(nn.len()) > limit {
            continue;
        }
        let d = osa_distance(nk.as_bytes(), nn.as_bytes());
        if d <= limit && best.is_none_or(|(_, b)| d < b) {
            best = Some((name, d));
        }
    }
    best.map(|(name, _)| canon(name))
}

/// 두 글의 편집 거리(삽입·삭제·바꿈·인접 전치 각 1).
fn osa_distance(a: &[u8], b: &[u8]) -> usize {
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, v) in d[0].iter_mut().enumerate() {
        *v = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

// ---- 차트·KPI(차트 갈래)

/// `:::chart` 컨테이너를 차트로 바꾼다.
pub(crate) fn chart(_tree: &mut Tree, _c: NodeId) {
    todo("차트");
}

/// `:::kpi` 컨테이너를 KPI 묶음으로 바꾼다.
pub(crate) fn kpi(_tree: &mut Tree, _c: NodeId) {
    todo("KPI");
}

// ---- 코드 블록(코드 블록 갈래)

/// info string 을 가른 결과다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CodeInfo {
    pub lang: Vec<u8>,
}

/// 펜스 info string 을 가른다. 지금은 언어 하나만 읽고, 다른 낱말이 있으면 「아직」 이다.
pub(crate) fn parse_code_info(info: &[u8]) -> CodeInfo {
    let words = fields(info);
    let first = words.first().copied().unwrap_or_default();
    let marks = ["{", "title=", "src=", "dim=", "mark=", "cols"];
    if first.iter().any(|c| matches!(c, b':' | b'='))
        || marks.iter().any(|m| contains(info, m))
        || words.iter().any(|w| matches!(*w, b"nonumber" | b"fit"))
    {
        todo("코드 블록 낱말");
    }
    let lang = first.split(|&c| c == b':').next().filter(|_| !first.contains(&b'=')).unwrap_or_default();
    CodeInfo { lang: lang.to_vec() }
}

/// 색칠할 언어인지 본다. 상한은 보지 않는다 — 넘는 블록도 「아직」 으로 센다.
pub(crate) fn highlight(lang: &str) {
    if !matches!(lang, "" | "math" | "mermaid") && lang.len() <= 64 && highlight::get(lang).is_some() {
        todo("코드 색칠");
    }
}

/// 펜스 바로 앞 Deckset 줄 강조 지시어 문단(`[.code-highlight: …]`)을 펜스에 건다.
pub(crate) fn code_hl_directives(tree: &Tree, fc: NodeId, src: &[u8]) {
    let before = tree.previous_sibling(fc).and_then(|p| tree[p].lines.first()).map(|l| l.value(src).to_ascii_lowercase());
    if before.is_some_and(|l| contains(&l, "[.code-highlight:")) {
        todo("코드 줄 강조 지시어");
    }
}
