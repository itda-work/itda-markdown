//! 그림 종류가 함께 쓰는 계층 배치(Sugiyama). 입력은 상자의 크기·subgraph 소속, 간선의 양끝·길이·라벨 줄, 방향이고, 출력은 상자
//! 가운데·간선이 지나는 점·라벨 자리다. 모양은 모른다 — 간선 끝을 테두리에서 자르는 일은 부르는 쪽의 `clip` 이 한다.
//!
//! 계산은 "위 → 아래" 공간에서 한다 — 계층 축(rank, 아래로 y)과 순서 축(order, 오른쪽 x). LR·RL·BT 는 마지막에 축을 바꾸거나 뒤집는다.
//!
//! 1. 순환 끊기: 선언 차례의 깊이 우선 탐색에서 뒤로 가는 간선을 거꾸로 센다(그릴 때는 원래 방향).
//! 2. 계층: 간선마다 최소 길이 2×길이로 가장 긴 경로, 그다음 나가는 간선이 더 많은 노드를 아래로 당긴다.
//! 3. 더미: 두 계층 넘게 걸친 간선은 계층마다 더미. 라벨은 가운데 더미가 크기를 갖는다. subgraph 의 빈 계층에는 경계 더미를 넣는다.
//! 4. 순서: 초기 차례(깊이 우선) → 위·아래로 번갈아 무게중심 정렬 → subgraph 묶기 → 교차 수가 가장 적은 차례를 남긴다.
//! 5. 좌표: 계층마다 이웃의 가중 평균 쪽으로, 간격 제약 안에서 제곱 오차가 가장 작은 자리(가중 등위 회귀, PAVA). 그다음 subgraph
//!    상자를 통째로 오른쪽으로 밀어 겹침을 푼다.

use std::collections::{HashMap, HashSet};

use crate::math::{max, min};
use crate::{Error, LINE_H, f1, lines_w, wrap_label};

/// 배치에 쓰는 점(노드 + 간선이 지나는 더미)의 상한.
pub const MAX_POINTS: usize = 12000;

const EDGE_SEP: f64 = 14.0;
const CLUSTER_PAD: f64 = 14.0;
const MARGIN: f64 = 8.0;
/// 세로 배치에서 subgraph 제목의 줄 너비.
const TITLE_WRAP_W: f64 = 264.0;

/// 그리는 방향.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Dir {
    /// 위 → 아래.
    #[default]
    Tb,
    Bt,
    Lr,
    Rl,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

impl Pt {
    pub const fn new(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }
}

/// 배치할 상자. `cluster` 는 들어 있는 subgraph 의 차례다.
#[derive(Clone, Debug)]
pub struct Node {
    pub w: f64,
    pub h: f64,
    pub cluster: Option<usize>,
}

/// 간선. `length` 는 1 이상(계층 2×length 만큼 떨어진다). `hidden` 은 배치에만 쓰고 그리지 않는다.
#[derive(Clone, Debug, Default)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub length: usize,
    pub label: Vec<String>,
    pub hidden: bool,
}

/// 간선 끝을 자르는 함수 — 상자 i(최종 좌표)의 가운데에서 그 점 쪽으로 간 선이 테두리와 만나는 점.
pub type Clip<'a> = &'a dyn Fn(usize, Rect, Pt) -> Pt;

/// 배치 입력. `node_sep` 은 이웃한 상자 사이, `rank_sep` 은 노드 계층 사이, `loop_out` 은 자기 간선 고리가 노드 끝보다 더 나가는 거리다.
#[derive(Clone, Default)]
pub struct Graph<'a> {
    pub dir: Dir,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// subgraph 의 제목.
    pub clusters: Vec<String>,
    pub node_sep: f64,
    pub rank_sep: f64,
    pub loop_out: f64,
    /// 없으면 [`clip_rect`].
    pub clip: Option<Clip<'a>>,
}

/// 배치된 상자(가운데 `c`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub c: Pt,
    pub w: f64,
    pub h: f64,
}

/// 배치된 간선. `pts` 는 원래 방향이고 양 끝은 상자 테두리다. 자기 간선(`own`)은 일곱 점의 고리, 숨은 자기 간선은 점이 없다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgePath {
    pub pts: Vec<Pt>,
    pub own: bool,
    pub label: Vec<String>,
    /// 라벨 가운데와 상자 크기.
    pub lc: Pt,
    pub lw: f64,
    pub lh: f64,
}

/// 배치된 subgraph 상자. 구성원이 없으면 `show` 가 거짓이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClusterBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub title: Vec<String>,
    pub show: bool,
}

/// 배치 결과(모든 것이 여백 8 부터 시작한다).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub w: f64,
    pub h: f64,
    pub nodes: Vec<Rect>,
    pub edges: Vec<EdgePath>,
    pub clusters: Vec<ClusterBox>,
}

/// 간선 라벨 상자(바탕 포함)의 크기.
pub fn label_size(lines: &[String]) -> (f64, f64) {
    (lines_w(lines) + 8.0, lines.len() as f64 * LINE_H + 4.0)
}

