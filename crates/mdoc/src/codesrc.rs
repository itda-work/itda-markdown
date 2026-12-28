//! 코드 블록 src= — 문서 폴더의 소스 파일을 코드 블록으로 불러온다.
//!
//! ````text
//! ```powershell title="~/assure-identity.ps1" src="./assets/03/assure-identity.ps1"
//! ```
//! ````
//!
//! 렌더러는 경로를 모르는 순수 함수 그대로다 — 파일 읽기는 호출자가 `Options::read_include` 로 넘긴다. 이 파일은 경로의 글자 검사
//! ([`check_include_path`] — 폴더 밖·숨김·확장자), 읽은 바이트의 검사(크기·UTF-8)·정규화(BOM·줄 끝)와 오류 칸·경고를 맡는다.
//! 불러온 글자는 코드 내용으로만 쓴다 — 마크다운으로 해석하지 않고(HTML 이스케이프, 구문 강조만) {{secret:}} 같은 자리표시자도 펼치지
//! 않는다. 원문을 미리 펼쳐 넣지 않는다 — 원문 줄 번호(경고·편집기 동기화)는 그대로다.
//!
//! 내려받기(화면 — 머리 띠 단추)는 pre 의 data-src-* 표시로 화면 글자에서 원본 바이트를 되살린다: data-src-bom(UTF-8 BOM 이 있었다)·
//! data-src-eol(crlf·cr — 없으면 lf)·data-src-nonl(마지막 줄 끝이 없었다). 줄 끝이 섞인 파일은 경고하고 많은 쪽으로 맞춘다.

use std::error::Error;
use std::fmt;
use std::rc::Rc;

use goldmark::ast::{NodeData, NodeId, Tree, Walk, WalkStatus};
use goldmark::renderer::RenderContext;
use goldmark::util::escape_html;

use crate::codetitle::{CodeInfo, parse_code_info};
use crate::gotext::{cat, contains, count, replace_all, to_lower, trim_space};
use crate::later::parse_frontmatter;
use crate::mdoc::{
    Options, WARN_CODE_SRC_EOL, WARN_CODE_SRC_EXT, WARN_CODE_SRC_HIDDEN, WARN_CODE_SRC_IGNORED, WARN_CODE_SRC_LINK,
    WARN_CODE_SRC_MISSING, WARN_CODE_SRC_NOT_ALLOWED, WARN_CODE_SRC_NOT_UTF8, WARN_CODE_SRC_OUTSIDE, WARN_CODE_SRC_TOO_LARGE,
    WARN_CODE_SRC_UNCHECKED, WARN_CODE_SRC_UNCOMMITTED, normalize,
};
use crate::nesting::MAX_NESTING_DEPTH;
use crate::render::{attr, data_attrs, fence_info};
use crate::state::{Pass, State};

/// src 파일 하나의 상한이다(바이트). 넘으면 오류 칸이다.
pub const MAX_INCLUDE_BYTES: usize = 256 << 10;
/// 한 문서가 불러오는 src 파일 바이트의 합 상한이다(같은 파일은 한 번만 센다).
const MAX_INCLUDE_DOC_BYTES: usize = 4 << 20;

/// 코드로 불러올 수 있는 확장자다(소문자, 점 포함). 정렬하지 않은 원래 차례 — 안내서·호출자의 안내 문구에 쓴다.
pub const CODE_SRC_EXTS: [&str; 31] = [
    ".ps1", ".psm1", ".bat", ".cmd", ".sh", ".bash", ".zsh", ".py", ".js", ".mjs", ".ts", ".go", ".rs", ".java", ".c", ".h",
    ".cpp", ".cs", ".rb", ".php", ".sql", ".yml", ".yaml", ".json", ".toml", ".ini", ".xml", ".html", ".css", ".txt", ".csv",
];

