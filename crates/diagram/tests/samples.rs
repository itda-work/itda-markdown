//! `porting/samples` 의 표본과 견준다.

use diagram::layered::{self, Dir, Pt, Rect};
use diagram::*;
use port_samples::{Sample, Value, check, diff, json, text};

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

/// 그림 종류 하나의 `Render` 표본.
fn check_render(func: &str, render: fn(&[u8]) -> Result<Diagram, Error>) {
    check(func, |s| match render(&port_samples::bytes(&s.args[0])) {
        Ok(d) => {
            let issues = d.issues.iter().map(|i| object(vec![("Line", json!(i.line)), ("Msg", json!(i.msg))])).collect();
            let fields =
                vec![("SVG", json!(d.svg)), ("Caption", json!(d.caption)), ("Descr", json!(d.descr)), ("Issues", list(issues))];
            json!([object(fields), null])
        }
        Err(e) => json!([{}, error(&e)]),
    });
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
    check("diagram.WrapLabel", |s| json!([wrap_label(&arg(s, 0), s.args[1].as_f64().unwrap())]));
    check("diagram.XMLProblem", |s| json!([xml_problem(&arg(s, 0), &arg(s, 1)).unwrap_or_default()]));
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
