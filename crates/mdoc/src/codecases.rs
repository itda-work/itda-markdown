//! 코드 블록과 판서 색칠을 Go 판의 정답과 견준다: `porting/codes/cases.jsonl`(블록 하나하나와 작은 함수)과 `porting/samples` 의 표본.
//!
//! 비공개 함수까지 부르므로 크레이트 안에 둔다. 문서 변환(`transform`)을 거치지 않고 「파싱 → 펜스마다 지시어 걸기 → 코드 블록을 문서 차례로
//! 그리기」 만 돌린다 — Go 쪽 정답도 같은 차례로 만들었다(`porting/codegen/mdoc_rec.go.txt` `CodegenBlocks`).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::LazyLock;

use goldmark::ast::{NodeId, NodeKind, Walk, WalkStatus};
use port_samples::{Sample, Value, Wrong, bytes, diff, from_bytes, json, load, settle, text};
use regex::bytes::Regex;

use crate::codecols::parse_code_cols;
use crate::codehl::{code_hl_directive_value, is_fence, normalize_hl};
use crate::codemark::short_mark;
use crate::codesrc::{
    CODE_SRC_EXTS, IncludeError, IncludeKind, check_include_path, code_spans, code_src_error_code, code_src_paths,
    include_message,
};
use crate::codetitle::{guess_code_lang, parse_code_info};
use crate::doc::Doc;
use crate::gotext::trim_space;
use crate::mdoc::{Options, Warning, normalize};
use crate::meta::{Meta, split_frontmatter};
use crate::nesting::MAX_NESTING_DEPTH;
use crate::render::EditorCodeToken;
use crate::state::Pass;
use crate::wbformat::{wb_format, wb_guess};

/// 블록 하나를 그린 결과다.
struct Block {
    html: Vec<u8>,
    warns: Vec<Warning>,
    line: usize,
    /// 펜스가 아니면 `None`
    tokens: Option<Vec<EditorCodeToken>>,
    lang: String,
    title: String,
    text: Vec<u8>,
}

/// 본문의 코드 블록을 문서 차례로 그린다. 중첩 상한을 넘은 본문이면 `None`. 앞의 값은 지시어를 걸며 낸 경고다.
fn blocks(body: &[u8], opts: Options) -> Option<(Vec<Warning>, Vec<Block>)> {
    let body: Rc<[u8]> = body.into();
    let pass = Pass::parse(body.clone(), &Rc::new(Meta::default()), &Rc::new(opts), MAX_NESTING_DEPTH).ok()?;
    let st = pass.st.clone();
    st.borrow_mut().warns.clear();
    let mut doc = Doc { body, pass: Some(pass), ..Doc::default() };
    let mut nodes: Vec<NodeId> = Vec::new();
    {
        let p = doc.pass.as_mut()?;
        let mut walk = Walk::new(p.doc);
        while let Some((n, entering)) = walk.next(&p.cx.tree, WalkStatus::Continue) {
            if entering && [NodeKind::FENCED_CODE_BLOCK, NodeKind::CODE_BLOCK].contains(&p.cx.tree.kind(n)) {
                nodes.push(n);
            }
        }
        for &n in &nodes {
            if is_fence(&p.cx.tree, n) {
                st.borrow_mut().code_hl_directives(&mut p.cx.tree, n);
            }
        }
    }
    let directives = std::mem::take(&mut st.borrow_mut().warns);
    let mut out = Vec::new();
    for n in nodes {
        let mut html = Vec::new();
        st.borrow_mut().editor_tokens.clear();
        doc.pass.as_mut()?.render(n, &mut html).expect("렌더");
        let mut st = st.borrow_mut();
        let block = st.editor_tokens.pop();
        let warns = std::mem::take(&mut st.warns);
        drop(st);
        let info = doc.code(n);
        out.push(Block {
            html,
            warns,
            line: block.as_ref().map_or(0, |b| b.line),
            tokens: block.map(|b| b.tokens),
            lang: info.lang,
            title: info.title,
            text: doc.code_text(n),
        });
    }
    Some((directives, out))
}

