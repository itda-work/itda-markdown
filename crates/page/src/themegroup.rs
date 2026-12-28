//! 테마의 성격 묶음(theme.json 의 group). 묶음 기준은 쓰임새가 아니라 성격·무드다.

use crate::theme::Theme;

/// 테마의 성격 묶음 하나다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeGroup {
    /// theme.json 에 적는 값
    pub name: &'static str,
    /// 테마 고르기에 보일 한글 이름
    pub title: &'static str,
}

/// 어휘이자 표시 순서다. spec/themes.md 2장의 묶음 표와 같다. 앱은 이것으로 테마 고르기를 묶고 한글 이름을 보인다. 묶음이 없는
/// 테마([`Theme::group`] 이 빈 글)는 앱이 따로 둔다.
pub const THEME_GROUPS: [ThemeGroup; 5] = [
    ThemeGroup { name: "basic", title: "기본" },
    ThemeGroup { name: "formal", title: "단정·격식" },
    ThemeGroup { name: "vivid", title: "선명·브랜드" },
    ThemeGroup { name: "editorial", title: "감성·에디토리얼" },
    ThemeGroup { name: "dark", title: "다크" },
];

pub(crate) fn valid_theme_group(name: &str) -> bool {
    THEME_GROUPS.iter().any(|g| g.name == name)
}

pub(crate) fn theme_group_names() -> String {
    THEME_GROUPS.map(|g| g.name).join("·")
}

impl Theme {
    /// theme.json 의 group 이 어휘 밖일 때의 경고 문장이다(없으면 빈 글). 그 테마는 쓸 수 있고 group 은 빈 글이다. 내장 테마에서는
    /// [`crate::builtin_theme_problems`] 가 문제로 잡는다.
    pub fn group_warning(&self) -> &str {
        &self.group_warn
    }
}
