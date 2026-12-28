//! 글자 폭 어림·줄바꿈·라벨 풀기.

use crate::{math, unicode};

/// 그림 글자의 크기.
pub const FONT_SIZE: f64 = 14.0;
/// 줄 간격.
pub const LINE_H: f64 = 18.0;

/// 글자 하나의 너비 어림(em) — 한글·한자·가나 약 1, 숫자 0.58, 영문 대문자 0.66·소문자 0.54.
fn em(r: char) -> f64 {
    match r {
        ' ' => 0.28,
        '0'..='9' => 0.58,
        'A'..='Z' | '%' => 0.66,
        'a'..='z' => 0.54,
        '.' | ',' | ':' | ';' | '·' | '\'' | '|' => 0.3,
        '\u{FF00}'..='\u{FFEF}' => 0.98,
        '\u{1100}'.. if unicode::is_wide_script(r) => 0.98,
        _ => 0.6,
    }
}

/// 글자 크기 `size` 인 글의 너비 어림.
pub fn text_w(s: &str, size: f64) -> f64 {
    s.chars().fold(0.0, |w, r| w + em(r)) * size
}

/// 라벨을 줄로 나눈다: `\n` 에서, 그리고 너비 `width` 를 넘으면 낱말 사이에서. 한 낱말이 너비보다 길면 글자에서 자른다.
/// 너비가 음수면 글자마다 나눈다(Go 판은 panic 한다).
pub fn wrap_label(s: &str, width: f64) -> Vec<String> {
    let mut out = Vec::new();
    for para in s.split('\n') {
        if text_w(para, FONT_SIZE) <= width {
            out.push(para.to_owned());
            continue;
        }
        let mut cur = String::new();
        for mut w in para.split_whitespace() {
            while !w.is_empty() && text_w(w, FONT_SIZE) > width {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                let mut sum = 0.0;
                let mut cut = w.len();
                for (k, (i, r)) in w.char_indices().enumerate() {
                    sum += em(r);
                    if k > 0 && sum * FONT_SIZE > width {
                        cut = i;
                        break;
                    }
                }
                out.push(w[..cut].to_owned());
                w = &w[cut..];
            }
            if w.is_empty() {
                continue;
            }
            if cur.is_empty() {
                cur.push_str(w);
                continue;
            }
            let keep = cur.len();
            cur.push(' ');
            cur.push_str(w);
            if text_w(&cur, FONT_SIZE) <= width {
                continue;
            }
            cur.truncate(keep); // 너비가 NaN 이어도 여기서 나눈다
            out.push(std::mem::replace(&mut cur, w.to_owned()));
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// 가장 넓은 줄의 너비.
pub fn lines_w<S: AsRef<str>>(lines: &[S]) -> f64 {
    lines.iter().fold(0.0, |w, l| math::max(w, text_w(l.as_ref(), FONT_SIZE)))
}

/// `s` 의 앞이 `<br>`(`<br/>`·`<br />`, 대소문자 무시)이면 그 길이.
pub(crate) fn br_tag(s: &[u8]) -> Option<usize> {
    let tag = |t: &str| s.get(..t.len()).filter(|p| p.eq_ignore_ascii_case(t.as_bytes())).map(<[u8]>::len);
    ["<br>", "<br/>", "<br />"].into_iter().find_map(tag)
}

/// 라벨 글을 푼다: `<br>` 은 줄바꿈, Mermaid 엔티티(`#quot;`·`#35;`)는 글자, 제어 문자는 빈칸. 줄마다 빈칸을 접는다.
/// 지금은 frontmatter title 의 길이 검사만 쓴다.
pub fn decode_label(s: &str) -> String {
    let mut b = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some(n) = br_tag(rest.as_bytes()) {
            b.push('\n');
            rest = &rest[n..];
            continue;
        }
        if c == '#'
            && let Some(end) = rest.bytes().skip(1).take(11).position(|b| b == b';')
            && let Some(r) = entity(&rest[1..1 + end])
        {
            b.push(r);
            rest = &rest[end + 2..];
            continue;
        }
        b.push(if c < ' ' || c == '\x7f' { ' ' } else { c });
        rest = &rest[c.len_utf8()..];
    }
    let lines: Vec<String> = b.split('\n').map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    lines.join("\n").trim().to_owned()
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "quot" => '"',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "nbsp" => ' ',
        "apos" => '\'',
        "num" => '#',
        "semi" => ';',
        _ if name.is_empty() || name.len() > 7 => return None,
        _ => {
            // 부호가 있는 수도 받는다(Go strconv.Atoi 와 같다)
            let n: u32 = name.parse().ok()?;
            return char::from_u32(n).filter(|_| n >= 0x20 && !(0x7F..0xA0).contains(&n));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        for (s, want) in [
            ("a<BR/>b <br />  c", "a\nb\nc"),
            ("#quot;#+65;#35;35;", "\"A#35;"),
            ("#nbsp;a#nbsp;", "a"),
            ("#127;#160;#55296;#1114112;#x41;#;", "#127; #55296;#1114112;#x41;#;"),
            ("a\tb\u{3000}\r\nc", "a b c"),
            ("#가가가;#12345678;", "#가가가;#12345678;"),
            ("<br><br>x<b>", "x<b>"),
        ] {
            assert_eq!(decode_label(s), want, "{s:?}");
        }
    }

    #[test]
    fn wraps() {
        assert_eq!(wrap_label("", 10.0), [""]);
        assert_eq!(wrap_label("   ", 1.0), [""]);
        assert_eq!(wrap_label("가나다 라\n마", 32.0), ["가나", "다 라", "마"]);
        assert_eq!(wrap_label("가나", 1.0), ["가", "나"]);
        assert_eq!(wrap_label("가나 다\n", -1.0), ["가", "나", "다"]);
        assert_eq!(wrap_label("\n", f64::NEG_INFINITY), [""]);
        assert_eq!(lines_w(&["a", "가"]), 0.98 * 14.0);
    }
}