/// 긴 글은 길이와 지문(FNV-1a 64)으로 줄여 적었다.
fn short(b: &[u8], limit: usize) -> Value {
    if b.len() <= limit {
        return from_bytes(b);
    }
    let h = b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
    json!({ "len": b.len(), "fnv": format!("{h:x}") })
}

fn warnings(ws: &[Warning]) -> Value {
    ws.iter().map(|w| json!([w.line, w.code, from_bytes(&w.message)])).collect()
}

const KINDS: [IncludeKind; 10] = [
    IncludeKind::Missing,
    IncludeKind::Outside,
    IncludeKind::Hidden,
    IncludeKind::Link,
    IncludeKind::Ext,
    IncludeKind::TooLarge,
    IncludeKind::NotUtf8,
    IncludeKind::NotAllowed,
    IncludeKind::Uncommitted,
    IncludeKind::Irregular,
];

fn kind_number(k: IncludeKind) -> usize {
    1 + KINDS.iter().position(|x| *x == k).expect("까닭")
}

/// 정답 한 줄의 파일 표를 옵션으로 바꾼다.
fn options(files: &Value, href: &Value, no_math: &Value) -> Options {
    let mut opts = Options { no_math: no_math == true, ..Options::default() };
    if let Some(list) = files.as_array() {
        type File = Result<Vec<u8>, Option<IncludeError>>;
        let file = |f: &Value| -> File {
            match f[2].as_i64().expect("까닭") {
                0 => Ok(bytes(&f[1])),
                k if k < 0 => Err(None),
                k => Err(Some(IncludeError::new(KINDS[k as usize - 1], text(&f[3]).expect("덧말")))),
            }
        };
        let files: HashMap<Vec<u8>, File> = list.iter().map(|f| (bytes(&f[0]), file(f))).collect();
        opts.read_include = Some(Rc::new(move |rel| match files.get(rel) {
            None => Err(IncludeError::from(IncludeKind::Missing).into()),
            Some(Ok(b)) => Ok(b.clone()),
            Some(Err(Some(e))) => Err(e.clone().into()),
            Some(Err(None)) => Err("권한".into()),
        }));
    }
    if href == true {
        opts.include_href = Some(Rc::new(|rel| [b"../_f/", rel].concat()));
    }
    opts
}

