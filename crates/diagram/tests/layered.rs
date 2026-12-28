//! 계층 배치의 성질 시험 — Go 판 `diagram/layered/layered_test.go` 를 옮긴 것. 정답은 구현 상수가 아니라 성질이다: 그림 안, 겹침 없음,
//! 간선 끝이 테두리 위, 방향대로 나아감, 묶음이 구성원을 감쌈, 결정성, 상한.

use diagram::layered::{Dir, Edge, EdgePath, Graph, Layout, MAX_POINTS, Node, Pt, Rect, label_size, layout, rect_t};

const DIRS: [Dir; 4] = [Dir::Tb, Dir::Bt, Dir::Lr, Dir::Rl];

/// 작은 난수(xorshift64*) — 씨가 같으면 늘 같다.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

/// [x0,x1]×[y0,y1].
#[derive(Clone, Copy, Debug)]
struct Area(f64, f64, f64, f64);

fn area(c: Pt, w: f64, h: f64) -> Area {
    Area(c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0)
}

fn box_area(b: &Rect) -> Area {
    area(b.c, b.w, b.h)
}

impl Area {
    /// tol 넘게 파고드는지(맞닿음은 겹침이 아니다).
    fn overlaps(self, b: Area, tol: f64) -> bool {
        self.0 < b.2 - tol && b.0 < self.2 - tol && self.1 < b.3 - tol && b.1 < self.3 - tol
    }

    fn contains(self, b: Area, tol: f64) -> bool {
        b.0 >= self.0 - tol && b.1 >= self.1 - tol && b.2 <= self.2 + tol && b.3 <= self.3 + tol
    }

    /// 점과 테두리 사이의 거리(안이든 밖이든).
    fn border_dist(self, p: Pt) -> f64 {
        if p.x >= self.0 && p.x <= self.2 && p.y >= self.1 && p.y <= self.3 {
            return (p.x - self.0).min(self.2 - p.x).min(p.y - self.1).min(self.3 - p.y);
        }
        let dx = (self.0 - p.x).max(0.0).max(p.x - self.2);
        let dy = (self.1 - p.y).max(0.0).max(p.y - self.3);
        dx.hypot(dy)
    }
}

fn word(rng: &mut Rng, n: usize) -> String {
    let pool: Vec<char> = "가나다라마바사아자차카타파하abcdefghijklmnopqrstuvwxyzWM0123456789".chars().collect();
    (0..n).map(|_| pool[rng.below(pool.len())]).collect()
}

fn label(rng: &mut Rng, lines: usize, len: usize) -> Vec<String> {
    (0..1 + rng.below(lines))
        .map(|_| {
            let n = 1 + rng.below(len);
            word(rng, n)
        })
        .collect()
}

/// 무작위 그래프의 모양. `local` 이 0 이 아니면 간선의 끝을 시작 노드 뒤 local 개 안에서 고른다.
struct Shape {
    nodes: usize,
    edges: usize,
    clusters: usize,
    dag: bool,
    local: usize,
}

fn rand_graph(rng: &mut Rng, o: &Shape, dir: Dir) -> Graph<'static> {
    let mut g = Graph {
        dir,
        node_sep: 10.0 + rng.below(50) as f64,
        rank_sep: 10.0 + rng.below(50) as f64,
        loop_out: (rng.below(3) * 6) as f64,
        ..Graph::default()
    };
    for _ in 0..o.clusters {
        g.clusters.push(if rng.below(3) > 0 { label(rng, 3, 30).join(" ") } else { String::new() });
    }
    for _ in 0..o.nodes {
        let mut n = Node { w: 8.0 + rng.below(2400) as f64 / 10.0, h: 8.0 + rng.below(1000) as f64 / 10.0, cluster: None };
        if rng.below(25) == 0 {
            (n.w, n.h) = (400.0 + rng.below(400) as f64, 200.0 + rng.below(200) as f64);
        }
        if o.clusters > 0 && rng.below(5) < 2 {
            n.cluster = Some(rng.below(o.clusters));
        }
        g.nodes.push(n);
    }
    for k in 0..o.edges {
        let (from, to) = if k > 0 && rng.below(10) == 0 {
            let e = &g.edges[rng.below(k)]; // 같은 쌍 여러 간선
            (e.from, e.to)
        } else if rng.below(20) == 0 {
            let v = rng.below(o.nodes);
            (v, v)
        } else {
            let (mut a, mut b) = (rng.below(o.nodes), rng.below(o.nodes));
            if o.local > 0 {
                b = (a + rng.below(o.local + 1)).min(o.nodes - 1);
                if rng.below(2) == 0 && !o.dag {
                    (a, b) = (b, a);
                }
            }
            if o.dag { (a.min(b), a.max(b)) } else { (a, b) }
        };
        let length = if rng.below(4) == 0 { 1 } else { 1 + rng.below(3) };
        let label = if rng.below(5) < 2 { label(rng, 3, 24) } else { Vec::new() };
        g.edges.push(Edge { from, to, length, label, hidden: rng.below(10) == 0 });
    }
    g
}

