//! 머리말의 표본 — `porting/samples`(시험·문서에서 거둔 것)와 `porting/edges`(경계를 겨눈 것)를 Go 판의 답과 견준다.

use mdoc::inherit::FolderMeta;
use mdoc::liststyle::normalize_list_style;
use mdoc::meta::{CodeMeta, Meta, MetaField, SlidesMeta};
use mdoc::metavalues::{meta_values, normalize_alias_key, resolve_frontmatter, tidy_folder_meta_node};
use mdoc::schema::FRONTMATTER_SCHEMA;
use mdoc::severity::severity_of;
use mdoc::shared::Warning;
use port_samples::{Sample, Value, bytes, check, diff, float, json, text};

/// 0 값인 칸을 뺀다(표본의 꼴). 빈 목록은 Go 에서 nil 이 아닌 것이라 남긴다.
fn object(fields: Vec<(&str, Value)>) -> Value {
    let zero = |v: &Value| v.is_null() || *v == json!("") || *v == json!(false) || v.as_f64() == Some(0.0);
    Value::Object(fields.into_iter().filter(|(_, v)| !zero(v)).map(|(k, v)| (k.to_owned(), v)).collect())
}

/// Go 의 nil 목록.
fn list(l: Vec<Value>) -> Value {
    if l.is_empty() { Value::Null } else { Value::Array(l) }
}

fn str_arg(v: &Value) -> String {
    text(v).expect("UTF-8")
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(str_arg).collect()
}

fn meta_out(m: &Meta) -> Value {
    let slides = m.slides.as_ref().map(|s| {
        object(vec![
            ("Ratio", json!(s.ratio)),
            ("Level", json!(s.level)),
            ("Transition", json!(s.transition)),
            ("Incremental", json!(s.incremental)),
            ("FontScale", json!(s.font_scale)),
            ("TextSize", json!(s.text_size)),
        ])
    });
    // 포인터라 false 도 남는다
    let code = m.code.as_ref().map(|c| c.line_numbers.map_or(json!({}), |b| json!({ "LineNumbers": b })));
    let extra = m.extra.iter().map(|f| object(vec![("Key", json!(f.key)), ("Value", json!(f.value)), ("List", json!(f.list))]));
    object(vec![
        ("Present", json!(m.present)),
        ("Title", json!(m.title)),
        ("Subtitle", json!(m.subtitle)),
        ("Author", list(m.author.iter().map(|a| json!(a)).collect())),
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
        ("Slides", json!(slides)),
        ("Code", json!(code)),
        ("Extra", list(extra.collect())),
    ])
}

fn meta_in(v: &Value) -> Meta {
    let s = |v: &Value| str_arg(v);
    let b = |v: &Value| v.as_bool().unwrap_or(false);
    let i = |v: &Value| v.as_i64().unwrap_or(0);
    let f = |v: &Value| if v.is_null() { 0.0 } else { float(v) };
    let some = |v: &Value| (!v.is_null()).then(|| v.clone());
    let field = |v: &Value| MetaField { key: s(&v["Key"]), value: s(&v["Value"]), list: some(&v["List"]).map(|l| strings(&l)) };
    Meta {
        present: b(&v["Present"]),
        title: s(&v["Title"]),
        subtitle: s(&v["Subtitle"]),
        author: strings(&v["Author"]),
        date: s(&v["Date"]),
        lang: s(&v["Lang"]),
        toc: b(&v["TOC"]),
        toc_depth: i(&v["TOCDepth"]),
        number_sections: b(&v["NumberSections"]),
        paper_size: s(&v["PaperSize"]),
        theme: s(&v["Theme"]),
        cover: b(&v["Cover"]),
        doc_no: s(&v["DocNo"]),
        version: s(&v["Version"]),
        classification: s(&v["Classification"]),
        organization: s(&v["Organization"]),
        list_style: s(&v["ListStyle"]),
        image_margin: s(&v["ImageMargin"]),
        image_padding: s(&v["ImagePadding"]),
        slides: some(&v["Slides"]).map(|v| SlidesMeta {
            ratio: s(&v["Ratio"]),
            level: i(&v["Level"]),
            transition: s(&v["Transition"]),
            incremental: b(&v["Incremental"]),
            font_scale: f(&v["FontScale"]),
            text_size: f(&v["TextSize"]),
        }),
        code: some(&v["Code"]).map(|v| CodeMeta { line_numbers: v["LineNumbers"].as_bool() }),
        extra: v["Extra"].as_array().into_iter().flatten().map(field).collect(),
    }
}

fn warning(w: &Warning) -> Value {
    object(vec![
        ("Line", json!(w.line)),
        ("Code", json!(w.code)),
        ("Message", json!(w.message)),
        ("Severity", json!(w.severity)),
        ("Key", json!(w.key)),
    ])
}

