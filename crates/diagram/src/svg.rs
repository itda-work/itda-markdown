//! SVG 쓰기 도구. 쓰는 요소·속성은 각 그리기가 정한다 — style·이벤트 속성·`url()`·href·id 를 쓰지 않는다.

use std::borrow::Cow;

/// SVG 요소를 쌓는다. 사용자 글자는 `text` 와 속성 값으로만 들어간다(둘 다 [`esc`] 를 지난다).
#[derive(Default)]
pub struct Writer(String);

impl Writer {
    pub fn open(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        self.0.push('<');
        self.0.push_str(tag);
        for (k, v) in attrs {
            self.0.push(' ');
            self.0.push_str(k);
            self.0.push_str("=\"");
            esc_into(&mut self.0, v);
            self.0.push('"');
        }
        self.0.push('>');
    }

    pub fn close(&mut self, tag: &str) {
        self.0.push_str("</");
        self.0.push_str(tag);
        self.0.push('>');
    }

    pub fn leaf(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        self.open(tag, attrs);
        self.close(tag);
    }

    /// 요소 글자.
    pub fn text(&mut self, t: &str) {
        esc_into(&mut self.0, t);
    }

    pub fn finish(self) -> String {
        self.0
    }
}

fn esc_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if xml_char(c) => out.push(c),
            _ => out.push('\u{FFFD}'),
        }
    }
}

/// SVG 에 쓰는 모든 사용자 글자가 지나는 하나뿐인 경계 — XML 1.0 이 허용하지 않는 글자를 U+FFFD 로 바꾸고 이스케이프한다.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    esc_into(&mut out, s);
    out
}

/// XML 1.0 의 Char 인지.
pub(crate) fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{FFFD}' | '\u{10000}'..)
}

/// XML 1.0 의 Char 밖 글자를 U+FFFD 로 바꾼다.
pub fn xml_chars(s: &str) -> Cow<'_, str> {
    if s.chars().all(xml_char) {
        return s.into();
    }
    s.chars().map(|c| if xml_char(c) { c } else { '\u{FFFD}' }).collect::<String>().into()
}

/// SVG 좌표·크기에 쓰는 숫자(소수 한 자리).
pub fn f1(v: f64) -> String {
    let v = (v * 10.0).round() / 10.0;
    let v = if v == 0.0 { 0.0 } else { v }; // -0
    v.to_string()
}

/// viewBox 단위(글자 14) → 화면 px.
pub const SCALE: f64 = 0.9;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(esc("a&<>\"'\x01\u{FFFF}\t가"), "a&amp;&lt;&gt;&quot;&#39;\u{FFFD}\u{FFFD}\t가");
        assert_eq!(xml_chars("a\u{FFFE}"), "a\u{FFFD}");
        assert!(matches!(xml_chars("a\u{7f}\u{85}"), Cow::Borrowed(_)));
        let mut w = Writer::default();
        w.open("g", &[("a", "<")]);
        w.leaf("b", &[]);
        w.text("&");
        w.close("g");
        assert_eq!(w.finish(), "<g a=\"&lt;\"><b></b>&amp;</g>");
    }

    #[test]
    fn numbers() {
        for (v, s) in [(0.0, "0"), (-0.04, "0"), (0.05, "0.1"), (-0.25, "-0.3"), (12.0, "12"), (1e21, "1000000000000000000000")] {
            assert_eq!(f1(v), s);
        }
    }
}
