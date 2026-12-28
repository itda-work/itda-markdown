//! 원문 → [`View`] 조립. 파일 읽기·감시·그림 내주기는 앱 몫이라 여기 없다.

use std::path::Path;
use std::sync::Arc;

use mdoc::gotext::quote;
use mdoc::metavalues::resolve_frontmatter;
use mdoc::severity::severity_of;
use mdoc::{FolderMeta, Options, WARN_REMOTE_IMAGE, Warning, render};

use crate::cat;
use crate::foldermeta;
use crate::gopath::{OS, base, ext};
use crate::osfile::path_bytes;
use crate::theme::{Theme, Themes};
use crate::view::{View, assemble, code_view, list_style, slide_view};

pub use crate::view::{meta_label, themed_value};

/// 원문을 테마로 조립해 화면에 넘길 [`View`] 를 만든다. `img_prefix` 는 상대 경로 그림 앞에 붙는 주소 머리다
/// (`mdoc::Options::local_image_prefix` — 문서 창은 "/_doc/"·탭별 주소, 비면 상대 경로 그대로).
pub fn render_view(src: &[u8], path: &Path, img_prefix: &str, ts: &Themes, theme_override: &str, allow_remote: bool) -> View {
    let opts = Options { allow_remote_images: allow_remote, local_image_prefix: img_prefix.to_owned(), ..Options::default() };
    render_view_opts(src, path, ts, theme_override, opts, None)
}

/// 문서의 theme: 를 쓸 수 없어 다른 테마로 보일 때의 경고 코드다. 렌더러(mdoc)가 아니라 테마를 고르는 여기서 더한다 — 입구 안내서의 경고 코드
/// 표에 함께 있다.
pub const WARN_UNKNOWN_THEME: &str = "unknown-theme";

/// [`render_view`] 와 같되 렌더 옵션을 통째로 받는다 — 공유 화면이 슬라이드 노트를 뺄 때(`opts.drop_notes`).
///
/// 폴더 기본값: `folder` 가 `None` 이고 `path` 가 있으면 문서 위 폴더의 `_metadata.yml` 을 읽어 frontmatter 기본값으로 넘긴다(모든 렌더 입구가 이
/// 함수를 지나므로 미리보기·발표·PDF·공유·고침 요청·검사가 같은 합친 값을 쓴다). 파일 읽기는 이쪽에서, 합치기는 mdoc 이 한다. 부르는 쪽이
/// `Some` 으로 주면 그 값을 그대로 쓴다(폴더 설정 편집 화면의 미리보기 — 디스크 대신 폼이 만들 내용으로 렌더한다. 빈 목록이면 상속이 없다).
/// `opts.folder_meta` 는 이 값으로 덮는다 — Go 판은 그 칸의 nil 과 빈 목록을 가려 썼고, 여기서는 인자를 나눴다.
///
/// `:::` 이름 검사(unknown-container)의 아는 이름도 정하지 않았으면 여기서 테마 묶음의 것으로 채운다([`Themes::container_names`]).
pub fn render_view_opts(
    src: &[u8],
    path: &Path,
    ts: &Themes,
    theme_override: &str,
    mut opts: Options,
    folder: Option<Vec<FolderMeta>>,
) -> View {
    opts.folder_meta = folder.unwrap_or_else(|| foldermeta::find_folder_metas(path));
    opts.container_names.get_or_insert_with(|| ts.container_names().to_vec());
    let file_name = base::<OS>(path_bytes(path)).to_vec();
    let mut v = View {
        path: path_bytes(path).to_vec(),
        themes: ts.list(),
        remote_allowed: opts.allow_remote_images,
        version: now(),
        theme_rev: ts.rev,
        file_name,
        ..View::default()
    };
    let r = match render(src, &opts) {
        Ok(r) => r,
        Err(e) => {
            v.error = e.to_string();
            return v;
        }
    };
    let doc_theme = &r.meta.theme;
    let t = pick_theme(ts, doc_theme, theme_override);
    let mut warnings = r.warnings.clone();
    let mut unknown = |message| {
        let severity = severity_of(WARN_UNKNOWN_THEME);
        warnings.push(Warning { severity, ..Warning::new(0, WARN_UNKNOWN_THEME, message) });
    };
    let q = quote(doc_theme.as_bytes());
    if let Some(dt) = ts.get(doc_theme) {
        v.doc_theme = dt.name.clone();
        v.doc_theme_from = doc_theme_from(src, &r.folder_meta, &opts.folder_meta);
    } else if let Some(why) = ts.broken(doc_theme) {
        unknown(cat!["테마 ", q, " 를 쓸 수 없음(", why, ") — ", t.name, " 로 보인다"]);
    } else if !doc_theme.is_empty() {
        unknown(cat!["모르는 테마 ", q, " — ", t.name, " 로 보인다"]);
    }
    v.theme = t.name.clone();
    v.theme_hash = t.hash.clone();
    (v.html, v.header, v.footer) = assemble(&r, &t);
    (v.h1_break, v.h1_always) = (t.h1_break, t.h1_always);
    v.list_style = list_style(&r.meta, &t);
    v.remote_images = warnings.iter().filter(|w| w.code == WARN_REMOTE_IMAGE).count();
    v.warnings = Some(warnings);
    v.paper = if r.meta.paper_size.is_empty() { "a4".to_owned() } else { r.meta.paper_size.clone() };
    v.slides = slide_view(&r);
    v.code = code_view(&r);
    v.logo = t.logo_url.clone();
    let keys = ["title", "subtitle", "author", "date", "organization", "doc-no", "classification"];
    v.info = Some(keys.into_iter().filter_map(|k| Some((k, themed_value(&r.meta, Some(&t), k)?))).collect());
    v.title = if r.meta.title.is_empty() {
        let e = ext::<OS>(&v.file_name).len();
        v.file_name[..v.file_name.len() - e].to_vec()
    } else {
        r.meta.title.into_bytes()
    };
    v.lang = r.meta.lang;
    v.toc = r.toc;
    v.editor_code_blocks = r.editor_tokens;
    (v.speaker, v.speaker_lines) = (r.speaker.unwrap_or_default(), r.speaker_lines);
    v.folder_meta = r.folder_meta;
    v
}

