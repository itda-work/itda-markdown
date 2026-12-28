//! 저장소의 견본 문서(`mdoc/testdata`·`spec/samples`)를 지금 읽어 보는 시험이다. 표본(`porting/samples`)은 뜰 때의 입력만 견주므로 견본을 고쳐
//! 어긋나는 것은 여기서 본다. Go 판의 `golden`·`security`·`table`·`doc`·`nomath`·`severity` 시험 가운데 견본을 읽는 것이다.

use std::collections::BTreeSet;
use std::fmt::Write;

use goldmark::ast::{Walk, WalkStatus};
use mdoc::metavalues::resolve_frontmatter;
use mdoc::severity::{SEVERITY_ERROR, SEVERITY_INFO, SEVERITY_WARNING, severity_of};
use mdoc::*;
use testkit::{Regex, re, read, repo};

/// 저장소 폴더 안의 파일 이름들(차례대로).
fn files(dir: &str, ext: &str) -> Vec<String> {
    let names = std::fs::read_dir(repo(dir)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut out: Vec<_> = names.filter(|n| n.ends_with(ext)).map(|n| format!("{dir}/{n}")).collect();
    out.sort();
    out
}

/// 견본 문서들(경로, 글).
fn docs(dir: &str) -> Vec<(String, String)> {
    files(dir, ".md").into_iter().map(|p| (p.clone(), read(&p).replace("\r\n", "\n"))).collect()
}

fn text(b: &[u8]) -> &str {
    std::str::from_utf8(b).unwrap()
}

fn draw(src: &str) -> RenderResult {
    render(src.as_bytes(), &Options::default()).unwrap()
}

/// 처음 다른 줄로 보인다.
#[track_caller]
fn assert_same(what: &str, want: &str, got: &str) {
    if want != got {
        let at = want.lines().zip(got.lines()).take_while(|(a, b)| a == b).count();
        panic!("{what}:{}\n기대 {:?}\n결과 {:?}", at + 1, want.lines().nth(at), got.lines().nth(at));
    }
}

// ---- 견본의 결과

/// Go 의 `%+v` 로 적은 머리말이다. slides·code 가 있는 견본은 없다(Go 에서는 주소가 찍힌다).
fn meta_line(m: &Meta) -> String {
    assert!(m.slides.is_none() && m.code.is_none());
    let extra = m.extra.iter().map(|f| {
        let list = f.list.as_ref().map(|l| l.join(" ")).unwrap_or_default();
        format!("{{Key:{} Value:{} List:[{list}]}}", f.key, f.value)
    });
    let extra = extra.collect::<Vec<_>>().join(" ");
    format!(
        "{{Present:{} Title:{} Subtitle:{} Author:[{}] Date:{} Lang:{} TOC:{} TOCDepth:{} NumberSections:{} PaperSize:{} Theme:{} \
         Cover:{} DocNo:{} Version:{} Classification:{} Organization:{} ListStyle:{} ImageMargin:{} ImagePadding:{} \
         Slides:<nil> Code:<nil> Extra:[{extra}]}}",
        m.present,
        m.title,
        m.subtitle,
        m.author.join(" "),
        m.date,
        m.lang,
        m.toc,
        m.toc_depth,
        m.number_sections,
        m.paper_size,
        m.theme,
        m.cover,
        m.doc_no,
        m.version,
        m.classification,
        m.organization,
        m.list_style,
        m.image_margin,
        m.image_padding,
    )
}

fn toc_lines(items: &[TocItem], depth: usize, out: &mut String) {
    for t in items {
        writeln!(out, "{}toc: h{} #{} [{}] {}", "  ".repeat(depth), t.level, t.id, t.number, text(&t.text)).unwrap();
        toc_lines(&t.children, depth + 1, out);
    }
}

/// 견본의 `.golden.txt` 꼴 — 머리말·목차·경고.
fn summary(r: &RenderResult) -> String {
    let mut out = format!("meta: {}\ntoc-placed: {}\n", meta_line(&r.meta), r.toc_placed);
    toc_lines(&r.toc, 0, &mut out);
    for w in &r.warnings {
        writeln!(out, "warning: {} {} {}", w.line, w.code, text(&w.message)).unwrap();
    }
    out
}

/// 견본 문서의 HTML·머리말·목차·경고가 옆에 적어 둔 것과 같다(Go 의 `TestGolden`).
#[test]
fn golden() {
    let docs = docs("mdoc/testdata");
    assert!(docs.len() > 1);
    for (path, src) in docs {
        let r = draw(&src);
        assert_safe(&path, text(&r.html));
        let base = path.strip_suffix(".md").unwrap();
        for (ext, got) in [("html", text(&r.html)), ("txt", &summary(&r))] {
            let name = format!("{base}.golden.{ext}");
            assert_same(&name, &read(&name).replace("\r\n", "\n"), got);
        }
    }
}

// ---- 안전한 HTML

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
    style: Regex,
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
            attr_name: re("^(id|class|href|src|alt|title|style|role|align|type|checked|disabled|start|data-[a-z0-9_-]+)$"),
            // 너비 하나이거나, 그림 여백의 변수들(imagebox.rs — Go 의 검사는 여백이 있는 글을 보지 않아 이 꼴을 모른다)
            style: re(&format!("^(width:{LENGTH}|--fig-[mp][trbl]:{LENGTH}(;--fig-[mp][trbl]:{LENGTH})*)$")),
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
        assert!(k != "style" || self.style.is_match(v), "<{name}> style 주입 {v:?}");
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
fn assert_safe(what: &str, html: &str) {
    static SAFE: std::sync::LazyLock<Safe> = std::sync::LazyLock::new(Safe::new);
    if let Err(e) = std::panic::catch_unwind(|| SAFE.check(html)) {
        let msg = e.downcast_ref::<String>().map_or("", |s| s);
        panic!("{what}: {msg}");
    }
}

/// 견주는 쪽이 살아 있다.
#[test]
fn safe_check_finds_bad_html() {
    let bad = |html: &str| std::panic::catch_unwind(|| assert_safe("", html)).is_err();
    for html in [
        "<script>x</script>",
        r#"<p onclick="x">a</p>"#,
        r#"<a href="java&#115;cript:x">a</a>"#,
        r#"<a href="javascript:x">a</a>"#,
        r#"<img src="https://a.example/x.png">"#,
        r#"<img src="//a.example/x.png">"#,
        r#"<p style="width:1px;color:red">a</p>"#,
        r#"<input type="checkbox">"#,
        r#"<figure><svg><script></script></svg></figure>"#,
        r#"<svg></svg>"#,
        r#"<figure><svg><rect fill="url(#a)"/></svg></figure>"#,
        r#"<math><mi href="x">a</mi></math>"#,
        "<p>a",
        "<p a='x'>a</p>",
    ] {
        assert!(bad(html), "{html}");
    }
    assert_safe("", r#"<p class="a">a &lt;b&gt;<br><a href="https://a.example/?a=1&amp;b">c</a><img src="a.png" alt="x"></p>"#);
}

/// 갖가지 꼬인 글의 결과도 안전하다(Go 의 `FuzzRender`·`TestSecurity`). 두 시험의 입력은 `mdoc.Render` 표본에 모두 있어야 한다
/// (`porting/samplegen` 의 `fullTests`) — 수가 줄면 실패한다. 퍼징이 찾아낸 글은 `mdoc/testdata/fuzz` 의 원본도 읽는다.
#[test]
fn odd_inputs_are_safe() {
    let mut srcs: Vec<(String, Vec<u8>)> = files("mdoc/testdata/fuzz/FuzzRender", "")
        .into_iter()
        .map(|p| {
            let text = read(&p);
            let quoted = text.lines().nth(1).and_then(|l| l.strip_prefix("string(")?.strip_suffix(')')).unwrap();
            (p, go_unquote(quoted))
        })
        .collect();
    assert!(!srcs.is_empty());
    let samples = port_samples::load("mdoc.Render");
    for (test, n) in [("FuzzRender", 193), ("TestSecurity", 218)] {
        let from = format!("mdoc/security_test.go:{test}");
        assert_eq!(samples.iter().filter(|s| s.from.contains(&from)).count(), n, "{test} 의 입력 가운데 표본에 있는 것");
    }
    srcs.extend(samples.iter().map(|s| (s.id.clone(), port_samples::bytes(&s.args[0]))));
    for (id, src) in srcs {
        let r = render(&src, &Options::default()).unwrap();
        assert_safe(&id, &String::from_utf8_lossy(&r.html));
    }
}

/// Go 의 `strconv.Unquote` 가운데 씨 파일에 있는 꼴.
fn go_unquote(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut it = s.strip_prefix('"').unwrap().strip_suffix('"').unwrap().chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.extend(c.encode_utf8(&mut [0; 4]).bytes());
            continue;
        }
        match it.next().unwrap() {
            'n' => out.push(b'\n'),
            't' => out.push(b'\t'),
            'x' => out.push(u8::from_str_radix(&it.by_ref().take(2).collect::<String>(), 16).unwrap()),
            c @ ('"' | '\\') => out.push(c as u8),
            c => panic!("모르는 꼴 \\{c}"),
        }
    }
    out
}

