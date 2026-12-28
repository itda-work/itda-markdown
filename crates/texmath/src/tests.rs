//! Go 판 `texmath_test.go` 를 옮긴 것과 표본 대조. 표본(410개)이 `TestSupported`·`TestDisplayOnly`·`TestBlocked`·`TestUnsupported`·
//! `TestNoStyleInOutput`·`FuzzRender` 의 씨앗을 바이트까지 견준다. 여기서는 표본이 보지 않는 성질을 본다.

use port_samples::{Value, bytes, check, from_bytes, json, load};

use super::*;

fn code(r: Result<String, Error>) -> Option<Code> {
    r.err().map(|e| e.code)
}

/// 기억을 거치지 않는 `render`.
fn fresh(tex: &str, display: bool) -> Result<String, Error> {
    render_new(tex, display)
}

#[test]
fn samples() {
    check("texmath.Render", |s| {
        let (html, err) = match render(&bytes(&s.args[0]), s.args[1].as_bool().unwrap()) {
            Ok(html) => (html, Value::Null),
            Err(e) => {
                let mut value = json!({"Code": e.code.as_str(), "Msg": e.msg});
                if !e.command.is_empty() {
                    value["Command"] = e.command.clone().into();
                }
                (String::new(), json!({"$error": e.to_string(), "type": "texmath.Error", "value": value}))
            }
        };
        json!([from_bytes(html.as_bytes()), err])
    });
}

/// 결과에 허용한 요소·속성만 있고 style·주소·주석이 없는지 구현의 표와 따로 본다(Go 의 `assertMathML`).
#[test]
fn output_is_allowlisted() {
    const ELEMS: &str = " math mrow mi mn mo mtext ms mspace mfrac msqrt mroot msub msup msubsup munder mover munderover \
        mmultiscripts mprescripts none mtable mtr mtd mstyle mpadded mphantom menclose ";
    const ATTRS: &str = " class display mathvariant displaystyle scriptlevel fence separator stretchy symmetric largeop \
        movablelimits accent accentunder form lspace rspace minsize maxsize linethickness width height depth voffset \
        notation columnalign rowalign ";
    let has = |list: &str, w: &str| list.contains(&format!(" {w} "));
    let mut n = 0;
    for s in load("texmath.Render") {
        let Ok(out) = render(&bytes(&s.args[0]), s.args[1].as_bool().unwrap()) else { continue };
        n += 1;
        assert!(out.starts_with("<math") && out.ends_with("</math>"), "{out}");
        for tag in out.split('<').skip(1) {
            let (tag, _) = tag.split_once('>').unwrap_or_else(|| panic!("닫히지 않음: {out}"));
            if let Some(name) = tag.strip_prefix('/') {
                assert!(has(ELEMS, name), "{name}\n{out}");
                continue;
            }
            let (name, mut rest) = tag.split_once(' ').unwrap_or((tag, ""));
            assert!(has(ELEMS, name), "{name}\n{out}");
            while !rest.is_empty() {
                let (k, r) = rest.split_once("=\"").unwrap();
                let (v, r) = r.split_once('"').unwrap();
                rest = r.trim_start();
                assert!(has(ATTRS, k), "{name}@{k}\n{out}");
                let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || " .+-".contains(c);
                assert!(!v.is_empty() && v.chars().all(ok), "{name}@{k}={v}");
            }
        }
    }
    assert!(n > 150, "그린 표본이 {n}개뿐");
}

/// 내부 오류는 한 문장이고 기억하지 않는다. 다음 수식은 그려진다.
#[test]
fn internal_error() {
    for tex in ["x^", "x_", r"\operatorname{__proto__}"] {
        let err = render(tex.as_bytes(), false).unwrap_err();
        assert_eq!((err.code, err.msg.as_str()), (Code::Engine, common::INTERNAL_MSG), "{tex}");
        assert!(with_cache(|c| !c.map[0].contains_key(tex.as_bytes())), "{tex}: 내부 오류가 기억됨");
    }
    assert!(render(b"x^2", false).is_ok());
}

/// 상한까지는 그리고 넘으면 `Limit`.
#[test]
fn limits() {
    let around = |open: &str, close: &str, n: usize| format!("{}x{}", open.repeat(n), close.repeat(n));
    let long = "a+".repeat(MAX_INPUT_BYTES / 2);
    assert!(render(format!("{}a", &long[..MAX_INPUT_BYTES - 1]).as_bytes(), false).is_ok());
    assert_eq!(code(render(format!("{long}a").as_bytes(), false)), Some(Code::Limit));
    for (open, close) in [("{", "}"), (r"\frac{1}{", "}"), (r"\left(", r"\right)")] {
        let max = MAX_DEPTH as usize;
        assert!(render(around(open, close, max).as_bytes(), false).is_ok(), "{open}");
        assert_eq!(code(render(around(open, close, max + 1).as_bytes(), false)), Some(Code::Limit), "{open}");
    }
    for tex in [r"\def\a{\a}\a", r"\def\a{x\a}\a", r"\def\b#1{#1#1}\def\c#1{\b{\b{#1}}}\c{\c{\c{\c{\c{x}}}}}"] {
        assert_eq!(code(render(tex.as_bytes(), false)), Some(Code::Limit), "{tex}");
    }
}