/// 그래프를 배치한다. 점 수가 [`MAX_POINTS`] 를 넘으면 오류다.
pub fn layout(g: &Graph) -> Result<Layout, Error> {
    let mut lg = Work::new(g);
    let rank = lg.ranks();
    lg.build(&rank)?;
    lg.order();
    lg.insert_self()?;
    lg.rank_axis();
    lg.position();
    Ok(lg.finish())
}

/// 배치용 점: 실제 노드, 간선 더미, 라벨 더미, subgraph 경계 더미.
#[derive(Default)]
struct Point {
    real: bool,
    label: bool,
    /// 자기 간선의 더미(노드 바로 오른쪽, 고리가 이 더미를 감싸고 라벨이 그 가운데).
    own: bool,
    /// 자기 간선 고리의 계층 축 반 높이.
    loop_dy: f64,
    border: bool,
    cluster: Option<usize>,
    /// 순서 축의 왼쪽·오른쪽 반 너비.
    lo: f64,
    ro: f64,
    /// 계층 축의 높이.
    hr: f64,
    rank: usize,
    order: usize,
    x: f64,
    ups: Vec<usize>,
    downs: Vec<usize>,
}

struct Work<'a, 'g> {
    g: &'a Graph<'g>,
    n: Vec<Point>,
    layers: Vec<Vec<usize>>,
    /// 간선마다 위 → 아래의 점 차례(자기 간선은 빔).
    chains: Vec<Vec<usize>>,
    rev: Vec<bool>,
    /// subgraph 수.
    nc: usize,
    c_order: Vec<f64>,
    /// 계층 축이 세로(TB·BT).
    vert: bool,
    /// 노드마다 자기 간선(그리는 것만, 원문 차례)과 그 더미.
    self_edges: Vec<Vec<usize>>,
    self_dummy: Vec<usize>,
    // 아래는 rank_axis 가 정한다
    /// 계층마다 띠 높이·가운데.
    band: Vec<f64>,
    y: Vec<f64>,
    /// subgraph 의 계층 범위(구성원이 없으면 `None`).
    span: Vec<Option<(usize, usize)>>,
    titles: Vec<Vec<String>>,
    /// 제목 띠 높이.
    title_h: Vec<f64>,
}

fn too_many() -> Error {
    Error::new(0, format!("그림이 너무 큼(배치 점이 {MAX_POINTS} 개를 넘음 — 노드·긴 화살표를 줄인다)"))
}