/// src 파일을 쓰지 못한 까닭이다. 까닭마다 경고 코드([`IncludeKind::code`])와 오류 칸 문구(`include_message`)가 하나씩이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncludeKind {
    /// 파일이 없음(또는 경로가 비었음·읽지 못함)
    Missing,
    /// 문서 폴더 밖(절대 경로·..·주소·역슬래시)
    Outside,
    /// 숨긴 이름(. 으로 시작하는 마디)
    Hidden,
    /// 심볼릭 링크를 거침
    Link,
    /// 허용 확장자가 아님
    Ext,
    /// 크기 상한을 넘음
    TooLarge,
    /// UTF-8 글이 아님
    NotUtf8,
    /// 문서 위 lecture.yml 의 files: 에 없음(호출자가 판정)
    NotAllowed,
    /// 커밋에 없음(묶기 — 호출자가 판정)
    Uncommitted,
    /// 보통 파일이 아님(폴더·장치 등)
    Irregular,
}

impl IncludeKind {
    /// 경고 코드.
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing | Self::Irregular => WARN_CODE_SRC_MISSING,
            Self::Outside => WARN_CODE_SRC_OUTSIDE,
            Self::Hidden => WARN_CODE_SRC_HIDDEN,
            Self::Link => WARN_CODE_SRC_LINK,
            Self::Ext => WARN_CODE_SRC_EXT,
            Self::TooLarge => WARN_CODE_SRC_TOO_LARGE,
            Self::NotUtf8 => WARN_CODE_SRC_NOT_UTF8,
            Self::NotAllowed => WARN_CODE_SRC_NOT_ALLOWED,
            Self::Uncommitted => WARN_CODE_SRC_UNCOMMITTED,
        }
    }
}

/// `read_include` 가 돌려주는 까닭 있는 오류다. `read_include` 가 다른 오류를 돌려주면 「읽지 못함」(`Missing` 의 코드)으로 다룬다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncludeError {
    pub kind: IncludeKind,
    /// 문구 뒤에 붙는 덧말이다(비어도 된다)
    pub detail: String,
}

impl IncludeError {
    pub fn new(kind: IncludeKind, detail: impl Into<String>) -> Self {
        Self { kind, detail: detail.into() }
    }
}

impl From<IncludeKind> for IncludeError {
    fn from(kind: IncludeKind) -> Self {
        Self::new(kind, "")
    }
}

impl fmt::Display for IncludeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "src: {}", String::from_utf8_lossy(&include_message(b"", self)))
    }
}

impl Error for IncludeError {}

/// 경고 코드가 src 블록을 오류 칸으로 그린 것인지다(불러오지 못함 — 경로 없는 검사 포함). 게시 묶음이 이 경고가 하나라도 있으면 거부할 때
/// 쓴다. code-src-ignored·code-src-eol 은 블록을 그렸으므로 아니다.
pub fn code_src_error_code(code: &str) -> bool {
    [
        WARN_CODE_SRC_UNCHECKED,
        WARN_CODE_SRC_MISSING,
        WARN_CODE_SRC_OUTSIDE,
        WARN_CODE_SRC_HIDDEN,
        WARN_CODE_SRC_LINK,
        WARN_CODE_SRC_EXT,
        WARN_CODE_SRC_TOO_LARGE,
        WARN_CODE_SRC_NOT_UTF8,
        WARN_CODE_SRC_NOT_ALLOWED,
        WARN_CODE_SRC_UNCOMMITTED,
    ]
    .contains(&code)
}

/// 까닭별 한 문장이다(오류 칸·경고 같은 글). src 는 원문에 적힌 값이다. 경로는 `…` 로 감싼다(오류 칸은 code 로 그린다).
pub(crate) fn include_message(src: &[u8], e: &IncludeError) -> Vec<u8> {
    let q = cat!["`", src, "`"];
    let mut m = match e.kind {
        IncludeKind::Outside => cat![q, " 는 문서 폴더 밖을 가리켜 불러올 수 없습니다(문서 폴더 아래 상대 경로만)"],
        IncludeKind::Hidden => cat![q, " 에 숨긴 이름(. 으로 시작)이 있어 불러오지 않습니다"],
        IncludeKind::Link => cat![q, " 는 심볼릭 링크를 거쳐 불러오지 않습니다(실제 파일 경로를 적습니다)"],
        IncludeKind::Ext => match path_ext(src) {
            b"" => cat![q, " 는 확장자가 없어 코드로 불러올 수 없는 파일입니다(텍스트 코드 파일만)"],
            ext => cat!["`", to_lower(ext), "` 는 코드로 불러올 수 없는 파일입니다(텍스트 코드 파일만)"],
        },
        IncludeKind::TooLarge => cat![q, format!(" 가 너무 커서({}KB 넘음) 불러오지 않습니다", MAX_INCLUDE_BYTES >> 10)],
        IncludeKind::NotUtf8 => cat![q, " 는 UTF-8 글이 아니라 불러오지 않습니다(UTF-8 로 저장합니다)"],
        IncludeKind::NotAllowed => cat![q, " 을 쓰려면 `lecture.yml` 의 `files:` 에 적어 허용해야 합니다"],
        IncludeKind::Uncommitted => cat![q, " 가 커밋에 없습니다 — 묶기는 커밋한 판만 읽습니다"],
        IncludeKind::Irregular => cat![q, " 는 보통 파일이 아니라 불러오지 않습니다"],
        IncludeKind::Missing if src.is_empty() => cat!["src 경로가 비어 있습니다"],
        IncludeKind::Missing => cat![q, " 파일이 없습니다"],
    };
    if !e.detail.is_empty() {
        m.extend(cat![" — ", e.detail]);
    }
    m
}

