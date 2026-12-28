//! 브라우저용 렌더 입구(Go 판 `cmd/itda-markdown-wasm` 을 옮긴 것). `scripts/build-wasm-rs.sh`(`just rs-wasm`)가 만든다.
//!
//! 페이지가 보는 것은 받침 JS(`web/viewer/itda-markdown-rs.js`)가 두는 전역 `itdaMarkdown` 의 `render`·`themes`·`themeCSS`·`version` 이다.
//! 인자의 형을 가리고 옵션 객체를 JSON 글로 바꾸는 것, 죽은 인스턴스를 버리고 새로 만드는 것은 받침 JS 의 몫이다. 여기는 글을 받아 글을
//! 돌려준다.
//!
//! 경로는 늘 빈 값이고 파일에 손대지 않는다. 폴더 기본값은 옵션으로 받은 내용만 쓰고, 테마는 내장뿐이다. 수식은 페이지가 올린
//! `globalThis.temml` 이 그린다(`crates/texmath/src/engine_wasm.rs`).

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
mod js;
mod opts;

use std::path::Path;
use std::sync::OnceLock;

use mdoc::Options;
use page::{CssMode, Themes, View, builtin_themes, render_view_opts};

use opts::{CssOpts, RenderOpts};

fn builtin() -> Result<&'static Themes, &'static [u8]> {
    static THEMES: OnceLock<Result<Themes, Vec<u8>>> = OnceLock::new();
    THEMES.get_or_init(builtin_themes).as_ref().map_err(Vec::as_slice)
}

fn text(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn view_json(v: &View) -> String {
    let mut out = Vec::new();
    v.write_json(&mut out);
    text(out)
}

/// 그리지 못한 까닭만 든 View JSON.
pub fn error_view(why: &str) -> String {
    let v = view_json(&View { error: why.to_owned(), warnings: Some(Vec::new()), ..View::default() });
    // Go 판은 테마 목록을 채우지 않은 View 를 `null` 로 적는다. `page` 의 View 는 채우지 않은 것과 빈 목록을 가르지 않는다
    v.replacen(r#""themes":[]"#, r#""themes":null"#, 1)
}

/// 원문을 그려 View JSON 을 낸다. `opts` 는 옵션의 JSON 글이다(없으면 기본값). 옵션 오류는 View 의 `error` 칸이다.
pub fn render(src: &str, opts: Option<&str>) -> String {
    let o: RenderOpts = match opts::read(opts) {
        Ok(o) => o,
        Err(why) => return error_view(&why),
    };
    let ts = match builtin() {
        Ok(ts) => ts,
        Err(why) => return error_view(&format!("테마를 불러오지 못함: {}", String::from_utf8_lossy(why))),
    };
    let folder = o.folder_meta.unwrap_or_default();
    let mo = Options { allow_remote_images: o.allow_remote_images, drop_notes: o.drop_notes, ..Options::default() };
    view_json(&render_view_opts(src.as_bytes(), Path::new(""), ts, &o.theme, mo, Some(folder)))
}

/// 테마 목록 JSON.
pub fn themes() -> String {
    let Ok(ts) = builtin() else { return "[]".to_owned() };
    let mut out = Vec::new();
    gostd::json::list(&mut out, Some(&ts.list()), |out, t| t.write_json(out));
    text(out)
}

/// 테마 하나의 CSS. 없는 이름이거나 옵션을 읽지 못하면 `None` 이다.
pub fn theme_css(name: &str, opts: Option<&str>) -> Option<String> {
    let o: CssOpts = opts::read(opts).ok()?;
    let t = builtin().ok()?.get(name)?;
    Some(text(t.style_sheet(CssMode { unscoped: o.unscoped, ..CssMode::default() })))
}