/// 자기 간선을 뺀 그래프에서 a 에서 갈 수 있는 노드.
fn reach(g: &Graph) -> Vec<Vec<bool>> {
    let mut out = vec![Vec::new(); g.nodes.len()];
    for e in &g.edges {
        out[e.from].push(e.to);
    }
    (0..g.nodes.len())
        .map(|a| {
            let mut seen = vec![false; g.nodes.len()];
            let mut stack = vec![a];
            while let Some(v) = stack.pop() {
                for &w in &out[v] {
                    if !std::mem::replace(&mut seen[w], true) {
                        stack.push(w);
                    }
                }
            }
            seen
        })
        .collect()
}

/// 방향 d 의 계층 축에서 상자가 차지하는 구간 — 나아가는 쪽이 커지게.
fn along(d: Dir, b: &Rect) -> (f64, f64) {
    let a = box_area(b);
    match d {
        Dir::Tb => (a.1, a.3),
        Dir::Bt => (-a.3, -a.1),
        Dir::Lr => (a.0, a.2),
        Dir::Rl => (-a.2, -a.0),
    }
}

fn ends<'a>(g: &Graph, e: &'a EdgePath, k: usize) -> [(&'a Pt, usize); 2] {
    [(&e.pts[0], g.edges[k].from), (&e.pts[e.pts.len() - 1], g.edges[k].to)]
}

/// 배치 결과가 입력에 대해 지켜야 할 성질을 본다.
fn check_props(name: &str, g: &Graph, r: &Layout) {
    const TOL: f64 = 0.5;
    assert_eq!((r.nodes.len(), r.edges.len(), r.clusters.len()), (g.nodes.len(), g.edges.len(), g.clusters.len()), "{name}");
    let all = Area(0.0, 0.0, r.w, r.h);
    for (i, b) in r.nodes.iter().enumerate() {
        assert_eq!((b.w, b.h), (g.nodes[i].w, g.nodes[i].h), "{name}: 노드 {i} 크기");
        assert!(all.contains(box_area(b), 0.01), "{name}: 노드 {i} 가 그림 밖");
        for (j, o) in r.nodes.iter().enumerate().skip(i + 1) {
            assert!(!box_area(b).overlaps(box_area(o), TOL), "{name}: 노드 {i}·{j} 겹침");
        }
    }
    let mut labels = Vec::new();
    for (k, e) in r.edges.iter().enumerate() {
        let inp = &g.edges[k];
        let own = inp.from == inp.to;
        if own && inp.hidden {
            assert!(e.pts.is_empty(), "{name}: 투명 자기 간선 {k} 에 점이 있음");
            continue;
        }
        assert_eq!(e.own, own, "{name}: 간선 {k}");
        assert!(if own { e.pts.len() == 7 } else { e.pts.len() >= 2 }, "{name}: 간선 {k} 의 점 {}개", e.pts.len());
        assert!(e.pts.iter().all(|&p| all.contains(area(p, 0.0, 0.0), 0.01)), "{name}: 간선 {k} 의 점이 그림 밖");
        for (p, v) in ends(g, e, k) {
            let d = box_area(&r.nodes[v]).border_dist(*p);
            assert!(d <= 0.05, "{name}: 간선 {k} 의 끝 {p:?} 가 노드 {v} 테두리에서 {d}");
        }
        assert_eq!(e.label, inp.label, "{name}: 간선 {k}");
        if !inp.label.is_empty() {
            assert_eq!((e.lw, e.lh), label_size(&inp.label), "{name}: 간선 {k}");
            let a = area(e.lc, e.lw, e.lh);
            assert!(all.contains(a, 0.01), "{name}: 간선 {k} 라벨이 그림 밖");
            labels.push((k, a));
        }
    }
    for (i, (k, a)) in labels.iter().enumerate() {
        assert!(!labels[i + 1..].iter().any(|(_, b)| a.overlaps(*b, TOL)), "{name}: 간선 {k} 라벨끼리 겹침");
        assert!(!r.nodes.iter().any(|n| a.overlaps(box_area(n), TOL)), "{name}: 간선 {k} 라벨과 노드 겹침");
    }
    // 순환에 들지 않은 간선은 From 의 먼 끝에서 To 의 가까운 끝까지 적어도 length × rank_sep 나아간다
    let reach = reach(g);
    for (k, e) in g.edges.iter().enumerate().filter(|(_, e)| !reach[e.to][e.from]) {
        let gap = along(g.dir, &r.nodes[e.to]).0 - along(g.dir, &r.nodes[e.from]).1;
        let want = e.length as f64 * g.rank_sep;
        assert!(e.from == e.to || gap >= want - 0.01, "{name}: 간선 {k} 가 {gap} 만 나아감(기대 {want} 이상)");
    }
    // 구성원이 있는 묶음은 구성원을 감싸고 다른 것과 겹치지 않는다. 없으면 보이지 않는다
    let boxes: Vec<Option<Area>> = r.clusters.iter().map(|c| c.show.then_some(Area(c.x, c.y, c.x + c.w, c.y + c.h))).collect();
    for (c, b) in boxes.iter().enumerate() {
        assert_eq!(b.is_some(), g.nodes.iter().any(|n| n.cluster == Some(c)), "{name}: 묶음 {c}");
        let Some(b) = b else { continue };
        assert!(all.contains(*b, 0.01), "{name}: 묶음 {c} 가 그림 밖");
        assert!(!boxes[c + 1..].iter().flatten().any(|o| b.overlaps(*o, TOL)), "{name}: 묶음 {c} 가 다른 묶음과 겹침");
        for (i, n) in r.nodes.iter().enumerate() {
            let a = box_area(n);
            let ok = if g.nodes[i].cluster == Some(c) { b.contains(a, TOL) } else { !b.overlaps(a, TOL) };
            assert!(ok, "{name}: 묶음 {c} 와 노드 {i}");
        }
    }
}

/// TestRandomProperties
#[test]
fn random_properties() {
    let mut rng = Rng(409);
    for it in 0..240 {
        let mut o = Shape { nodes: 0, edges: 0, clusters: 0, dag: false, local: 0 };
        (o.nodes, o.edges, o.clusters, o.local) = match it % 6 {
            0..=2 => (1 + rng.below(25), rng.below(45), rng.below(4), 0),
            3 => (20 + rng.below(60), rng.below(120), rng.below(11), 6),
            4 => (2 + rng.below(60), rng.below(100), rng.below(5), 8),
            _ => (100 + rng.below(101), 200 + rng.below(201), rng.below(11), 3),
        };
        o.dag = it % 6 == 4;
        let g = rand_graph(&mut rng, &o, DIRS[it % 4]);
        let name = format!("판 {it}");
        let r = layout(&g).unwrap();
        check_props(&name, &g, &r);
        assert_eq!(r, layout(&g).unwrap(), "{name}: 같은 입력 두 번이 다름");
        // 노드 차례를 섞는다(간선·묶음 소속을 따라 옮긴다)
        let mut perm: Vec<usize> = (0..o.nodes).collect();
        for i in (1..o.nodes).rev() {
            perm.swap(i, rng.below(i + 1));
        }
        let mut pg = g.clone();
        for (i, n) in g.nodes.iter().enumerate() {
            pg.nodes[perm[i]] = n.clone();
        }
        for e in &mut pg.edges {
            (e.from, e.to) = (perm[e.from], perm[e.to]);
        }
        check_props(&format!("{name} 섞음"), &pg, &layout(&pg).unwrap());
    }
}

fn plain(dir: Dir, n: usize, w: f64, h: f64) -> Graph<'static> {
    Graph { dir, nodes: vec![Node { w, h, cluster: None }; n], node_sep: 30.0, rank_sep: 40.0, ..Graph::default() }
}

