//! `porting/samples` 의 `page.*` 표본과 견준다. mdoc 이 아직 옮기지 않은 길(차트·KPI·코드 블록)에 닿은 표본은 「아직」 으로 까닭별로 세고, 그
//! 표본도 본문에서 나오지 않는 칸은 견준다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, atomic};

use mdoc::{EditorCodeBlock, FolderMeta, IncludeHref, Options, ReadInclude, TocItem, Warning};
use port_samples::{Sample, Value, bytes, check, diff, from_bytes, json, load, text};
use regex::bytes::Regex;

use crate::*;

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
fn filled<T>(v: &[T], f: impl Fn(&T) -> Value) -> Value {
    if v.is_empty() { Value::Null } else { v.iter().map(f).collect() }
}

/// 지어낸 폴더의 자리. 시험이 끝나면 지운다.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static N: atomic::AtomicUsize = atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("itda-page-{}-{n}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        // macOS 의 임시 폴더는 링크(/var → /private/var)를 거친다
        Self(p.canonicalize().unwrap())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// 파일을 만든다(중간 폴더 포함). "이름/" 은 빈 폴더다.
    pub fn put(&self, p: &str, b: impl AsRef<[u8]>) -> PathBuf {
        let abs = self.0.join(p);
        if p.ends_with('/') {
            std::fs::create_dir_all(&abs).unwrap();
        } else {
            std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
            std::fs::write(&abs, b).unwrap();
        }
        abs
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 지어낸 내장 테마 묶음. "이름/" 은 빈 폴더다.
pub(crate) fn files<'a, B: Into<Vec<u8>>>(all: impl IntoIterator<Item = (&'a str, B)>) -> Arc<Files> {
    let mut f = Files::default();
    for (p, b) in all {
        match p.strip_suffix('/') {
            Some(dir) => f.insert(dir, Entry::Dir),
            None => f.insert(p, Entry::File(b.into().into())),
        }
    }
    Arc::new(f)
}

/// 표본의 테마 재료(`{"builtin":…,"user":…}`)를 불러온다.
fn load_spec(spec: &Value) -> Result<Themes, Vec<u8>> {
    let all = |v: &Value| v.as_object().unwrap().iter().map(|(p, b)| (p.clone(), bytes(b))).collect::<Vec<_>>();
    let builtin = match &spec["builtin"] {
        Value::Object(_) => files(all(&spec["builtin"]).iter().map(|(p, b)| (p.as_str(), b.clone()))),
        _ => builtin(),
    };
    if spec.get("user").is_none() {
        return load_themes(&builtin);
    }
    let dir = TempDir::new();
    let mut themes = dir.path().join("missing");
    if spec["user"].is_object() {
        themes = dir.path().to_owned();
        for (p, b) in all(&spec["user"]) {
            dir.put(&p, b);
        }
    }
    load_theme_set(&builtin, &themes)
}

