//! 결과 HTML 이 안전한지 보는 검사(Go 의 `assertSafe`)다. `tests/golden.rs` 와 크레이트 안의 성질 시험(`src/textprop_test.rs`)이 함께 쓴다.

use testkit::{Regex, re};

const ELEMENTS: &str = " p h1 h2 h3 h4 h5 h6 ul ol li blockquote pre code hr br em strong del a img input table caption thead tbody tr th td \
    dl dt dd sup sub kbd mark u ins small div span nav figure figcaption ";
const SVG_ELEMENTS: &str = " svg g rect path line circle text tspan title ";
const MATH_ELEMENTS: &str = " math mrow mi mn mo mtext ms mspace mfrac msqrt mroot msub msup msubsup munder mover munderover \
    mmultiscripts mprescripts none mtable mtr mtd mstyle mpadded mphantom menclose ";
const MATH_ATTRS: &str = " class display mathvariant displaystyle scriptlevel fence separator stretchy symmetric largeop \
    movablelimits accent accentunder form lspace rspace minsize maxsize linethickness width height depth voffset \
    notation columnalign rowalign ";
const SVG_NUMBERS: &str = " x y width height rx x1 y1 x2 y2 cx cy r font-size ";
const LENGTH: &str = r"(\d+(\.\d+)?|\.\d+)(%|mm|cm|in|pt|pc|px|em|rem|ch)";