fn edge(from: usize, to: usize, length: usize, label: &[&str]) -> Edge {
    Edge { from, to, length, label: label.iter().map(|s| s.to_string()).collect(), hidden: false }
}

/// TestExtremes
#[test]
fn extremes() {
    for d in DIRS {
        let mut cases = vec![("노드 하나", plain(d, 1, 40.0, 20.0)), ("간선 없음", plain(d, 30, 50.0, 30.0))];
        let mut add = |name, mut g: Graph<'static>, edges: Vec<Edge>| {
            g.edges = edges;
            cases.push((name, g));
        };
        let pairs = (0..36).map(|i| (i / 6, i % 6)).filter(|(a, b)| a != b);
        add("완전 그래프 6", plain(d, 6, 60.0, 30.0), pairs.map(|(a, b)| edge(a, b, 1, &[&format!("{a}→{b}")])).collect());
        add("긴 사슬 200", plain(d, 200, 40.0, 20.0), (0..199).map(|i| edge(i, i + 1, 1, &[])).collect());
        add("넓은 별 200", plain(d, 200, 40.0, 20.0), (1..200).map(|i| edge(0, i, 1 + i % 3, &["x"])).collect());
        let big = ["가".repeat(200), "W".repeat(200), "나".repeat(50)];
        let big: Vec<&str> = big.iter().map(String::as_str).collect();
        let edges = [(0, 1, 1), (0, 1, 1), (1, 1, 1), (2, 0, 3)];
        add("큰 라벨", plain(d, 3, 900.0, 400.0), edges.iter().map(|&(a, b, n)| edge(a, b, n, &big)).collect());
        let mut own: Vec<Edge> = (0..6).map(|k| edge(k % 2, k % 2, 1, &[&"가".repeat(1 + k * 3)])).collect();
        own.push(Edge { hidden: true, ..edge(0, 0, 1, &[]) });
        add("자기 간선만", Graph { loop_out: 12.0, ..plain(d, 2, 40.0, 20.0) }, own);
        let both = (0..20).map(|k| edge(k % 2, 1 - k % 2, 1 + k % 3, &[&k.to_string()])).collect();
        add("같은 쌍 20 간선·순환", plain(d, 2, 40.0, 20.0), both);
        let mut g = plain(d, 40, 50.0, 25.0);
        g.clusters = (0..10).map(|c| "제목 ".repeat(1 + c * 8)).collect();
        g.nodes.iter_mut().enumerate().for_each(|(i, n)| n.cluster = Some(i % 10));
        add("묶음 10·모두 구성원", g, (0..39).map(|i| edge(i, i * 7 % 40, 1, &[])).collect());
        let mut g = plain(d, 3, 40.0, 20.0);
        g.clusters = vec!["빈".into(), "찬".into()];
        g.nodes[1].cluster = Some(1);
        add("빈 묶음", g, vec![edge(0, 1, 1, &[]), edge(1, 2, 1, &[])]);
        for (name, g) in cases {
            check_props(&format!("{name}({d:?})"), &g, &layout(&g).unwrap());
        }
    }
}