fn call(func: &str, a: &[Value]) -> Value {
    let s = bytes(&a[0]);
    let opt = |v: &Option<Vec<u8>>| v.as_ref().map_or(Value::Null, |v| from_bytes(v));
    match func {
        "blocks" => {
            let Some((directives, blocks)) = blocks(&s, options(&a[1], &a[2], &a[3])) else { return json!([]) };
            let block = |b: &Block| {
                let tokens = b.tokens.iter().flatten().fold(String::new(), |mut s, t| {
                    let _ = write!(s, "{}:{} ", t.kind, t.length);
                    s
                });
                json!([
                    short(&b.html, 1500),
                    warnings(&b.warns),
                    short(tokens.as_bytes(), 300),
                    b.lang,
                    b.title,
                    short(&b.text, 60)
                ])
            };
            json!([warnings(&directives), blocks.iter().map(block).collect::<Value>()])
        }
        "paths" => json!([code_src_paths(&s).iter().map(|p| from_bytes(p)).collect::<Value>()]),
        "info" => {
            let c = parse_code_info(&s);
            json!([
                from_bytes(&c.lang),
                c.title,
                opt(&c.hl),
                opt(&c.src),
                c.title_from_src,
                c.no_number,
                c.fit,
                opt(&c.dim),
                c.marks.iter().map(|m| from_bytes(m)).collect::<Value>(),
                c.guess_lang(),
            ])
        }
        "cols" => {
            let (n, warn) = parse_code_cols(&s);
            json!([n, warn.iter().map(|w| from_bytes(w)).collect::<Value>()])
        }
        "hl" => {
            let (out, bad) = normalize_hl(&s, a[1].as_u64().expect("줄 수") as usize, a[2] == true);
            json!([out, bad.iter().map(|w| from_bytes(w)).collect::<Value>()])
        }
        "path" => match check_include_path(&s) {
            Ok(p) => json!([from_bytes(&p), 0, "", ""]),
            Err(e) => json!(["", kind_number(e.kind), e.detail, from_bytes(&include_message(&s, &e))]),
        },
        "message" => {
            let e = IncludeError::new(KINDS[a[1].as_u64().expect("까닭") as usize - 1], text(&a[2]).expect("덧말"));
            json!([from_bytes(&include_message(&s, &e))])
        }
        "spans" => json!([from_bytes(&code_spans(&s))]),
        "shortmark" => json!([short_mark(&s)]),
        "directive" => json!([code_hl_directive_value(trim_space(&s)).map_or(Value::Null, from_bytes)]),
        "guesslang" => json!([guess_code_lang(std::str::from_utf8(&s).expect("파일명"))]),
        "guess" => json!([wb_guess(&s).unwrap_or_default()]),
        "wb" => match wb_format(std::str::from_utf8(&s).expect("kind"), &bytes(&a[1]), &bytes(&a[2])) {
            Err(e) => json!([e.to_string()]),
            Ok(r) => {
                let spans = r.spans.iter().fold(String::new(), |mut s, x| {
                    let _ = write!(s, "{}:{} ", x.k, x.n);
                    s
                });
                json!([r.lang, short(spans.as_bytes(), 600)])
            }
        },
        _ => panic!("모르는 fn {func}"),
    }
}

/// 정답 파일을 모두 돌려 fn 마다의 줄 수를 돌려준다. 다른 것이 있으면 모아 보이고 실패한다.
fn check_cases(path: &std::path::Path) -> HashMap<String, usize> {
    let file = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let at: std::sync::Arc<std::path::Path> = path.into();
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut bad = Vec::new();
    for (i, line) in file.lines().enumerate() {
        let v: Value = serde_line(line);
        let func = v["fn"].as_str().expect("fn");
        *count.entry(func.to_owned()).or_default() += 1;
        let args = v["args"].as_array().expect("args");
        let got = call(func, args);
        if v["out"][0] == "panic" {
            // Go 판이 panic 하는 글: 언어 자리에 유니코드 공백뿐인 판서 md 의 펜스(wbformat.rs `wb_markdown`). 여기서는 언어가 없다.
            // 까닭이 다른 panic 은 넘기지 않는다
            let known = v["out"][1] == "runtime error: index out of range [0] with length 0";
            assert!(known && func == "wb" && args[0] == "md", "{}번째 줄: {line}", i + 1);
            *count.entry("panic".to_owned()).or_default() += 1;
            continue;
        }
        if let Some(d) = diff(&v["out"], &got) {
            let text = format!("{}번째 줄 {}\n  {d}", i + 1, line.chars().take(300).collect::<String>());
            bad.push(Wrong { at: (at.clone(), i), got: Some(got), text });
        }
    }
    settle("코드 블록", file.lines().count(), bad);
    count
}

fn serde_line(line: &str) -> Value {
    line.parse().unwrap_or_else(|e| panic!("{e}: {line}"))
}

#[test]
fn go_cases() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../porting/codes/cases.jsonl");
    let count = check_cases(&path);
    for (func, least) in [
        ("blocks", 150),
        ("paths", 150),
        ("info", 300),
        ("cols", 300),
        ("hl", 100),
        ("path", 250),
        ("message", 70),
        ("spans", 10),
        ("shortmark", 7),
        ("directive", 14),
        ("guesslang", 30),
        ("guess", 120),
        ("wb", 300),
    ] {
        assert!(count.get(func).is_some_and(|n| *n >= least), "{func}: {:?}", count.get(func));
    }
}