/// 순서 정하기에 쓰는 비교 — 열쇠에 NaN 은 없다(차례 수의 평균).
fn by(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

impl<'a, 'g> Work<'a, 'g> {
    fn new(g: &'a Graph<'g>) -> Self {
        let nc = g.clusters.len();
        Work {
            g,
            n: Vec::with_capacity(g.nodes.len()),
            layers: Vec::new(),
            chains: vec![Vec::new(); g.edges.len()],
            rev: reversed(g),
            nc,
            c_order: Vec::new(),
            vert: matches!(g.dir, Dir::Tb | Dir::Bt),
            self_edges: vec![Vec::new(); g.nodes.len()],
            self_dummy: vec![0; g.edges.len()],
            band: Vec::new(),
            y: Vec::new(),
            span: vec![None; nc],
            titles: vec![Vec::new(); nc],
            title_h: vec![0.0; nc],
        }
    }

    /// 배치에서의 위·아래 끝(거꾸로 센 간선은 뒤집어서).
    fn ends(&self, i: usize) -> (usize, usize) {
        let e = &self.g.edges[i];
        if self.rev[i] { (e.to, e.from) } else { (e.from, e.to) }
    }

    // ---- 2. 계층

    fn ranks(&self) -> Vec<usize> {
        let g = self.g;
        let n = g.nodes.len();
        let mut rank = vec![0i64; n];
        let mut ins = vec![0usize; n];
        let mut outs: Vec<Vec<(usize, i64)>> = vec![Vec::new(); n]; // (아래 끝, 최소 거리)
        for (i, e) in g.edges.iter().enumerate() {
            if e.from != e.to {
                let (a, b) = self.ends(i);
                ins[b] += 1;
                outs[a].push((b, 2 * e.length as i64));
            }
        }
        let mut left = ins.clone();
        let mut topo: Vec<usize> = (0..n).filter(|&v| left[v] == 0).collect();
        let mut head = 0;
        while head < topo.len() {
            let v = topo[head];
            head += 1;
            for &(b, len) in &outs[v] {
                rank[b] = rank[b].max(rank[v] + len);
                left[b] -= 1;
                if left[b] == 0 {
                    topo.push(b);
                }
            }
        }
        // 아래로 당기기: 나가는 간선이 더 많은 노드(들어오는 간선이 없으면 늘)를 가장 가까운 자식 쪽으로
        for &v in topo.iter().rev() {
            if ins[v] > 0 && outs[v].len() <= ins[v] {
                continue;
            }
            if let Some(hi) = outs[v].iter().map(|&(b, len)| rank[b] - len).min() {
                rank[v] = rank[v].max(hi);
            }
        }
        let lo = rank.iter().copied().min().unwrap_or(0);
        rank.into_iter().map(|r| (r - lo) as usize).collect()
    }

    // ---- 3. 더미

    fn add(&mut self, p: Point) -> usize {
        self.n.push(p);
        self.n.len() - 1
    }

    fn link(&mut self, a: usize, b: usize) {
        self.n[a].downs.push(b);
        self.n[b].ups.push(a);
    }

    /// 최종 너비·높이를 순서 축의 반 너비와 계층 축의 높이로.
    fn extent(&self, (w, h): (f64, f64)) -> (f64, f64) {
        if self.vert { (w / 2.0, h) } else { (h / 2.0, w) }
    }

    fn build(&mut self, rank: &[usize]) -> Result<(), Error> {
        let g = self.g;
        // 자기 간선은 순서를 정한 뒤 노드 바로 오른쪽에 더미를 끼운다(insert_self) — 여기서는 모아만 둔다
        for (i, e) in g.edges.iter().enumerate() {
            if e.from == e.to && !e.hidden {
                self.self_edges[e.from].push(i);
            }
        }
        for (v, nd) in g.nodes.iter().enumerate() {
            let (lo, hr) = self.extent((nd.w, nd.h));
            self.add(Point { real: true, cluster: nd.cluster, lo, ro: lo, hr, rank: rank[v], ..Point::default() });
        }
        for (i, e) in g.edges.iter().enumerate() {
            if e.from == e.to {
                continue;
            }
            let (a, b) = self.ends(i);
            let (ra, rb) = (rank[a], rank[b]);
            let cluster = g.nodes[a].cluster.filter(|_| g.nodes[a].cluster == g.nodes[b].cluster);
            let mid = ra + (rb - ra) / 2;
            let mut chain = vec![a];
            let mut prev = a;
            for r in ra + 1..rb {
                let mut d = Point { cluster, rank: r, ..Point::default() };
                if r == mid && !e.label.is_empty() {
                    d.label = true;
                    (d.lo, d.hr) = self.extent(label_size(&e.label));
                    d.ro = d.lo;
                }
                let id = self.add(d);
                self.link(prev, id);
                chain.push(id);
                prev = id;
            }
            self.link(prev, b);
            chain.push(b);
            self.chains[i] = chain;
            if self.n.len() > MAX_POINTS {
                return Err(too_many());
            }
        }
        // subgraph 경계 더미
        if self.nc > 0 {
            let mut span: Vec<Option<(usize, usize)>> = vec![None; self.nc];
            let mut has = HashSet::new();
            for p in &self.n {
                if let Some(c) = p.cluster {
                    widen(&mut span[c], p.rank);
                    has.insert((c, p.rank));
                }
            }
            for (c, s) in span.into_iter().enumerate() {
                let Some((lo, hi)) = s else { continue };
                for r in (lo..=hi).filter(|&r| !has.contains(&(c, r))) {
                    self.add(Point { border: true, cluster: Some(c), rank: r, ..Point::default() });
                }
            }
            if self.n.len() > MAX_POINTS {
                return Err(too_many());
            }
        }
        self.layers = vec![Vec::new(); rank.iter().copied().max().unwrap_or(0) + 1];
        Ok(())
    }

    // ---- 4. 순서

    fn order(&mut self) {
        // 초기 차례: 계층·선언 차례로 실제 노드에서 아래로 깊이 우선. 점이 많아도 스택이 넘치지 않게 직접 쌓는다
        let mut roots: Vec<usize> = (0..self.g.nodes.len()).collect();
        roots.sort_by_key(|&v| self.n[v].rank);
        roots.extend(0..self.n.len()); // 경계 더미
        let mut seen = vec![false; self.n.len()];
        let mut stack = Vec::new();
        for root in roots {
            stack.push(root);
            while let Some(v) = stack.pop() {
                if seen[v] {
                    continue;
                }
                seen[v] = true;
                self.layers[self.n[v].rank].push(v);
                stack.extend(self.n[v].downs.iter().rev());
            }
        }
        for r in 0..self.layers.len() {
            self.renumber(r);
        }
        self.cluster_order();
        for r in 0..self.layers.len() {
            self.group(r);
        }
        let mut best = self.layers.clone();
        let mut best_c = self.crossings();
        let mut best_co = self.c_order.clone();
        let mut stale = 0;
        for it in 0..24 {
            if best_c == 0 || stale >= 4 {
                break;
            }
            self.cluster_order();
            if it % 2 == 0 {
                for r in 1..self.layers.len() {
                    self.sort_layer(r, true);
                }
            } else {
                for r in (0..self.layers.len() - 1).rev() {
                    self.sort_layer(r, false);
                }
            }
            let c = self.crossings();
            if c < best_c {
                best.clone_from(&self.layers);
                best_c = c;
                best_co.clone_from(&self.c_order);
                stale = 0;
            } else {
                stale += 1;
            }
        }
        self.layers = best;
        for r in 0..self.layers.len() {
            self.renumber(r);
        }
        // 쓸기는 한쪽 끝 계층을 다시 묶지 않아 그 계층만 앞 반복의 subgraph 차례로 남을 수 있다 — 고른 차례를 만든 반복의 subgraph
        // 차례로 두 끝 계층을 다시 묶는다(어긋나면 상자가 겹친다)
        if self.nc > 0 {
            self.c_order = best_co;
            self.group(0);
            self.group(self.layers.len() - 1);
        }
    }

    fn renumber(&mut self, r: usize) {
        for (i, &v) in self.layers[r].iter().enumerate() {
            self.n[v].order = i;
        }
    }

    /// 계층 r 을 위(`up`) 또는 아래 계층 이웃의 무게중심으로 정렬한다. 이웃 없는 점은 자리를 지킨다.
    fn sort_layer(&mut self, r: usize, up: bool) {
        let mut slots = Vec::new();
        let mut keyed = Vec::new();
        for (i, &v) in self.layers[r].iter().enumerate() {
            let nb = if up { &self.n[v].ups } else { &self.n[v].downs };
            if !nb.is_empty() {
                let s = nb.iter().fold(0.0, |s, &u| s + self.n[u].order as f64);
                slots.push(i);
                keyed.push((s / nb.len() as f64, v));
            }
        }
        keyed.sort_by(|a, b| by(a.0, b.0));
        for (slot, (_, v)) in slots.into_iter().zip(keyed) {
            self.layers[r][slot] = v;
        }
        self.renumber(r);
        self.group(r);
    }

    /// subgraph 끼리의 차례 열쇠(구성원의 계층 안 상대 자리 평균) — 모든 계층에서 같은 차례로 둔다.
    fn cluster_order(&mut self) {
        let mut sum = vec![(0.0, 0.0); self.nc];
        if self.nc == 0 {
            return;
        }
        for l in &self.layers {
            for (i, &v) in l.iter().enumerate() {
                if let Some(c) = self.n[v].cluster {
                    sum[c].0 += (i + 1) as f64 / (l.len() + 1) as f64;
                    sum[c].1 += 1.0;
                }
            }
        }
        self.c_order = sum.into_iter().map(|(s, n)| if n > 0.0 { s / n } else { 0.0 }).collect();
    }

    /// 계층 r 에서 subgraph 구성원을 붙이고(덩이의 자리는 구성원 자리의 평균) subgraph 덩이들을 `c_order` 차례로 둔다.
    fn group(&mut self, r: usize) {
        if self.nc == 0 {
            return;
        }
        struct Block {
            c: Option<usize>,
            members: Vec<usize>,
            key: f64,
        }
        let mut blocks: Vec<Block> = Vec::new();
        let mut by_c: HashMap<usize, usize> = HashMap::new();
        for (i, &v) in self.layers[r].iter().enumerate() {
            let c = self.n[v].cluster;
            let at = match c {
                Some(c) => *by_c.entry(c).or_insert(blocks.len()),
                None => blocks.len(),
            };
            if at == blocks.len() {
                blocks.push(Block { c, members: Vec::new(), key: 0.0 });
            }
            blocks[at].members.push(v);
            blocks[at].key += i as f64;
        }
        if by_c.is_empty() {
            return;
        }
        for b in &mut blocks {
            b.key /= b.members.len() as f64;
        }
        blocks.sort_by(|a, b| by(a.key, b.key));
        let mut cbs: Vec<(usize, usize)> = blocks.iter().enumerate().filter_map(|(i, b)| b.c.map(|c| (c, i))).collect();
        cbs.sort_by(|a, b| by(self.c_order[a.0], self.c_order[b.0]).then(a.0.cmp(&b.0)));
        let mut next = cbs.into_iter();
        let mut out = Vec::with_capacity(self.layers[r].len());
        for i in 0..blocks.len() {
            let from = if blocks[i].c.is_some() { next.next().map_or(i, |(_, k)| k) } else { i };
            out.append(&mut blocks[from].members);
        }
        self.layers[r] = out;
        self.renumber(r);
    }

    /// 이웃 계층 사이 간선 조각의 교차 수(정렬 + 펜윅 트리, O(E log V)).
    fn crossings(&self) -> usize {
        let mut total = 0;
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let mut tree: Vec<usize> = Vec::new();
        for w in self.layers.windows(2) {
            pairs.clear();
            for &v in &w[0] {
                pairs.extend(self.n[v].downs.iter().map(|&d| (self.n[v].order, self.n[d].order)));
            }
            pairs.sort_unstable();
            tree.clear();
            tree.resize(w[1].len() + 2, 0);
            for (seen, p) in pairs.iter().enumerate() {
                // 지금까지 넣은 것 가운데 아래 끝이 p 보다 오른쪽인 수
                let mut i = p.1 + 1;
                let mut le = 0;
                while i > 0 {
                    le += tree[i];
                    i &= i - 1;
                }
                total += seen - le;
                i = p.1 + 1;
                while i < tree.len() {
                    tree[i] += 1;
                    i += i.isolate_lowest_one();
                }
            }
        }
        total
    }

    /// 자기 간선마다 더미를 노드 바로 오른쪽에 원문 차례로 끼운다. 더미는 라벨 크기를 갖고 고리가 감싼다. 같은 노드의 k 번째 고리는 앞
    /// 고리보다 더 멀리, 더 높게(반 높이 + 8k) 돌아 앞 고리의 라벨 위아래를 지난다.
    fn insert_self(&mut self) -> Result<(), Error> {
        if self.self_edges.iter().all(Vec::is_empty) {
            return Ok(());
        }
        let g = self.g;
        for r in 0..self.layers.len() {
            let mut out = Vec::with_capacity(self.layers[r].len());
            for v in std::mem::take(&mut self.layers[r]) {
                out.push(v);
                let own = self.self_edges.get_mut(v).map(std::mem::take).unwrap_or_default();
                if own.is_empty() {
                    continue;
                }
                let size = |ei: usize| Some(&g.edges[ei].label).filter(|l| !l.is_empty()).map(|l| label_size(l));
                let max_lh = own.iter().filter_map(|&ei| size(ei)).fold(0.0, |m, s| max(m, self.extent(s).1));
                let (cluster, rank) = (self.n[v].cluster, self.n[v].rank);
                let base = max(self.n[v].hr / 2.0 + g.loop_out, max_lh / 2.0 + 6.0);
                for (k, ei) in own.into_iter().enumerate() {
                    let mut d = Point { own: true, cluster, rank, lo: 5.0, ro: 5.0, ..Point::default() };
                    if let Some(s) = size(ei) {
                        d.label = true;
                        d.lo = self.extent(s).0;
                        d.ro = d.lo;
                    }
                    d.loop_dy = base + (8 * k) as f64;
                    d.hr = 2.0 * d.loop_dy + 4.0;
                    let id = self.add(d);
                    self.self_dummy[ei] = id;
                    out.push(id);
                }
            }
            self.layers[r] = out;
            self.renumber(r);
        }
        if self.n.len() > MAX_POINTS { Err(too_many()) } else { Ok(()) }
    }

    // ---- 5. 좌표

    /// 이웃한 두 점 a(왼쪽)·b 의 가운데 사이 최소 거리.
    fn sep(&self, a: usize, b: usize) -> f64 {
        let (na, nb) = (&self.n[a], &self.n[b]);
        let thin = |p: &Point| !p.real && !p.label;
        let mut gap = match (thin(na), thin(nb)) {
            (true, true) => EDGE_SEP,
            (false, false) => self.g.node_sep,
            _ => (EDGE_SEP + self.g.node_sep) / 2.0,
        };
        if na.cluster != nb.cluster {
            if na.cluster.is_some() {
                gap += CLUSTER_PAD;
            }
            if let Some(c) = nb.cluster {
                gap += CLUSTER_PAD;
                if !self.vert {
                    gap += self.title_h[c]; // LR·RL 은 subgraph 제목이 순서 축(위)에 선다
                }
            }
        }
        na.ro + nb.lo + gap
    }

    /// 간선 조각의 무게 — 긴 간선(더미끼리)을 곧게.
    fn weight(&self, a: usize, b: usize) -> f64 {
        match (self.n[a].real, self.n[b].real) {
            (false, false) => 8.0,
            (true, true) => 1.0,
            _ => 2.0,
        }
    }

    fn position(&mut self) {
        for r in 0..self.layers.len() {
            let mut x = 0.0;
            for i in 0..self.layers[r].len() {
                let v = self.layers[r][i];
                if i == 0 {
                    x = self.n[v].lo;
                } else {
                    x += self.sep(self.layers[r][i - 1], v);
                }
                self.n[v].x = x;
            }
        }
        // 간격은 자리와 무관하다 — 한 번만 잰다
        let offs: Vec<Vec<f64>> = self
            .layers
            .iter()
            .map(|l| {
                let mut at = 0.0;
                let rest = l.windows(2).map(|w| {
                    at += self.sep(w[0], w[1]);
                    at
                });
                std::iter::once(0.0).chain(rest).collect()
            })
            .collect();
        let nr = self.layers.len();
        for it in 0..12 {
            if it >= 9 {
                // 마지막은 위아래 이웃을 함께
                (0..nr).for_each(|r| self.place(r, &offs[r], true, true));
            } else if it % 2 == 0 {
                (1..nr).for_each(|r| self.place(r, &offs[r], true, false));
            } else {
                (0..nr - 1).rev().for_each(|r| self.place(r, &offs[r], false, true));
            }
        }
        self.unoverlap_clusters();
    }

    /// 계층 r 의 점을 이웃의 가중 평균 쪽으로, 간격을 지키며 제곱 오차가 가장 작게 놓는다(가중 PAVA).
    fn place(&mut self, r: usize, off: &[f64], up: bool, down: bool) {
        let l = &self.layers[r];
        let mut stack: Vec<(f64, f64, usize)> = Vec::with_capacity(l.len()); // (무게 합, 무게×자리 합, 점 수)
        for (i, &v) in l.iter().enumerate() {
            let p = &self.n[v];
            let (mut sw, mut swx) = (0.0, 0.0);
            let ups = if up { &p.ups[..] } else { &[] };
            let downs = if down { &p.downs[..] } else { &[] };
            for &u in ups.iter().chain(downs) {
                let w = self.weight(v, u);
                sw += w;
                swx += w * self.n[u].x;
            }
            let mut want = p.x;
            if p.own && i > 0 {
                // 자기 간선 더미는 왼쪽 이웃(노드 또는 앞 고리의 더미)에 붙는다
                want = self.n[l[i - 1]].x + (off[i] - off[i - 1]);
                sw = 4.0;
            } else if sw > 0.0 {
                want = swx / sw;
            } else {
                sw = 0.05; // 이웃 없는 점은 제자리를 약하게
            }
            let mut b = (sw, sw * (want - off[i]), 1);
            while let Some(&t) = stack.last()
                && t.1 / t.0 > b.1 / b.0
            {
                stack.pop();
                b = (b.0 + t.0, b.1 + t.1, b.2 + t.2);
            }
            stack.push(b);
        }
        let mut i = 0;
        for (sw, swt, n) in stack {
            let y = swt / sw;
            for _ in 0..n {
                self.n[self.layers[r][i]].x = y + off[i];
                i += 1;
            }
        }
    }

    /// subgraph 상자의 순서 축 범위(여백 포함). 경계 더미는 넣지 않는다.
    fn cbox(&self, c: usize) -> Option<(f64, f64)> {
        self.span[c]?;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in self.n.iter().filter(|p| p.cluster == Some(c) && !p.border) {
            lo = min(lo, p.x - p.lo);
            hi = max(hi, p.x + p.ro);
        }
        lo -= CLUSTER_PAD;
        hi += CLUSTER_PAD;
        if self.vert {
            let tw = lines_w(&self.titles[c]) + 16.0;
            if hi - lo < tw {
                let m = (lo + hi) / 2.0;
                (lo, hi) = (m - tw / 2.0, m + tw / 2.0);
            }
        } else {
            lo -= self.title_h[c];
        }
        Some((lo, hi))
    }

    /// subgraph 상자가 같은 계층의 다른 점·상자와 겹치지 않게 덩이(subgraph 통째, 또는 밖의 점 하나)를 오른쪽으로 민다.
    fn unoverlap_clusters(&mut self) {
        let nc = self.nc;
        if nc == 0 {
            return;
        }
        // 덩이 번호: subgraph 는 0…nc-1, 밖의 점은 nc + v
        let unit = |n: &[Point], v: usize| n[v].cluster.unwrap_or(nc + v);
        let mut range: Vec<Option<(f64, f64)>> = (0..nc).map(|c| self.cbox(c)).collect();
        range.extend(self.n.iter().map(|p| p.cluster.is_none().then_some((p.x - p.lo, p.x + p.ro))));
        let nu = range.len();
        let mut succ: Vec<Vec<(usize, f64)>> = vec![Vec::new(); nu];
        let mut indeg = vec![0usize; nu];
        let mut seen = HashSet::new();
        for l in &self.layers {
            for w in l.windows(2) {
                let (a, b) = (unit(&self.n, w[0]), unit(&self.n, w[1]));
                if a == b || range[a].is_none() || range[b].is_none() || !seen.insert((a, b)) {
                    continue;
                }
                let gap = if a >= nc && b >= nc { self.sep(w[0], w[1]) - self.n[w[0]].ro - self.n[w[1]].lo } else { 10.0 };
                succ[a].push((b, gap));
                indeg[b] += 1;
            }
        }
        let mut shift = vec![0.0; nu];
        let mut queue: Vec<usize> = (0..nu).filter(|&u| indeg[u] == 0).collect();
        let mut head = 0;
        while head < queue.len() {
            let a = queue[head];
            head += 1;
            for &(to, gap) in &succ[a] {
                if let (Some((_, hi)), Some((lo, _))) = (range[a], range[to]) {
                    let need = hi + shift[a] + gap - lo;
                    if need > shift[to] {
                        shift[to] = need;
                    }
                }
                indeg[to] -= 1;
                if indeg[to] == 0 {
                    queue.push(to);
                }
            }
        }
        // 순환이 있으면(있으면 안 된다) 남은 덩이는 밀지 않는다 — 겹칠 수는 있어도 끝난다
        for v in 0..self.n.len() {
            self.n[v].x += shift[unit(&self.n, v)];
        }
    }

    // ---- 계층 축 좌표(순서 축과 무관하다)

    fn set_title(&mut self, c: usize, width: f64) {
        let t = &self.g.clusters[c];
        if !t.is_empty() {
            self.titles[c] = wrap_label(t, width);
            self.title_h[c] = self.titles[c].len() as f64 * LINE_H + 4.0;
        }
    }

    /// 계층마다의 띠 높이·가운데 좌표, subgraph 의 계층 범위와 제목 줄을 정한다.
    fn rank_axis(&mut self) {
        let nr = self.layers.len();
        self.band = vec![0.0; nr];
        for p in &self.n {
            self.band[p.rank] = max(self.band[p.rank], p.hr);
            if let Some(c) = p.cluster.filter(|_| !p.border) {
                widen(&mut self.span[c], p.rank);
            }
        }
        if self.vert {
            (0..self.nc).for_each(|c| self.set_title(c, TITLE_WRAP_W));
        }
        let mut start = vec![0.0; nr + 1]; // 계층 r 앞에 더할 간격
        for c in 0..self.nc {
            let Some((lo, hi)) = self.span[c] else { continue };
            let (mut top, mut bot) = (CLUSTER_PAD, CLUSTER_PAD);
            match self.g.dir {
                Dir::Tb => top += self.title_h[c],
                Dir::Bt => bot += self.title_h[c],
                _ => {}
            }
            start[lo] = max(start[lo], top);
            start[hi + 1] = max(start[hi + 1], bot);
        }
        let band = &self.band;
        let mut y = Vec::with_capacity(nr);
        y.push(start[0] + band[0] / 2.0);
        for r in 1..nr {
            y.push(y[r - 1] + band[r - 1] / 2.0 + self.g.rank_sep / 2.0 + start[r] + band[r] / 2.0);
        }
        self.y = y;
        if !self.vert {
            for c in 0..self.nc {
                if let Some((lo, hi)) = self.span[c] {
                    let ext = self.y[hi] + self.band[hi] / 2.0 - self.y[lo] + self.band[lo] / 2.0 + 28.0;
                    self.set_title(c, max(ext - 16.0, 48.0));
                }
            }
        }
    }

    // ---- 마무리: 최종 좌표, 간선 점

    fn finish(mut self) -> Layout {
        let g = self.g;
        let to_final = |x: f64, y: f64| match g.dir {
            Dir::Tb => Pt::new(x, y),
            Dir::Bt => Pt::new(x, -y),
            Dir::Lr => Pt::new(y, x),
            Dir::Rl => Pt::new(-y, x),
        };
        let clip = |i: usize, b: Rect, to: Pt| match g.clip {
            Some(f) => f(i, b, to),
            None => clip_rect(b, to),
        };
        let at = |p: &Point| to_final(p.x, self.y[p.rank]);
        let nodes: Vec<Rect> = g.nodes.iter().zip(&self.n).map(|(n, p)| Rect { c: at(p), w: n.w, h: n.h }).collect();
        let mut clusters = Vec::with_capacity(self.nc);
        for c in 0..self.nc {
            let (Some((lo, hi)), Some((rlo, rhi))) = (self.cbox(c), self.span[c]) else {
                clusters.push(ClusterBox::default());
                continue;
            };
            let mut r0 = self.y[rlo] - self.band[rlo] / 2.0 - CLUSTER_PAD;
            let mut r1 = self.y[rhi] + self.band[rhi] / 2.0 + CLUSTER_PAD;
            match g.dir {
                Dir::Tb => r0 -= self.title_h[c],
                Dir::Bt => r1 += self.title_h[c],
                _ => {}
            }
            let (a, b) = (to_final(lo, r0), to_final(hi, r1));
            clusters.push(ClusterBox {
                x: min(a.x, b.x),
                y: min(a.y, b.y),
                w: (a.x - b.x).abs(),
                h: (a.y - b.y).abs(),
                title: std::mem::take(&mut self.titles[c]),
                show: true,
            });
        }
        let at = |p: &Point| to_final(p.x, self.y[p.rank]);
        let mut edges = Vec::with_capacity(g.edges.len());
        for (i, e) in g.edges.iter().enumerate() {
            if e.from == e.to && e.hidden {
                edges.push(EdgePath::default());
                continue;
            }
            let mut ep = EdgePath { label: e.label.clone(), ..EdgePath::default() };
            if !ep.label.is_empty() {
                (ep.lw, ep.lh) = label_size(&ep.label);
            }
            if e.from == e.to {
                // 고리: 노드 → 더미 위 → 더미 가운데(라벨) → 더미 아래 → 노드
                let (nv, d) = (&self.n[e.from], &self.n[self.self_dummy[i]]);
                let (y, dx, dy) = (self.y[nv.rank], d.x - nv.x, d.loop_dy);
                let (near, far) = (nv.x + dx * 2.0 / 3.0, nv.x + dx * 5.0 / 6.0);
                let up = [to_final(near, y - dy), to_final(far, y - dy)];
                let down = [to_final(far, y + dy), to_final(near, y + dy)];
                let n = nodes[e.from];
                ep.own = true;
                ep.lc = to_final(d.x, y);
                ep.pts = vec![clip(e.from, n, up[0]), up[0], up[1], ep.lc, down[0], down[1], clip(e.from, n, down[1])];
                edges.push(ep);
                continue;
            }
            let chain = &self.chains[i];
            let mut pts: Vec<Pt> = chain.iter().map(|&v| at(&self.n[v])).collect();
            if let Some(k) = chain.iter().rposition(|&v| self.n[v].label) {
                ep.lc = pts[k];
            }
            if self.rev[i] {
                pts.reverse();
            }
            let last = pts.len() - 1;
            pts[0] = clip(e.from, nodes[e.from], pts[1]);
            pts[last] = clip(e.to, nodes[e.to], pts[last - 1]);
            ep.pts = straighten(pts);
            edges.push(ep);
        }
        let mut out = Layout { w: 0.0, h: 0.0, nodes, edges, clusters };
        normalize(&mut out);
        out
    }
}

/// 범위를 r 까지 넓힌다.
fn widen(s: &mut Option<(usize, usize)>, r: usize) {
    *s = Some(s.map_or((r, r), |(lo, hi)| (lo.min(r), hi.max(r))));
}

/// 1. 순환 끊기 — 뒤로 가는 간선.
fn reversed(g: &Graph) -> Vec<bool> {
    let mut rev = vec![false; g.edges.len()];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); g.nodes.len()];
    for (i, e) in g.edges.iter().enumerate() {
        if e.from != e.to {
            out[e.from].push(i);
        }
    }
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        New,
        Open,
        Done,
    }
    let mut state = vec![State::New; g.nodes.len()];
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for root in 0..g.nodes.len() {
        if state[root] != State::New {
            continue;
        }
        state[root] = State::Open;
        stack.push((root, 0));
        while let Some((v, next)) = stack.last_mut() {
            let Some(&ei) = out[*v].get(*next) else {
                state[*v] = State::Done;
                stack.pop();
                continue;
            };
            *next += 1;
            let w = g.edges[ei].to;
            match state[w] {
                State::Open => rev[ei] = true,
                State::New => {
                    state[w] = State::Open;
                    stack.push((w, 0));
                }
                State::Done => {}
            }
        }
    }
    rev
}

