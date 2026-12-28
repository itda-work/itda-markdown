//! goldmark 의 시험 자료(`testdata/`)와 시험 몇을 옮긴 것.

mod common;

use goldmark::ast::{AttrValue, NodeData, NodeKind, Tree, WalkStatus};
use goldmark::extension::{
    CellAlignMethod, DefinitionList, Footnote, Gfm, Linkify, LinkifyParser, Strikethrough, Table, TaskList,
};
use goldmark::parser::{Context, Ids};
use goldmark::text::SourceReader;
use goldmark::{Builder, Extender, Markdown};

fn builder(xhtml: bool, allow_unsafe: bool) -> Builder {
    let mut b = Markdown::builder();
    b.renderer.options.xhtml = xhtml;
    b.renderer.options.allow_unsafe = allow_unsafe;
    b
}

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn convert(md: &Markdown, src: impl AsRef<[u8]>) -> String {
    String::from_utf8_lossy(&md.convert(src.as_ref()).unwrap()).into_owned()
}

fn unescape(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let simple = match b.get(i + 1).filter(|_| b[i] == b'\\') {
            Some(b'a') => Some(0x07),
            Some(b'b') => Some(0x08),
            Some(b'f') => Some(0x0c),
            Some(b'n') => Some(b'\n'),
            Some(b'r') => Some(b'\r'),
            Some(b't') => Some(b'\t'),
            Some(b'v') => Some(0x0b),
            Some(b'\\') => Some(b'\\'),
            _ => None,
        };
        let hex = |from: usize, n: usize| {
            let d = b.get(from..from + n).filter(|d| d.iter().all(u8::is_ascii_hexdigit))?;
            u32::from_str_radix(std::str::from_utf8(d).ok()?, 16).ok()
        };
        if let Some(c) = simple {
            out.push(c);
            i += 2;
        } else if b[i..].starts_with(b"\\x")
            && let Some(v) = hex(i + 2, 2)
        {
            out.push(v as u8);
            i += 4;
        } else if (b[i..].starts_with(b"\\u") || b[i..].starts_with(b"\\U"))
            && let Some((v, n)) = hex(i + 2, 8).map(|v| (v, 10)).or_else(|| hex(i + 2, 4).map(|v| (v, 6)))
        {
            out.extend_from_slice(char::from_u32(v).unwrap_or('\u{fffd}').to_string().as_bytes());
            i += n;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// goldmark `testutil.DoTestCaseFile` 의 형식. 옵션은 다음 예제로 이어진다(원본과 같다).
fn run_file(md: &Markdown, name: &str, count: usize) {
    const PART: &str = "//- - - - - - - - -//";
    const END: &str = "//= = = = = = = = = = = = = = = = = = = = = = = =//";
    let text = read(name);
    let mut lines = text.lines();
    let (mut trim, mut escape) = (false, false);
    let (mut total, mut bad) = (0, Vec::new());
    while let Some(header) = lines.next() {
        if header.trim().is_empty() {
            continue;
        }
        let mut line = lines.next().unwrap();
        if let Some((_, json)) = line.split_once("OPTIONS:") {
            let o: serde_json::Value = serde_json::from_str(json).unwrap();
            trim = o["trim"].as_bool().unwrap_or(trim);
            escape = o["enableEscape"].as_bool().unwrap_or(escape);
            line = lines.next().unwrap();
        }
        assert_eq!(line, PART, "{name}: {header}");
        let mut part = |end: &str| lines.by_ref().take_while(|l| *l != end).collect::<Vec<_>>().join("\n");
        let (src, want) = (part(PART), part(END) + "\n");
        let prepare = |s: &str| {
            let s = if trim { s.trim() } else { s };
            if escape { unescape(s.as_bytes()) } else { s.as_bytes().to_vec() }
        };
        let (src, want) = (prepare(&src), prepare(&want));
        let got = md.convert(&src).unwrap();
        total += 1;
        if got.trim_ascii() != want.trim_ascii() {
            bad.push(format!("{header}\n기대 {:?}\n결과 {:?}", String::from_utf8_lossy(&want), String::from_utf8_lossy(&got)));
        }
    }
    assert!(bad.is_empty(), "{name}: {total}개 가운데 {}개가 다름\n{}", bad.len(), bad.join("\n\n"));
    assert_eq!(total, count, "{name}: 예제 수");
}

fn run_extension(e: &dyn Extender, xhtml: bool, name: &str, count: usize) {
    run_file(&builder(xhtml, true).with(e).build(), name, count);
}

#[test]
fn commonmark() {
    let md = builder(true, true).build();
    let cases: Vec<serde_json::Value> = serde_json::from_str(&read("spec.json")).unwrap();
    for c in &cases {
        let got = convert(&md, c["markdown"].as_str().unwrap());
        assert_eq!(got.trim(), c["html"].as_str().unwrap().trim(), "예제 {}", c["example"]);
    }
    assert_eq!(cases.len(), 652);
}

#[test]
fn extra() {
    run_file(&builder(true, true).build(), "extra.txt", 71);
}

#[test]
fn options() {
    let mut b = Markdown::builder();
    b.parser.heading.attribute = true;
    b.parser.heading.auto_heading_id = true;
    run_file(&b.build(), "options.txt", 7);
}

#[test]
fn table() {
    run_extension(&Table::default(), true, "table.txt", 14);
}

#[test]
fn strikethrough() {
    run_extension(&Strikethrough, false, "strikethrough.txt", 5);
}

#[test]
fn task_list() {
    run_extension(&TaskList, false, "tasklist.txt", 4);
}

#[test]
fn linkify() {
    run_extension(&Linkify::default(), false, "linkify.txt", 20);
}

#[test]
fn definition_list() {
    run_extension(&DefinitionList, false, "definition_list.txt", 6);
}

#[test]
fn footnote() {
    run_extension(&Footnote::default(), false, "footnote.txt", 5);
}

// ---- 자료 파일에 없는 시험

#[test]
fn ends_without_newline() {
    assert_eq!(convert(&builder(true, true).build(), "```\na\n```"), "<pre><code>a\n</code></pre>\n");
}

#[test]
fn windows_newlines() {
    let md = builder(true, false).build();
    for src in ["a  \r\nb\n", "a\\\r\nb\r\n"] {
        assert_eq!(convert(&md, src), "<p>a<br />\nb</p>\n");
    }
}

#[test]
fn custom_ids() {
    struct MyIds;
    impl Ids for MyIds {
        fn generate(&mut self, _value: &[u8], _kind: NodeKind) -> Vec<u8> {
            b"my-id".to_vec()
        }
        fn put(&mut self, _value: &[u8]) {}
    }
    let mut b = Markdown::builder();
    b.parser.heading.auto_heading_id = true;
    let md = b.build();
    let src = b"# Title1\n## Title2";
    let mut cx = Context::new();
    cx.ids = Box::new(MyIds);
    let doc = md.parser.parse(&mut SourceReader::new(src), &mut cx).unwrap();
    let mut out = Vec::new();
    md.renderer.render(&mut out, src, &mut cx.tree, doc).unwrap();
    assert_eq!(out, b"<h1 id=\"my-id\">Title1</h1>\n<h2 id=\"my-id\">Title2</h2>\n");
}

#[test]
fn dangerous_urls() {
    let md = Markdown::builder().build();
    for (src, want) in [
        ("[a](javascript:alert('Basic'))\n[b](JaVaScRiPt:alert('x'))", "<p><a href=\"\">a</a>\n<a href=\"\">b</a></p>\n"),
        ("[click](&#106;avascript:alert(1))", "<p><a href=\"\">click</a></p>\n"),
        ("<javascript:alert(document.domain)>", "<p><a href=\"\">javascript:alert(document.domain)</a></p>\n"),
        ("![alt](javascript:alert(document.domain))", "<p><img src=\"\" alt=\"alt\"></p>\n"),
    ] {
        assert_eq!(convert(&md, src), want);
    }
}

#[test]
fn nested_heading_attributes() {
    let mut b = Markdown::builder();
    b.parser.heading.attribute = true;
    let src = br#"# Heading {test=[a, simple, "attribute", { with="nested values" }]}"#;
    let mut cx = Context::new();
    let doc = b.build().parser.parse(&mut SourceReader::new(src), &mut cx).unwrap();
    let heading = cx.tree.first_child(doc).unwrap();
    let Some(AttrValue::Array(v)) = cx.tree[heading].attribute(b"test") else { panic!("test 속성이 없음") };
    let AttrValue::Attributes(a) = &v[3] else { panic!("속성이 아님") };
    assert_eq!((&*a[0].name, a[0].value.as_bytes()), (&b"with"[..], Some(&b"nested values"[..])));
}

/// 원본은 `id` 가 글이 아니면 panic 한다. 여기서는 그 값을 쓴 id 로 적지 않을 뿐이다.
#[test]
fn heading_id_that_is_not_text() {
    let mut b = Markdown::builder();
    b.parser.heading.attribute = true;
    b.parser.heading.auto_heading_id = true;
    assert_eq!(convert(&b.build(), "# a {id=1}"), "<h1 id=\"\">a</h1>\n");
}

#[test]
fn table_in_list_after_tab() {
    let md = builder(true, true).with(&Table::default()).build();
    let want = "<ul>\n<li>\n<table>\n<thead>\n<tr>\n<th>0</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>0</td>\n</tr>\n</tbody>\n</table>\n</li>\n</ul>\n";
    assert_eq!(convert(&md, "* 0\n-|\n\t0"), want);
}

#[test]
fn table_alignments() {
    let src = "|a|\n|:-:|\n|b|\n";
    let cell = |align, xhtml| {
        let html = convert(&builder(xhtml, false).with(&Table { align }).build(), src);
        html.lines().find(|l| l.starts_with("<td")).unwrap().to_owned()
    };
    let (attribute, style) = ("<td align=\"center\">b</td>", "<td style=\"text-align:center\">b</td>");
    assert_eq!(cell(CellAlignMethod::Default, true), attribute);
    assert_eq!(cell(CellAlignMethod::Default, false), style);
    assert_eq!(cell(CellAlignMethod::Attribute, false), attribute);
    assert_eq!(cell(CellAlignMethod::Style, true), style);
    assert_eq!(cell(CellAlignMethod::None, true), "<td>b</td>");
}

#[test]
fn linkify_with_own_regex() {
    let www = goldmark::regex::bytes::Regex::new(r"www\.example\.com").unwrap();
    let md = builder(true, true).with(&Linkify(LinkifyParser { www, ..LinkifyParser::default() })).build();
    assert_eq!(
        convert(&md, "www.google.com www.example.com"),
        "<p>www.google.com <a href=\"http://www.example.com\">www.example.com</a></p>\n"
    );
}

/// mdoc 이 주는 정규식 글(`mdoc/linkify.go` linkifyURL·linkifyWWW) 그대로. Go 의 `\d` 는 ASCII 숫자만이다.
/// 기대값은 Go 의 것이다(samples.tsv 의 `edge:url-unicode-digit` 도 같은 글을 기본 정규식으로 본다).
#[test]
fn linkify_with_go_patterns() {
    let url = r##"^(?:http|https|ftp)://[-a-zA-Z0-9@:%._\+~#=]{1,256}\.[a-z]+(?::\d+)?(?:[/#?][-a-zA-Z0-9@:%_+.~#$!?&/=\(\);,'">\^{}\[\]`]*)?"##;
    let www = r##"^www\.[-a-zA-Z0-9@:%._\+~#=]{1,256}\.[a-z]+(?:[/#?][-a-zA-Z0-9@:%_\+.~#!?&/=\(\);,'">\^{}\[\]`]*)?"##;
    let md = Markdown::builder().with(&Linkify(LinkifyParser::from_patterns(url, www).unwrap())).build();
    for (src, want) in [
        ("http://a.co:٣/x", "<p><a href=\"http://a.co\">http://a.co</a>:٣/x</p>\n"),
        ("http://a.co:3/x", "<p><a href=\"http://a.co:3/x\">http://a.co:3/x</a></p>\n"),
        ("www.a.co/x", "<p><a href=\"http://www.a.co/x\">www.a.co/x</a></p>\n"),
    ] {
        assert_eq!(convert(&md, src), want);
    }
    assert!(LinkifyParser::from_patterns("(", www).is_err());
}

#[test]
fn footnote_id_prefix() {
    let f = Footnote { id_prefix: Some(std::rc::Rc::new(|_, _| b"x-".to_vec())) };
    let html = convert(&Markdown::builder().with(&f).build(), "a[^1]\n\n[^1]: b\n");
    for part in ["<sup id=\"x-fnref:1\">", "href=\"#x-fn:1\"", "<li id=\"x-fn:1\">", "href=\"#x-fnref:1\""] {
        assert!(html.contains(part), "{part} 가 없음: {html}");
    }
}

#[test]
fn gfm() {
    let md = Markdown::builder().with(&Gfm).build();
    let html = convert(&md, "- [x] ~a~ www.a.com\n\n|a|\n|-|\n");
    for part in ["type=\"checkbox\"", "<del>a</del>", "<a href=\"http://www.a.com\">", "<table>"] {
        assert!(html.contains(part), "{part} 가 없음: {html}");
    }
}

#[test]
fn walk_statuses() {
    for (status, want) in [
        (WalkStatus::Continue, vec![NodeKind::DOCUMENT, NodeKind::HEADING, NodeKind::STRING, NodeKind::PARAGRAPH]),
        (WalkStatus::SkipChildren, vec![NodeKind::DOCUMENT, NodeKind::HEADING, NodeKind::PARAGRAPH]),
        (WalkStatus::Stop, vec![NodeKind::DOCUMENT, NodeKind::HEADING]),
    ] {
        let mut t = Tree::new();
        let doc = t.new_document();
        let h = t.new_block(NodeKind::HEADING, NodeData::Heading { level: 1 });
        let s = t.new_string("a");
        let p = t.new_block(NodeKind::PARAGRAPH, NodeData::None);
        t.append_child(doc, h);
        t.append_child(h, s);
        t.append_child(doc, p);
        let mut kinds = Vec::new();
        let r: Result<(), ()> = t.walk(doc, |t, n, entering| {
            if entering {
                kinds.push(t.kind(n));
            }
            Ok(if t.kind(n) == NodeKind::HEADING { status } else { WalkStatus::Continue })
        });
        assert_eq!((r, kinds), (Ok(()), want));
    }
}