// ---- 경로(Go `path`)

/// `path.Ext`.
fn path_ext(p: &[u8]) -> &[u8] {
    match p.iter().rposition(|c| matches!(c, b'/' | b'.')) {
        Some(i) if p[i] == b'.' => &p[i..],
        _ => b"",
    }
}

/// `path.Base`.
pub(crate) fn path_base(p: &[u8]) -> &[u8] {
    if p.is_empty() {
        return b".";
    }
    let Some(end) = p.iter().rposition(|&c| c != b'/') else { return b"/" };
    let p = &p[..=end];
    &p[p.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1)..]
}

/// `path.Clean`.
fn path_clean(p: &[u8]) -> Vec<u8> {
    let rooted = p.first() == Some(&b'/');
    let mut out: Vec<&[u8]> = Vec::new();
    for seg in p.split(|&c| c == b'/') {
        match seg {
            b"" | b"." => {}
            b".." if out.last().is_some_and(|s| *s != b"..") => {
                out.pop();
            }
            b".." if rooted => {}
            _ => out.push(seg),
        }
    }
    let path = out.join(&b'/');
    match (rooted, path.is_empty()) {
        (true, _) => cat!["/", path],
        (false, true) => b".".to_vec(),
        (false, false) => path,
    }
}

/// 주소·드라이브 꼴(http:·file:·C:)의 머리가 있는지다(`^[A-Za-z][A-Za-z0-9+.-]*:`).
fn has_scheme(src: &[u8]) -> bool {
    src.first().is_some_and(u8::is_ascii_alphabetic)
        && src.iter().find(|c| !c.is_ascii_alphanumeric() && !b"+.-".contains(c)) == Some(&b':')
}

/// src 값의 글자만 보고(디스크를 보지 않는다) 문서 폴더 기준의 정리된 상대 경로(슬래시)를 돌려준다. 빈 값·주소·절대 경로·~·역슬래시·
/// 폴더 밖(..)·숨긴 마디·허용 밖 확장자는 [`IncludeError`] 다. 렌더러가 `read_include` 를 부르기 전에 쓰고, 디스크를 읽는 호출자도 같은
/// 판정으로 다시 본다.
pub fn check_include_path(src: &[u8]) -> Result<Vec<u8>, IncludeError> {
    if trim_space(src).is_empty() {
        return Err(IncludeKind::Missing.into());
    }
    if src.iter().any(|c| matches!(c, b'\\' | 0)) {
        return Err(IncludeError::new(IncludeKind::Outside, "경로 구분은 / 로 적습니다"));
    }
    if matches!(src[0], b'/' | b'~') || has_scheme(src) {
        return Err(IncludeKind::Outside.into());
    }
    let clean = path_clean(src);
    if clean == b"." {
        return Err(IncludeKind::Missing.into());
    }
    if clean == b".." || clean.starts_with(b"../") {
        return Err(IncludeKind::Outside.into());
    }
    if clean.split(|&c| c == b'/').any(|seg| seg.starts_with(b".")) {
        return Err(IncludeKind::Hidden.into());
    }
    let ext = to_lower(path_ext(&clean));
    if !CODE_SRC_EXTS.iter().any(|e| e.as_bytes() == ext) {
        return Err(IncludeKind::Ext.into());
    }
    Ok(clean)
}

