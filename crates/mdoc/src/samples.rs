//! `porting/samples` 의 표본과 견준다. 아직 옮기지 않은 길(later.rs)에 닿은 표본은 「아직」 으로 까닭별로 따로 센다.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree};
use port_samples::{Sample, Value, bytes, check, diff, from_bytes, json, load, text};

use crate::codecases::include_error;
use crate::later::take_todo;
use crate::mdoc::{IncludeHref, Options, ReadInclude, RenderResult, Warning, render};
use crate::nodes::{MATH_BLOCK, MATH_INLINE};
use crate::table::{Table, format_cell, format_table, table_at, transpose_table, write_table};
use crate::{CONTAINER_NAMES, Doc, EditorCodeBlock, FolderMeta, Meta, MetaField, TocItem, render_toc};

/// 0 값 칸을 뺀 구조체다. 빈 목록은 nil 로 적은 것만 뺀다([`list`]).
fn object(fields: Vec<(&str, Value)>) -> Value {
    let zero = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|f| f.to_bits() == 0),
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    Value::Object(fields.into_iter().filter(|(_, v)| !zero(v)).map(|(k, v)| (k.to_owned(), v)).collect())
}

/// Go 의 목록 — 비었으면 nil.
fn list<T>(v: &[T], f: impl Fn(&T) -> Value) -> Value {
    if v.is_empty() { Value::Null } else { v.iter().map(f).collect() }
}

fn options(s: &Sample, v: &Value) -> Options {
    let flag = |k: &str| v[k].as_bool().unwrap_or(false);
    let names = |a: &Vec<Value>| a.iter().map(|n| text(n).expect("이름")).collect();
    // 콜백은 받은 값이 같은 칸의 결과를 돌려준다
    let answer = |name: &str| {
        let calls = s.calls[name].as_array().cloned().unwrap_or_default();
        move |arg: &[u8]| {
            let arg = from_bytes(arg);
            let call = calls.iter().find(|c| c["in"][0] == arg);
            call.unwrap_or_else(|| panic!("표본에 없는 콜백 인자: {arg}"))["out"].clone()
        }
    };
    let read = answer("ReadInclude");
    let href = answer("IncludeHref");
    let read: ReadInclude = Rc::new(move |p| {
        let out = read(p);
        if out[1].is_null() { Ok(bytes(&out[0])) } else { Err(include_error(&out[1])) }
    });
    let href: IncludeHref = Rc::new(move |p| bytes(&href(p)[0]));
    let folder = |f: &Value| FolderMeta {
        rel: text(&f["Rel"]).expect("Rel"),
        yaml: bytes(&f["YAML"]),
        err: text(&f["Err"]).expect("Err"),
    };
    Options {
        allow_remote_images: flag("AllowRemoteImages"),
        local_image_prefix: text(&v["LocalImagePrefix"]).expect("LocalImagePrefix"),
        drop_notes: flag("DropNotes"),
        speaker: flag("Speaker"),
        folder_meta: v["FolderMeta"].as_array().into_iter().flatten().map(folder).collect(),
        no_math: flag("NoMath"),
        require_figure_desc: flag("RequireFigureDesc"),
        container_names: v["ContainerNames"].as_array().map(names),
        read_include: v["ReadInclude"].is_object().then_some(read),
        include_href: v["IncludeHref"].is_object().then_some(href),
    }
}

fn toc(t: &TocItem) -> Value {
    object(vec![
        ("Level", json!(t.level)),
        ("ID", json!(t.id)),
        ("Number", json!(t.number)),
        ("Text", from_bytes(&t.text)),
        ("Children", list(&t.children, toc)),
    ])
}

fn warning(w: &Warning) -> Value {
    let fix = |f: &crate::Fix| object(vec![("Line", json!(f.line)), ("Old", from_bytes(&f.old)), ("New", from_bytes(&f.new))]);
    object(vec![
        ("Line", json!(w.line)),
        ("Code", json!(w.code)),
        ("Message", from_bytes(&w.message)),
        ("Severity", json!(w.severity)),
        ("Fix", w.fix.as_ref().map_or(Value::Null, fix)),
        ("Key", json!(w.key)),
    ])
}

fn editor_block(b: &EditorCodeBlock) -> Value {
    object(vec![
        ("Kind", json!(b.kind)),
        ("Line", json!(b.line)),
        ("End", json!(b.end)),
        ("Close", json!(b.close)),
        ("Hash", json!(b.hash)),
        ("Content", list(&b.content, |l| object(vec![("Line", json!(l.line)), ("Col", json!(l.col))]))),
        ("Tokens", list(&b.tokens, |t| object(vec![("Kind", json!(t.kind)), ("Length", json!(t.length))]))),
    ])
}