/// 지시어 문단이 아주 많아도 끝난다. Go 의 `TestCodeHLDirectivesLinear` 는 누적 할당을 재지만 여기서는 결과만 본다.
#[test]
fn many_directives() {
    let body = format!("{}```go\na\n```\n", "[.code-highlight: 1]\n\n".repeat(8000));
    let (warns, blocks) = blocks(body.as_bytes(), Options::default()).expect("파싱");
    assert_eq!(blocks.len(), 1);
    assert!(blocks[0].html.starts_with(br#"<pre data-hl="1"><code"#));
    let warns: Vec<_> = warns.iter().map(|w| (w.line, String::from_utf8_lossy(&w.message))).collect();
    assert!(matches!(&warns[..], [(1, m)] if m.contains("지시어가 8000개")), "{warns:?}");
}

/// `just code-fuzz` 가 저장소 밖 폴더에 만든 정답과 견준다.
#[test]
#[ignore = "just code-fuzz 가 MDOC_CODE_FUZZ_DIR 을 주고 부른다"]
fn go_fuzz() {
    let dir = std::env::var("MDOC_CODE_FUZZ_DIR").expect("MDOC_CODE_FUZZ_DIR");
    println!("{:?}", check_cases(&std::path::Path::new(&dir).join("cases.jsonl")));
}

// ---- porting/samples 의 표본

#[test]
fn sample_functions() {
    port_samples::check("mdoc.CodeSrcExts", |_| json!([CODE_SRC_EXTS]));
    port_samples::check("mdoc.CodeSrcErrorCode", |s| json!([code_src_error_code(&text(&s.args[0]).expect("코드"))]));
    port_samples::check("mdoc.CodeSrcPaths", |s| {
        let paths = code_src_paths(&bytes(&s.args[0]));
        json!([if paths.is_empty() { Value::Null } else { paths.iter().map(|p| from_bytes(p)).collect() }])
    });
    port_samples::check("mdoc.CheckIncludePath", |s| match check_include_path(&bytes(&s.args[0])) {
        Ok(p) => json!([from_bytes(&p), null]),
        Err(e) => {
            let mut value = json!({ "Kind": kind_number(e.kind) });
            if !e.detail.is_empty() {
                value["Detail"] = json!(e.detail);
            }
            json!(["", { "$error": e.to_string(), "type": "mdoc.IncludeError", "value": value }])
        }
    });
    port_samples::check("mdoc.WbFormat", |s| {
        match wb_format(&text(&s.args[0]).expect("kind"), &bytes(&s.args[1]), &bytes(&s.args[2])) {
            Err(e) => json!([{}, { "$error": e.to_string() }]),
            Ok(r) => {
                let span = |s: &crate::wbformat::WbSpan| {
                    if s.k.is_empty() { json!({ "N": s.n }) } else { json!({ "N": s.n, "K": s.k }) }
                };
                let mut out = json!({ "Spans": r.spans.iter().map(span).collect::<Value>() });
                if !r.lang.is_empty() {
                    out["Lang"] = json!(r.lang);
                }
                json!([out, null])
            }
        }
    });
}

/// HTML 에서 코드 블록과 불러오기 오류 칸을 차례로 뽑고 `data-line` 을 뗀다(줄은 변환이 단다).
fn code_html(html: &[u8]) -> Vec<String> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<pre[^>]*><code[^>]*>.*?</code></pre>\n|<div class="code-src-error".*?</div>\n"#).unwrap()
    });
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^(<pre|<div class="code-src-error") data-line="\d+""#).unwrap());
    BLOCK.find_iter(html).map(|m| String::from_utf8_lossy(&LINE.replace(m.as_bytes(), &b"$1"[..])).into_owned()).collect()
}

