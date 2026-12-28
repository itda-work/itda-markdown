//! YouTube 블록 — 그림 문법의 목적지가 YouTube 동영상 주소이면 「대표 그림 + ▶」 블록이 된다.
//! 결과는 링크(`<a class="yt">`)와 그 안의 대표 그림(`<img>`)뿐이다 — 스크립트·이벤트 속성·iframe 은 내지 않는다.
//! 누르면 그 자리에서 플레이어로 바꾸는 것은 화면 JS(web/share.js 가 찾는 호스트 부품)가 하고, 부품이 없는 화면·PDF 에서는 그림과
//! 링크로만 남는다.

use crate::gotext::{contains, count, cut, index_byte, trim, trim_space, unescape_html};
use crate::render::inline_value;

/// 받는 YouTube 호스트다(소문자, 포트 없음). youtu.be 는 경로가 곧 ID 다.
const YT_HOSTS: [&[u8]; 4] = [b"youtube.com", b"www.youtube.com", b"m.youtube.com", b"youtu.be"];

/// YouTube 블록 하나의 값이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct YtVideo {
    pub id: String,
    /// 시작 초(0 이면 없음)
    pub start: u32,
    /// poster= 로 받은 로컬 대표 그림(`classify_image` 가 Ok) — 없으면 빈 글
    pub poster: Vec<u8>,
}

impl YtVideo {
    /// 링크로 내는 정규화한 주소다(ID 와 시작 초만 — 원래 주소의 다른 매개변수는 버린다).
    pub fn watch_url(&self) -> String {
        let u = format!("https://www.youtube.com/watch?v={}", self.id);
        if self.start > 0 { format!("{u}&t={}s", self.start) } else { u }
    }

    /// YouTube 가 주는 대표 그림 주소다(원격 그림 — 원격 그림을 켠 문서에서만 불러온다).
    pub fn thumb_url(&self) -> String {
        format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.id)
    }
}

/// 이미지 목적지가 YouTube 동영상 주소이면 그 값을 돌려준다. 받는 꼴:
/// http(s)://(www.|m.)youtube.com/watch?v=ID, /shorts/ID, /embed/ID, http(s)://youtu.be/ID — 시작 시각은 t= 또는 start=(초, 90s, 1m30s).
/// 사용자 정보(user@)·포트가 있는 주소, 받는 호스트가 아닌 주소(youtube.com.evil.example·notyoutube.com), ID 가 11자 [A-Za-z0-9_-] 가
/// 아닌 주소는 YouTube 블록이 아니다(보통 원격 그림·막은 주소 규칙 그대로). 시작 시각을 읽지 못하면 시작 시각만 버린다.
pub(crate) fn parse_youtube(dest: &[u8]) -> Option<YtVideo> {
    let s = unescape_html(&inline_value(dest));
    let u = parse_url(trim_space(&s))?;
    let path = trim(&u.path, b"/");
    let parts: Vec<&[u8]> = path.split(|&c| c == b'/').collect();
    let id = match parts.as_slice() {
        [id] if u.host == b"youtu.be" => id.to_vec(),
        _ if u.host == b"youtu.be" => return None,
        [b"watch"] => query_get(u.query, b"v"),
        [b"shorts" | b"embed", id] => id.to_vec(),
        _ => return None,
    };
    if id.len() != 11 || !id.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')) {
        return None;
    }
    let mut t = query_get(u.query, b"t");
    if t.is_empty() {
        t = query_get(u.query, b"start");
    }
    Some(YtVideo { id: String::from_utf8(id).ok()?, start: yt_seconds(&t), poster: Vec::new() })
}

struct Url<'a> {
    host: Vec<u8>,
    path: Vec<u8>,
    query: &'a [u8],
}

/// Go `url.Parse` 가 읽는 것 가운데 받는 YouTube 호스트의 http(s) 주소만 낸다. 사용자 정보·포트가 있으면 `None` 이다.
fn parse_url(s: &[u8]) -> Option<Url<'_>> {
    let (s, fragment) = cut(s, "#").unwrap_or((s, b""));
    if s.iter().any(u8::is_ascii_control) {
        return None;
    }
    unescape(fragment, false)?;
    let (scheme, rest) = cut(s, ":")?;
    if !scheme.eq_ignore_ascii_case(b"http") && !scheme.eq_ignore_ascii_case(b"https") {
        return None;
    }
    let (rest, query) = cut(rest, "?").unwrap_or((rest, b""));
    let authority = rest.strip_prefix(b"//")?;
    let (host, path) = authority.split_at(index_byte(authority, b'/').unwrap_or(authority.len()));
    let host = host.strip_suffix(b":").unwrap_or(host).to_ascii_lowercase();
    if !YT_HOSTS.contains(&host.as_slice()) {
        return None;
    }
    Some(Url { host, path: unescape(path, false)?, query })
}

/// `%NN` 을 푼다. 꼴이 틀리면 `None`.
fn unescape(s: &[u8], plus_is_space: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'%' => {
                let hex = |at: usize| s.get(at).and_then(|&c| (c as char).to_digit(16));
                out.push((hex(i + 1)? << 4 | hex(i + 2)?) as u8);
                i += 2;
            }
            b'+' if plus_is_space => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    Some(out)
}

