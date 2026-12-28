//! 차트·KPI 가 든 온 문서의 HTML 을 Go 판의 정답(`porting/charts/cases.jsonl` 의 `html`)과 견준다. 변환 가운데 차트·KPI 만 한다 —
//! 정답을 만든 `porting/chartgen/mdoc_rec.go.txt` 의 `ChartgenHTML` 과 하는 일이 같다.

use std::path::Path;
use std::rc::Rc;

use goldmark::ast::{NodeId, NodeKind, Walk, WalkStatus};
use port_samples::{Value, bytes, diff, from_bytes, json};

use crate::later::{Meta, take_todo};
use crate::mdoc::{Options, Warning, normalize};
use crate::nesting::MAX_NESTING_DEPTH;
use crate::nodes::{TABLE_CAPTION, container, new_plain};
use crate::state::Pass;

/// 차트의 SVG 를 `<svg/>` 로 줄인다.
fn without_svg(html: &[u8]) -> Vec<u8> {
    let re = regex::bytes::Regex::new(r#"(?s-u)<svg class="chart-svg.*?</svg>"#).expect("고정한 식");
    re.replace_all(html, &b"<svg/>"[..]).into_owned()
}

fn html(src: &[u8], require_figure_desc: bool) -> Value {
    let body: Rc<[u8]> = normalize(src).into();
    let opts = Rc::new(Options { require_figure_desc, ..Options::default() });
    let mut pass = Pass::parse(body.clone(), &Rc::new(Meta::default()), &opts, MAX_NESTING_DEPTH).expect("중첩 상한 안");
    {
        let (tree, mut st) = (&mut pass.cx.tree, pass.st.borrow_mut());
        let (mut charts, mut kpis, mut tables) = (Vec::new(), Vec::new(), Vec::new());
        let mut walk = Walk::new(pass.doc);
        while let Some((n, entering)) = walk.next(tree, WalkStatus::Continue) {
            match container(tree, n).map(|c| c.name.as_slice()) {
                _ if !entering => {}
                Some(b"chart") => charts.push(n),
                Some(b"kpi") => kpis.push(n),
                _ if tree.kind(n) == NodeKind::TABLE => tables.push(n),
                _ => {}
            }
        }
        for t in tables {
            let Some(p) = tree.next_sibling(t).filter(|&p| tree.kind(p) == NodeKind::PARAGRAPH) else { continue };
            if tree[p].lines.first().is_some_and(|l| l.value(&body).starts_with(b": ")) {
                let caption = new_plain(tree, &TABLE_CAPTION);
                tree.move_children(p, caption);
                tree.detach(p);
                let first = tree.first_child(t);
                tree.insert_before(t, first, caption);
            }
        }
        for c in charts {
            st.chart(tree, c);
        }
        for c in kpis {
            st.kpi(tree, c);
        }
        for c in tree.children(pass.doc).collect::<Vec<NodeId>>() {
            let line = st.block_line(tree, c);
            if line > 0 {
                tree[c].set_attribute(&b"data-line"[..], line.to_string());
            }
        }
    }
    let mut out = Vec::new();
    pass.render(pass.doc, &mut out).expect("렌더");
    let one = |w: &Warning| {
        let mut v = json!({"Code": w.code, "Message": from_bytes(&w.message)});
        if w.line > 0 {
            v["Line"] = json!(w.line);
        }
        if let Some(fix) = &w.fix {
            v["Fix"] = json!(format!("{fix:?}"));
        }
        v
    };
    let warns: Value = pass.st.borrow().warns.iter().map(one).collect();
    json!([from_bytes(&without_svg(&out)), warns])
}

/// 정답 파일의 `html` 을 모두 견주고 (문서, 차트, KPI 묶음)의 수를 낸다.
fn check(path: &Path) -> [usize; 3] {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut seen = [0; 3];
    let mut bad = Vec::new();
    for l in s.lines().filter(|l| l.starts_with(r#"{"fn":"html""#)) {
        let c: Value = l.parse().expect("JSON");
        let got = html(&bytes(&c["args"][0]), c["args"][1] == true);
        let todo = take_todo();
        assert!(todo.is_empty(), "아직 옮기지 않은 길 {todo:?}: {}", c["args"]);
        if let Some(d) = diff(&c["out"], &got) {
            bad.push(format!("{}\n  {d}", c["args"].to_string().chars().take(600).collect::<String>()));
        }
        let text = String::from_utf8_lossy(&bytes(&c["out"][0])).into_owned();
        for (n, mark) in seen.iter_mut().zip(["", "<svg/>", "kpi kpi-tiles"]) {
            *n += if mark.is_empty() { 1 } else { text.matches(mark).count() };
        }
    }
    assert!(bad.is_empty(), "{}개 가운데 {}개가 다름\n{}", seen[0], bad.len(), bad[..bad.len().min(8)].join("\n"));
    println!("온 문서 {}개(차트 {}개, KPI 묶음 {}개)", seen[0], seen[1], seen[2]);
    seen
}

#[test]
fn whole_documents() {
    let [docs, charts, kpis] = check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../porting/charts/cases.jsonl"));
    assert!(docs > 200 && charts > 200 && kpis >= 10, "문서 {docs}개, 차트 {charts}개, KPI {kpis}개뿐");
}

/// `just chart-fuzz` 가 만든 것을 견준다.
#[test]
#[ignore = "MDOC_CHART_FUZZ_DIR 에 만든 것이 있어야 한다"]
fn fuzz() {
    let dir = std::env::var_os("MDOC_CHART_FUZZ_DIR").expect("MDOC_CHART_FUZZ_DIR");
    check(&Path::new(&dir).join("cases.jsonl"));
}