/// 표본 문서의 본문(머리말 자리는 빈 줄)이다.
fn sample_body(src: &[u8]) -> Vec<u8> {
    let src = normalize(src);
    let Some((_, end)) = split_frontmatter(&src) else { return src };
    let blank = src[..end].iter().copied().filter(|b| *b == b'\n').collect::<Vec<_>>();
    [&blank, &src[end..]].concat()
}

/// 표본의 `ReadInclude` 가 돌려준 오류다.
pub(crate) fn include_error(e: &Value) -> Box<dyn std::error::Error> {
    if e["type"] != "mdoc.IncludeError" {
        return e["$error"].to_string().into();
    }
    let kind = KINDS[e["value"]["Kind"].as_u64().expect("Kind") as usize - 1];
    IncludeError::new(kind, e["value"]["Detail"].as_str().unwrap_or_default()).into()
}

fn sample_options(s: &Sample) -> Options {
    let o = &s.args[1];
    let mut opts = Options { no_math: o["NoMath"] == true, ..Options::default() };
    let answers = |name: &str| -> HashMap<Vec<u8>, Value> {
        s.calls[name].as_array().into_iter().flatten().map(|c| (bytes(&c["in"][0]), c["out"].clone())).collect()
    };
    if !o["ReadInclude"].is_null() {
        let files = answers("ReadInclude");
        opts.read_include = Some(Rc::new(move |rel| {
            // 표본에 없는 파일은 변환이 뺀 블록(노트 등)의 것이다
            let Some(out) = files.get(rel) else { return Err(IncludeError::from(IncludeKind::Missing).into()) };
            match &out[1] {
                Value::Null => Ok(bytes(&out[0])),
                e => Err(include_error(e)),
            }
        }));
    }
    if !o["IncludeHref"].is_null() {
        let hrefs = answers("IncludeHref");
        opts.include_href = Some(Rc::new(move |rel| bytes(&hrefs[rel][0])));
    }
    opts
}

/// 코드 블록 층이 내는 경고인지다. 여러 층이 함께 쓰는 코드는 문구로 가른다. 발표자 노트 안의 것은 그 층이 문구를 바꾼다(speaker.rs).
fn is_code_warning(code: &str, msg: &str) -> bool {
    !msg.starts_with("발표자 노트 안") && (code.starts_with("code-") || code == "bad-attribute" && msg.starts_with("코드 "))
}

/// 표본의 본문에 없는 블록 `left` 가 이 층에만 있는 까닭이다. 알려진 까닭이 아니면 `None`.
fn why_only_here(s: &Sample, html: &[u8], left: &[String]) -> Option<&'static str> {
    let notes: Vec<u8> = s.out[0]["Speaker"].as_array().into_iter().flatten().flat_map(|n| bytes(&n["HTML"])).collect();
    let withheld = br#"class="raw-withheld""#;
    let in_notes = code_html(&notes);
    if [html, &notes].iter().any(|h| crate::gotext::contains(h, withheld)) {
        Some("원문 보류")
    } else if left.iter().all(|b| in_notes.contains(b)) {
        Some("발표자 노트의 글")
    } else if s.args[1]["Speaker"] != true && crate::gotext::contains(&bytes(&s.args[0]), "speaker") {
        Some("그리지 않은 발표자 노트")
    } else {
        None
    }
}

