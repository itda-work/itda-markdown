//! TeX 수식 하나를 MathML 로 바꾼다. Go 판 `texmath` 를 옮긴 것이다.
//!
//! 변환은 Temml 이 한다. 네이티브 판은 내장한 Temml 을 QuickJS 에서 돌리고(`engine_native.rs`), wasm 판은 페이지가 올린
//! `globalThis.temml` 을 부른다(`engine_wasm.rs`). 두 판의 옵션·오류 고르기는 `common.rs` 한 곳이다.
//! Temml 의 결과는 그대로 내지 않는다.
//!
//! - 앞(`check.rs`): 길이·중첩 상한, 문서에 모양을 적는 명령을 막는다.
//! - 뒤(`sanitize.rs`): 결과 XML 을 다시 읽어 허용 목록의 요소·속성·값만 다시 쓴다. `style` 은 정해진 class 로 바꾸고,
//!   모르는 것이 하나라도 있으면 그 수식을 그리지 않는다.
//!
//! 수식마다 Temml 의 매크로 표가 새로 만들어진다 — `\def`·`\newcommand` 는 그 수식 안에서만 산다.

mod check;
mod common;
#[cfg(not(target_family = "wasm"))]
#[path = "engine_native.rs"]
mod engine;
#[cfg(target_family = "wasm")]
#[path = "engine_wasm.rs"]
mod engine;
mod sanitize;
mod tables;
mod xml;

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

/// 수식 하나의 TeX 길이(바이트).
pub const MAX_INPUT_BYTES: usize = 4000;
/// `{ … }`·`\begin…\end`·`\left…\right` 의 중첩.
pub const MAX_DEPTH: i64 = 32;
/// 매크로 확장 횟수(Temml `maxExpand`).
pub const MAX_EXPAND: u32 = 500;
/// 길이 값(간격 등)의 절댓값 상한(em). 결과의 길이 속성도 이것으로 본다.
pub const MAX_LENGTH_EM: u32 = 10;
/// Temml 결과의 바이트 상한.
pub const MAX_OUTPUT: usize = 256 << 10;

/// 오류 코드.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// Temml 이 모르는 명령·환경
    Unsupported,
    /// 알지만 막은 명령(색·크기·HTML·주소·식 번호·배치)
    Blocked,
    /// 괄호가 맞지 않는 등 TeX 문법 오류
    Syntax,
    /// 길이·중첩·확장·시간·크기 상한
    Limit,
    /// 결과에 허용 목록 밖의 요소·속성·style 이 있음
    Output,
    /// 엔진을 올리지 못함(내부 오류)
    Engine,
}

impl Code {
    /// Go 판의 `Code…` 상수와 같은 글.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Unsupported => "unsupported",
            Code::Blocked => "blocked",
            Code::Syntax => "syntax",
            Code::Limit => "limit",
            Code::Output => "output",
            Code::Engine => "engine",
        }
    }
}

/// 수식을 그리지 못한 까닭. `msg` 는 사람에게 보이는 한국어 문장이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub code: Code,
    pub msg: String,
    /// 걸린 명령(`\color` 등). 모르면 빈 글.
    pub command: String,
}

impl Error {
    fn new(code: Code, msg: impl Into<String>) -> Self {
        Error { code, msg: msg.into(), command: String::new() }
    }

    fn on(code: Code, msg: impl Into<String>, command: impl Into<String>) -> Self {
        Error { code, msg: msg.into(), command: command.into() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {}

// 결과 기억. 넘치면 통째로 비운다(순서 관리 없이 메모리만 묶는다). 수식 수와 글자 수 둘로 묶는다.
const CACHE_MAX: usize = 4096;
const CACHE_MAX_BYTES: usize = 16 << 20;

/// TeX → 결과
type Results = HashMap<Box<[u8]>, Result<String, Error>>;

#[derive(Default)]
struct Cache {
    // 글 안(false)·블록(true). 열쇠를 복사하지 않고 찾으려고 둘로 나눈다
    map: [Results; 2],
    bytes: usize,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
    f(CACHE.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
}

/// TeX 수식(구분자 `$` 없이)을 `<math>` 하나로 바꾼다. `display` 면 `<math display="block">`.
/// UTF-8 이 아닌 바이트는 하나마다 U+FFFD 로 읽는다.
pub fn render(tex: &[u8], display: bool) -> Result<String, Error> {
    if tex.len() > MAX_INPUT_BYTES {
        // 기억하기 전에 거른다 — 긴 원문을 열쇠로 쥐지 않는다
        return Err(Error::new(Code::Limit, format!("수식이 너무 김({} 바이트, 상한 {MAX_INPUT_BYTES})", tex.len())));
    }
    if let Some(r) = with_cache(|c| c.map[usize::from(display)].get(tex).cloned()) {
        return r;
    }
    let r = render_new(&decode(tex), display);
    if matches!(&r, Err(e) if e.code == Code::Engine) {
        return r; // 내부 오류는 기억하지 않는다
    }
    let size = tex.len() + r.as_ref().map_or(0, String::len);
    with_cache(|c| {
        if c.map[0].len() + c.map[1].len() >= CACHE_MAX || c.bytes + size > CACHE_MAX_BYTES {
            *c = Cache::default();
        }
        c.map[usize::from(display)].insert(tex.into(), r.clone());
        c.bytes += size;
    });
    r
}

/// 기억을 거치지 않고 그린다.
fn render_new(tex: &str, display: bool) -> Result<String, Error> {
    let src = check::check(tex)?;
    let raw = engine::temml(&src, display)?;
    if raw.len() > MAX_OUTPUT {
        return Err(Error::new(Code::Limit, "수식의 결과가 너무 큼"));
    }
    sanitize::sanitize(&raw, display)
}

/// Go 의 `for range` 처럼 UTF-8 이 아닌 바이트를 하나마다 U+FFFD 로 바꾼다(`from_utf8_lossy` 는 이어진 것을 묶는다).
fn decode(b: &[u8]) -> Cow<'_, str> {
    if let Ok(s) = std::str::from_utf8(b) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(b.len());
    for c in b.utf8_chunks() {
        out.push_str(c.valid());
        out.extend(c.invalid().iter().map(|_| char::REPLACEMENT_CHARACTER));
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests;