fn meta(m: &Meta) -> Value {
    let field = |f: &MetaField| object(vec![("Key", json!(f.key)), ("Value", json!(f.value)), ("List", json!(f.list))]);
    let mut v = object(vec![
        ("Present", json!(m.present)),
        ("Title", json!(m.title)),
        ("Subtitle", json!(m.subtitle)),
        ("Author", list(&m.author, |a| json!(a))),
        ("Date", json!(m.date)),
        ("Lang", json!(m.lang)),
        ("TOC", json!(m.toc)),
        ("TOCDepth", json!(m.toc_depth)),
        ("NumberSections", json!(m.number_sections)),
        ("PaperSize", json!(m.paper_size)),
        ("Theme", json!(m.theme)),
        ("Cover", json!(m.cover)),
        ("DocNo", json!(m.doc_no)),
        ("Version", json!(m.version)),
        ("Classification", json!(m.classification)),
        ("Organization", json!(m.organization)),
        ("ListStyle", json!(m.list_style)),
        ("ImageMargin", json!(m.image_margin)),
        ("ImagePadding", json!(m.image_padding)),
        ("Extra", list(&m.extra, field)),
    ]);
    // 정한 묶음은 하위 키가 모두 비어도 nil 이 아니다
    if let Some(s) = &m.slides {
        v["Slides"] = object(vec![
            ("Ratio", json!(s.ratio)),
            ("Level", json!(s.level)),
            ("Transition", json!(s.transition)),
            ("Incremental", json!(s.incremental)),
            ("FontScale", json!(s.font_scale)),
            ("TextSize", json!(s.text_size)),
        ]);
    }
    if let Some(c) = &m.code {
        v["Code"] = c.line_numbers.map_or(json!({}), |b| json!({ "LineNumbers": b }));
    }
    v
}

fn result(r: &RenderResult) -> Value {
    let note = |n: &crate::SpeakerNote| object(vec![("Line", json!(n.line)), ("HTML", from_bytes(&n.html))]);
    object(vec![
        ("EditorTokens", list(&r.editor_tokens, editor_block)),
        ("Meta", meta(&r.meta)),
        ("HTML", from_bytes(&r.html)),
        ("Speaker", r.speaker.as_ref().map_or(Value::Null, |s| s.iter().map(note).collect())),
        ("SpeakerLines", list(&r.speaker_lines, |l| json!(l))),
        ("TOC", list(&r.toc, toc)),
        ("TOCPlaced", json!(r.toc_placed)),
        ("Warnings", list(&r.warnings, warning)),
        ("SlideLevel", json!(r.slide_level)),
        ("FolderMeta", list(&r.folder_meta, |f| json!(f))),
    ])
}