/// TestCustomClip — 간선 끝은 부르는 쪽이 준 점이다(여기서는 상자에 내접한 타원 위).
#[test]
fn custom_clip() {
    let mut rng = Rng(7);
    for it in 0..40 {
        let o = Shape { nodes: 2 + rng.below(20), edges: 1 + rng.below(40), clusters: rng.below(3), dag: false, local: 0 };
        let mut g = rand_graph(&mut rng, &o, DIRS[it % 4]);
        let sizes: Vec<(f64, f64)> = g.nodes.iter().map(|n| (n.w, n.h)).collect();
        let ellipse = |i: usize, b: Rect, to: Pt| {
            assert_eq!((b.w, b.h), sizes[i]);
            let (dx, dy) = (to.x - b.c.x, to.y - b.c.y);
            let k = 1.0 / (dx / (b.w / 2.0)).hypot(dy / (b.h / 2.0));
            Pt::new(b.c.x + dx * k, b.c.y + dy * k)
        };
        g.clip = Some(&ellipse);
        let r = layout(&g).unwrap();
        for (k, e) in r.edges.iter().enumerate().filter(|(_, e)| !e.pts.is_empty()) {
            for (p, v) in ends(&g, e, k) {
                let b = &r.nodes[v];
                let u = ((p.x - b.c.x) / (b.w / 2.0)).hypot((p.y - b.c.y) / (b.h / 2.0));
                assert!((u - 1.0).abs() < 1e-6, "판 {it}: 간선 {k} 끝이 노드 {v} 의 타원 위가 아님({u})");
            }
        }
    }
}