/// 사용자 테마의 주소에 붙는 판(불러온 차례)을 자리표로 바꾼다.
fn mask_rev(s: &[u8], rev: i64) -> Value {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?-u)(/_theme/[^\s"'()<>?]+\?v=)([0-9]+)"#).unwrap());
    let rev = rev.to_string();
    from_bytes(&RE.replace_all(s, |m: &regex::bytes::Captures| {
        let v = if m[2] == *rev.as_bytes() { b"REV" } else { &m[2] };
        [&m[1], v].concat()
    }))
}

fn theme_info(i: &ThemeInfo) -> Value {
    object(vec![
        ("Name", from_bytes(&i.name)),
        ("Title", from_bytes(&i.title)),
        ("Description", json!(i.description)),
        ("HasTemplate", json!(i.has_template)),
        ("User", json!(i.user)),
        ("Extends", json!(i.extends)),
        ("Group", json!(i.group)),
        ("Error", from_bytes(&i.error)),
    ])
}

fn theme(t: &Theme, rev: i64) -> Value {
    let pairs = |v: &[(String, String)]| filled(v, |(k, v)| json!([k, v]));
    // 자리 셋이 모두 비면 0 값이다
    let slots = |s: &[String; 3]| if s.iter().all(String::is_empty) { Value::Null } else { json!(s) };
    let mut v = object(vec![
        ("Name", json!(t.name)),
        ("Title", json!(t.title)),
        ("Description", json!(t.description)),
        ("Aliases", json!(t.aliases)),
        ("Group", json!(t.group)),
        ("Extends", json!(t.extends)),
        ("User", json!(t.user)),
        ("Tokens", pairs(&t.tokens)),
        ("Derived", pairs(&t.derived)),
        ("Header", slots(&t.header)),
        ("Footer", slots(&t.footer)),
        ("NoCover", json!(t.no_cover)),
        ("Meta", filled(&t.meta, |m| json!(m))),
        ("LogoURL", mask_rev(t.logo_url.as_bytes(), rev)),
        ("H1Break", json!(t.h1_break)),
        ("H1Always", json!(t.h1_always)),
        ("TOCBreak", json!(t.toc_break)),
        ("ListStyle", json!(t.list_style)),
        ("CSS", mask_rev(&t.css, rev)),
        ("Fonts", mask_rev(&t.fonts, rev)),
        ("Template", from_bytes(&t.template)),
        ("Hash", json!(t.hash)),
    ]);
    // 늘 만든 맵이라 비어도 nil 이 아니다
    v["Labels"] = json!(t.labels);
    v["Defaults"] = json!(t.defaults);
    v
}

fn call_load(s: &Sample) -> Value {
    let ts = match load_spec(&s.args[0]) {
        Ok(ts) => ts,
        Err(e) => return json!([null, { "$error": from_bytes(&e) }]),
    };
    let list = ts.list();
    let user = list.iter().any(|i| i.user);
    let dump = |i: &ThemeInfo| {
        let t = ts.get(text(&from_bytes(&i.name))?.as_str())?;
        // 사용자 테마가 있으면 그 테마만, 아니면 모두 싣는다
        (i.error.is_empty() && user == t.user).then(|| {
            let sheet = |unscoped| mask_rev(&t.style_sheet(CssMode { unscoped, ..CssMode::default() }), ts.rev);
            object(vec![
                ("Theme", theme(t, ts.rev)),
                ("GroupWarning", json!(t.group_warning())),
                ("Scoped", sheet(false)),
                ("Unscoped", sheet(true)),
            ])
        })
    };
    let themes: Vec<Value> = list.iter().filter_map(dump).collect();
    let themes = filled(&themes, Value::clone);
    let list: Value = list.iter().map(theme_info).collect();
    json!([object(vec![("List", list), ("ContainerNames", json!(ts.container_names())), ("Themes", themes)]), null])
}

#[test]
fn themes() {
    check("page.LoadThemes", call_load);
    check("page.LoadThemeSet", call_load);
}

#[test]
fn small() {
    check("page.FolderMetaStop", |s| json!([folder_meta_stop(&bytes(&s.args[0]))]));
    check("page.ValidThemeName", |s| json!([valid_theme_name(&bytes(&s.args[0]))]));
    check("page.ThemeGroups", |_| json!([THEME_GROUPS.map(|g| json!({"Name": g.name, "Title": g.title}))]));
}

fn options(s: &Sample, v: &Value) -> (Options, Option<Vec<FolderMeta>>) {
    let flag = |k: &str| v[k].as_bool().unwrap_or(false);
    let names = |a: &Vec<Value>| a.iter().map(|n| text(n).expect("이름")).collect();
    let answer = |name: &str| {
        let calls = s.calls[name].as_array().cloned().unwrap_or_default();
        move |arg: &str| {
            let call = calls.iter().find(|c| c["in"][0] == arg);
            call.unwrap_or_else(|| panic!("표본에 없는 콜백 인자: {arg}"))["out"].clone()
        }
    };
    let read = answer("ReadInclude");
    let href = answer("IncludeHref");
    let read: ReadInclude = Rc::new(move |p| {
        let out = read(p);
        if out[1].is_null() { Ok(bytes(&out[0])) } else { Err(out[1]["$error"].to_string().into()) }
    });
    let href: IncludeHref = Rc::new(move |p| text(&href(p)[0]).expect("주소"));
    let folder = |f: &Value| FolderMeta {
        rel: text(&f["Rel"]).expect("Rel"),
        yaml: bytes(&f["YAML"]),
        err: text(&f["Err"]).expect("Err"),
    };
    let opts = Options {
        allow_remote_images: flag("AllowRemoteImages"),
        local_image_prefix: text(&v["LocalImagePrefix"]).expect("LocalImagePrefix"),
        drop_notes: flag("DropNotes"),
        speaker: flag("Speaker"),
        folder_meta: Vec::new(),
        no_math: flag("NoMath"),
        require_figure_desc: flag("RequireFigureDesc"),
        container_names: v["ContainerNames"].as_array().map(names),
        read_include: v["ReadInclude"].is_object().then_some(read),
        include_href: v["IncludeHref"].is_object().then_some(href),
    };
    (opts, v["FolderMeta"].as_array().map(|a| a.iter().map(folder).collect()))
}

/// 원문이 닿는, mdoc 이 아직 옮기지 않은 길. 넉넉하게 본다(닿지 않는데 닿는다고 셀 수 있다) — 그런 표본은 「이미 같은 것」 으로 센다.
pub(crate) fn todo(src: &[u8]) -> Vec<&'static str> {
    let src = String::from_utf8_lossy(src);
    let mut out = Vec::new();
    let mut open: Option<String> = None;
    for line in src.lines() {
        let l = line.trim_start_matches([' ', '\t', '>']);
        let l = l.trim_start_matches("- ");
        let ticks = l.len() - l.trim_start_matches(['`', '~']).len();
        if ticks >= 3 {
            match &open {
                Some(f) if l.trim_end().len() == ticks && ticks >= f.len() => open = None,
                Some(_) => {}
                None => {
                    open = Some(l[..ticks].to_owned());
                    let lang = l[ticks..].trim();
                    if !matches!(lang, "" | "mermaid" | "math" | "text" | "txt") {
                        out.push("코드 블록 낱말·색칠");
                    }
                }
            }
        }
        if l.starts_with(":::") {
            let name = l.trim_start_matches([':', ' ']);
            out.extend(name.starts_with("chart").then_some("차트"));
            out.extend(name.starts_with("kpi").then_some("KPI"));
        }
        out.extend(l.to_lowercase().contains("[.code-highlight:").then_some("코드 줄 강조 지시어"));
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn toc(t: &TocItem) -> Value {
    object(vec![
        ("Level", json!(t.level)),
        ("ID", json!(t.id)),
        ("Number", json!(t.number)),
        ("Text", from_bytes(&t.text)),
        ("Children", filled(&t.children, toc)),
    ])
}

fn warning(w: &Warning) -> Value {
    let fix = |f: &mdoc::Fix| object(vec![("Line", json!(f.line)), ("Old", from_bytes(&f.old)), ("New", from_bytes(&f.new))]);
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
        ("Content", filled(&b.content, |l| object(vec![("Line", json!(l.line)), ("Col", json!(l.col))]))),
        ("Tokens", filled(&b.tokens, |t| object(vec![("Kind", json!(t.kind)), ("Length", json!(t.length))]))),
    ])
}