/// 표본을 모두 돌려 「아직」 이 아닌 것이 모두 같은지 본다. 아직인 것은 까닭별로 세어 적는다.
fn check_ready(func: &str, all: &[Sample], call: fn(&Sample) -> Value) {
    let next = AtomicUsize::new(0);
    // 한 스레드의 몫: 다른 것과, 「아직」 의 까닭마다의 (수, 그 가운데 이미 같은 것). 까닭이 빈 것은 견준 것이다
    type Later = BTreeMap<BTreeSet<&'static str>, (usize, usize)>;
    let run = || {
        let (mut bad, mut counts) = (Vec::new(), Later::new());
        while let Some(s) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
            take_todo();
            let d = match catch_unwind(AssertUnwindSafe(|| call(s))) {
                Ok(got) => diff(&s.out, &got),
                Err(_) => Some("panic".to_owned()),
            };
            let why = take_todo();
            let n = counts.entry(why.clone()).or_default();
            n.0 += 1;
            n.1 += usize::from(d.is_none());
            if let Some(d) = d.filter(|d| why.is_empty() || d == "panic") {
                bad.push(format!("{} {:?}\n  {d}", s.id, s.from.first()));
            }
        }
        (bad, counts)
    };
    let (mut bad, mut counts) = (Vec::new(), Later::new());
    std::thread::scope(|scope| {
        // 깊이 겹친 블록은 최적화하지 않은 빌드에서 시험 스레드의 기본 스택을 넘는다
        let spawn = |_| std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(scope, run).unwrap();
        for t in (0..4).map(spawn).collect::<Vec<_>>() {
            let (b, c) = t.join().unwrap();
            bad.extend(b);
            for (why, (n, same)) in c {
                let sum = counts.entry(why).or_default();
                (sum.0, sum.1) = (sum.0 + n, sum.1 + same);
            }
        }
    });
    let ready = counts.remove(&BTreeSet::new()).unwrap_or_default().0;
    println!("{func}: {}개 가운데 견준 것 {ready}개, 다른 것 {}개. 아직(수, 그 가운데 이미 같은 것):", all.len(), bad.len());
    counts.iter().for_each(|(why, n)| println!("  {why:?} {n:?}"));
    assert!(bad.is_empty(), "{func}: {ready}개 가운데 {}개가 다름\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}

fn call_render(s: &Sample) -> Value {
    match render(&bytes(&s.args[0]), &options(s, &s.args[1])) {
        Ok(r) => json!([result(&r), null]),
        Err(e) => json!([null, e.to_string()]),
    }
}

#[test]
fn render_samples() {
    check_ready("mdoc.Render", &load("mdoc.Render"), call_render);
}

/// 저장소 밖 폴더의 표본(`samplegen make -out`·`samplegen fuzz`)과 견준다. `just mdoc-fuzz` 가 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "MDOC_SAMPLES_DIR 가 필요"]
fn samples_in_dir() {
    let dir = std::path::PathBuf::from(std::env::var("MDOC_SAMPLES_DIR").expect("MDOC_SAMPLES_DIR"));
    type Call = fn(&Sample) -> Value;
    let calls: [(&str, Call); 3] = [("mdoc.Render", call_render), ("mdoc.Parse", call_parse), ("mdoc.TableAt", call_table_at)];
    for (func, call) in calls {
        let lines = std::fs::read_to_string(dir.join(format!("{func}.jsonl"))).unwrap();
        let all: Vec<Sample> = lines.lines().map(port_samples::parse_line).collect();
        check_ready(func, &all, call);
    }
}

fn node(d: &Doc, tree: &Tree, n: NodeId) -> Value {
    let kind = tree.kind(n);
    let string = |s: Option<Vec<u8>>| s.map(|s| from_bytes(&s));
    // 「없음」 과 빈 값을 가려야 하는 칸은 object 뒤에 넣는다
    let mut kept: Vec<(&str, Option<Value>)> = Vec::new();
    let mut o = vec![("Kind", json!(kind.name())), ("Line", json!(d.line(n)))];
    let math = || d.math(n).map(|m| json!(m));
    match &tree[n].data {
        NodeData::Heading { .. } => {
            let h = d.heading(n);
            let h = object(vec![("ID", json!(h.id)), ("Number", json!(h.number)), ("Unlisted", json!(h.unlisted))]);
            kept.push(("Heading", Some(h)));
        }
        NodeData::Link(_) if kind == NodeKind::IMAGE => {
            let i = d.image(n).expect("그림");
            let i = object(vec![
                ("Kind", json!(i.kind as u8)),
                ("Dest", from_bytes(&i.dest)),
                ("Alt", from_bytes(&i.alt)),
                ("Title", from_bytes(&i.title)),
                ("Width", json!(i.width)),
            ]);
            kept.push(("Image", Some(i)));
        }
        NodeData::Link(_) => kept.push(("Link", string(d.link(n)))),
        NodeData::AutoLink(l) => {
            kept.push(("Link", string(d.link(n))));
            o.push(("AutoLabel", from_bytes(&l.label(d.source()))));
        }
        NodeData::RawHtml(_) => kept.push(("RawTag", d.raw_tag(n).map(|t| json!(t)))),
        NodeData::HtmlBlock(_) => o.push(("Breaks", json!(d.break_block(n)))),
        NodeData::FencedCodeBlock { .. } => {
            let c = d.code(n);
            kept.push(("Code", Some(object(vec![("Lang", json!(c.lang)), ("Title", json!(c.title))]))));
            kept.push(("Math", math()));
            let pic = d.diagram(n).map(|p| object(vec![("SVG", json!(p.svg)), ("Caption", json!(p.caption))]));
            kept.push(("Diagram", pic));
            let source = d.code_source(n).map(|s| {
                object(vec![
                    ("Src", from_bytes(&s.src)),
                    ("Name", from_bytes(&s.name)),
                    ("Text", from_bytes(&s.text)),
                    ("Err", from_bytes(&s.err)),
                    ("Code", json!(s.code)),
                ])
            });
            kept.push(("CodeSource", source));
            o.push(("CodeText", from_bytes(&d.code_text(n))));
        }
        NodeData::Text(_) | NodeData::String { .. } => o.push(("Text", from_bytes(&d.text(n)))),
        _ if kind == NodeKind::CODE_BLOCK => o.push(("CodeText", from_bytes(&d.code_text(n)))),
        _ if kind == MATH_INLINE.kind() || kind == MATH_BLOCK.kind() => {
            kept.push(("Math", math()));
            o.push(("MathSource", from_bytes(&d.math_source(n))));
        }
        _ => {}
    }
    o.push(("Children", list(&tree.children(n).collect::<Vec<_>>(), |&c| node(d, tree, c))));
    let mut v = object(o);
    for (k, x) in kept {
        if let Some(x) = x {
            v[k] = x;
        }
    }
    v
}

fn call_parse(s: &Sample) -> Value {
    let d = Doc::parse(&bytes(&s.args[0]), &options(s, &s.args[1])).expect("오류 없음");
    let lines = d.raw_lines().map_or(Value::Null, |l| l.into_iter().map(from_bytes).collect());
    let root = d.root().map_or(Value::Null, |(tree, n)| node(&d, tree, n));
    let mut doc = object(vec![("Result", result(&d.result)), ("RawLines", lines), ("Root", root)]);
    if d.withheld.is_none() {
        doc["Source"] = from_bytes(d.source()); // 빈 글이어도 nil 이 아니다
    }
    json!([doc, null])
}

#[test]
fn parse_samples() {
    check_ready("mdoc.Parse", &load("mdoc.Parse"), call_parse);
}

fn toc_items(v: &Value) -> Vec<TocItem> {
    let item = |v: &Value| TocItem {
        level: v["Level"].as_u64().unwrap_or(0) as usize,
        id: text(&v["ID"]).expect("ID"),
        number: text(&v["Number"]).expect("Number"),
        text: bytes(&v["Text"]),
        children: toc_items(&v["Children"]),
    };
    v.as_array().into_iter().flatten().map(item).collect()
}

#[test]
fn render_toc_samples() {
    check("mdoc.RenderTOC", |s| json!([from_bytes(render_toc(&toc_items(&s.args[0])).as_ref())]));
}

#[test]
fn container_names() {
    check("mdoc.ContainerNames", |_| json!([CONTAINER_NAMES]));
}

fn table(v: &Value) -> Table {
    let line = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
    let cells = |v: &Value| v.as_array().into_iter().flatten().map(bytes).collect::<Vec<_>>();
    let strings = |v: &Value| v.as_array().into_iter().flatten().map(|s| text(s).expect("글")).collect::<Vec<_>>();
    Table {
        start: line("Start"),
        end: line("End"),
        header: cells(&v["Header"]),
        align: strings(&v["Align"]),
        rows: v["Rows"].as_array().into_iter().flatten().map(cells).collect(),
        caption: bytes(&v["Caption"]),
        caption_prefix: bytes(&v["CaptionPrefix"]),
        caption_start: line("CaptionStart"),
        caption_end: line("CaptionEnd"),
        in_chart: v["InChart"].as_bool().unwrap_or(false),
        head_prefix: bytes(&v["HeadPrefix"]),
        prefix: bytes(&v["Prefix"]),
        notes: strings(&v["Notes"]),
        tabs: v["Tabs"].as_bool().unwrap_or(false),
    }
}

/// 읽은 표의 목록은 비어도 nil 이 아니다. 전치한 표의 `Notes` 만 nil 이다.
fn table_value(t: &Table, notes: Value) -> Value {
    let row = |r: &Vec<Vec<u8>>| r.iter().map(|c| from_bytes(c)).collect::<Value>();
    object(vec![
        ("Start", json!(t.start)),
        ("End", json!(t.end)),
        ("Header", row(&t.header)),
        ("Align", json!(t.align)),
        ("Rows", t.rows.iter().map(row).collect()),
        ("Caption", from_bytes(&t.caption)),
        ("CaptionPrefix", from_bytes(&t.caption_prefix)),
        ("CaptionStart", json!(t.caption_start)),
        ("CaptionEnd", json!(t.caption_end)),
        ("InChart", json!(t.in_chart)),
        ("HeadPrefix", from_bytes(&t.head_prefix)),
        ("Prefix", from_bytes(&t.prefix)),
        ("Notes", notes),
        ("Tabs", json!(t.tabs)),
    ])
}

fn call_table_at(s: &Sample) -> Value {
    let line = s.args[1].as_i64().unwrap_or(0);
    match table_at(&bytes(&s.args[0]), usize::try_from(line).unwrap_or(0)) {
        Some(t) => json!([table_value(&t, json!(t.notes)), true]),
        None => json!([{}, false]),
    }
}

#[test]
fn table_at_samples() {
    check_ready("mdoc.TableAt", &load("mdoc.TableAt"), call_table_at);
}

#[test]
fn table_text_samples() {
    check("mdoc.FormatCell", |s| json!([from_bytes(&format_cell(&bytes(&s.args[0])))]));
    check("mdoc.FormatTable", |s| json!([from_bytes(&format_table(&table(&s.args[0])))]));
    check("mdoc.TransposeTable", |s| json!([table_value(&transpose_table(&table(&s.args[0])), Value::Null)]));
    check("mdoc.WriteTable", |s| {
        let t = write_table(&table(&s.args[0])).expect("예산 안");
        json!([object(vec![("Markdown", from_bytes(&t.markdown)), ("Note", json!(t.note))]), null])
    });
}
