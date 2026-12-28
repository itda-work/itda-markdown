//! `porting/samples`·`porting/edges` 의 표본과 견준다.

use diagram::float::{format_f, format_g};
use diagram::layered::{self, Dir, Pt, Rect};
use diagram::*;
use port_samples::{Sample, Value, check, diff, float, json, load, text};

fn arg(s: &Sample, i: usize) -> String {
    text(&s.args[i]).expect("UTF-8")
}

/// Go 의 (값, 까닭) 꼴.
fn pair(r: Result<String, String>) -> Value {
    match r {
        Ok(v) => json!([v, ""]),
        Err(m) => json!(["", m]),
    }
}

/// 0 값 칸을 뺀 구조체. 음의 0 은 0 값이 아니다.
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
fn list(v: Vec<Value>) -> Value {
    if v.is_empty() { Value::Null } else { Value::Array(v) }
}

fn error(e: &Error) -> Value {
    json!({ "$error": e.to_string(), "type": "diagram.Error", "value": object(vec![("Line", json!(e.line)), ("Msg", json!(e.msg))]) })
}

type Render = fn(&[u8]) -> Result<Diagram, Error>;

fn call_render(s: &Sample, render: Render) -> Value {
    match render(&port_samples::bytes(&s.args[0])) {
        Ok(d) => {
            let issues = d.issues.iter().map(|i| object(vec![("Line", json!(i.line)), ("Msg", json!(i.msg))])).collect();
            let fields =
                vec![("SVG", json!(d.svg)), ("Caption", json!(d.caption)), ("Descr", json!(d.descr)), ("Issues", list(issues))];
            json!([object(fields), null])
        }
        Err(e) => json!([{}, error(&e)]),
    }
}

/// 그림 종류 하나의 `Render` 표본.
fn check_render(func: &str, render: Render) {
    check(func, |s| call_render(s, render));
}

/// 저장소 밖 폴더에 있는 일곱 종류의 `Render` 표본과 견준다. `just go-all` 이 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "DIAGRAM_SAMPLES_DIR 가 필요"]
fn samples_in_dir() {
    let dir = std::path::PathBuf::from(std::env::var("DIAGRAM_SAMPLES_DIR").expect("DIAGRAM_SAMPLES_DIR"));
    let kinds: [(&str, Render); 7] = [
        ("flowchart", flowchart::render),
        ("er", er::render),
        ("state", state::render),
        ("classdiag", classdiag::render),
        ("gantt", gantt::render),
        ("timeline", timeline::render),
        ("sequence", sequence::render),
    ];
    let mut bad = Vec::new();
    for (kind, render) in kinds {
        let lines = std::fs::read_to_string(dir.join(format!("diagram-{kind}.Render.jsonl"))).unwrap();
        let (mut n, before) = (0, bad.len());
        for s in lines.lines().map(port_samples::parse_line) {
            n += 1;
            bad.extend(diff(&s.out, &call_render(&s, render)).map(|d| format!("{kind} {} {}\n  {d}", s.id, s.args[0])));
        }
        println!("diagram/{kind}.Render: 견준 것 {n}개, 다른 것 {}개", bad.len() - before);
        assert!(n > 0, "{kind} 의 표본이 없음");
    }
    assert!(bad.is_empty(), "{}개가 다름\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}

/// 무작위 흐름도 300개(`porting/corpus`)를 그린 결과의 지문이 Go 판과 같다(flowchart_test.go TestCorpusHash).
#[test]
fn corpus() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../porting/corpus/flowchart.jsonl")).unwrap();
    let fnv = |s: &str| s.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
    let mut n = 0;
    for line in text.lines() {
        let v: Value = line.parse().unwrap();
        let src = v["src"].as_str().unwrap();
        let svg = flowchart::render(src.as_bytes()).unwrap().svg;
        assert_eq!(v["svg"], format!("{:016x}", fnv(&svg)), "{n}번째 그림이 다름\n{src}");
        n += 1;
    }
    assert_eq!(n, 300);
}

#[test]
fn flowchart_render() {
    check_render("diagram/flowchart.Render", flowchart::render);
}

#[test]
fn er_render() {
    check_render("diagram/er.Render", er::render);
}

#[test]
fn state_render() {
    check_render("diagram/state.Render", state::render);
}

#[test]
fn classdiag_render() {
    check_render("diagram/classdiag.Render", classdiag::render);
}

#[test]
fn gantt_render() {
    check_render("diagram/gantt.Render", gantt::render);
}

#[test]
fn timeline_render() {
    check_render("diagram/timeline.Render", timeline::render);
}

#[test]
fn sequence_render() {
    check_render("diagram/sequence.Render", sequence::render);
}

#[test]
fn common() {
    check("diagram.AccLine", |s| match acc_line(&arg(s, 0), &arg(s, 1)) {
        Some((c, v)) => json!([c as u32, v, true]),
        None => json!([0, "", false]),
    });
    check("diagram.Caption", |s| pair(caption(&arg(s, 0))));
    check("diagram.DirectiveProblem", |s| json!([directive_problem(&arg(s, 0), s.args[1] == true)]));
    check("diagram.EncodeEntities", |s| json!([encode_entities(&arg(s, 0))]));
    check("diagram.Label", |s| pair(label(&arg(s, 0), &arg(s, 1), s.args[2] == true)));
    check("diagram.TextW", |s| json!([text_w(&arg(s, 0), s.args[1].as_f64().unwrap())]));
    check("diagram.WrapLabel", |s| json!([wrap_label(&arg(s, 0), float(&s.args[1]))]));
    check("diagram.F1", |s| json!([f1(float(&s.args[0]))]));
    check("diagram.XMLProblem", |s| json!([xml_problem(&arg(s, 0), &arg(s, 1)).unwrap_or_default()]));
}

/// 소수를 적은 글 — 가장 짧은 꼴 둘과, 정한 자릿수(`porting/edgegen/float.go` 의 `floatPrecs`)의 것.
fn floats(s: &Sample) -> Value {
    let f = float(&s.args[0]);
    let mut out = vec![format_f(f), format_g(f)];
    // 무한대를 적는 글은 Rust 와 달라 부르는 쪽이 가린다
    out.extend([0, 1, 2, 3, 4, 5, 6].map(|p| if f.is_infinite() { format_f(f) } else { format!("{f:.p$}") }));
    json!(out)
}

#[test]
fn float_samples() {
    check("strconv.FormatFloat", floats);
}

/// 지어낸 소수 견주기. `just meta-fuzz` 가 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "META_FUZZ_DIR 가 필요"]
fn matches_go_on_fuzz() {
    let dir = std::path::PathBuf::from(std::env::var("META_FUZZ_DIR").expect("META_FUZZ_DIR"));
    let (mut total, mut ties, mut bad) = (0, 0, Vec::new());
    for line in std::fs::read_to_string(dir.join("strconv.FormatFloat.jsonl")).unwrap().lines() {
        let mut v: Value = line.parse().unwrap();
        let args = v["args"].as_array().unwrap().clone();
        let s = Sample { id: String::new(), from: Vec::new(), args, calls: Value::Null, out: v["out"].take() };
        total += 1;
        ties += usize::from(s.out[0] != json!(float(&s.args[0]).to_string()));
        if let Some(d) = diff(&s.out, &floats(&s)) {
            bad.push(format!("{}\n  {d}", s.args[0]));
        }
    }
    println!("strconv.FormatFloat: {total}개 견줌, {}개 다름(Rust 의 `{{}}` 와 답이 다른 수 {ties}개)", bad.len());
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(10)].join("\n"));
}