/// Go `u.Query().Get(key)`. 매개변수가 10000개를 넘으면 하나도 읽지 않는다(Go 의 상한).
fn query_get(query: &[u8], key: &[u8]) -> Vec<u8> {
    if count(query, "&") + 1 > 10000 {
        return Vec::new();
    }
    let found = query.split(|&c| c == b'&').filter(|p| !p.is_empty() && !contains(p, ";")).find_map(|p| {
        let (k, v) = cut(p, "=").unwrap_or((p, b""));
        (unescape(k, true)? == key).then(|| unescape(v, true))?
    });
    found.unwrap_or_default()
}

/// 시작 시각 글자를 초로 읽는다: 초(90, 90s) 또는 1h2m3s 꼴. 비었거나 꼴이 틀리면 0 이다. 하루(86400초)를 넘으면 0 이다.
fn yt_seconds(t: &[u8]) -> u32 {
    let mut rest = t;
    let mut total = 0;
    for (unit, mul) in [(b'h', 3600), (b'm', 60), (b's', 1)] {
        let n = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        let ends = match rest.get(n) {
            Some(c) => c.to_ascii_lowercase() == unit,
            None => unit == b's',
        };
        if n == 0 || !ends {
            continue;
        }
        let Some(x) = std::str::from_utf8(&rest[..n]).ok().and_then(|d| d.parse::<u32>().ok()).filter(|&x| x <= 86400) else {
            return 0;
        };
        total += x * mul;
        rest = rest.get(n + 1..).unwrap_or_default();
    }
    if rest.is_empty() && total <= 86400 { total } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        const ID: &str = "9Luu4itC-Zs";
        for (dest, start) in [
            ("https://www.youtube.com/watch?v=ID", 0),
            ("https://youtube.com/watch?v=ID&list=PL1&index=2", 0),
            ("http://m.youtube.com/watch?v=ID", 0),
            ("https://WWW.YouTube.com/watch?v=ID", 0),
            ("https://youtu.be/ID", 0),
            ("https://youtu.be/ID?si=abc&t=90", 90),
            ("https://www.youtube.com/shorts/ID", 0),
            ("https://www.youtube.com/embed/ID?start=75", 75),
            ("https://www.youtube.com/watch?v=ID&t=1m30s", 90),
            ("https://www.youtube.com/watch?v=ID&t=1h2m3s", 3723),
            ("https://www.youtube.com/watch?v=ID&t=45s", 45),
            ("https://www.youtube.com/watch?v=ID&t=abc", 0), // 시작 시각만 버린다
            ("https://www.youtube.com/watch?v=ID&t=999999", 0), // 하루 넘음
            ("https://www.youtube.com/watch?v=ID&amp;t=10", 10), // 엔티티는 푼다
            ("https://www.youtube.com/watch/?v=ID", 0),      // 끝 / 는 같은 경로
        ] {
            let v = parse_youtube(dest.replace("ID", ID).as_bytes()).unwrap_or_else(|| panic!("{dest}"));
            assert_eq!((v.id.as_str(), v.start), (ID, start), "{dest}");
        }
        for dest in [
            "https://youtube.com.evil.example/watch?v=ID",
            "https://notyoutube.com/watch?v=ID",
            "https://evil.example/youtube.com/watch?v=ID",
            "https://youtube.com@evil.example/watch?v=ID",
            "https://user@www.youtube.com/watch?v=ID",
            "https://www.youtube.com:8443/watch?v=ID",
            "javascript:alert(1)//youtube.com/watch?v=ID",
            "javascript://www.youtube.com/watch?v=ID",
            "ftp://www.youtube.com/watch?v=ID",
            "//www.youtube.com/watch?v=ID",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=IDx",
            "https://www.youtube.com/watch?v=9Luu4itC%22Zs",
            "https://www.youtube.com/watch?v=9Luu4itC<Zs",
            "https://www.youtube.com/watch",
            "https://www.youtube.com/channel/ID",
            "https://www.youtube.com/shorts/ID/x",
            "https://youtu.be/",
            "https://youtu.be/ID/more",
            "https://www.youtube-nocookie.com/embed/ID",
            "https://i.ytimg.com/vi/ID/hqdefault.jpg",
            "youtube.com/watch?v=ID",
        ] {
            assert!(parse_youtube(dest.replace("ID", ID).as_bytes()).is_none(), "{dest}");
        }
    }

    #[test]
    fn seconds() {
        for (t, want) in [
            ("90", 90),
            ("90s", 90),
            ("1M30S", 90),
            ("1h", 3600),
            ("1h2m3", 3723),
            ("24h", 86400),
            ("24h1", 0),
            ("", 0),
            ("90x", 0),
            ("1s2", 0),
            ("1m1h", 0),
            ("99999999999", 0),
        ] {
            assert_eq!(yt_seconds(t.as_bytes()), want, "{t}");
        }
    }
}
