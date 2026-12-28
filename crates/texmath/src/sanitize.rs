//! Temml 결과를 허용 목록대로 다시 쓴다(Go 판 `sanitize.go`).

use std::collections::BTreeMap;

use crate::xml::{Decoder, Token};
use crate::{Code, Error, MAX_LENGTH_EM};

/// 결과에 남기는 MathML 요소.
const ELEMENTS: &[&str] = &[
    "math",
    "mrow",
    "mi",
    "mn",
    "mo",
    "mtext",
    "ms",
    "mspace",
    "mfrac",
    "msqrt",
    "mroot",
    "msub",
    "msup",
    "msubsup",
    "munder",
    "mover",
    "munderover",
    "mmultiscripts",
    "mprescripts",
    "none",
    "mtable",
    "mtr",
    "mtd",
    "mstyle",
    "mpadded",
    "mphantom",
    "menclose",
];

/// 글자를 담는 요소. 다른 요소 안의 글자는 공백만 허용한다.
const TOKEN_ELEMENTS: &[&str] = &["mi", "mn", "mo", "mtext", "ms"];

const NOTATION_OK: &[&str] = &[
    "top",
    "bottom",
    "left",
    "right",
    "box",
    "roundedbox",
    "circle",
    "updiagonalstrike",
    "downdiagonalstrike",
    "horizontalstrike",
    "verticalstrike",
    "longdiv",
    "actuarial",
    "madruwb",
    "phasorangle",
    "updiagonalarrow",
];

const ALIGN_OK: &[&str] = &["left", "center", "right", "top", "bottom", "baseline", "axis"];

/// 테마가 아는 Temml 의 class. 나머지 낱말은 버린다 — 문서의 다른 class 와 겹치는 이름이 수식에서 나오지 않게.
#[rustfmt::skip]
const CLASS_OK: &[&str] = &[
    "tml-display", "tml-jot", "tml-small", "tml-left", "tml-right", "tml-sml-pad", "tml-med-pad", "tml-lrg-pad", "tml-prime",
    "tml-vec", "tml-overline", "tml-underline", "tml-cancel", "upstrike", "downstrike", "sout", "tml-xcancel",
    "tml-hat-1", "tml-hat-2", "tml-hat-3", "tml-hat-4", "tml-tilde-2", "tml-tilde-3", "tml-tilde-4",
    "chr-sml", "chr-med", "chr-lrg", "chr-sml-vec", "chr-med-vec", "chr-lrg-vec",
    "wbk-acc", "wbk-sml", "wbk-sml-acc", "wbk-sml-vec", "wbk-med", "wbk-med-acc", "wbk-med-vec", "wbk-lrg", "wbk-lrg-acc", "wbk-lrg-vec",
    "mathcal", "mathscr",
];

/// `[+-]?(\d+(\.\d*)?|\.\d+)(em|ex|pt|px|mu)?` 꼴이면 부호 뺀 수와 단위.
fn split_length(v: &str) -> Option<(&str, &str)> {
    let v = v.strip_prefix(['+', '-']).unwrap_or(v);
    let int = v.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = int;
    if v[int..].starts_with('.') {
        let frac = v[int + 1..].bytes().take_while(u8::is_ascii_digit).count();
        if int == 0 && frac == 0 {
            return None;
        }
        end = int + 1 + frac;
    }
    let (num, unit) = v.split_at(end);
    (end > 0 && matches!(unit, "" | "em" | "ex" | "pt" | "px" | "mu")).then_some((num, unit))
}

/// 길이 값인가. 절댓값이 `MAX_LENGTH_EM` 을 넘으면 받지 않는다(간격으로 쪽을 밀어내지 못하게).
fn is_length(v: &str) -> bool {
    let Some((num, unit)) = split_length(v) else { return false };
    let Ok(n) = num.parse::<f64>() else { return false };
    let em = match unit {
        "pt" => n / 10.0,
        "px" => n / 13.33,
        "ex" => n / 2.0,
        "mu" => n / 18.0,
        "" if n != 0.0 => return false, // 단위 없는 길이는 0 만
        _ => n,
    };
    em <= f64::from(MAX_LENGTH_EM)
}

/// `[a-z]+` 를 `sep` 하나로 이은 꼴인가.
fn is_words(v: &str, sep: char) -> bool {
    v.split(sep).all(|w| !w.is_empty() && w.bytes().all(|c| c.is_ascii_lowercase()))
}