#[test]
fn frontmatter() {
    check("diagram.ParseFrontmatter", |s| match parse_frontmatter(&arg(s, 0)) {
        Ok(f) => {
            let others = f.others.iter().map(|k| object(vec![("Key", json!(k.key)), ("Line", json!(k.line))])).collect();
            let fields = vec![
                ("Title", json!(f.title)),
                ("HasTitle", json!(f.has_title)),
                ("Raw", json!(f.raw)),
                ("TitleLine", json!(f.title_line)),
                ("Others", list(others)),
            ];
            json!([object(fields), null])
        }
        Err(e) => json!([{}, error(&e)]),
    });
}

/// 옮긴 YAML 읽개의 오류 문구가 저마다 표본에 한 번은 나온다. 나온 문구가 Go 와 같은지는 `frontmatter` 가 본다.
#[test]
fn yaml_messages() {
    // 어떤 입력으로도 닿지 않는 문구와 까닭
    const UNREACHED: [&str; 1] = [
        // 문구 없이 실패했을 때의 말이다(Go 의 `fail` 과 같다). 읽개·훑개·파서는 모두 문구를 적고 실패한다.
        "unknown problem parsing YAML content",
    ];
    let source = include_str!("../../yaml/src/lib.rs");
    // `…_error(` 가운데 정의 넷과, 받은 문구를 넘기는 collection_error 안의 하나·decode_char 를 부른 자리 하나는 문구가 없다.
    // decode_char 의 문구(UTF-16 과 잘못된 UTF-8)는 그림에서는 닿지 않는다 — `crates/yaml/tests/samples.rs` 의 reader_messages 가 센다
    let calls: Vec<&str> = source.split("_error(").skip(1).collect();
    let mut messages: Vec<&str> = calls
        .iter()
        .filter_map(|c| {
            let call = &c[..c.find(['{', ';']).unwrap_or(c.len())];
            call.split('"').nth(1)
        })
        .collect();
    assert_eq!(messages.len() + 6, calls.len(), "문구를 뽑지 못한 _error( 가 있음");
    messages.sort_unstable();
    messages.dedup();
    assert!(messages.len() >= 40, "문구가 {}개뿐", messages.len());

    let outs: Vec<String> =
        load("diagram.ParseFrontmatter").iter().filter_map(|s| s.out[1]["$error"].as_str().map(str::to_owned)).collect();
    // 문구는 줄 번호 다음이나 괄호 바로 뒤에서 시작해 괄호로 끝난다
    let seen = |m: &str| {
        outs.iter().any(|o| {
            let o = o.strip_suffix(&format!("{m})"));
            o.is_some_and(|o| o.ends_with('(') || o.ends_with(": "))
        })
    };
    let missing: Vec<&str> = messages.iter().copied().filter(|m| !seen(m)).collect();
    assert!(missing.is_empty(), "표본에 없는 문구: {missing:#?}\nporting/edgegen/yaml.go 에 입력을 더한다");
    assert!(source.contains("unknown anchor '{value}' referenced") && seen("unknown anchor 'none' referenced"));
    for m in UNREACHED {
        assert!(source.contains(m) && !outs.iter().any(|o| o.contains(m)), "{m}");
    }
}