// ---- 불러오기

/// src 블록 하나를 불러온 결과다. `err` 가 있으면 오류 칸이다.
#[derive(Clone, Debug, Default)]
pub(crate) struct CodeSrc {
    /// 원문에 적힌 값
    pub src: Vec<u8>,
    /// 정리된 상대 경로(`check_include_path`)
    pub rel: Vec<u8>,
    /// 불러온 글자 — 줄 끝은 \n, 비지 않으면 \n 으로 끝난다
    pub text: Vec<u8>,
    /// 내용 줄 수
    pub n: usize,
    /// 원본에 UTF-8 BOM 이 있었다
    bom: bool,
    /// 원본 줄 끝: "" (lf 또는 줄 끝 없음)·"crlf"·"cr"
    eol: &'static str,
    /// 원본 마지막 줄에 줄 끝이 없었다
    nonl: bool,
    /// 원본 바이트 주소(`Options::include_href` — 묶음의 첨부 주소)
    href: String,
    /// 오류 칸·경고 문구와 경고 코드
    pub err: Option<(Vec<u8>, &'static str)>,
}

/// 한 렌더에서 읽은 파일 하나다(같은 rel 을 여러 블록이 불러도 한 번만 읽고 한 번만 센다).
pub(crate) type IncludeData = Result<Rc<[u8]>, IncludeError>;

impl State {
    /// src 블록 fc 를 불러온다. 경고(까닭별 코드, 블록 안 글과 함께 적은 것, 줄 끝 섞임)는 여기서 낸다(블록마다 한 번). 결과는 문서
    /// 모델(`Doc::code_text`·`Doc::code_source`)이 다시 쓴다.
    pub(crate) fn code_source(&mut self, tree: &Tree, fc: NodeId, src: &[u8]) -> Rc<CodeSrc> {
        if let Some(cs) = self.src_out.get(&fc) {
            return cs.clone();
        }
        let line = self.lines.line(tree.pos(fc));
        if has_code_body(tree, fc, &self.src) {
            let msg = cat!["코드 블록 안 글과 src 가 함께 있음 — src 파일(", src, ") 내용을 쓰고 블록 안 글은 버림"];
            self.warn(line, WARN_CODE_SRC_IGNORED, msg);
        }
        let cs = self.load_code_source(line, src).unwrap_or_else(|(msg, code)| {
            self.warn(line, code, msg.clone());
            CodeSrc { src: src.to_vec(), err: Some((msg, code)), ..CodeSrc::default() }
        });
        let cs = Rc::new(cs);
        self.src_out.insert(fc, cs.clone());
        cs
    }

    /// 경로를 검사하고 읽어 정규화한다. 못 쓰면 (문구, 경고 코드).
    fn load_code_source(&mut self, line: usize, src: &[u8]) -> Result<CodeSrc, (Vec<u8>, &'static str)> {
        let fail = |e: IncludeError| (include_message(src, &e), e.kind.code());
        let rel = check_include_path(src).map_err(fail)?;
        if self.opts.read_include.is_none() {
            let msg = cat!["`", src, "` — 문서 파일 경로 없이 검사해 src 를 확인하지 못함(문서 파일로 열거나 경로로 검사합니다)"];
            return Err((msg, WARN_CODE_SRC_UNCHECKED));
        }
        let data = match self.src_files.get(&rel) {
            Some(d) => d.clone(),
            None => {
                let d = self.read_include(&rel);
                self.src_files.insert(rel.clone(), d.clone());
                d
            }
        };
        let data = data.map_err(fail)?;
        let b = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
        let (crlf, lf, cr) = count_eol(b);
        let eol = if crlf >= lf && crlf >= cr && crlf > 0 {
            "crlf"
        } else if cr > lf && cr > crlf {
            "cr"
        } else {
            ""
        };
        if [crlf, lf, cr].iter().filter(|n| **n > 0).count() > 1 {
            let want = if eol.is_empty() { "LF".to_owned() } else { eol.to_ascii_uppercase() };
            let msg = cat![
                "`",
                src,
                format!(
                    "` 의 줄 끝이 섞여 있음(CRLF {crlf}·LF {lf}·CR {cr}) — 화면은 같고, 내려받으면 줄 끝이 모두 {want} 로 맞춰짐"
                )
            ];
            self.warn(line, WARN_CODE_SRC_EOL, msg);
        }
        let mut text = replace_all(&replace_all(b, "\r\n", "\n"), "\r", "\n");
        let nonl = !text.is_empty() && !text.ends_with(b"\n");
        if nonl {
            text.push(b'\n');
        }
        // 읽은 파일의 경로는 UTF-8 이다(`read_include`)
        let href = self.opts.include_href.as_ref().zip(std::str::from_utf8(&rel).ok()).map(|(f, rel)| f(rel)).unwrap_or_default();
        let (n, bom) = (count(&text, "\n"), b.len() != data.len());
        Ok(CodeSrc { src: src.to_vec(), rel, text, n, bom, eol, nonl, href, err: None })
    }