/// 한 직선 위의 가운데 점을 뺀다(긴 간선의 곧은 더미 줄). 양 끝은 남긴다.
fn straighten(p: Vec<Pt>) -> Vec<Pt> {
    if p.len() < 3 {
        return p;
    }
    let mut out = vec![p[0]];
    let mut a = p[0];
    for w in p[1..].windows(2) {
        let (b, c) = (w[0], w[1]);
        let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        let dot = (b.x - a.x) * (c.x - b.x) + (b.y - a.y) * (c.y - b.y);
        if cross.abs() <= 0.5 * hyp(c.x - a.x, c.y - a.y) && dot >= 0.0 {
            continue; // b 는 a–c 선분 위(0.5 안)
        }
        out.push(b);
        a = b;
    }
    out.push(p[p.len() - 1]);
    out
}

/// 상자 가운데에서 `to` 쪽으로 간 선이 사각형 테두리와 만나는 점.
pub fn clip_rect(b: Rect, to: Pt) -> Pt {
    let (dx, dy) = (to.x - b.c.x, to.y - b.c.y);
    if dx == 0.0 && dy == 0.0 {
        return b.c;
    }
    let t = rect_t(b.w / 2.0, b.h / 2.0, dx, dy);
    Pt::new(b.c.x + dx * t, b.c.y + dy * t)
}

