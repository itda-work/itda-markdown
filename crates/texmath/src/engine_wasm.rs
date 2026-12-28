//! wasm 판의 엔진(Go 판 `temml_js.go`): 페이지가 올린 `globalThis.temml.renderToString` 을 부른다. Temml 을 내장하지 않는다.
//!
//! 네이티브 판과 다른 점: 동기 JS 호출은 끊을 수 없어 수식 하나의 시간 상한이 없고, 예외 뒤에도 같은 전역 Temml 을 계속 부른다.
//! 네이티브 판과 같은 결과인지는 `crates/wasm/tests/node.rs` 가 node 에서 견준다.

use js_sys::{Function, JsString, Reflect};
use wasm_bindgen::{JsCast, JsValue};

use crate::Error;
use crate::common::{classify_thrown, load_error, options_json};

pub(crate) fn temml(tex: &str, display: bool) -> Result<String, Error> {
    let get = |o: &JsValue, k: &str| Reflect::get(o, &JsValue::from_str(k)).unwrap_or(JsValue::UNDEFINED);
    let temml = get(&js_sys::global(), "temml");
    if !temml.is_object() && !temml.is_function() {
        return Err(load_error("globalThis.temml 이 없음"));
    }
    let Ok(render) = get(&temml, "renderToString").dyn_into::<Function>() else {
        return Err(load_error("temml.renderToString 이 함수가 아님"));
    };
    match render.call2(&JsValue::UNDEFINED, &JsValue::from_str(tex), &options(display)) {
        // 외톨이 서로게이트는 하나마다 U+FFFD 가 된다
        Ok(v) => match v.dyn_into::<JsString>() {
            Ok(s) => Ok(String::from(s)),
            Err(_) => Err(load_error("renderToString 이 글자를 돌려주지 않음")),
        },
        Err(thrown) => {
            let is_parse = thrown.is_object() && get(&thrown, "name").as_string().as_deref() == Some("ParseError");
            let msg = if is_parse { get(&thrown, "message").as_string() } else { None };
            Err(classify_thrown(msg.as_deref()))
        }
    }
}

/// 옵션 객체. CSP 가 `eval` 을 막는 페이지에서도 되게 JSON 으로 만든다.
fn options(display: bool) -> JsValue {
    js_sys::JSON::parse(&options_json(display)).unwrap_or(JsValue::UNDEFINED)
}