    /// `Options::read_include` 로 rel 을 읽고 크기·UTF-8·문서 합 상한을 본다.
    ///
    /// 콜백이 받는 경로는 `&str` 이라, 깨진 UTF-8 이 든 경로는 부르지 않고 없는 파일로 둔다(글자를 바꿔 넘기면 다른 파일을 읽을 수 있다).
    /// Go 판은 바이트 그대로 부른다 — 그런 이름의 파일이 실제로 있는 곳에서만 결과가 갈린다.
    fn read_include(&mut self, rel: &[u8]) -> IncludeData {
        let unread = || IncludeError::new(IncludeKind::Missing, "읽지 못함");
        let read = self.opts.read_include.as_ref().ok_or_else(unread)?;
        let rel = std::str::from_utf8(rel).map_err(|_| IncludeError::from(IncludeKind::Missing))?;
        let b = read(rel).map_err(|e| {
            // 감싼 오류 속의 까닭도 찾는다(`errors.As`)
            let mut next: Option<&(dyn Error + 'static)> = Some(&*e);
            while let Some(e) = next {
                if let Some(e) = e.downcast_ref::<IncludeError>() {
                    return e.clone();
                }
                next = e.source();
            }
            unread()
        })?;
        if b.len() > MAX_INCLUDE_BYTES {
            return Err(IncludeKind::TooLarge.into());
        }
        if self.src_bytes + b.len() > MAX_INCLUDE_DOC_BYTES {
            let detail = format!("한 문서가 불러오는 파일의 합은 {}MB 까지", MAX_INCLUDE_DOC_BYTES >> 20);
            return Err(IncludeError::new(IncludeKind::TooLarge, detail));
        }
        if std::str::from_utf8(&b).is_err() {
            return Err(IncludeKind::NotUtf8.into());
        }
        if contains(&b, "\0") {
            return Err(IncludeError::new(IncludeKind::NotUtf8, "글자가 아닌 바이트(NUL)가 있음"));
        }
        self.src_bytes += b.len();
        Ok(b.into())
    }
}

/// 줄 끝 종류별 수다(CRLF·홀로 LF·홀로 CR).
fn count_eol(b: &[u8]) -> (usize, usize, usize) {
    let crlf = count(b, "\r\n");
    (crlf, count(b, "\n") - crlf, count(b, "\r") - crlf)
}

/// 펜스 안에 공백 아닌 글이 있는지다.
fn has_code_body(tree: &Tree, fc: NodeId, src: &[u8]) -> bool {
    tree[fc].lines.iter().any(|l| !trim_space(&l.value(src)).is_empty())
}

/// 불러오지 못한 src 블록 자리의 오류 칸이다 — 문구의 `…` 는 code 로 그린다(이스케이프한 뒤).
pub(crate) fn src_error_box(cx: &mut RenderContext<'_>, fc: NodeId, src: &[u8], msg: &[u8], code: &str) {
    cx.push(r#"<div class="code-src-error""#);
    data_attrs(cx, fc);
    attr(cx.out, "data-src", src);
    attr(cx.out, "data-code", code);
    cx.push(r#" role="note"><strong>코드 파일을 불러오지 못함</strong> "#);
    cx.push(cat![code_spans(msg), "</div>\n"]);
}

/// 글을 이스케이프하고 짝이 맞는 `…` 를 `<code>` 로 바꾼다(짝이 안 맞으면 글자 그대로).
pub(crate) fn code_spans(s: &[u8]) -> Vec<u8> {
    let parts: Vec<_> = s.split(|&c| c == b'`').collect();
    if parts.len() % 2 == 0 {
        return escape_html(s).into_owned();
    }
    let mut out = Vec::new();
    for (i, p) in parts.into_iter().enumerate() {
        let e = escape_html(p);
        out.extend(if i % 2 == 1 { cat!["<code>", e, "</code>"] } else { e.into_owned() });
    }
    out
}

impl CodeSrc {
    /// 불러온 src 블록의 pre 표시다 — 내려받기(화면)가 원본 바이트를 되살리는 데 쓴다.
    pub(crate) fn attrs(&self, out: &mut Vec<u8>) {
        attr(out, "data-src", &self.src);
        attr(out, "data-src-name", path_base(&self.rel));
        if self.bom {
            attr(out, "data-src-bom", "1");
        }
        if !self.eol.is_empty() {
            attr(out, "data-src-eol", self.eol);
        }
        if self.nonl {
            attr(out, "data-src-nonl", "1");
        }
        if !self.href.is_empty() {
            attr(out, "data-src-href", &self.href);
        }
    }
}

/// src 블록의 불러온 결과다(문서 모델 — 내보내기가 쓴다). `err` 가 비지 않으면 불러오지 못한 블록이고 `text` 는 비어 있다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeSource {
    /// 원문에 적힌 src 값
    pub src: Vec<u8>,
    /// 파일 이름(src 의 마지막 이름)
    pub name: Vec<u8>,
    /// 불러온 글자(줄 끝 \n, \n 으로 끝난다)
    pub text: Vec<u8>,
    /// 오류 칸 문구(경고와 같은 글)
    pub err: Vec<u8>,
    /// 오류의 경고 코드
    pub code: &'static str,
}

impl From<&CodeSrc> for CodeSource {
    fn from(cs: &CodeSrc) -> CodeSource {
        let src = cs.src.clone();
        match &cs.err {
            Some((msg, code)) => CodeSource { src, err: msg.clone(), code, ..CodeSource::default() },
            None => CodeSource { src, name: path_base(&cs.rel).to_vec(), text: cs.text.clone(), ..CodeSource::default() },
        }
    }
}

/// 그림·수식이 되는 언어다 — src 를 쓰지 않는다.
pub(crate) fn is_drawn(info: &CodeInfo) -> bool {
    matches!(&info.lang[..], b"math" | b"mermaid")
}

/// 원문에서 코드 블록 src= 가 불러올 경로(문서 폴더 기준, [`check_include_path`] 로 정리한 슬래시 경로)를 원문 차례로, 겹침 없이
/// 돌려준다(호스트가 렌더 전에 불러올 파일의 상태로 다시 그리기 도장을 만든다). 렌더와 같은 파서·펜스 판정·info 해석을 쓰되 렌더는 하지
/// 않는다. 노트(:::notes) 안 블록도 넣는다. 그림·수식(mermaid·math)의 src 는 쓰지 않으므로 빼고, `check_include_path` 를 통과하지 못한 값도
/// 뺀다(읽지 않는다). 블록 중첩 상한을 넘어 원문 글자로 보이는 문서는 코드 블록이 없으므로 비어 있다.
pub fn code_src_paths(src: &[u8]) -> Vec<Vec<u8>> {
    let src = normalize(src);
    let (meta, body, ..) = parse_frontmatter(&src, &[]);
    let body: Rc<[u8]> = body.into();
    let Ok(pass) = Pass::parse(body.clone(), &Rc::new(meta), &Rc::new(Options::default()), MAX_NESTING_DEPTH) else {
        return Vec::new();
    };
    let tree = &pass.cx.tree;
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut walk = Walk::new(pass.doc);
    while let Some((n, entering)) = walk.next(tree, WalkStatus::Continue) {
        if !entering || !matches!(tree[n].data, NodeData::FencedCodeBlock { .. }) {
            continue;
        }
        let info = parse_code_info(&fence_info(tree, n, &body));
        let path = info.src.as_ref().filter(|_| !is_drawn(&info)).and_then(|s| check_include_path(s).ok());
        out.extend(path.filter(|p| !out.contains(p)));
    }
    out
}
