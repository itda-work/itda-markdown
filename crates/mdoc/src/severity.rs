//! 경고의 심각도([`Warning::severity`]). 받는 쪽이 무엇을 할지 — 묶기가 거부할지, 화면이 어떻게 보일지 — 가르는 값이고 렌더는 그대로다.

use crate::shared::{WARN_SPEAKER_EXPOSED, WARN_TODO_LEFT, WARN_UNKNOWN_CONTAINER, Warning};

/// 저자의 뜻과 다르게 나간다 — 게시 묶기가 거부할 일.
pub const SEVERITY_ERROR: &str = "error";
/// 버리거나 글자로 둔 곳이 있다.
pub const SEVERITY_WARNING: &str = "warning";
/// 안내다 — 고치지 않아도 된다.
pub const SEVERITY_INFO: &str = "info";

/// 경고 코드의 심각도 — 코드 → 심각도의 하나뿐인 표다. 여기 없는 코드는 warning 이다. 안내서의 심각도 표(`spec/markdown.md` 9장)와 시험이
/// 묶는다. 이 크레이트 밖에서 더하는 코드도 받는다.
pub fn severity_of(code: &str) -> &'static str {
    match code {
        WARN_UNKNOWN_CONTAINER | WARN_SPEAKER_EXPOSED => SEVERITY_ERROR,
        WARN_TODO_LEFT => SEVERITY_INFO,
        _ => SEVERITY_WARNING,
    }
}

/// 경고마다 심각도를 채운다. 경고를 만드는 자리마다 적지 않고 결과를 내보내는 곳에서 한 번 부른다.
pub fn with_severity(mut ws: Vec<Warning>) -> Vec<Warning> {
    for w in &mut ws {
        w.severity = severity_of(w.code);
    }
    ws
}