/// 가운데에서 (dx,dy) 방향의 반직선이 반 너비 hw·반 높이 hh 사각형 테두리와 만나는 t(둘 다 0 이면 무한대).
pub fn rect_t(hw: f64, hh: f64, dx: f64, dy: f64) -> f64 {
    let mut t = f64::INFINITY;
    if dx != 0.0 {
        t = min(t, hw / dx.abs());
    }
    if dy != 0.0 {
        t = min(t, hh / dy.abs());
    }
    t
}

/// 모든 것이 여백부터 시작하게 옮기고 전체 크기를 정한다.
fn normalize(l: &mut Layout) {
    let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
    let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |ax: f64, ay: f64, bx: f64, by: f64| {
        (x0, y0) = (min(x0, ax), min(y0, ay));
        (x1, y1) = (max(x1, bx), max(y1, by));
    };
    let mut around = |c: Pt, w: f64, h: f64| add(c.x - w, c.y - h, c.x + w, c.y + h);
    for n in &l.nodes {
        around(n.c, n.w / 2.0, n.h / 2.0);
    }
    for e in &l.edges {
        for &p in &e.pts {
            around(p, 5.0, 5.0);
        }
        if !e.label.is_empty() {
            around(e.lc, e.lw / 2.0, e.lh / 2.0);
        }
    }
    for c in l.clusters.iter().filter(|c| c.show) {
        add(c.x, c.y, c.x + c.w, c.y + c.h);
    }
    let (dx, dy) = (MARGIN - x0, MARGIN - y0);
    let shift = |p: &mut Pt| {
        p.x += dx;
        p.y += dy;
    };
    l.nodes.iter_mut().for_each(|n| shift(&mut n.c));
    for c in &mut l.clusters {
        c.x += dx;
        c.y += dy;
    }
    for e in &mut l.edges {
        e.pts.iter_mut().for_each(shift);
        shift(&mut e.lc);
    }
    l.w = (x1 - x0 + 2.0 * MARGIN).ceil();
    l.h = (y1 - y0 + 2.0 * MARGIN).ceil();
}

