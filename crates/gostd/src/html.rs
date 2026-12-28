//! Go 표준 꾸러미 `html`.

/// `html.EscapeString` — `<`·`>`·`&`·`'`·`"` 다섯만 바꾼다.
pub fn escape(s: impl AsRef<[u8]>) -> Vec<u8> {
    let mut b = Vec::with_capacity(s.as_ref().len());
    for &c in s.as_ref() {
        match c {
            b'&' => b.extend_from_slice(b"&amp;"),
            b'\'' => b.extend_from_slice(b"&#39;"),
            b'<' => b.extend_from_slice(b"&lt;"),
            b'>' => b.extend_from_slice(b"&gt;"),
            b'"' => b.extend_from_slice(b"&#34;"),
            c => b.push(c),
        }
    }
    b
}
