//! 흐름도 노드의 크기(모양·라벨 줄)와 간선 라벨 줄을 정해 공통 배치에 넘기고, 간선 끝을 모양의 테두리에서 자른다.

use std::collections::HashSet;

use super::{Edge, Graph, Shape, Stroke};
use crate::layered::{self, EdgePath, Layout, Pt, Rect, hyp, rect_t};
use crate::math::{max, min};
use crate::{Error, LINE_H, lines_w, wrap_label};

const PAD_X: f64 = 14.0;
const PAD_Y: f64 = 9.0;
/// 노드 라벨의 줄 너비.
const WRAP_W: f64 = 176.0;
const EDGE_WRAP_W: f64 = 140.0;
const NODE_SEP: f64 = 40.0;
const RANK_SEP: f64 = 44.0;
/// 둥근 사각형 노드의 모서리 반지름.
pub(super) const ROUND_RX: f64 = 7.0;

/// 배치 결과와 노드마다의 라벨 줄.
pub(super) struct Laid {
    pub at: Layout,
    pub lines: Vec<Vec<String>>,
}

pub(super) fn layout(g: &Graph) -> Result<Laid, Error> {
    let lines: Vec<Vec<String>> = g.nodes.iter().map(|n| wrap_label(&n.label, WRAP_W)).collect();
    let nodes = g.nodes.iter().zip(&lines).map(|(n, l)| {
        let (w, h) = shape_size(n.shape, l);
        layered::Node { w, h, cluster: n.cluster }
    });
    let edges = g.edges.iter().map(|e| {
        let hidden = e.link.stroke == Stroke::Invisible;
        let label = if e.link.label.is_empty() || hidden { Vec::new() } else { wrap_label(&e.link.label, EDGE_WRAP_W) };
        layered::Edge { from: e.from, to: e.to, length: e.link.length, label, hidden }
    });
    let clip = |i: usize, b: Rect, to: Pt| clip_shape(&b, g.nodes[i].shape, to);
    let mut at = layered::layout(&layered::Graph {
        dir: g.dir,
        nodes: nodes.collect(),
        edges: edges.chain(cluster_links(g)).collect(),
        clusters: g.clusters.iter().map(|c| c.title.clone()).collect(),
        node_sep: NODE_SEP,
        rank_sep: RANK_SEP,
        loop_out: 0.0,
        clip: Some(&clip),
    })?;
    at.edges.truncate(g.edges.len()); // 뒤는 묶음 잇기의 숨은 간선
    let mut paths = std::mem::take(&mut at.edges);
    for (e, p) in g.edges.iter().zip(&mut paths) {
        if e.from_cluster.is_some() || e.to_cluster.is_some() {
            cluster_ends(g, &at, e, p);
        }
    }
    at.edges = paths;
    Ok(Laid { at, lines })
}