fn slots(s: &Slots) -> Value {
    let part = |p: &Part| object(vec![("Text", json!(p.text)), ("Field", json!(p.field))]);
    if s.iter().all(Vec::is_empty) { Value::Null } else { s.iter().map(|s| filled(s, part)).collect() }
}

fn view(v: &View) -> Value {
    let s = &v.slides;
    object(vec![
        ("FileName", from_bytes(&v.file_name)),
        ("Title", from_bytes(&v.title)),
        ("Theme", json!(v.theme)),
        ("DocTheme", json!(v.doc_theme)),
        ("DocThemeFrom", json!(v.doc_theme_from)),
        ("Paper", json!(v.paper)),
        ("Lang", json!(v.lang)),
        ("HTML", mask_rev(&v.html, v.theme_rev)),
        ("EditorTokens", filled(&v.editor_code_blocks, editor_block)),
        ("Header", slots(&v.header)),
        ("Footer", slots(&v.footer)),
        ("Speaker", filled(&v.speaker, |n| object(vec![("Line", json!(n.line)), ("HTML", from_bytes(&n.html))]))),
        ("SpeakerLines", filled(&v.speaker_lines, |l| json!(l))),
        ("H1Break", json!(v.h1_break)),
        ("H1Always", json!(v.h1_always)),
        ("ListStyle", json!(v.list_style)),
        ("TOC", filled(&v.toc, toc)),
        ("Warnings", v.warnings.as_ref().map_or(Value::Null, |w| w.iter().map(warning).collect())),
        ("RemoteImages", json!(v.remote_images)),
        ("RemoteAllowed", json!(v.remote_allowed)),
        ("ThemeHash", json!(v.theme_hash)),
        (
            "Slides",
            object(vec![
                ("Present", json!(s.present)),
                ("Ratio", json!(s.ratio)),
                ("Level", json!(s.level)),
                ("Transition", json!(s.transition)),
                ("Incremental", json!(s.incremental)),
                ("FontScale", json!(s.font_scale)),
                ("TextSize", json!(s.text_size)),
            ]),
        ),
        ("FolderMeta", filled(&v.folder_meta, |f| json!(f))),
        ("Code", object(vec![("LineNumbers", json!(v.code.line_numbers))])),
        ("Logo", mask_rev(v.logo.as_bytes(), v.theme_rev)),
        ("Error", json!(v.error)),
    ])
    .as_object()
    .cloned()
    .map(|mut o| {
        if let Some(info) = &v.info {
            o.insert("Info".to_owned(), json!(info)); // 비어도 nil 이 아니다
        }
        Value::Object(o)
    })
    .unwrap()
}