/// 점들을 지나는 B-스플라인(d3 curveBasis)의 SVG 경로. 두 점이면 직선이다. 점은 둘 이상이다.
pub fn basis(p: &[Pt]) -> String {
    let mut b = String::from("M");
    let mut put = |lead: &str, x: f64, y: f64| {
        b.push_str(lead);
        b.push_str(&f1(x));
        b.push(' ');
        b.push_str(&f1(y));
    };
    put("", p[0].x, p[0].y);
    let (mut a, mut c) = (p[0], p[1]);
    if p.len() == 2 {
        put(" L", c.x, c.y);
        return b;
    }
    put(" L", (5.0 * a.x + c.x) / 6.0, (5.0 * a.y + c.y) / 6.0);
    for &x in p[2..].iter().chain([&p[p.len() - 1]]) {
        put(" C", (2.0 * a.x + c.x) / 3.0, (2.0 * a.y + c.y) / 3.0);
        put(" ", (a.x + 2.0 * c.x) / 3.0, (a.y + 2.0 * c.y) / 3.0);
        put(" ", (a.x + 4.0 * c.x + x.x) / 6.0, (a.y + 4.0 * c.y + x.y) / 6.0);
        (a, c) = (c, x);
    }
    put(" L", c.x, c.y);
    b
}

/// √(x²+y²) — `f64::hypot` 과 끝자리가 다를 수 있어 원본의 식 그대로 둔다.
pub(crate) fn hyp(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}
