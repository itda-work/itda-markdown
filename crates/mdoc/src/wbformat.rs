//! 화이트보드 글상자 칠하기. 화이트보드 표면(web/whiteboard.js)이 코드·md 글상자를 판 배경 테마로 칠하려고 부르는 순수 함수다 — 파일·창·
//! 네트워크를 모른다.
//!
//! [`wb_format`] 은 원문의 앞에서부터의 조각을 돌려준다. `n` 은 UTF-16 글자 수(화면의 문자열 길이와 같다), `k` 는 토큰 종류다 — 테마와
//! 무관한 분류명이라 색은 표면이 정한다.
//!   - kind "code": 코드 블록 구문 강조와 같은 렉서로 나누고 종류는 hl-* 다. lang 이 아는 이름이면 그 렉서, 비었거나 모르면 글로
//!     추정한다(못 고르면 조각 없음). 돌려주는 `lang` 은 쓴 렉서의 첫 별명이다.
//!   - kind "md": goldmark(CommonMark)로 읽어 제목 md-h1~h6, 굵게 md-b·기울임 md-i·둘 다 md-bi, 코드 조각 md-code, 링크 글 md-link,
//!     인용 md-quote, 목록 표지 md-li, 문법 표지(#·**·`·펜스 줄·[]() 등) md-mark, 펜스 코드 안은 그 언어의 hl-* 다. 원문은 바꾸지 않는다.
//!
//! 상한: 원문은 [`WB_FORMAT_MAX_BYTES`] 바이트까지, lang 은 64 바이트까지(넘으면 없는 것으로 본다). 넘는 원문·모르는 kind 는 오류다.

use std::fmt;
use std::sync::LazyLock;

use goldmark::Markdown;
use goldmark::ast::{NodeData, NodeId, NodeKind, NodeType, Tree, Walk, WalkStatus};
use goldmark::parser::Context;
use goldmark::text::SourceReader;
use highlight::{Lexer, go_lower};
use regex::bytes::Regex;

use crate::gotext::{fields, to_lower, trim_space};
use crate::highlight::{
    MAX_HIGHLIGHT_BLOCK_BYTES, editor_token_kind, highlight_language, highlight_lexers, highlight_off_name, highlight_tokens,
};

/// [`wb_format`] 이 받는 원문의 바이트 상한이다.
pub const WB_FORMAT_MAX_BYTES: usize = MAX_HIGHLIGHT_BLOCK_BYTES;

/// 조각 하나다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WbSpan {
    /// UTF-16 글자 수(1 이상)
    pub n: usize,
    /// 토큰 종류(없으면 서식 없음)
    pub k: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WbFormatResult {
    /// code 에서 쓴 렉서의 별명(모르면 "")
    pub lang: String,
    pub spans: Vec<WbSpan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WbFormatError {
    /// 원문이 [`WB_FORMAT_MAX_BYTES`] 를 넘는다
    TooLarge,
    /// kind 가 code·md 가 아니다
    Kind,
}

impl fmt::Display for WbFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "화이트보드 글상자: 원문이 64KB 를 넘습니다",
            Self::Kind => "화이트보드 글상자: kind 는 code·md 만 받습니다",
        })
    }
}

impl std::error::Error for WbFormatError {}