// ---- 문서 모델과 표

/// 문서 모델의 결과는 렌더의 결과와 같다(Go 의 `TestParseResultMatchesRender`).
#[test]
fn parse_result_matches_render() {
    let docs = docs("mdoc/testdata");
    assert!(!docs.is_empty());
    for (path, src) in docs {
        let d = Doc::parse(src.as_bytes(), &Options::default()).unwrap();
        assert_same(&path, &format!("{:#?}", draw(&src)), &format!("{:#?}", d.result));
        assert!(d.root().is_some(), "{path}");
    }
}

/// `no_math` 면 견본의 수식을 하나도 그리지 않고 결과는 안전하다(Go 의 `TestNoMathGoldenAndDoc`).
#[test]
fn no_math() {
    let mut with_math = 0;
    for (path, src) in docs("mdoc/testdata") {
        let d = Doc::parse(src.as_bytes(), &Options { no_math: true, ..Options::default() }).unwrap();
        let html = text(&d.result.html);
        assert_safe(&path, html);
        assert!(!html.contains("<math"), "{path}");
        let (tree, root) = d.root().unwrap();
        let mut walk = Walk::new(root);
        while let Some((n, _)) = walk.next(tree, WalkStatus::Continue) {
            assert_eq!(d.math(n), None, "{path}");
        }
        with_math += draw(&src).html.windows(5).filter(|w| w == b"<math").count();
    }
    assert!(with_math > 0, "견본 문서에 수식이 없음");
}