/// 상한 안의 가장 깊은 입력도 스택이 넘치지 않는다. 답은 Go 판과 같다(porting/samplegen 이 고르지 않은 입력이라 적어 둔다).
#[test]
fn deep_inputs() {
    for unit in ["(", "[", r"\big(", r"\bf ", r"\displaystyle "] {
        let tex = unit.repeat(MAX_INPUT_BYTES / unit.len());
        let r = std::thread::Builder::new()
            .stack_size(256 << 10) // 부르는 쪽의 스택이 작아도 된다
            .spawn(move || fresh(&tex, false))
            .unwrap()
            .join()
            .unwrap();
        match unit {
            r"\displaystyle " => {
                let e = r.unwrap_err();
                assert_eq!((e.code, e.msg.as_str()), (Code::Limit, "수식의 중첩이 너무 깊음"), "{unit}");
            }
            _ => assert!(r.is_ok(), "{unit}: {r:?}"),
        }
    }
}

/// `\gdef` 도 다음 수식에 남지 않는다 — 기억과 실행기 되쓰기 모두.
#[test]
fn macro_isolation() {
    assert!(fresh(r"\gdef\leak{X}\global\def\leakb{Y}\leak\leakb", false).is_ok());
    for _ in 0..3 {
        assert!(engine::temml(r"\gdef\leakc{Z}\leakc", false).is_ok());
        for tex in [r"\leak", r"\leakb", r"\leakc"] {
            let e = fresh(tex, false).unwrap_err();
            assert_eq!((e.code, e.command.as_str()), (Code::Unsupported, tex));
        }
    }
}

/// 여러 스레드가 함께 그려도 바이트까지 같다.
#[test]
fn deterministic() {
    let list: Vec<(String, String)> = load("texmath.Render")
        .iter()
        .filter(|s| s.from.iter().any(|f| f.ends_with(":TestSupported")) && s.args[1] == true)
        .filter_map(|s| Some((s.args[0].as_str()?.to_owned(), s.out[0].as_str()?.to_owned())))
        .collect();
    assert!(list.len() > 20);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for (tex, want) in &list {
                    assert_eq!(fresh(tex, true).as_deref(), Ok(want.as_str()), "{tex}");
                }
            });
        }
    });
}

/// 예외 뒤에도 다음 수식이 된다.
#[test]
fn engine_recovers() {
    for _ in 0..3 {
        assert!(fresh(r"\frac{", false).is_err());
        assert!(fresh("x", false).is_ok());
    }
}

/// UTF-8 이 아닌 바이트는 하나마다 U+FFFD, NUL 도 글로 넘어간다. 답은 Go 판에 넣어 본 것이다.
#[test]
fn odd_text() {
    assert_eq!(decode(b"a\xe2\x82b\xff"), "a\u{fffd}\u{fffd}b\u{fffd}");
    let e = render(b"\\text{a\0b}", false).unwrap_err();
    assert_eq!((e.code, e.msg.as_str()), (Code::Syntax, "수식 문법 오류: Unexpected character: '\0' at position 8:"));
}

/// Go 판의 버그를 그대로 둔 것(`engine_native.rs` 의 `ASTRAL_BRANCH`): BMP 밖 글자는 문법 오류다.
#[test]
fn astral_is_error() {
    for (tex, at) in [("😀", 1), ("𝑥+1", 1), (r"a+\text{b😀}", 10)] {
        let e = render(tex.as_bytes(), false).unwrap_err();
        let want = format!("수식 문법 오류: Unexpected character: '\u{fffd}' at position {at}:");
        assert_eq!((e.code, e.msg), (Code::Syntax, want), "{tex}");
    }
}