/// `mdoc.Render` 표본의 본문 코드 블록 HTML·색 토큰·경고가 이 층이 낸 것과 같다. 표본에 있는 것은 모두 이 층의 결과에 있어야 하고, 이
/// 층에만 있는 것은 변환이 문서에서 뺀 블록이다(노트) — 그런 문서의 수를 까닭별로 못 박는다. 발표자 노트의 글(`Speaker`)은 보지 않는다.
#[test]
fn render_samples() {
    let (mut docs, mut seen, mut formulas) = (0, 0, 0);
    let mut fewer: BTreeMap<&str, usize> = BTreeMap::new();
    let mut bad = Vec::new();
    for s in load("mdoc.Render") {
        let out = &s.out[0];
        let html = bytes(&out["HTML"]);
        if html.starts_with(br#"<pre class="raw-source""#) {
            continue; // 중첩 상한을 넘은 문서 — 코드 블록이 없다
        }
        let want = code_html(&html);
        let body = sample_body(&bytes(&s.args[0]));
        let Some((mut warns, blocks)) = blocks(&body, sample_options(&s)) else { continue };
        if want.is_empty() && blocks.is_empty() {
            continue;
        }
        docs += 1;
        seen += want.len();
        let mut got: Vec<String> = blocks.iter().flat_map(|b| code_html(&b.html)).collect();
        let mut fail = |what: String| bad.push(format!("{} {:?}: {what}", s.id, s.from.first()));
        for w in &want {
            match got.iter().position(|g| g == w) {
                Some(i) => drop(got.remove(i)),
                // $$ 블록 수식은 코드 블록이 아니다. 구분자까지 글로 남으므로 글만 남는 ```math 블록과 갈린다
                None if w.starts_with(r#"<pre><code class="language-math">$$"#) => formulas += 1,
                None => fail(format!("없는 블록\n  표본 {w:?}\n  남은 결과 {got:?}")),
            }
        }
        if !got.is_empty() {
            match why_only_here(&s, &html, &got) {
                Some(why) => *fewer.entry(why).or_default() += 1,
                None => fail(format!("표본에 없는 블록 {got:?}")),
            }
        }
        let dropped = !got.is_empty();
        let tokens: HashMap<u64, &Value> = out["EditorTokens"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["Kind"] == "fence")
            .map(|b| (b["Line"].as_u64().expect("Line"), &b["Tokens"]))
            .collect();
        for b in &blocks {
            let Some((want, got)) = tokens.get(&(b.line as u64)).zip(b.tokens.as_ref()) else { continue };
            let got = got.iter().map(|t| json!({ "Kind": t.kind, "Length": t.length })).collect::<Value>();
            let want = if want.is_null() { json!([]) } else { (*want).clone() };
            if let Some(d) = diff(&want, &got) {
                fail(format!("{}번째 줄 블록의 토큰: {d}", b.line));
            }
        }
        warns.extend(blocks.into_iter().flat_map(|b| b.warns));
        // 겹친 경고까지 센다. 변환이 뺀 블록이 있는 문서만 이 층의 경고가 더 많을 수 있다
        let mut more: BTreeMap<(u64, String), isize> = BTreeMap::new();
        for w in &warns {
            let msg = String::from_utf8_lossy(&w.message);
            if is_code_warning(w.code, &msg) {
                *more.entry((w.line as u64, format!("{} {msg}", w.code))).or_default() += 1;
            }
        }
        for w in out["Warnings"].as_array().into_iter().flatten() {
            let (code, msg) =
                (w["Code"].as_str().unwrap_or_default(), String::from_utf8_lossy(&bytes(&w["Message"])).into_owned());
            if is_code_warning(code, &msg) {
                *more.entry((w["Line"].as_u64().unwrap_or(0), format!("{code} {msg}"))).or_default() -= 1;
            }
        }
        more.retain(|_, n| *n < 0 || *n > 0 && !dropped);
        if !more.is_empty() {
            fail(format!("경고의 수가 다름(결과 − 표본) {more:?}"));
        }
    }
    println!("문서 {docs}개, 표본의 블록 {seen}개, $$ 수식 {formulas}개, 이 층에만 블록이 있는 문서 {fewer:?}");
    assert!(bad.is_empty(), "{}개가 다름\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
    assert_eq!(formulas, 8);
    let want = [("그리지 않은 발표자 노트", 18), ("발표자 노트의 글", 14), ("원문 보류", 31)];
    assert_eq!(fewer.into_iter().collect::<Vec<_>>(), want);
    assert!(docs > 1000 && seen > 900, "문서 {docs} 블록 {seen}");
}
