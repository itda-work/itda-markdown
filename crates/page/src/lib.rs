//! 원문 → 화면에 넘길 문서(Go 판 `page` 를 옮긴 것). Go 파일 하나가 같은 이름의 모듈 하나다.
//!
//! Go 에서 표준 꾸러미가 하던 몫은 따로 둔다: `files`(메모리 파일 묶음), `osfile`(운영 체제의 파일·`os.Root`), `gopath`(경로),
//! `themefile`(theme.json 풀기 — `encoding/json` 의 규칙과 오류 문구).
//!
//! 테마 폴더와 폴더 기본값(`_metadata.yml`)은 남이 만든 파일이다. 오류 문구에는 그 이름과 내용의 조각이 들어가므로 UTF-8 이 아닐 수 있어
//! 바이트로 둔다.

mod builtin;
mod builtincheck;
mod check;
mod compat;
mod containernames;
#[cfg(test)]
mod csstests;
mod files;
mod foldermeta;
#[cfg(test)]
mod fuzz;
mod gopath;
mod osfile;
mod render;
#[cfg(test)]
mod samples;
#[cfg(test)]
mod tests;
mod theme;
mod themecss;
mod themefile;
mod themegroup;
mod usertheme;
mod view;

pub use builtin::{builtin, builtin_themes, set_builtin, theme_set};
pub use builtincheck::builtin_theme_problems;
pub use check::{CheckMeta, CheckResult, CheckWarning, MAX_CHECK_BYTES, check, check_opts, load_check_themes};
pub use compat::{CssMode, NO_SCOPE_REASON, OldWebKit, fake_old_webkit};
pub use files::{Entry, Files, ReadError};
pub use foldermeta::{
    FOLDER_META_NAME, MAX_FOLDER_META_BYTES, MAX_FOLDER_META_DEPTH, MetaFileRead, folder_meta_stamp, folder_meta_stop,
    home_dir_for, read_folder_meta, read_meta_file,
};
pub use osfile::{abs, os_path, path_error};
pub use render::{WARN_UNKNOWN_THEME, find_folder_metas, meta_label, pick_theme, render_view, render_view_opts, themed_value};
pub use theme::{
    Theme, ThemeAsset, ThemeInfo, Themes, load_theme_set, load_themes, theme_file_type, theme_url, valid_theme_name,
};
pub use themecss::set_shell_css;
pub use themegroup::{THEME_GROUPS, ThemeGroup};
pub use usertheme::{NewTheme, create_user_theme, read_logo, user_themes_stamp};
pub use view::{AskView, CodeView, Part, SlideView, Slots, View, assemble};

/// 글과 바이트를 이어 `Vec<u8>` 로 만든다. 인자는 `AsRef<[u8]>` 다.
macro_rules! cat {
    ($($s:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut v: Vec<u8> = Vec::new();
        $(v.extend_from_slice(AsRef::<[u8]>::as_ref(&$s));)*
        v
    }};
}
pub(crate) use cat;