struct Safe {
    /// 태그 하나 — 닫는 빗금, 이름, 속성들, 스스로 닫는 빗금. 이 꼴이 아닌 `<` 는 없어야 한다
    tag: Regex,
    attr: Regex,
    attr_name: Regex,
    width: Regex,
    fig_box: Regex,
    math_value: Regex,
    svg: Vec<(&'static str, Regex)>,
    entity: Regex,
    scheme: Regex,
}

impl Safe {
    fn new() -> Self {
        let svg = [
            ("viewBox", r"^0 0 \d+(\.\d+)? \d+(\.\d+)?$"),
            ("class", "^[a-z0-9 -]+$"),
            ("role", "^img$"),
            ("d", "^[MLCAZ0-9 .-]+$"),
            ("text-anchor", "^(start|middle|end)$"),
            ("pathLength", "^1$"),
            ("aria-label", ""),
        ];
        Safe {
            tag: re(r#"^<(/?)([A-Za-z][A-Za-z0-9]*)((?: [^\s"'<>/=]+(?:="[^"]*")?)*) ?(/?)>"#),
            attr: re(r#" ([^\s"'<>/=]+)(?:="([^"]*)")?"#),
            attr_name: re("^(id|class|href|src|alt|title|role|align|type|checked|disabled|start|data-[a-z0-9_-]+)$"),
            width: re(&format!("^{LENGTH}$")),
            // 그림 여백의 변수들(imagebox.rs)
            fig_box: re(&format!("^--fig-[mp][trbl]:{LENGTH}(;--fig-[mp][trbl]:{LENGTH})*$")),
            math_value: re("^[a-z0-9 .+-]+$"),
            svg: svg.map(|(name, value)| (name, re(value))).into(),
            entity: re("&(#?[A-Za-z0-9]+);"),
            scheme: re("^([a-z][a-z0-9+.-]*):"),
        }
    }

    /// 주소의 스킴이다. 브라우저처럼 공백·제어 문자를 빼고 본다. 이름 있는 다섯 밖의 엔티티는 스킴을 숨길 수 있어 받지 않는다.
    fn scheme(&self, v: &str) -> (Option<String>, String) {
        let v = self.entity.replace_all(v, |m: &regex::Captures| match &m[1] {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "#39" => "'",
            e => panic!("주소에 엔티티 {e}: {v}"),
        });
        let v: String = v.chars().filter(|&c| c > ' ' && c != '\x7f').flat_map(char::to_lowercase).collect();
        (self.scheme.captures(&v).map(|m| m[1].to_owned()), v)
    }

    fn html_attr(&self, name: &str, k: &str, v: &str) {
        assert!(self.attr_name.is_match(k), "<{name}> 의 허용하지 않은 속성 {k}={v:?}");
        assert!(k != "data-w" || self.width.is_match(v), "<{name}> 의 너비 {v:?}");
        assert!(k != "data-fig-box" || self.fig_box.is_match(v), "<{name}> 의 그림 여백 {v:?}");
        assert!(k != "type" || v == "checkbox", "input type {v:?}");
        if k == "href" || k == "src" {
            let (scheme, full) = self.scheme(v);
            let ok = match scheme.as_deref() {
                None => k == "href" || !full.starts_with("//"),
                Some("http" | "https" | "mailto" | "tel") => k == "href",
                Some(_) => k == "src" && full.starts_with("data:image/"),
            };
            assert!(ok, "<{name}> 의 위험한 주소이거나 기본으로 불러오는 원격 그림 {k}={v:?}");
        }
    }

    fn svg_attr(&self, name: &str, k: &str, v: &str) {
        static NUMBER: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| re(r"^-?\d+(\.\d+)?$"));
        let form = if listed(SVG_NUMBERS, k) { Some(&*NUMBER) } else { self.svg.iter().find(|(n, _)| *n == k).map(|(_, r)| r) };
        assert!(form.is_some_and(|r| r.is_match(v)), "<{name}> 의 허용하지 않은 SVG 속성이나 값 {k}={v:?}");
    }

    fn check(&self, html: &str) {
        let mut open: Vec<&str> = Vec::new();
        let mut rest = html;
        while let Some(i) = rest.find('<') {
            assert!(!rest[..i].contains('>'), "태그 밖의 >: {:?}", &rest[..i]);
            let m = self.tag.captures(&rest[i..]).unwrap_or_else(|| panic!("읽지 못하는 태그: {:.80}", &rest[i..]));
            rest = &rest[i + m[0].len()..];
            let name = m.get(2).unwrap().as_str();
            if &m[1] == "/" {
                assert_eq!(open.pop(), Some(name), "여닫는 짝이 맞지 않음");
                continue;
            }
            let space = if name == "svg" || name == "math" {
                name
            } else {
                *open.iter().find(|n| matches!(**n, "svg" | "math")).unwrap_or(&"")
            };
            let elements = match space {
                "svg" => SVG_ELEMENTS,
                "math" => MATH_ELEMENTS,
                _ => ELEMENTS,
            };
            assert!(listed(elements, name), "허용하지 않은 요소 <{name}>");
            let attrs: Vec<_> = self
                .attr
                .captures_iter(&m[3])
                .map(|a| (a.get(1).unwrap().as_str(), a.get(2).map_or("", |v| v.as_str())))
                .collect();
            for (k, v) in &attrs {
                match space {
                    "svg" => self.svg_attr(name, k, v),
                    "math" => assert!(listed(MATH_ATTRS, k) && self.math_value.is_match(v), "<{name}> 의 MathML 속성 {k}={v:?}"),
                    _ => self.html_attr(name, k, v),
                }
            }
            match name {
                "input" => assert!(attrs.iter().any(|a| a.0 == "disabled"), "작업 목록 체크박스가 disabled 가 아님"),
                "svg" => assert_eq!(open.last(), Some(&"figure"), "<svg> 가 차트·그림 figure 밖에 있음"),
                "math" => assert!(!open.iter().any(|n| matches!(*n, "svg" | "math")), "<math> 가 다른 이름 공간 안에 있음"),
                _ => {}
            }
            if &m[4] != "/" && !matches!(name, "br" | "hr" | "img" | "input") {
                open.push(name);
            }
        }
        assert_eq!(open, [""; 0], "닫히지 않은 요소");
    }
}

fn listed(list: &str, w: &str) -> bool {
    list.contains(&format!(" {w} "))
}

/// 결과에 허용한 요소·속성·주소만 있다(Go 의 `assertSafe`). 우리 결과는 글자를 모두 이스케이프하므로 HTML 파서 없이 태그를 차례로 읽는다 — 읽지
/// 못하는 꼴과 짝이 맞지 않는 태그도 실패다.
#[track_caller]
pub fn assert_safe(what: &str, html: &str) {
    static SAFE: std::sync::LazyLock<Safe> = std::sync::LazyLock::new(Safe::new);
    if let Err(e) = std::panic::catch_unwind(|| SAFE.check(html)) {
        let msg = e.downcast_ref::<String>().map_or("", |s| s);
        panic!("{what}: {msg}");
    }
}
