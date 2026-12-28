//! 받침 JS(`web/viewer/itda-markdown-rs.js`)가 부르는 함수들.
//!
//! wasm 에서는 panic 을 받지 못한다(`catch_unwind` 가 듣지 않는다). panic 의 글을 JS 예외로 던져 받침 JS 가 받게 한다. 던진 뒤의
//! 인스턴스는 빌린 채 남은 것이 있을 수 있어 다시 쓰면 안 된다 — 받침 JS 가 버리고 새로 만든다. 스택이 넘친 것은 여기를 지나지 않고
//! `WebAssembly.RuntimeError` 나 `RangeError` 로 나간다. 받침 JS 는 셋을 똑같이 다룬다.

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| wasm_bindgen::throw_str(info.payload_as_str().unwrap_or("panic"))));
}

#[wasm_bindgen]
pub fn render(src: &str, opts: Option<String>) -> String {
    #[cfg(feature = "fail-on-purpose")]
    fail_if_told();
    crate::render(src, opts.as_deref())
}

#[wasm_bindgen]
pub fn themes() -> String {
    #[cfg(feature = "fail-on-purpose")]
    fail_if_told();
    crate::themes()
}

#[wasm_bindgen]
pub fn theme_css(name: &str, opts: Option<String>) -> Option<String> {
    #[cfg(feature = "fail-on-purpose")]
    fail_if_told();
    crate::theme_css(name, opts.as_deref())
}

#[wasm_bindgen]
pub fn error_view(why: &str) -> String {
    crate::error_view(why)
}

/// 빌드가 넣은 itda-markdown 커밋(`scripts/build-wasm-rs.sh`). 없으면 빈 글이다.
#[wasm_bindgen]
pub fn commit() -> String {
    option_env!("ITDA_MARKDOWN_COMMIT").unwrap_or_default().to_owned()
}

/// 이 wasm 을 만든 컴파일러의 판. 없으면 빈 글이다.
#[wasm_bindgen]
pub fn toolchain() -> String {
    option_env!("ITDA_MARKDOWN_TOOLCHAIN").unwrap_or_default().to_owned()
}

/// 시험 전용: 페이지가 `globalThis.itdaMarkdownFail` 에 적은 꼴로 한 번 죽는다. 죽기 전에 상태를 빌린 채로 두어, 그 인스턴스를 다시 쓰면
/// 드러나게 한다.
#[cfg(feature = "fail-on-purpose")]
fn fail_if_told() {
    use std::cell::RefCell;
    use wasm_bindgen::JsValue;

    thread_local!(static HELD: RefCell<u8> = const { RefCell::new(0) });
    #[allow(unconditional_recursion)]
    fn deep(b: [u8; 1024]) -> usize {
        std::hint::black_box(deep(std::hint::black_box(b)) + 1)
    }

    HELD.with(|h| {
        let _held = h.borrow_mut(); // 앞에 죽은 인스턴스라면 여기서 panic 한다
        let (global, key) = (js_sys::global(), JsValue::from_str("itdaMarkdownFail"));
        let how = js_sys::Reflect::get(&global, &key).ok().and_then(|v| v.as_string());
        _ = js_sys::Reflect::delete_property(&global, &key);
        match how.as_deref() {
            Some("panic") => panic!("일부러 냄 {}", 7),
            Some("stack") => _ = deep([0; 1024]),
            Some("index") => _ = [1u8, 2, 3][std::hint::black_box(9)],
            _ => {}
        }
    });
}
