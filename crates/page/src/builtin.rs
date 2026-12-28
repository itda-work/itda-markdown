//! 바이너리에 든 테마.

use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

use crate::files::Files;
use crate::theme::{Themes, load_theme_set, load_themes};

static BUILTIN: RwLock<Option<Arc<Files>>> = RwLock::new(None);

/// 내장 테마 묶음이다(맨 위 폴더마다 테마 하나). 기본은 `themes` 크레이트의 것이다. [`builtin_themes`]·[`theme_set`]·[`crate::check`] 가 모두
/// 이것을 읽는다.
pub fn builtin() -> Arc<Files> {
    if let Some(f) = &*BUILTIN.read().unwrap_or_else(PoisonError::into_inner) {
        return f.clone();
    }
    let mut slot = BUILTIN.write().unwrap_or_else(PoisonError::into_inner);
    slot.get_or_insert_with(|| Arc::new(Files::embedded(themes::FILES))).clone()
}

/// 앱이 자기 테마를 더한 묶음을 내장 테마로 삼는다 — 첫 호출 전에 정한다([`crate::set_shell_css`] 와 같은 꼴).
pub fn set_builtin(files: Files) {
    *BUILTIN.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(files));
}

/// 바이너리에 든 테마다.
pub fn builtin_themes() -> Result<Themes, Vec<u8>> {
    load_themes(&builtin())
}

/// 내장 테마와 사용자 테마 폴더(`dir`)를 함께 불러온다.
pub fn theme_set(dir: &Path) -> Result<Themes, Vec<u8>> {
    load_theme_set(&builtin(), dir)
}