fn tokens_in(ok: &[&str], v: &str) -> bool {
    is_words(v, ' ') && v.split(' ').all(|w| ok.contains(&w))
}

/// 속성 값이 그 요소에 허용한 꼴인가. 허용하지 않는 속성이면 `None`. class 와 style 은 따로 다룬다.
fn attr_ok(elem: &str, key: &str, v: &str) -> Option<bool> {
    let boolean = || matches!(v, "true" | "false");
    Some(match (elem, key) {
        ("math", "display") => v == "block",
        ("mo", "fence" | "separator" | "stretchy" | "symmetric" | "largeop" | "movablelimits" | "accent")
        | ("mover" | "munderover", "accent")
        | ("munder" | "munderover", "accentunder")
        | (_, "displaystyle") => boolean(),
        ("mo", "form") => matches!(v, "prefix" | "infix" | "postfix"),
        ("mo", "lspace" | "rspace" | "minsize" | "maxsize")
        | ("mfrac", "linethickness")
        | ("mspace" | "mpadded", "width" | "height" | "depth")
        | ("mpadded", "lspace" | "voffset") => is_length(v),
        ("menclose", "notation") => tokens_in(NOTATION_OK, v),
        ("mtable" | "mtr" | "mtd", "columnalign" | "rowalign") => tokens_in(ALIGN_OK, v),
        (_, "mathvariant") => is_words(v, '-'),
        (_, "scriptlevel") => {
            matches!(v.strip_prefix(['+', '-']).unwrap_or(v).as_bytes(), [b'0'..=b'7'])
        }
        _ => return None,
    })
}

/// 안쪽 여백의 값 → class 의 꼬리. 표에 없는 값은 버린다(브라우저 기본 여백).
fn pad_code(v: &str) -> Option<&'static str> {
    Some(match v {
        "0" | "0em" | "0pt" | "0px" => "0",
        "0.1389em" => "t",
        "0.25em" => "q",
        "0.4em" => "d",
        "0.5em" => "h",
        "1em" => "1",
        "5.9776pt" => "a",
        _ => return None,
    })
}

fn margin_code(v: &str) -> Option<&'static str> {
    Some(match v {
        "-0.1667em" => "1667",
        "-0.125em" => "125",
        "-0.15em" => "15",
        "-0.35em" => "35",
        _ => return None,
    })
}

fn border_code(v: &str) -> Option<&'static str> {
    Some(match v {
        "0.06em solid" => "",
        "0.06em dashed" => "-d",
        "0.15em double" => "-2",
        _ => return None,
    })
}

fn side(s: &str) -> Option<&'static str> {
    Some(match s {
        "left" => "l",
        "right" => "r",
        "top" => "t",
        "bottom" => "b",
        _ => return None,
    })
}

/// Temml 이 style 로 적는 배치를 class 낱말로 바꾼다. 옮기지 못하는 선언이 하나라도 있으면 `None`.
fn style_classes(elem: &str, style: &str, classes: &mut Vec<String>) -> Option<()> {
    for decl in style.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            if decl.trim().is_empty() {
                continue;
            }
            return None;
        };
        let prop = prop.trim();
        let val = val.split_whitespace().collect::<Vec<_>>().join(" ");
        let val = val.as_str();
        match (elem, prop) {
            // Chromium 이 display="block" 을 쓰게 하는 선언이다 — base.css 가 math[display=block] 에 같은 것을 준다
            ("math", "display") if val == "block math" => {}
            // 악센트(0)·겹친 분수의 첨자 단계
            (_, "math-depth") if matches!(val.as_bytes(), [b'0'..=b'7']) => classes.push(format!("tml-md{val}")),
            ("mtd", p) if p.starts_with("padding-") => {
                let side = side(&p["padding-".len()..])?;
                if let Some(code) = pad_code(val) {
                    classes.push(format!("tml-p{side}-{code}"));
                }
            }
            ("mtd", p) if p.starts_with("border-") => {
                classes.push(format!("tml-b{}{}", side(&p["border-".len()..])?, border_code(val)?));
            }
            (_, "text-align") if matches!(val, "left" | "right" | "center") => classes.push(format!("tml-{val}")),
            // \! 와 \TeX 의 글자 겹침
            ("mrow", "margin-left") => classes.push(format!("tml-ml-{}", margin_code(val)?)),
            // multline
            ("mtable", "width") if val == "100%" => classes.push("tml-full".to_owned()),
            // \boxed
            ("mrow", "padding") if val == "3pt" => classes.push("tml-fbox".to_owned()),
            ("mrow", "border") if val == "1px solid" => classes.push("tml-fbox".to_owned()),
            _ => return None,
        }
    }
    Some(())
}

