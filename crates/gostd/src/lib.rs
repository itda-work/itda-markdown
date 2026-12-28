//! Go 표준 꾸러미 가운데 결과가 바이트까지 같아야 하는 것. `mdsyntax`·`page` 가 함께 쓴다.
//!
//! - [`html`] — `html.EscapeString`
//! - [`json`]: `encoding/json` 의 읽기(오류 문구까지)와 쓰기(HTML 이스케이프·소수 꼴)
//! - [`sha256`]: `crypto/sha256` 과 `encoding/hex`

pub mod html;
pub mod json;
pub mod sha256;