/// 지금 시각(1970 년부터의 나노초).
#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
fn now() -> i64 {
    foldermeta::nanos(std::time::SystemTime::now())
}

/// 표준 라이브러리의 시계는 `wasm32-unknown-unknown` 에서 panic 한다 — 페이지의 `Date.now()`(밀리초)로 읽는다. 같은 밀리초에 다시 렌더해도
/// 값은 오른다.
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
fn now() -> i64 {
    thread_local!(static LAST: std::cell::Cell<i64> = const { std::cell::Cell::new(0) });
    LAST.with(|last| later(js_sys::Date::now() as i64 * 1_000_000, last))
}

/// `now` 를 쓰되 앞에 낸 값(`last`)보다 적어도 1마이크로초 크게 한다. 받는 쪽은 이 값을 JS 의 수로 읽는데, 이 크기에서는 256 아래의 차이가
/// 사라진다 — 1 만 더하면 같은 값으로 보인다.
#[cfg(any(test, all(target_family = "wasm", target_os = "unknown")))]
fn later(now: i64, last: &std::cell::Cell<i64>) -> i64 {
    let t = now.max(last.get() + 1000);
    last.set(t);
    t
}

/// 합친 theme 값이 폴더 파일에서 왔으면 그 파일의 문서 기준 상대 경로다. 적용된 폴더 파일이 없으면(`applied` 가 비면) 문서가 정한 것이라 빈 글이다.
/// 출처는 렌더와 한 길(`resolve_frontmatter` — 같은 정리·합치기)로 본다 — 따로 계산하지 않는다(frontmatter 만 다시 푼다, 본문은 렌더하지 않는다).
fn doc_theme_from(src: &[u8], applied: &[String], folder: &[FolderMeta]) -> String {
    if applied.is_empty() {
        return String::new();
    }
    let (_, mut keys, _) = resolve_frontmatter(src, folder);
    keys.remove("theme").map(|k| k.from_rel).unwrap_or_default()
}

/// 화면에서 고른 테마 → 문서의 theme: → classic 순으로 고른다.
pub fn pick_theme(ts: &Themes, doc_theme: &str, theme_override: &str) -> Arc<Theme> {
    let named = [theme_override, doc_theme, "classic"].into_iter().filter(|n| !n.is_empty()).find_map(|n| ts.get(n));
    let first = || ts.order.first().map(|n| &ts.by_name[n]);
    let none = || Arc::new(Theme { name: "none".to_owned(), ..Theme::default() });
    named.or_else(first).cloned().unwrap_or_else(none)
}

/// 문서(`doc_path`)에 얹힐 폴더 기본값 파일(`_metadata.yml`)을 먼 폴더 → 가까운 폴더 순으로 돌려준다 — `mdoc::Options::folder_meta` 에 그대로
/// 넘긴다. [`render_view`]·[`crate::check`] 가 쓰는 것과 같다. `doc_path` 가 비면 빈 목록이다.
pub fn find_folder_metas(doc_path: &Path) -> Vec<FolderMeta> {
    foldermeta::find_folder_metas(doc_path)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    /// 시계가 멈추거나 뒤로 가도 JS 의 수(f64)로 읽은 값이 오른다. 시계가 앞서면 그 값을 그대로 쓴다.
    #[test]
    fn later_always_rises() {
        let start = 1_798_000_000_123 * 1_000_000;
        let last = Cell::new(0);
        assert_eq!(super::later(start, &last), start);
        let mut before = start;
        for step in 0..2000 {
            let t = super::later(start - step % 2 * 1_000_000, &last);
            assert!(t as f64 > before as f64, "{step}: {before} {t}");
            before = t;
        }
        assert_eq!(super::later(start + 5_000_000, &last), start + 5_000_000);
    }
}