fn resolve(s: &Sample) -> Value {
    let folder = |v: &Value| FolderMeta { rel: str_arg(&v["Rel"]), yaml: bytes(&v["YAML"]), err: str_arg(&v["Err"]) };
    let folder: Vec<FolderMeta> = s.args[1].as_array().into_iter().flatten().map(folder).collect();
    let (meta, keys, warns) = resolve_frontmatter(&bytes(&s.args[0]), &folder);
    let key = |k: &mdoc::metavalues::FrontmatterKey| {
        object(vec![
            ("Value", json!(k.value)),
            ("Applied", json!(k.applied)),
            ("FromDoc", json!(k.from_doc)),
            ("FromRel", json!(k.from_rel)),
        ])
    };
    let keys: port_samples::Map<String, Value> = keys.iter().map(|(p, k)| (p.clone(), key(k))).collect();
    json!([meta_out(&meta), keys, list(warns.iter().map(warning).collect())])
}

fn values(s: &Sample) -> Value {
    json!([meta_values(&meta_in(&s.args[0]))])
}

fn tidy(s: &Sample) -> Value {
    let mut y = yaml::parse(bytes(&s.args[0])).unwrap();
    let before = yaml::marshal(&y.nodes, 0);
    let n = tidy_folder_meta_node(&mut y, 0);
    assert_eq!(yaml::marshal(&y.nodes, 0), before, "원본 노드가 바뀜");
    json!([yaml::marshal(&y.nodes, n), null])
}

#[test]
fn frontmatter_schema() {
    let names = |l: &[&str]| if l.is_empty() { Value::Null } else { json!(l) };
    check("mdoc.FrontmatterSchema", |_| {
        let key = |k: &mdoc::schema::MetaKey| {
            object(vec![
                ("Key", json!(k.key)),
                ("Group", json!(k.group)),
                ("Kind", json!(k.kind)),
                ("Range", json!(k.range)),
                ("Default", json!(k.default)),
                ("Desc", json!(k.desc)),
                ("Aliases", names(k.aliases)),
                ("Input", json!(k.input)),
                ("Values", names(k.values)),
                ("Min", json!(k.min)),
                ("Max", json!(k.max)),
                ("Step", json!(k.step)),
                ("PerDoc", json!(k.per_doc)),
            ])
        };
        json!([FRONTMATTER_SCHEMA.iter().map(key).collect::<Vec<_>>()])
    });
}

#[test]
fn meta_values_samples() {
    check("mdoc.MetaValues", values);
}

#[test]
fn resolve_frontmatter_samples() {
    check("mdoc.ResolveFrontmatter", resolve);
}

#[test]
fn severity_of_samples() {
    check("mdoc.SeverityOf", |s| json!([severity_of(&str_arg(&s.args[0]))]));
}

#[test]
fn tidy_folder_meta_node_samples() {
    check("mdoc.TidyFolderMetaNode", tidy);
}

#[test]
fn normalize_list_style_samples() {
    check("mdoc.NormalizeListStyle", |s| {
        let vals = strings(&s.args[0]);
        match normalize_list_style(&vals.iter().map(String::as_str).collect::<Vec<_>>()) {
            Ok(v) => json!([v, null]),
            Err(e) => json!(["", { "$error": e }]),
        }
    });
}

#[test]
fn normalize_alias_key_samples() {
    check("mdoc.NormalizeAliasKey", |s| json!([normalize_alias_key(&str_arg(&s.args[0]), &str_arg(&s.args[1]))]));
}

/// 지어낸 글 견주기. `just meta-fuzz` 가 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "META_FUZZ_DIR 가 필요"]
fn matches_go_on_fuzz() {
    let dir = std::path::PathBuf::from(std::env::var("META_FUZZ_DIR").expect("META_FUZZ_DIR"));
    type Call = fn(&Sample) -> Value;
    let mut bad = Vec::new();
    for (name, call) in [("ResolveFrontmatter", resolve as Call), ("MetaValues", values), ("TidyFolderMetaNode", tidy)] {
        let (mut total, before) = (0, bad.len());
        for line in std::fs::read_to_string(dir.join(format!("mdoc.{name}.jsonl"))).unwrap().lines() {
            let mut v: Value = line.parse().unwrap();
            let args = v["args"].as_array().unwrap().clone();
            let s = Sample { id: String::new(), from: Vec::new(), args, calls: Value::Null, out: v["out"].take() };
            total += 1;
            if let Some(d) = diff(&s.out, &call(&s)) {
                bad.push(format!("{name} {}\n  {d}", Value::Array(s.args)));
            }
        }
        println!("{name}: {total}개 견줌, {}개 다름", bad.len() - before);
    }
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(10)].join("\n"));
}
