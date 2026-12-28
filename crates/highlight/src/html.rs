//! 토큰을 HTML 로 적는다. chroma 의 HTML 포매터를 mdoc 이 부르는 옵션(`WithClasses`·`ClassPrefix`·
//! `PreventSurroundingPre`)으로 부른 것과 같다.

use crate::token::Token;

/// 토큰마다 `<span class="…">` 로 감싼다. 줄바꿈이 든 토큰은 줄마다 나눈다. 색이 없는 종류는 감싸지 않는다.
pub fn to_html(tokens: &[Token], prefix: &str) -> String {
    let mut out = String::new();
    // 마지막 줄이 빈 토큰 하나뿐이면 chroma 는 그 줄을 뺀다
    let tokens = match tokens {
        [rest @ .., last] if last.text.is_empty() && rest.last().is_none_or(|t| t.text.ends_with('\n')) => rest,
        all => all,
    };
    for t in tokens {
        let class = t.kind.class().unwrap_or("");
        let mut write = |text: &str| {
            if class.is_empty() {
                escape(&mut out, text);
            } else {
                out.push_str("<span class=\"");
                out.push_str(prefix);
                out.push_str(class);
                out.push_str("\">");
                escape(&mut out, text);
                out.push_str("</span>");
            }
        };
        if t.text.is_empty() {
            write("");
        }
        for line in t.text.split_inclusive('\n') {
            write(line);
        }
    }
    out
}

/// Go `html.EscapeString`
fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&#39;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            c => out.push(c),
        }
    }
}