/// TestMaxPoints 와 TestTime 의 「점 상한 바로 밑」
#[test]
fn max_points() {
    let mut g = plain(Dir::Tb, 200, 30.0, 20.0);
    g.edges = (0..199).map(|i| edge(i, i + 1, 3, &[])).collect();
    layout(&g).unwrap();
    let chain = g.clone();
    g.edges.extend((0..10).map(|_| edge(0, 199, 1, &["긴"]))); // 200 + 199×5 + 10×1193 = 13125
    let want = format!("그림이 너무 큼(배치 점이 {MAX_POINTS} 개를 넘음 — 노드·긴 화살표를 줄인다)");
    assert_eq!(layout(&g).unwrap_err().to_string(), want);
    // 묶음 경계 더미로 넘는 길
    let mut g = chain;
    g.clusters = vec![String::new(); 10];
    for c in 0..10 {
        g.nodes[c].cluster = Some(c);
        g.nodes[199 - c].cluster = Some(c);
    }
    assert_eq!(layout(&g).unwrap_err().to_string(), want);
    // 점 150 + 149 + Σ(2(149−i)−1) = 11891
    let mut g = plain(Dir::Tb, 150, 40.0, 20.0);
    g.edges = (0..149).map(|i| edge(i, i + 1, 1, &[])).collect();
    g.edges.extend((0..46).map(|i| edge(0, 149 - i, 1, &[&format!("라벨 {i}")])));
    check_props("점 상한 바로 밑", &g, &layout(&g).unwrap());
}

/// 깊은 사슬에서 스택이 넘치지 않는다 — 점 상한까지 한 줄로 이은 그래프를 작은 스택에서 배치한다.
#[test]
fn deep_chain() {
    let run = || {
        let mut g = plain(Dir::Lr, 6000, 10.0, 10.0);
        g.edges = (0..5999).map(|i| edge(i, i + 1, 1, &[])).collect();
        layout(&g).map(|r| r.nodes.len())
    };
    let got = std::thread::Builder::new().stack_size(128 << 10).spawn(run).unwrap().join().unwrap();
    assert_eq!(got, Ok(6000));
}

/// TestLabelSize·TestClipRect 의 RectT
#[test]
fn parts() {
    let size = |l: &[&str]| label_size(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let (w0, h0) = size(&[]);
    assert!(w0 > 0.0 && h0 > 0.0 && size(&[""]).0 == w0);
    let (one, two, three) = (size(&["가"]), size(&["가", "가"]), size(&["가", "가", "가"]));
    assert!(one.0 == two.0 && one.0 > w0 && two.1 - one.1 == one.1 - h0 && three.1 - two.1 == one.1 - h0);
    assert_eq!(size(&["짧음", &"긺".repeat(40)]).0, size(&[&"긺".repeat(40)]).0);
    assert_eq!(rect_t(5.0, 5.0, 0.0, 0.0), f64::INFINITY);
    assert_eq!((rect_t(0.0, 5.0, 1.0, 0.0), rect_t(4.0, 2.0, 2.0, 2.0)), (0.0, 1.0));
}