fn check_result(r: &CheckResult) -> Value {
    let warning = |w: &CheckWarning| {
        object(vec![
            ("Code", json!(w.code)),
            ("Line", json!(w.line)),
            ("Message", from_bytes(&w.message)),
            ("Severity", json!(w.severity)),
        ])
    };
    let m = &r.meta;
    object(vec![
        ("SourceHash", json!(r.source_hash)),
        ("SyntaxHash", json!(r.syntax_hash)),
        ("FolderMeta", filled(&r.folder_meta, |f| json!(f))),
        ("Warnings", r.warnings.iter().map(warning).collect()),
        (
            "Meta",
            object(vec![
                ("Title", from_bytes(&m.title)),
                ("Theme", json!(m.theme)),
                ("DocTheme", json!(m.doc_theme)),
                ("Slides", json!(m.slides)),
                ("Headings", json!(m.headings)),
            ]),
        ),
        ("LayoutChecked", json!(r.layout_checked)),
    ])
}

/// 재료마다 한 번만 불러온다.
#[derive(Default)]
struct Loaded(BTreeMap<String, Arc<Themes>>);

impl Loaded {
    fn get(&mut self, spec: &Value) -> Option<Arc<Themes>> {
        let load = || Arc::new(load_spec(spec).expect("표본의 테마"));
        (!spec.is_null()).then(|| self.0.entry(spec.to_string()).or_insert_with(load).clone())
    }
}

/// 「아직」 인 표본은 본문에서 나오는 칸(`body`)을 뺀 나머지를 견준다.
fn check_ready(func: &str, body: &[&str], mut call: impl FnMut(&Sample) -> Value) {
    let all = load(func);
    let mut bad = Vec::new();
    // 까닭 → (수, 그 가운데 본문까지 이미 같은 것)
    let mut later: BTreeMap<Vec<&str>, (usize, usize)> = BTreeMap::new();
    for s in &all {
        let mut got = call(s);
        let mut want = s.out.clone();
        let why = todo(&bytes(&s.args[0]));
        if !why.is_empty() {
            let n = later.entry(why).or_default();
            n.0 += 1;
            n.1 += usize::from(diff(&want, &got).is_none());
            for v in [&mut want, &mut got] {
                for k in body {
                    _ = v[0].as_object_mut().and_then(|o| o.remove(*k));
                }
            }
        }
        if let Some(d) = diff(&want, &got) {
            bad.push(format!("{} {:?}\n  {d}", s.id, s.from.first()));
        }
    }
    let n: usize = later.values().map(|n| n.0).sum();
    println!("{func}: {}개 가운데 모두 견준 것 {}개. 아직(수, 그 가운데 이미 같은 것): {later:?}", all.len(), all.len() - n);
    assert!(bad.is_empty(), "{func}: {}개 가운데 {}개가 다름\n{}", all.len(), bad.len(), bad[..bad.len().min(12)].join("\n"));
}

/// 깊이 겹친 블록은 최적화하지 않은 빌드에서 시험 스레드의 기본 스택을 넘는다.
pub(crate) fn big_stack(f: impl FnOnce() + Send) {
    std::thread::scope(|s| {
        std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, f).unwrap().join().unwrap();
    });
}

#[test]
fn render_view_opts_samples() {
    big_stack(|| {
        let mut themes = Loaded::default();
        check_ready("page.RenderViewOpts", &["HTML", "EditorTokens", "Warnings", "RemoteImages", "Speaker"], |s| {
            let ts = themes.get(&s.args[2]).expect("테마");
            let (opts, folder) = options(s, &s.args[4]);
            let path = text(&s.args[1]).unwrap();
            let over = text(&s.args[3]).unwrap();
            json!([view(&render_view_opts(&bytes(&s.args[0]), Path::new(&path), &ts, &over, opts, folder))])
        });
    });
}

#[test]
fn check_opts_samples() {
    big_stack(|| {
        let mut themes = Loaded::default();
        check_ready("page.CheckOpts", &["Warnings"], |s| {
            let ts = themes.get(&s.args[2]);
            let (opts, folder) = options(s, &s.args[3]);
            let path = text(&s.args[1]).unwrap();
            match check_opts(&bytes(&s.args[0]), Path::new(&path), ts.as_deref(), opts, folder) {
                Ok(r) => json!([check_result(&r), null]),
                Err(e) => json!([{}, { "$error": from_bytes(&e) }]),
            }
        });
    });
}
