//! 글 하나를 나누는 데 쓸 수 있는 시간.

use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
use std::time::Instant;

/// wasm 에서는 페이지의 시계를 쓴다. 기계의 시각을 바꾸면 함께 바뀐다.
#[cfg(target_family = "wasm")]
#[derive(Clone, Copy)]
struct Instant(f64);

#[cfg(target_family = "wasm")]
impl Instant {
    fn now() -> Instant {
        Instant(js_sys::Date::now())
    }

    fn elapsed(self) -> Duration {
        Duration::from_millis((js_sys::Date::now() - self.0).max(0.0) as u64)
    }
}

/// 시작한 때와 상한. 상한이 없으면 시계를 보지 않는다.
#[derive(Clone, Copy)]
pub(crate) struct Deadline(Option<(Instant, Duration)>);

impl Deadline {
    pub const NONE: Deadline = Deadline(None);

    pub fn after(limit: Duration) -> Deadline {
        Deadline(Some((Instant::now(), limit)))
    }

    pub fn passed(self) -> bool {
        self.0.is_some_and(|(start, limit)| start.elapsed() >= limit)
    }
}