/// 바이트 하나의 종류다.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Kind {
    #[default]
    None,
    /// hl- 뒤의 글
    Hl(&'static str),
    Md(&'static str),
}

/// 글상자 원문을 칠할 조각으로 나눈다(위 머리 주석).
pub fn wb_format(kind: &str, lang: &[u8], src: &[u8]) -> Result<WbFormatResult, WbFormatError> {
    if src.len() > WB_FORMAT_MAX_BYTES {
        return Err(WbFormatError::TooLarge);
    }
    let lang = if lang.len() > 64 { b"" } else { lang };
    let src = &to_valid_utf8(src);
    let mut kinds = vec![Kind::None; src.len()];
    let mut res = WbFormatResult::default();
    match kind {
        "code" => {
            let Some(lx) = wb_lexer(lang, src) else { return Ok(res) };
            res.lang = wb_lexer_name(lx);
            wb_tokens(lx, src.as_bytes(), &mut kinds);
        }
        "md" => wb_markdown(src.as_bytes(), &mut kinds),
        _ => return Err(WbFormatError::Kind),
    }
    res.spans = wb_runs(src, &kinds);
    Ok(res)
}

/// `strings.ToValidUTF8(s, "\uFFFD")` — 잇달아 깨진 바이트를 하나로 바꾼다.
fn to_valid_utf8(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut broken = false;
    for part in s.utf8_chunks() {
        broken &= part.valid().is_empty();
        out.push_str(part.valid());
        if !part.invalid().is_empty() && !broken {
            out.push(char::REPLACEMENT_CHARACTER);
            broken = true;
        }
    }
    out
}

/// lang 의 렉서다 — 비었거나 모르면 원문으로 추정한다. 못 고르면 `None`.
fn wb_lexer(lang: &[u8], src: &str) -> Option<Lexer> {
    let lower = |s: &[u8]| String::from_utf8(to_lower(s)).unwrap_or_default();
    let l = lower(trim_space(lang));
    if highlight_off_name(&l) {
        return None; // 색칠하지 않기로 한 언어 — 다른 언어로 추정하지 않는다(highlight.rs)
    }
    if highlight_language(&l)
        && let Some(lx) = highlight_lexers().get(&l)
    {
        return Some(lx);
    }
    if highlight_language(&lower(lang)) || trim_space(src.as_bytes()).is_empty() {
        return None;
    }
    wb_guess(src.as_bytes()).and_then(|g| highlight_lexers().get(g)).or_else(|| highlight_lexers().analyse(src))
}

/// 언어 추정의 앞 단계다 — chroma 의 추정은 흔한 언어를 자주 놓쳐 줄 첫머리 표지로 먼저 본다. 차례대로 처음 맞는 것이 이긴다.
///
/// Go 의 것과 같게 `\s` 는 `\v` 를 뺀 공백이고, `(?i)` 의 s·k·`\w` 는 `ſ`·`K` 도 받는다. 바이트로 맞추므로 글자 가운데에서 잘린 머리도 Go 와
/// 같이 읽는다.
const WB_GUESS_RULES: [(&str, &str); 13] = [
    (
        "python",
        r"(?m)^#!.*\bpython|^\s*(def \w+\(.*\):|from [\w.]+ import |import \w+(\.\w+)*\s*$|class \w+(\(.*\))?:\s*$|if __name__ ==)",
    ),
    ("go", r"(?m)^package \w+\s*$|^func (\(\w+ \*?\w+\) )?\w+\(|^import \($|:= "),
    ("rust", r"(?m)^\s*(fn \w+\(.*\)( -> .+)? \{|let mut |use \w+::|impl\b)"),
    ("java", r"(?m)^\s*(public|private|protected) (static )?(class|void|int|String)\b|System\.out\.print"),
    ("typescript", r"(?m)^\s*(interface \w+ \{|type \w+ = |(const|let) \w+: \w+)"),
    ("javascript", r"(?m)^\s*(const|let|var) \w+ = |^\s*function \w*\(|=> \{|console\.log\(|require\(|^export (default )?"),
    ("c", r#"(?m)^#include\s*[<"]"#),
    ("sql", r"(?im)^\s*(@select .+ from |in@sert into |update @w+ @set |create table |delete from )"),
    ("bash", r"(?m)^#!.*\b(ba|z)?sh\b|^\s*(echo |export \w+=|if \[ )"),
    ("html", r"(?i)^\s*<(!doctype html|html|div|body|head)\b"),
    ("json", r#"^\s*[\[{]\s*""#),
    ("css", r"(?m)^\s*[.#]?[\w-]+\s*\{\s*$|^\s*[\w-]+:\s*[^;]+;\s*$"),
    ("yaml", r"(?m)^[\w-]+:\s*$|^\s*- [\w-]+:\s"),
];

pub(crate) fn wb_guess(src: &[u8]) -> Option<&'static str> {
    static RULES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
        let compile = |(lang, re): (&'static str, &str)| {
            // @w·@s 는 (?i) 에서 접히는 글자까지 받는 자리다
            let re = re.replace("@w", r"(?:\w|\xC5\xBF|\xE2\x84\xAA)").replace("@s", r"(?:s|\xC5\xBF)");
            let re = re.replace(r"\s", r"[\t\n\f\r ]");
            (lang, Regex::new(&format!("(?-u){re}")).expect("정규식"))
        };
        WB_GUESS_RULES.map(compile).into()
    });
    let head = &src[..src.len().min(4096)];
    RULES.iter().find(|(_, re)| re.is_match(head)).map(|(lang, _)| *lang)
}