/// `from`~`to` 줄(1부터)을 `text` 로 바꾼다.
fn replace_lines(src: &str, from: usize, to: usize, text: &str) -> String {
    let lines: Vec<_> = src.split('\n').collect();
    [&lines[..from - 1], &[text], &lines[to..]].concat().join("\n")
}

/// 표를 읽어 바로 쓰면 렌더가 그대로고, 한 번 더 읽어 쓰면 글이 그대로다(Go 의 `TestTableRoundTrip`).
#[test]
fn table_round_trip() {
    let mut total = 0;
    for (path, src) in ["mdoc/testdata", "spec/samples", "mdoc/testdata/tables"].into_iter().flat_map(docs) {
        for line in 1..=src.split('\n').count() {
            let Some(t) = table_at(src.as_bytes(), line).filter(|t| t.start == line) else { continue };
            total += 1;
            if !t.notes.is_empty() {
                continue; // 긴 행은 넣으면 열이 생긴다
            }
            let write = |src: &str, t: &Table| replace_lines(src, t.start, t.end.max(t.caption_end), text(&format_table(t)));
            let once = write(&src, &t);
            assert_same(&format!("{path}:{line} 표의 렌더"), text(&draw(&src).html), text(&draw(&once).html));
            let again = table_at(once.as_bytes(), line).unwrap();
            assert_same(&format!("{path}:{line} 두 번째 쓰기"), &once, &write(&once, &again));
        }
    }
    assert!(total >= 20, "왕복한 표가 {total} 개뿐");
}

/// 경고마다 코드의 심각도가 적혀 있다 — 보통 문서, 원문 글자로 보이는 문서, 노트를 빼는 문서, 발표자 노트, 견본(Go 의
/// `TestWarningsCarrySeverity`).
#[test]
fn warnings_carry_severity() {
    let deep = "> ".repeat(MAX_NESTING_DEPTH + 3) + "깊음\n";
    let head = "---\ntoc-depth: 9\n---\n\n";
    let srcs = [
        format!("{head}:::zzz\n가\n:::\n\n> [!TODO]\n> 남은 일\n\n<b>x</b>\n"),
        format!("{head}{deep}"),
        format!("{head}:::speaker\n가\n:::\n\n{deep}"),
        ":::speaker\n:::zzz\n가\n:::\n\n<b>x</b>\n\n> [!TODO]\n> 남은 일\n:::\n".to_owned(),
        read("mdoc/testdata/report.md"),
    ];
    let names = Some(CONTAINER_NAMES.iter().map(|n| (*n).into()).collect());
    let opts = Options { container_names: names, speaker: true, ..Options::default() };
    let mut all: Vec<_> = srcs.iter().map(|s| render(s.as_bytes(), &opts).unwrap().warnings).collect();
    all.push(resolve_frontmatter(srcs[0].as_bytes(), &[]).2);
    let mut seen = BTreeSet::new();
    for (i, warnings) in all.iter().enumerate() {
        assert!(!warnings.is_empty(), "{i}번째 문서에 경고가 없음");
        for w in warnings {
            assert_eq!(w.severity, severity_of(w.code), "{w:?}");
            seen.insert(w.severity);
        }
    }
    assert_eq!(seen, BTreeSet::from([SEVERITY_ERROR, SEVERITY_WARNING, SEVERITY_INFO]));
}