/// 외톨이 서로게이트는 U+FFFD 하나다.
#[test]
fn lone_surrogates() {
    for (tex, want) in [
        (r#"\char"D800"#, "<math><mi>\u{fffd}</mi></math>"),
        (r#"\text{\char"D83D \char"DE00}"#, "<math><mtext>\u{fffd}\u{a0}\u{fffd}</mtext></math>"),
    ] {
        assert_eq!(fresh(tex, false).as_deref(), Ok(want), "{tex}");
    }
}

/// Temml 을 믿지 않는 것으로 부른다(`trust: false`). `check` 의 막는 목록에 없는 명령도 HTML 속성을 만들지 못한다.
#[test]
fn trust_is_off() {
    for (tex, name) in [(r"\id{x}{x}", r"\id"), (r"\data{a=b}{x}", r"\data")] {
        let e = fresh(tex, false).unwrap_err();
        let want = format!("수식 문법 오류: Function \"{name}\" is not trusted at position 1:");
        assert_eq!((e.code, e.msg), (Code::Syntax, want));
    }
}

/// 결과의 크기 상한. 매크로로 부풀린 것이다.
#[test]
fn output_limit() {
    let tex = |n: usize| format!("\\def\\a{{{}}}{}", "x".repeat(2000), r"\a".repeat(n));
    assert_eq!(fresh(&tex(11), false).map(|s| s.len()), Ok(220_026));
    let e = fresh(&tex(20), false).unwrap_err();
    assert_eq!((e.code, e.msg.as_str()), (Code::Limit, "수식의 결과가 너무 큼"));
}

/// 닫은 것은 하나만 뺀다 — `\right`·`\end` 를 앞에 두어 중첩 상한을 넘기지 못한다.
#[test]
fn closing_lowers_depth_by_one() {
    for head in [r"\left(x\right)", r"\begin{matrix}x\end{matrix}", "{x}"] {
        let nested = |n: usize| format!("{head}{}x{}", "{".repeat(n), "}".repeat(n));
        let max = MAX_DEPTH as usize;
        assert!(fresh(&nested(max), false).is_ok(), "{head}");
        assert_eq!(code(fresh(&nested(max + 1), false)), Some(Code::Limit), "{head}");
    }
}

/// 길이의 경계. 답은 Go 판에 넣어 본 것이다.
#[test]
fn length_boundaries() {
    let width = |w: &str| sanitize::sanitize(&format!(r#"<math><mspace width="{w}"></mspace></math>"#), false);
    for w in ["0", "0.0", "-0", ".5em", "10em", "-10em", "+10em", "100pt", "133px", "20ex", "180mu"] {
        assert_eq!(width(w), Ok(format!(r#"<math><mspace width="{w}"></mspace></math>"#)));
    }
    for w in ["1", "5", "0.1", "10.1em", "-10.1em", "101pt", "134px", "140px", "21ex", "181mu"] {
        assert_eq!(code(width(w)), Some(Code::Limit), "{w}");
    }
    for w in ["5width", ".", "1e3em"] {
        assert_eq!(code(width(w)), Some(Code::Output), "{w}");
    }
}

/// XML 로 읽지 못하는 글. 답은 Go 판에 넣어 본 것이다.
#[test]
fn xml_text() {
    let text = |t: &str| sanitize::sanitize(&format!("<math><mtext>{t}</mtext></math>"), false);
    for (t, want) in [
        ("a]]b", "a]]b"),
        ("a]>b", "a]&gt;b"),
        ("&alpha;", "α"),
        ("&#xD800;", "\u{fffd}"),
        ("\t\n", "\t\n"),
        ("a\u{7f}b", "a\u{7f}b"),
        ("<![CDATA[a]]>", "a"),
    ] {
        assert_eq!(text(t), Ok(format!("<math><mtext>{want}</mtext></math>")), "{t:?}");
    }
    let bad =
        ["a]]>b", "&nosuch;", "&amp", "&;", "&#;", "&#1;", "\u{1}", "\u{fffe}", "&#xFFFE;", "&#x110000;", "<![CDATA[a\u{1}]]>"];
    let in_text = bad.map(|t| format!("<math><mtext>{t}</mtext></math>"));
    let in_attr = ["\u{1}", "&nosuch;"].map(|t| format!(r#"<math><mi class="{t}">x</mi></math>"#));
    for raw in in_text.iter().chain(&in_attr) {
        let e = sanitize::sanitize(raw, false).unwrap_err();
        assert_eq!((e.code, e.msg.as_str()), (Code::Output, "이 수식은 그릴 수 없음(XML 아님)"), "{raw:?}");
    }
}

/// 이름공간. 요소는 MathML 것만, 속성은 이름공간 없는 것만 받는다. 답은 Go 판에 넣어 본 것이다.
#[test]
fn namespaces() {
    for raw in [
        r#"<math><mi xmlns="http://www.w3.org/1998/Math/MathML">x</mi></math>"#,
        r#"<math><x:mi xmlns:x="http://www.w3.org/1998/Math/MathML">x</x:mi></math>"#,
    ] {
        assert_eq!(sanitize::sanitize(raw, false).as_deref(), Ok("<math><mi>x</mi></math>"), "{raw}");
    }
    for (raw, what) in [
        (r#"<math><mi xmlns="http://www.w3.org/2000/svg">x</mi></math>"#, "<mi>"),
        (r#"<math xmlns="http://www.w3.org/1999/xhtml"><mi>x</mi></math>"#, "<math>"),
        (r#"<math><x:mi xmlns:x="http://www.w3.org/2000/svg">x</x:mi></math>"#, "<mi>"),
        ("<math><x:mi>x</x:mi></math>", "<mi>"),
        (r#"<math><mi x:mathvariant="bold">x</mi></math>"#, "x:mathvariant"),
        (
            r#"<math xmlns:x="http://www.w3.org/1998/Math/MathML"><mi x:mathvariant="bold">x</mi></math>"#,
            "http://www.w3.org/1998/Math/MathML:mathvariant",
        ),
        (r#"<math><mi xml:class="tml-left">x</mi></math>"#, "http://www.w3.org/XML/1998/namespace:class"),
    ] {
        let e = sanitize::sanitize(raw, false).unwrap_err();
        assert_eq!((e.code, e.msg), (Code::Output, format!("이 수식은 그릴 수 없음({what})")), "{raw}");
    }
}

#[test]
fn sanitize_rejects() {
    for raw in [
        "<math><script>alert(1)</script></math>",
        r#"<math><mi onclick="alert(1)">x</mi></math>"#,
        r#"<math><mi style="color:red">x</mi></math>"#,
        r#"<math><mi style="background:url(https://evil.example)">x</mi></math>"#,
        r#"<math><mrow mathcolor="red"><mi>x</mi></mrow></math>"#,
        r#"<math><mrow mathbackground="red"><mi>x</mi></mrow></math>"#,
        r#"<math><mi href="javascript:alert(1)">x</mi></math>"#,
        r#"<math xmlns:xlink="http://www.w3.org/1999/xlink"><mi xlink:href="javascript:alert(1)">x</mi></math>"#,
        r#"<math><annotation-xml encoding="text/html"><img src=x onerror=alert(1)></annotation-xml></math>"#,
        "<math><semantics><mi>x</mi><annotation>x</annotation></semantics></math>",
        "<math><mtext><span>x</span></mtext></math>",
        "<math><mrow>글자</mrow></math>",
        "<math><mi>x</mi></math><math><mi>y</mi></math>",
        "<mi>x</mi>",
        "<math><!-- c --><mi>x</mi></math>",
        "<math><mi>x</mi>",
        r#"<math><mspace width="1000em"></mspace></math>"#,
        r#"<math><mpadded lspace="-0.5width"><mi>x</mi></mpadded></math>"#,
        r#"<math><mo lspace="calc(1em)">x</mo></math>"#,
        r#"<math><mtd style="padding-left:1em;position:absolute"></mtd></math>"#,
        r#"<math><mi mathvariant="bold&quot; onclick=&quot;x">x</mi></math>"#,
        r#"<math><mstyle mathsize="5em"><mi>x</mi></mstyle></math>"#,
        r#"<math><maction actiontype="toggle"><mi>x</mi></maction></math>"#,
        r#"<math><svg:svg xmlns:svg="http://www.w3.org/2000/svg"></svg:svg></math>"#,
        r#"<math><mi dir="rtl">x</mi></math>"#,
        r#"<math><mi id="x">x</mi></math>"#,
        r#"<math><mi tabindex="1">x</mi></math>"#,
    ] {
        let r = sanitize::sanitize(raw, false);
        assert!(r.is_err(), "거부해야 함 {raw}\n→ {r:?}");
    }
    // 꺾쇠·따옴표·앰퍼샌드는 이스케이프되고, 모르는 class 낱말은 버리며, display 는 렌더 꼴이 정한다
    let raw = r#"<math display="block" class="page-break tml-display"><mtext class="x toc tml-left">&lt;script&gt;"&amp;'</mtext></math>"#;
    let want = r#"<math><mtext class="tml-left">&lt;script&gt;&quot;&amp;&#39;</mtext></math>"#;
    assert_eq!(sanitize::sanitize(raw, false).as_deref(), Ok(want));
    let raw = r#"<math><mtd style="padding-left:0em;padding-right:5.9776pt;border-top:0.06em dashed;padding-top:3.1em"><mi>x</mi></mtd></math>"#;
    let want = r#"<math class="tml-display" display="block"><mtd class="tml-bt-d tml-pl-0 tml-pr-a"><mi>x</mi></mtd></math>"#;
    assert_eq!(sanitize::sanitize(raw, true).as_deref(), Ok(want));
}
