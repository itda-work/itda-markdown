//! 링크·이미지 주소 규칙(1.9).
//!
//! 링크는 허용 목록이다: 상대 경로·#조각, http·https·mailto·tel.
//! 설계 문서는 javascript·vbscript·data·file 을 막는다고 적었지만, 목록 밖의 스킴(ms-msdt:·search-ms: 처럼
//! Windows 프로토콜 처리기를 부르는 것)도 같은 위험이라 모르는 스킴은 모두 막는다.

use crate::gotext::{runes, to_lower, unescape_html};
use crate::render::inline_value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum UrlKind {
    #[default]
    Ok,
    /// http(s) 이미지 — 기본으로 불러오지 않는다
    Remote,
    /// 막은 스킴
    Blocked,
}

/// 브라우저가 볼 스킴(없으면 빈 글)과 그것을 본 글을 돌려준다. 엔티티를 풀고, 브라우저가 무시하는 공백·제어 문자를 지운 뒤 본다
/// (java&#x09;script: · " javascript:" 같은 우회를 같은 것으로 본다).
/// 백슬래시 이스케이프도 먼저 푼다 — 출력의 `url_escape(…, true)` 가 javascript\: 를 javascript: 로 풀기 때문이다.
fn scheme_of(dest: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let s = unescape_html(&inline_value(dest));
    let s: String = runes(&s).map(|(_, c, _)| c).filter(|&c| c > ' ' && c != '\x7f').collect();
    let s = to_lower(s.as_bytes());
    // ^([a-z][a-z0-9+.\-]*):
    let n = s.iter().take_while(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'+' | b'.' | b'-')).count();
    let scheme =
        if s.first().is_some_and(u8::is_ascii_lowercase) && s.get(n) == Some(&b':') { s[..n].to_vec() } else { Vec::new() };
    (scheme, s)
}

pub(crate) fn classify_link(dest: &[u8]) -> UrlKind {
    match scheme_of(dest).0.as_slice() {
        b"" | b"http" | b"https" | b"mailto" | b"tel" => UrlKind::Ok,
        _ => UrlKind::Blocked,
    }
}

pub(crate) fn classify_image(dest: &[u8]) -> UrlKind {
    let (scheme, s) = scheme_of(dest);
    match scheme.as_slice() {
        // //host·\\host 는 원격이다(Windows 에서 \\server 는 SMB 로 나가 자격 증명이 샐 수 있다)
        b"" if matches!(s.as_slice(), [b'/' | b'\\', b'/' | b'\\', ..]) => UrlKind::Remote,
        b"" => UrlKind::Ok,
        b"http" | b"https" => UrlKind::Remote,
        b"data" if s.starts_with(b"data:image/") => UrlKind::Ok,
        _ => UrlKind::Blocked,
    }
}

/// data: 주소인지다(`classify_image` 가 data:image/* 만 통과시킨다).
pub(crate) fn is_data_url(dest: &[u8]) -> bool {
    scheme_of(dest).0 == b"data"
}
