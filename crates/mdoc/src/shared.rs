//! 머리말 모듈이 쓰는, 다른 Go 파일의 것(`mdoc.go` 의 경고, `imagebox.go`·`attrs.go` 의 길이). 그 파일들의 모듈이 들어오면 거기 것으로 바꾸고
//! 이 파일은 지운다.

/// 렌더하면서 버리거나 고친 것 하나.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Warning {
    /// 원문 줄 번호(1부터). 모르면 0.
    pub line: usize,
    pub code: &'static str,
    pub message: String,
    /// 심각도(`severity.rs`).
    pub severity: &'static str,
    /// 경고가 말하는 정규 키 경로(`theme`·`slides.font-scale`). 머리말 값 경고에만 있고, JSON 에는 내지 않는다.
    pub key: String,
}

pub const WARN_FRONTMATTER_INVALID: &str = "frontmatter-invalid";
pub const WARN_FRONTMATTER_VALUE: &str = "frontmatter-value";
pub const WARN_FRONTMATTER_TYPO: &str = "frontmatter-typo";
pub const WARN_FOLDER_SLIDES_UNUSED: &str = "folder-slides-unused";
pub const WARN_UNKNOWN_CONTAINER: &str = "unknown-container";
pub const WARN_SPEAKER_EXPOSED: &str = "speaker-exposed";
pub const WARN_TODO_LEFT: &str = "todo-left";

/// image-margin·image-padding 이 틀렸을 때 경고에 적는 바라는 꼴.
pub const IMAGE_BOX_WANT: &str = "길이 1~4개(숫자 + mm·cm·in·pt·pc·px·em·rem·ch, 단위 없으면 px — % ·음수 제외, 공백으로 가름)";

/// CSS 축약 1~4값을 값마다 CSS 길이로 고쳐 공백 하나로 잇는다(단위 없는 숫자는 px).
pub fn norm_box_shorthand(v: &[u8]) -> Option<String> {
    let vals: Vec<String> = std::str::from_utf8(v).ok()?.split_whitespace().map(box_length).collect::<Option<_>>()?;
    (1..=4).contains(&vals.len()).then(|| vals.join(" "))
}

/// `^(?:\d+(?:\.\d+)?|\.\d+)(?:mm|cm|in|pt|pc|px|em|rem|ch)?$`
fn box_length(v: &str) -> Option<String> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(v);
    let mut unit = &v[whole..];
    if let Some(r) = unit.strip_prefix('.') {
        let n = digits(r);
        if n == 0 {
            return None;
        }
        unit = &r[n..];
    } else if whole == 0 {
        return None;
    }
    match unit {
        "" => Some(format!("{v}px")),
        "mm" | "cm" | "in" | "pt" | "pc" | "px" | "em" | "rem" | "ch" => Some(v.to_owned()),
        _ => None,
    }
}