fn wb_lexer_name(lx: Lexer) -> String {
    let ok = |s: &&str| (1..=32).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"+#._-".contains(&c));
    match lx.aliases().iter().copied().find(ok) {
        Some(a) => a.to_owned(),
        None => Some(go_lower(lx.name())).filter(|n| ok(&&n[..])).unwrap_or_default(),
    }
}

/// part 를 렉서 lx 로 나눠 kinds(같은 구간)에 hl-* 를 적는다. 토큰 글자가 원문과 어긋나면(렉서가 줄 끝을 더하는 등) 거기서 멈춘다.
fn wb_tokens(lx: Lexer, part: &[u8], kinds: &mut [Kind]) {
    let mut pos = 0;
    // 실패하면 토큰이 없다 — 색 없이 둔다
    for tok in highlight_tokens(lx, part).unwrap_or_default() {
        let v = tok.text.as_bytes();
        if !part[pos..].starts_with(v) {
            return;
        }
        if let Some(class) = editor_token_kind(tok.kind) {
            kinds[pos..pos + v.len()].fill(Kind::Hl(class));
        }
        pos += v.len();
    }
}

/// 바이트마다의 종류를 UTF-16 글자 수 조각으로 묶는다(같은 종류가 이어지면 하나로). 끝의 서식 없는 조각은 없어도 같아 뺀다.
fn wb_runs(src: &str, kinds: &[Kind]) -> Vec<WbSpan> {
    let mut runs: Vec<(usize, Kind)> = Vec::new();
    for (i, c) in src.char_indices() {
        match runs.last_mut() {
            Some((n, k)) if *k == kinds[i] => *n += c.len_utf16(),
            _ => runs.push((c.len_utf16(), kinds[i])),
        }
    }
    runs.pop_if(|(_, k)| *k == Kind::None);
    let name = |k| match k {
        Kind::None => String::new(),
        Kind::Hl(class) => format!("hl-{class}"),
        Kind::Md(name) => name.to_owned(),
    };
    runs.into_iter().map(|(n, k)| WbSpan { n, k: name(k) }).collect()
}

/// from 부터 to 앞까지(글 밖은 잘라) 종류를 적는다.
fn set(kinds: &mut [Kind], from: usize, to: usize, k: &'static str) {
    let to = to.min(kinds.len());
    if from < to {
        kinds[from..to].fill(Kind::Md(k));
    }
}

/// tree 의 n 아래를 깊이 우선으로 걸으며 (노드, 들어가는지)를 낸다.
fn walk(tree: &Tree, n: NodeId) -> impl Iterator<Item = (NodeId, bool)> + '_ {
    let mut w = Walk::new(n);
    std::iter::from_fn(move || w.next(tree, WalkStatus::Continue))
}