const MAX_NESTING: usize = 200;
const MATHML_NS: &str = "http://www.w3.org/1998/Math/MathML";

fn reject<T>(what: impl std::fmt::Display) -> Result<T, Error> {
    Err(Error::new(Code::Output, format!("이 수식은 그릴 수 없음({what})")))
}

/// Temml 의 XML 결과를 다시 읽어 허용 목록대로 다시 쓴다. 속성은 이름 차례로 쓴다.
pub(crate) fn sanitize(raw: &str, display: bool) -> Result<String, Error> {
    let mut dec = Decoder::new(raw);
    let mut out = String::with_capacity(raw.len());
    let mut stack: Vec<&'static str> = Vec::new();
    let mut roots = 0;
    loop {
        let tok = match dec.token() {
            Ok(Some(t)) => t,
            Ok(None) => break,
            Err(_) => return reject("XML 아님"),
        };
        match tok {
            Token::Start(name, list) => {
                let known = ELEMENTS.iter().find(|e| **e == name.local);
                let Some(&elem) = known.filter(|_| name.space.is_empty() || name.space == MATHML_NS) else {
                    return reject(format_args!("<{}>", name.local));
                };
                if stack.is_empty() != (elem == "math") {
                    return reject("<math> 밖");
                }
                if stack.is_empty() {
                    roots += 1;
                    if roots > 1 {
                        return reject("<math> 둘");
                    }
                }
                if stack.len() >= MAX_NESTING {
                    return Err(Error::new(Code::Limit, "수식의 중첩이 너무 깊음"));
                }
                let mut attrs = BTreeMap::new();
                let mut classes = Vec::new();
                for (n, v) in list {
                    let k = n.local;
                    if n.space == "xmlns" || (n.space.is_empty() && k == "xmlns") {
                        continue; // 이름공간 선언. HTML 은 <math> 로 이름공간을 정한다
                    }
                    if !n.space.is_empty() {
                        return reject(format_args!("{}:{k}", n.space));
                    }
                    match k.as_str() {
                        "class" => {
                            classes.extend(v.split_whitespace().filter(|c| CLASS_OK.contains(c)).map(str::to_owned));
                        }
                        "style" => {
                            if style_classes(elem, &v, &mut classes).is_none() {
                                return reject(format_args!("style {v}"));
                            }
                        }
                        _ => match attr_ok(elem, &k, &v) {
                            None => return reject(format_args!("{elem}@{k}")),
                            Some(true) => {
                                attrs.insert(k, v);
                            }
                            Some(false) if split_length(&v).is_some() => {
                                let msg = format!("수식의 간격·크기가 상한({MAX_LENGTH_EM}em)을 넘음");
                                return Err(Error::new(Code::Limit, msg));
                            }
                            Some(false) => return reject(format_args!("{elem}@{k}={v}")),
                        },
                    }
                }
                if elem == "math" {
                    // display 는 렌더 꼴로 정한다(Temml 의 것을 믿지 않는다). class tml-display 는 테마가 블록 수식에 쓴다
                    attrs.remove("display");
                    classes.retain(|c| c != "tml-display");
                    if display {
                        attrs.insert("display".to_owned(), "block".to_owned());
                        classes.push("tml-display".to_owned());
                    }
                }
                classes.sort_unstable();
                classes.dedup();
                if !classes.is_empty() {
                    attrs.insert("class".to_owned(), classes.join(" "));
                }
                out.extend(["<", elem]);
                for (k, v) in &attrs {
                    out.extend([" ", k, "=\""]);
                    escape(&mut out, v);
                    out.push('"');
                }
                out.push('>');
                stack.push(elem);
            }
            Token::End => {
                // 디코더가 짝을 맞춘다
                if let Some(elem) = stack.pop() {
                    out.extend(["</", elem, ">"]);
                }
            }
            Token::Text(t) => {
                if stack.last().is_some_and(|e| TOKEN_ELEMENTS.contains(e)) {
                    escape(&mut out, &t);
                } else if !t.trim().is_empty() {
                    return reject("글자 위치");
                }
            }
            Token::Other => return reject("XML 지시"),
        }
    }
    if roots != 1 {
        return reject("<math> 없음");
    }
    Ok(out)
}

fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}