// ---- 계층 배치

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn strings(v: &Value) -> Vec<String> {
    items(v).map(|s| text(s).expect("UTF-8")).collect()
}

fn pt(v: &Value) -> Pt {
    Pt::new(num(&v["X"]), num(&v["Y"]))
}

fn rect(v: &Value) -> Rect {
    Rect { c: pt(&v["C"]), w: num(&v["W"]), h: num(&v["H"]) }
}

fn pt_out(p: Pt) -> Value {
    object(vec![("X", json!(p.x)), ("Y", json!(p.y))])
}

fn rect_out(b: &Rect) -> Value {
    object(vec![("C", pt_out(b.c)), ("W", json!(b.w)), ("H", json!(b.h))])
}

fn layout_out(l: &layered::Layout) -> Value {
    let edges: Vec<Value> = l
        .edges
        .iter()
        .map(|e| {
            object(vec![
                ("Pts", list(e.pts.iter().map(|&p| pt_out(p)).collect())),
                ("Self", json!(e.own)),
                ("Label", list(e.label.iter().map(|l| json!(l)).collect())),
                ("LC", pt_out(e.lc)),
                ("LW", json!(e.lw)),
                ("LH", json!(e.lh)),
            ])
        })
        .collect();
    let clusters: Vec<Value> = l
        .clusters
        .iter()
        .map(|c| {
            object(vec![
                ("X", json!(c.x)),
                ("Y", json!(c.y)),
                ("W", json!(c.w)),
                ("H", json!(c.h)),
                ("Title", list(c.title.iter().map(|l| json!(l)).collect())),
                ("Show", json!(c.show)),
            ])
        })
        .collect();
    let nodes: Vec<Value> = l.nodes.iter().map(rect_out).collect();
    object(vec![
        ("W", json!(l.w)),
        ("H", json!(l.h)),
        ("Nodes", nodes.into()),
        ("Edges", edges.into()),
        ("Clusters", clusters.into()),
    ])
}

#[test]
fn layered_layout() {
    check("diagram/layered.Layout", |s| {
        let g = &s.args[0];
        // 콜백은 받은 값이 같은 기록의 답을 돌려준다
        let replay = |i: usize, b: Rect, to: Pt| {
            let got = json!([i, rect_out(&b), pt_out(to)]);
            let call = items(&s.calls["Clip"]).find(|c| diff(&c["in"], &got).is_none());
            pt(&call.unwrap_or_else(|| panic!("{}: 기록에 없는 Clip {got}", s.id))["out"][0])
        };
        let graph = layered::Graph {
            dir: [Dir::Tb, Dir::Bt, Dir::Lr, Dir::Rl][int(&g["Dir"])],
            nodes: items(&g["Nodes"])
                .map(|n| layered::Node {
                    w: num(&n["W"]),
                    h: num(&n["H"]),
                    cluster: usize::try_from(n["Cluster"].as_i64().unwrap_or(0)).ok(),
                })
                .collect(),
            edges: items(&g["Edges"])
                .map(|e| layered::Edge {
                    from: int(&e["From"]),
                    to: int(&e["To"]),
                    length: int(&e["Length"]),
                    label: strings(&e["Label"]),
                    hidden: e["Hidden"] == true,
                })
                .collect(),
            clusters: items(&g["Clusters"]).map(|c| text(&c["Title"]).expect("UTF-8")).collect(),
            node_sep: num(&g["NodeSep"]),
            rank_sep: num(&g["RankSep"]),
            loop_out: num(&g["LoopOut"]),
            clip: g["Clip"].is_object().then_some(&replay as layered::Clip),
        };
        match layered::layout(&graph) {
            Ok(l) => json!([layout_out(&l), null]),
            Err(e) => json!([null, error(&e)]),
        }
    });
}

#[test]
fn layered_parts() {
    check("diagram/layered.Basis", |s| json!([layered::basis(&items(&s.args[0]).map(pt).collect::<Vec<_>>())]));
    check("diagram/layered.ClipRect", |s| json!([pt_out(layered::clip_rect(rect(&s.args[0]), pt(&s.args[1])))]));
    check("diagram/layered.LabelSize", |s| {
        let (w, h) = layered::label_size(&strings(&s.args[0]));
        json!([w, h])
    });
}