/// md 원문의 바이트마다 종류를 적는다(머리 주석 「md」) — 바깥 블록이 먼저, 안쪽 인라인이 나중에 덮는다.
fn wb_markdown(b: &[u8], kinds: &mut [Kind]) {
    let mut cx = Context::new();
    let Ok(doc) = Markdown::builder().build().parser.parse(&mut SourceReader::new(b), &mut cx) else { return };
    let tree = &cx.tree;
    let line_start = |i: usize| b[..i].iter().rposition(|&c| c == b'\n').map_or(0, |p| p + 1);
    let line_end = |i: usize| b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| i + p);
    let mut emph = 0;
    for (n, entering) in walk(tree, doc) {
        let lines = &tree[n].lines;
        match &tree[n].data {
            &NodeData::Emphasis { level } if !entering => emph -= level,
            _ if !entering => {}
            _ if tree.kind(n) == NodeKind::BLOCKQUOTE => {
                // 인용 안 블록들의 줄 — 줄 앞 > 표지는 md-mark, 나머지는 md-quote
                for (c, _) in walk(tree, n).filter(|&(c, entering)| entering && tree[c].node_type() == NodeType::Block) {
                    for seg in &tree[c].lines {
                        let start = seg.start as usize;
                        set(kinds, line_start(start), start, "md-mark");
                        set(kinds, start, line_end(start), "md-quote");
                    }
                }
            }
            NodeData::ListItem { .. } => {
                if let Some(seg) = tree.first_child(n).and_then(|c| tree[c].lines.first()) {
                    let st = seg.start as usize;
                    let ls = line_start(st);
                    let lead = b[ls..st].iter().take_while(|c| b" \t>".contains(c)).count();
                    set(kinds, ls + lead, st, "md-li");
                }
            }
            &NodeData::Heading { level } => {
                if let Some(seg) = lines.first() {
                    let (start, stop) = (seg.start as usize, seg.stop as usize);
                    let (ls, le) = (line_start(start), line_end(start));
                    set(kinds, ls, le, ["md-h1", "md-h2", "md-h3", "md-h4", "md-h5", "md-h6"][level - 1]);
                    set(kinds, ls, start, "md-mark");
                    set(kinds, stop, le, "md-mark"); // 닫는 # 표지
                }
            }
            NodeData::FencedCodeBlock { info } => {
                let first = lines.first().map(|l| l.start as usize);
                let open = info.map(|s| s.start as usize).or(first.and_then(|f| f.checked_sub(1)));
                if let Some(open) = open.map(line_start) {
                    set(kinds, open, line_end(open), "md-mark");
                }
                let (Some(from), Some(last)) = (first, lines.last()) else { continue };
                let to = last.stop as usize;
                if to < b.len() && line_start(to) == to {
                    set(kinds, to, line_end(to), "md-mark"); // 닫는 펜스 줄(마지막 내용 줄 다음 줄)
                }
                // Go 판은 info 가 유니코드 공백뿐이면 첫 낱말을 찾다 panic 한다. 여기서는 언어가 없는 것으로 본다
                let info = info.map(|s| s.value(b)).unwrap_or_default();
                let lang = to_lower(fields(&info).first().unwrap_or(&&b""[..]));
                let lang = std::str::from_utf8(&lang).unwrap_or_default();
                let contiguous = lines.windows(2).all(|w| w[1].start == w[0].stop);
                // 모르는 이름을 `get` 에 넘기면 모든 렉서의 파일 이름 꼴까지 훑는다 — 표를 먼저 본다
                if contiguous
                    && highlight_language(lang)
                    && let Some(lx) = highlight_lexers().get(lang)
                {
                    wb_tokens(lx, &b[from..to], &mut kinds[from..to]);
                }
            }
            &NodeData::Emphasis { level } => {
                emph += level;
                if let Some((from, to)) = wb_inline(tree, n, b) {
                    let k = match (emph, level) {
                        (3.., _) => "md-bi",
                        (_, 2..) => "md-b",
                        _ => "md-i",
                    };
                    set(kinds, from, to, k);
                    set(kinds, from.saturating_sub(level), from, "md-mark");
                    set(kinds, to, to + level, "md-mark");
                }
            }
            _ if tree.kind(n) == NodeKind::CODE_SPAN => {
                if let Some((from, to)) = wb_inline(tree, n, b) {
                    set(kinds, from, to, "md-code");
                    let l = b[..from].iter().rev().take_while(|c| **c == b'`').count();
                    let r = b[to..].iter().take_while(|c| **c == b'`').count();
                    set(kinds, from - l, from, "md-mark");
                    set(kinds, to, to + r, "md-mark");
                }
            }
            NodeData::Link(_) if tree.kind(n) == NodeKind::LINK => {
                if let Some((from, to)) = wb_inline(tree, n, b) {
                    set(kinds, from, to, "md-link");
                    if b[..from].ends_with(b"[") {
                        set(kinds, from - 1, from, "md-mark");
                    }
                    if let Some(dest) = b[to..].strip_prefix(b"](")
                        && let Some(e) = dest.iter().position(|c| matches!(c, b')' | b'\n')).filter(|&e| dest[e] == b')')
                    {
                        set(kinds, to, to + e + 3, "md-mark");
                    }
                }
            }
            _ => {}
        }
    }
}

/// 인라인 노드 n 의 글 범위(첫 자손 글의 시작 ~ 마지막 자손 글의 끝, 바이트)다.
fn wb_inline(tree: &Tree, n: NodeId, b: &[u8]) -> Option<(usize, usize)> {
    let mut texts = walk(tree, n).filter(|&(_, entering)| entering).filter_map(|(c, _)| tree[c].text()).map(|t| t.segment);
    let first = texts.next()?;
    let (from, to) = (first.start as usize, texts.last().unwrap_or(first).stop as usize);
    (from <= to && to <= b.len()).then_some((from, to))
}
