//! 원문 검사 — 문서 창과 같은 렌더러·테마 고르기로 경고를 모은다.

use std::path::Path;

use gostd::json::{Object, string};
use mdoc::{FolderMeta, Options, TocItem};

use crate::builtin::{builtin_themes, theme_set};
use crate::render::render_view_opts;
use crate::theme::Themes;

/// [`check`] 가 받는 원문 상한이다. 문서 창의 편집기·렌더 상한을 재 본 문서는 수백 KB 이고(64겹 중첩 시험의 8만 줄 문서가 약 1MB), MCP 응답·CLI 가 한
/// 번에 다룰 크기로 4MB 를 둔다 — 넘으면 검사하지 않고 알린다.
pub const MAX_CHECK_BYTES: usize = 4 << 20;

/// 경고 하나다(문서 창의 경고 단추와 같은 목록).
#[derive(Clone, Debug, PartialEq)]
pub struct CheckWarning {
    pub code: &'static str,
    pub line: usize,
    pub message: Vec<u8>,
    /// error·warning·info — 코드가 정한다
    pub severity: &'static str,
}

/// 검사한 문서의 정보 몇 가지다. 값은 글자 그대로다(문서 내용은 데이터).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckMeta {
    pub title: Vec<u8>,
    /// 실제로 보일 테마(모르면 classic)
    pub theme: String,
    /// 문서가 적은 theme:(쓸 수 있을 때만)
    pub doc_theme: String,
    /// frontmatter slides: 가 있다
    pub slides: bool,
    /// 목차에 드는 제목 수
    pub headings: usize,
}

/// [`check`] 의 결과다. 같은 원문·같은 path(문서 위 폴더의 `_metadata.yml` 까지 같으면)이면 같은 결과다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckResult {
    /// 검사한 원문 바이트의 sha256(앞 16자리)이다. path 가 있어도 원문만 해시한다 — 조상 폴더 파일이 달라지면 결과가 달라질 수 있으니
    /// `folder_meta` 를 함께 본다.
    pub source_hash: String,
    /// 이 판의 문법 단일본 해시(`mdsyntax::hash`)
    pub syntax_hash: String,
    /// 검사에 얹힌 폴더 `_metadata.yml` 의 문서 기준 상대 경로다(가까운 것부터). 같은 원문도 path 의 조상 파일에 따라 결과가 달라지므로 출처를 함께
    /// 돌려준다. 경로 없는 검사는 비어 있다.
    pub folder_meta: Vec<String>,
    pub warnings: Vec<CheckWarning>,
    pub meta: CheckMeta,
    /// 쪽 나눔·넘침까지 봤는지다. 늘 거짓 — 렌더 경고만 본다(쪽수·잘림은 문서 창·PDF 에서 본다).
    pub layout_checked: bool,
}

impl CheckResult {
    /// Go 판의 JSON 과 같은 바이트로 적는다. 펴 적으려면 `gostd::json::indent` 를 쓴다.
    pub fn write_json(&self, out: &mut Vec<u8>) {
        let mut o = Object::new(out);
        o.string("source_hash", &self.source_hash).string("syntax_hash", &self.syntax_hash);
        if !self.folder_meta.is_empty() {
            o.list("folder_meta", Some(&self.folder_meta), |out, f| string(out, f.as_bytes()));
        }
        o.list("warnings", Some(&self.warnings), |out, w| {
            let mut o = Object::new(out);
            o.string("code", w.code).int("line", w.line).string("message", &w.message).string("severity", w.severity);
            o.end();
        });
        let mut m = Object::new(o.key("meta"));
        m.string_if("title", &self.meta.title).string("theme", &self.meta.theme);
        m.string_if("doc_theme", &self.meta.doc_theme);
        m.bool("slides", self.meta.slides).int("headings", self.meta.headings);
        m.end();
        o.bool("layout_checked", self.layout_checked);
        o.end();
    }
}

/// 문서 창과 같은 렌더러·테마 고르기로 원문을 검사한다(앱의 검사 도구와 `itda-markdown check` 가 부른다). 창을 띄우지 않고, 테마 폴더와 path 가
/// 있으면 그 위 폴더의 `_metadata.yml` 만 읽는다 — 원격 그림은 문서 창의 기본처럼 불러오지 않은 것으로 센다. 폴더 파일은 frontmatter 기본값으로
/// 함께 검사에 얹힌다(문서 창과 같은 값). path 가 비면 상속이 없다. `ts` 는 쓸 테마 묶음이다(`None` 이면 내장 테마만).
pub fn check(src: &[u8], path: &Path, ts: Option<&Themes>) -> Result<CheckResult, Vec<u8>> {
    check_opts(src, path, ts, Options::default(), None)
}

/// [`check`] 와 같되 렌더 옵션을 받는다 — 호스트 앱이 코드 블록 src= 읽기(`Options::read_include`)를 넘길 때 쓴다. 원격 그림은 늘 불러오지 않은
/// 것으로 세고 그림 주소 머리는 비우며, 발표자 노트(`:::speaker`) 안의 경고도 싣는다(`opts` 의 세 값은 쓰지 않는다). 발표자 노트 안의 경고는
/// 줄·코드와 코드마다 정한 문구뿐이다 — 노트의 글은 결과에 없다. `folder` 는 [`render_view_opts`] 와 같다.
pub fn check_opts(
    src: &[u8],
    path: &Path,
    ts: Option<&Themes>,
    opts: Options,
    folder: Option<Vec<FolderMeta>>,
) -> Result<CheckResult, Vec<u8>> {
    if src.len() > MAX_CHECK_BYTES {
        return Err(format!("문서가 너무 큼({}바이트 — 상한 {MAX_CHECK_BYTES})", src.len()).into());
    }
    let builtin;
    let ts = match ts {
        Some(ts) => ts,
        None => {
            builtin = builtin_themes()?;
            &builtin
        }
    };
    let opts = Options { allow_remote_images: false, local_image_prefix: String::new(), speaker: true, ..opts };
    let v = render_view_opts(src, path, ts, "", opts, folder);
    if !v.error.is_empty() {
        return Err(v.error.into()); // 렌더러 내부 실패뿐이다 — 문법 문제는 경고로 온다
    }
    let warnings = v.warnings.into_iter().flatten();
    Ok(CheckResult {
        source_hash: gostd::sha256::hex(src)[..16].to_owned(),
        syntax_hash: mdsyntax::hash(),
        folder_meta: v.folder_meta,
        warnings: warnings
            .map(|w| CheckWarning { code: w.code, line: w.line, message: w.message, severity: w.severity })
            .collect(),
        meta: CheckMeta {
            title: v.title,
            theme: v.theme,
            doc_theme: v.doc_theme,
            slides: v.slides.present,
            headings: count_headings(&v.toc),
        },
        layout_checked: false,
    })
}

/// [`check`] 가 쓸 테마 묶음이다 — 내장 테마와 사용자 테마 폴더(`dir`, 비면 내장만).
pub fn load_check_themes(dir: &Path) -> Result<Themes, Vec<u8>> {
    if dir.as_os_str().is_empty() { builtin_themes() } else { theme_set(dir) }
}

/// 목차 트리의 제목 수다(toc-depth·.unlisted 를 따르고 노트 안 제목을 뺀 목차 기준).
fn count_headings(items: &[TocItem]) -> usize {
    items.iter().map(|it| 1 + count_headings(&it.children)).sum()
}