/// subgraph 를 끝으로 쓴 화살표마다 배치에만 쓰는 숨은 간선 — 나가는 묶음의 다른 구성원 → 들어오는 대표, 나가는 대표 → 들어오는
/// 묶음의 다른 구성원을 더해 묶음 전체가 화살표의 앞·뒤 계층에 놓이게 한다(같은 간선은 한 번).
fn cluster_links(g: &Graph) -> Vec<layered::Edge> {
    let mut members = vec![Vec::new(); g.clusters.len()];
    for (i, n) in g.nodes.iter().enumerate() {
        if let Some(c) = n.cluster {
            members[c].push(i);
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for e in g.edges.iter().filter(|e| e.from_cluster.is_some() || e.to_cluster.is_some()) {
        let side = |c: Option<usize>, v: usize| c.map_or_else(|| vec![v], |c| members[c].clone());
        let pairs = side(e.from_cluster, e.from).into_iter().map(|a| (a, e.to));
        for (a, b) in pairs.chain(side(e.to_cluster, e.to).into_iter().map(|b| (e.from, b))) {
            if a != b && (a, b) != (e.from, e.to) && seen.insert((a, b)) {
                out.push(layered::Edge { from: a, to: b, length: e.link.length, label: Vec::new(), hidden: true });
            }
        }
    }
    out
}

/// 묶음을 끝으로 쓴 화살표의 경로를 묶음 상자의 테두리에서 끝낸다. 상자 안의 지나는 점을 빼고, 끝을 상자 가운데에서 이웃 점 쪽으로
/// 간 선이 테두리와 만나는 점에 둔다. 이웃 점이 바뀐 노드 끝은 그 쪽으로 모양 테두리에서 다시 자른다.
fn cluster_ends(g: &Graph, l: &Layout, e: &Edge, path: &mut EdgePath) {
    let pts = &path.pts;
    if pts.len() < 2 {
        return;
    }
    let anchor = |c: Option<usize>, v: usize| match c.map(|c| &l.clusters[c]) {
        Some(b) => (Pt::new(b.x + b.w / 2.0, b.y + b.h / 2.0), Some(b)),
        None => (l.nodes[v].c, None),
    };
    let (from, to) = (anchor(e.from_cluster, e.from), anchor(e.to_cluster, e.to));
    let inside =
        |p: &Pt| [from.1, to.1].into_iter().flatten().any(|b| p.x > b.x && p.x < b.x + b.w && p.y > b.y && p.y < b.y + b.h);
    let last = pts.len() - 1;
    let mid: Vec<Pt> = pts[1..last].iter().filter(|p| !inside(p)).copied().collect();
    // 끝마다 이웃 점
    let first_next = mid.first().copied().unwrap_or(to.0);
    let last_next = mid.last().copied().unwrap_or(from.0);
    let cut = |(c, b): (Pt, Option<&layered::ClusterBox>), v: usize, toward: Pt, old: Pt, old_next: Pt| match b {
        Some(b) => {
            let (dx, dy) = (toward.x - c.x, toward.y - c.y);
            let t = rect_t(b.w / 2.0, b.h / 2.0, dx, dy);
            if t == f64::INFINITY { c } else { Pt::new(c.x + dx * t, c.y + dy * t) }
        }
        None if toward == old_next => old, // 이웃 점이 그대로면 배치가 자른 점 그대로
        None => clip_shape(&l.nodes[v], g.nodes[v].shape, toward),
    };
    let mut out = vec![cut(from, e.from, first_next, pts[0], pts[1])];
    out.extend(mid);
    out.push(cut(to, e.to, last_next, pts[last], pts[last - 1]));
    path.pts = out;
}

// ---- 모양

fn hex_slant(h: f64) -> f64 {
    h * 0.3
}

fn lean_slant(h: f64) -> f64 {
    h * 0.35
}

pub(super) fn cyl_ry(w: f64) -> f64 {
    min(10.0, w * 0.06 + 2.0)
}

/// 라벨 줄을 담는 모양의 너비·높이.
fn shape_size(sh: Shape, lines: &[String]) -> (f64, f64) {
    let tw = lines_w(lines);
    let th = lines.len() as f64 * LINE_H;
    let (mut w, mut h) = (tw + 2.0 * PAD_X, th + 2.0 * PAD_Y);
    match sh {
        Shape::Rect | Shape::Round => {}
        Shape::Subroutine => w += 14.0,
        Shape::Stadium => w += h / 2.0,
        Shape::Circle => {
            w = max(hyp(tw, th) + 14.0, 44.0);
            h = w;
        }
        Shape::Diamond => {
            // 글 상자(bw×bh)를 담는 마름모 가운데 둘레가 가장 짧은 것: 반대각선 a = bw/2·s, b = bh/2·t, 1/s + 1/t = 1
            let (bw, bh) = (tw + 12.0, th + 6.0);
            let s = 1.0 + (bh / bw).sqrt();
            let t = 1.0 + (bw / bh).sqrt();
            (w, h) = (max(bw * s, 44.0), max(bh * t, 36.0));
        }
        Shape::Hexagon => w += 2.0 * hex_slant(h),
        Shape::Lean | Shape::LeanAlt | Shape::Trap | Shape::TrapAlt => w += 2.0 * lean_slant(h),
        Shape::Cylinder => h += 2.0 * cyl_ry(w),
    }
    (w.ceil(), h.ceil())
}

/// 다각형 모양의 꼭짓점.
pub(super) fn shape_poly(n: &Rect, sh: Shape) -> Vec<Pt> {
    let (x0, y0, x1, y1) = (n.c.x - n.w / 2.0, n.c.y - n.h / 2.0, n.c.x + n.w / 2.0, n.c.y + n.h / 2.0);
    let k = if sh == Shape::Hexagon { hex_slant(n.h) } else { lean_slant(n.h) };
    let p = match sh {
        Shape::Diamond => vec![(n.c.x, y0), (x1, n.c.y), (n.c.x, y1), (x0, n.c.y)],
        Shape::Hexagon => vec![(x0, n.c.y), (x0 + k, y0), (x1 - k, y0), (x1, n.c.y), (x1 - k, y1), (x0 + k, y1)],
        Shape::Lean => vec![(x0 + k, y0), (x1, y0), (x1 - k, y1), (x0, y1)],
        Shape::LeanAlt => vec![(x0, y0), (x1 - k, y0), (x1, y1), (x0 + k, y1)],
        Shape::Trap => vec![(x0 + k, y0), (x1 - k, y0), (x1, y1), (x0, y1)],
        Shape::TrapAlt => vec![(x0, y0), (x1, y0), (x1 - k, y1), (x0 + k, y1)],
        _ => vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
    };
    p.into_iter().map(|(x, y)| Pt::new(x, y)).collect()
}

/// 노드 가운데에서 `to` 쪽으로 간 선이 모양의 테두리와 만나는 점.
fn clip_shape(n: &Rect, sh: Shape, to: Pt) -> Pt {
    let c = n.c;
    let (dx, dy) = (to.x - c.x, to.y - c.y);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let (hw, hh) = (n.w / 2.0, n.h / 2.0);
    let along = |t: f64| Pt::new(c.x + dx * t, c.y + dy * t);
    match sh {
        Shape::Circle => {
            let d = hyp(dx, dy);
            return Pt::new(c.x + dx / d * hw, c.y + dy / d * hw);
        }
        Shape::Diamond => return along(1.0 / (dx.abs() / hw + dy.abs() / hh)),
        Shape::Hexagon | Shape::Lean | Shape::LeanAlt | Shape::Trap | Shape::TrapAlt => {
            let poly = shape_poly(n, sh);
            let next = poly.iter().cycle().skip(1);
            let hits = poly.iter().zip(next).filter_map(|(p, q)| ray_hit(c, Pt::new(dx, dy), *p, *q));
            let best = hits.fold(f64::INFINITY, |b, t| if t < b { t } else { b });
            if best != f64::INFINITY {
                return along(best);
            }
        }
        _ => {}
    }
    let mut t = rect_t(hw, hh, dx, dy);
    // 둥근 모양은 사각형 교점이 둥근 부분에 들면 그 원호·타원호와 다시 교차시킨다
    match sh {
        Shape::Stadium | Shape::Round => {
            let (rx, ry) = corner_radii(sh, n.w, n.h);
            let (px, py) = (dx * t, dy * t);
            if px.abs() > hw - rx + 1e-9 && py.abs() > hh - ry + 1e-9 {
                // 모서리 타원의 가운데(노드 가운데 기준)
                let (ox, oy) = ((hw - rx).copysign(dx), (hh - ry).copysign(dy));
                t = ray_ellipse(-ox, -oy, dx, dy, rx, ry).unwrap_or(t);
            }
        }
        Shape::Cylinder => {
            let ry = cyl_ry(n.w);
            let ey = hh - ry;
            if (dy * t).abs() > ey + 1e-9 {
                // 위(아래) 타원호: 가운데 (0, ∓ey), 반지름 hw·ry
                t = ray_ellipse(0.0, -ey.copysign(dy), dx, dy, hw, ry).unwrap_or(t);
            }
        }
        _ => {}
    }
    along(t)
}

/// 둥근 rect 의 실제 모서리 반지름 — SVG 규칙대로 너비·높이의 반을 넘지 않게 따로 줄인다.
fn corner_radii(sh: Shape, w: f64, h: f64) -> (f64, f64) {
    let r = if sh == Shape::Stadium { h / 2.0 } else { ROUND_RX };
    (min(r, w / 2.0), min(r, h / 2.0))
}

/// 반직선이 타원(반지름 a·b)과 만나는 큰 쪽의 t. (x0,y0) 은 타원 가운데 기준의 시작점이다.
fn ray_ellipse(x0: f64, y0: f64, dx: f64, dy: f64, a: f64, b: f64) -> Option<f64> {
    let (u0, v0, du, dv) = (x0 / a, y0 / b, dx / a, dy / b);
    let qa = du * du + dv * dv;
    let qb = 2.0 * (u0 * du + v0 * dv);
    let qc = u0 * u0 + v0 * v0 - 1.0;
    let disc = qb * qb - 4.0 * qa * qc;
    if qa == 0.0 || disc < 0.0 {
        return None;
    }
    Some((-qb + disc.sqrt()) / (2.0 * qa))
}

/// c + t·d 가 선분 pq 와 만나는 t(> 0).
fn ray_hit(c: Pt, d: Pt, p: Pt, q: Pt) -> Option<f64> {
    let (ex, ey) = (q.x - p.x, q.y - p.y);
    let den = d.x * ey - d.y * ex;
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((p.x - c.x) * ey - (p.y - c.y) * ex) / den;
    let u = ((p.x - c.x) * d.y - (p.y - c.y) * d.x) / den;
    // 1.000000001 은 Go 상수 1+1e-9 를 정확히 접은 값이다
    if t <= 0.0 || u < -1e-9 || u > 1.000000001 { None } else { Some(t) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUNDED: [Shape; 4] = [Shape::Round, Shape::Stadium, Shape::Cylinder, Shape::Circle];

    /// 점이 그려진 테두리에서 떨어진 정도(둥근 모양 — 음함수 값).
    fn off(n: &Rect, sh: Shape, p: Pt) -> f64 {
        let (hw, hh) = (n.w / 2.0, n.h / 2.0);
        let (x, y) = ((p.x - n.c.x).abs(), (p.y - n.c.y).abs());
        let ell = |ox: f64, oy: f64, rx: f64, ry: f64| (((x - ox) / rx).hypot((y - oy) / ry) - 1.0).abs() * rx.min(ry);
        match sh {
            Shape::Circle => (x.hypot(y) - hw).abs(),
            Shape::Cylinder if y > hh - cyl_ry(n.w) => ell(0.0, hh - cyl_ry(n.w), hw, cyl_ry(n.w)),
            Shape::Cylinder => (x - hw).abs(),
            _ => {
                let (rx, ry) = corner_radii(sh, n.w, n.h);
                if x > hw - rx && y > hh - ry { ell(hw - rx, hh - ry, rx, ry) } else { (x - hw).abs().min((y - hh).abs()) }
            }
        }
    }

    /// 둥근 모양의 화살표 끝은 어느 방향이든 그려진 테두리 위다(TestRoundClip).
    #[test]
    fn round_clip() {
        for sh in ROUNDED {
            for (w, h) in [(120.0, 36.0), (60.0, 60.0), (44.0, 200.0), (200.0, 90.0)] {
                let n = Rect { c: Pt::new(10.0, -5.0), w, h: if sh == Shape::Circle { w } else { h } };
                for k in 0..720 {
                    let a = f64::from(k) * std::f64::consts::PI / 360.0;
                    let p = clip_shape(&n, sh, Pt::new(10.0 + 500.0 * a.cos(), -5.0 + 500.0 * a.sin()));
                    assert!(off(&n, sh, p) < 1e-6, "{sh:?} {w}×{h} {k}: {p:?}");
                }
            }
        }
    }
}
