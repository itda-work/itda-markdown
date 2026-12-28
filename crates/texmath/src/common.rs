//! 두 엔진 판(`engine_native.rs`·`engine_wasm.rs`)이 함께 쓰는 옵션과 오류 고르기(Go 판 `temmlcommon.go`).

use crate::{Code, Error, MAX_EXPAND, MAX_LENGTH_EM};

/// Temml `renderToString` 의 옵션을 JSON 으로 적은 것.
///
/// `macros` 를 주지 않는다 — 렌더마다 새 매크로 표라 `\gdef` 도 그 수식 밖으로 나가지 않는다.
/// `maxSize` 는 [em, pt] 상한, `maxExpand` 는 매크로 확장 횟수 상한이다.
pub(crate) fn options_json(display: bool) -> String {
    format!(
        r#"{{"displayMode":{display},"throwOnError":true,"trust":false,"strict":false,"xml":true,"annotate":false,"maxSize":[{MAX_LENGTH_EM},{}],"maxExpand":{MAX_EXPAND}}}"#,
        MAX_LENGTH_EM * 10
    )
}

/// Temml 이 `ParseError` 가 아닌 것을 던졌을 때의 문장. JS 엔진이 지은 문장은 판마다 달라 내보이지 않는다.
pub(crate) const INTERNAL_MSG: &str = "수식 엔진 내부 오류(Temml 이 문법 오류가 아닌 예외를 냄)";

/// 엔진을 올리지 못했을 때의 오류.
pub(crate) fn load_error(why: impl std::fmt::Display) -> Error {
    Error::new(Code::Engine, format!("수식 엔진을 올리지 못함: {why}"))
}

/// Temml 이 던진 값을 고른다. `msg` 는 그 값이 `ParseError`(name 이 "ParseError" 이고 message 가 글자인 객체)일 때의 message 다.
pub(crate) fn classify_thrown(msg: Option<&str>) -> Error {
    match msg {
        Some(m) => classify_error(m),
        None => Error::new(Code::Engine, INTERNAL_MSG),
    }
}

/// Temml 의 영어 오류 문장을 고른다. 모르는 명령은 따로 알린다.
fn classify_error(msg: &str) -> Error {
    let msg = msg.split('\n').next().unwrap_or_default().trim();
    let msg = msg.strip_prefix("ParseError:").unwrap_or(msg).trim();
    let first_word = |rest: &str| rest.split(' ').next().unwrap_or_default().to_owned();
    for p in ["Unsupported function name: ", "Undefined control sequence: "] {
        if let Some(rest) = msg.strip_prefix(p) {
            let name = first_word(rest);
            return Error::on(Code::Unsupported, format!("지원하지 않는 명령 {name}"), name);
        }
    }
    if let Some(rest) = msg.strip_prefix("No such environment: ") {
        let name = first_word(rest);
        return Error::on(Code::Unsupported, format!("지원하지 않는 환경 {name}"), name);
    }
    if let Some(env) = msg.strip_suffix(" can be used only in display mode.") {
        let env = env.trim_matches(['{', '}']);
        let env = env.strip_suffix('*').unwrap_or(env);
        return Error::new(Code::Syntax, format!("환경 {env} 은 $$…$$ 블록 수식에서만 쓴다"));
    }
    if msg.starts_with("Too many expansions") {
        return Error::new(Code::Limit, format!("매크로 확장이 {MAX_EXPAND} 번을 넘음(재귀 매크로?)"));
    }
    Error::new(Code::Syntax, format!("수식 문법 오류: {}", clip(msg, 120)))
}

pub(crate) fn clip(s: &str, n: usize) -> String {
    match s.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_owned(),
    }
}
