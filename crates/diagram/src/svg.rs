//! SVG 쓰기 도구. 쓰는 요소·속성은 각 그리기가 정한다 — style·이벤트 속성·`url()`·href·id 를 쓰지 않는다.

use std::borrow::Cow;

use crate::float::format_f;
use crate::reader::Head;
use crate::{LINE_H, aria_refs};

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

    /// 그림의 첫 요소와 설명. `kind` 는 접근성 이름을 적지 않은 그림의 이름이다.
    pub(crate) fn begin(w: f64, h: f64, head: &Head, kind: &str) -> Writer {
        let mut s = Writer::default();
        s.open(
            "svg",
            &[
                ("class", "diagram-svg"),
                ("viewBox", &format!("0 0 {} {}", f1(w), f1(h))),
                ("width", &f1(w * SCALE)),
                ("height", &f1(h * SCALE)),
                ("role", "img"),
                ("aria-label", head.label(kind)),
            ],
        );
        if !head.acc_descr.text.is_empty() {
            s.open("title", &[]);
            s.text(&head.acc_descr.text);
            s.close("title");
        }
        s
    }

    /// [`Writer::begin`] 으로 연 그림을 닫는다.
    pub(crate) fn end(mut self) -> String {
        self.close("svg");
        aria_refs(self.0)
    }

    /// 빈 요소 하나 — 클래스와 수 속성들.
    pub(crate) fn shape(&mut self, tag: &str, class: &str, at: &[(&str, f64)]) {
        let at: Vec<(&str, String)> = at.iter().map(|(k, v)| (*k, f1(*v))).collect();
        let attrs: Vec<(&str, &str)> = [("class", class)].into_iter().chain(at.iter().map(|(k, v)| (*k, &**v))).collect();
        self.leaf(tag, &attrs);
    }

    pub(crate) fn rect(&mut self, class: &str, x: f64, y: f64, w: f64, h: f64) {
        self.shape("rect", class, &[("x", x), ("y", y), ("width", w), ("height", h)]);
    }

    /// 모서리가 둥근 사각형.
    pub(crate) fn round_rect(&mut self, class: &str, [x, y, w, h]: [f64; 4], rx: f64) {
        self.shape("rect", class, &[("x", x), ("y", y), ("width", w), ("height", h), ("rx", rx)]);
    }

    pub(crate) fn line(&mut self, class: &str, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.shape("line", class, &[("x1", x1), ("y1", y1), ("x2", x2), ("y2", y2)]);
    }

    pub(crate) fn path(&mut self, class: &str, d: &str) {
        self.leaf("path", &[("class", class), ("d", d)]);
    }

    /// 한 줄 글(왼쪽 맞춤).
    pub(crate) fn line_text(&mut self, class: &str, x: f64, y: f64, size: f64, text: &str) {
        self.open("text", &[("class", class), ("x", &f1(x)), ("y", &f1(y)), ("font-size", &f1(size))]);
        self.text(text);
        self.close("text");
    }

    /// 한 줄 글(가운데 맞춤).
    pub(crate) fn mid_text(&mut self, class: &str, x: f64, y: f64, size: f64, text: &str) {
        let (x, y, size) = (f1(x), f1(y), f1(size));
        self.open("text", &[("class", class), ("x", &x), ("y", &y), ("text-anchor", "middle"), ("font-size", &size)]);
        self.text(text);
        self.close("text");
    }

    /// 줄 하나(`<tspan>`).
    pub(crate) fn span(&mut self, x: f64, y: f64, text: &str) {
        self.open("tspan", &[("x", &f1(x)), ("y", &f1(y))]);
        self.text(text);
        self.close("tspan");
    }

    /// 상자 안에 줄들을 가운데 맞춤으로 쓴다(줄마다 `<tspan>`).
    pub(crate) fn box_text(&mut self, class: &str, [x, y, w, h]: [f64; 4], lines: &[String]) {
        let top = y + (h - lines.len() as f64 * LINE_H) / 2.0;
        self.open("text", &[("class", class), ("text-anchor", "middle"), ("font-size", "14")]);
        for (i, line) in lines.iter().enumerate() {
            self.span(x + w / 2.0, top + LINE_H * (i as f64 + 0.5) + BASELINE, line);
        }
        self.close("text");
    }
}

/// 글자 크기 14 의 0.35 — 줄 가운데에서 기준선까지. Go 의 상수식 FontSize*0.35 는 정확히 4.9 로 접힌다.
pub(crate) const BASELINE: f64 = 4.9;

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

/// SVG 좌표·크기에 쓰는 숫자(소수 한 자리). 무한대는 Go 처럼 `+Inf`·`-Inf` 다.
pub fn f1(v: f64) -> String {
    let v = (v * 10.0).round() / 10.0;
    format_f(if v == 0.0 { 0.0 } else { v }) // -0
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

    /// flowchart_test.go TestXMLChars — 잘못된 UTF-8 은 원문을 받을 때(`to_valid`) 묶음 하나가 U+FFFD 하나가 된다.
    #[test]
    fn xml_char_table() {
        for (s, want) in [
            ("보통 글 ABC 😀 \u{10FFFF}".as_bytes(), "보통 글 ABC 😀 \u{10FFFF}"),
            ("탭\t줄\n복귀\r".as_bytes(), "탭\t줄\n복귀\r"),
            (b"\x01\x08\x0b\x1f\x7f", "\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\x7f"),
            ("\u{FFFE}\u{FFFF}\u{FFFD}".as_bytes(), "\u{FFFD}\u{FFFD}\u{FFFD}"),
            (&["잘못된".as_bytes(), b"\xff", "바이트".as_bytes()].concat(), "잘못된\u{FFFD}바이트"),
            (b"\xed\xa0\x80", "\u{FFFD}"),
        ] {
            assert_eq!(xml_chars(&crate::unicode::to_valid(s)), want, "{s:?}");
        }
    }

    #[test]
    fn numbers() {
        for (v, s) in [(0.0, "0"), (-0.04, "0"), (0.05, "0.1"), (-0.25, "-0.3"), (12.0, "12"), (1e21, "1000000000000000000000")] {
            assert_eq!(f1(v), s);
        }
    }
}
