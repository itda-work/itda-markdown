//! 클래스 상자의 크기를 정해 공통 배치에 넘기고, 관계 양끝의 수량 글을 놓는다.

use std::cmp::Ordering;

use super::{Chart, Class, Classifier, Member};
use crate::layered::{self, Dir, EdgePath, Layout, Pt};
use crate::math::{max, min};
use crate::{Error, FONT_SIZE, LINE_H, lines_w, text_w, wrap_label};

const NAME_WRAP: f64 = 260.0;
const MEMBER_WRAP: f64 = 320.0;
const LABEL_WRAP: f64 = 140.0;
pub(super) const PAD_X: f64 = 10.0;
/// 이름 칸의 위아래 여백(한쪽).
pub(super) const PAD_Y: f64 = 7.0;
/// 멤버 칸의 위아래 여백(한쪽).
pub(super) const SECTION_PAD: f64 = 5.0;
const EMPTY_SECTION: f64 = 12.0;
const MIN_W: f64 = 80.0;
/// 굵은 이름의 너비 어림 배수.
const BOLD: f64 = 1.1;
const NODE_SEP: f64 = 50.0;
const RANK_SEP: f64 = 56.0;
/// 자기 관계 고리가 상자 끝보다 더 나가는 거리.
const LOOP_OUT: f64 = 18.0;
/// 수량 글 상자와 계층 띠 사이.
const CARD_PAD: f64 = 3.0;
/// 같은 자리의 수량 글 상자 사이.
const CARD_GAP: f64 = 6.0;
/// 수량 글 상자와 관계 선 사이.
const CARD_SIDE: f64 = 5.0;
const MARGIN: f64 = 8.0;

/// 멤버 칸 하나 — 멤버마다의 줄과 분류자.
pub(super) type Section = Vec<(Vec<String>, Classifier)>;

pub(super) struct ClassBox {
    pub w: f64,
    pub h: f64,
    /// «주석» 줄.
    pub annotation: Vec<String>,
    pub name: Vec<String>,
    pub attrs: Section,
    pub methods: Section,
    pub name_h: f64,
    pub attrs_h: f64,
}

/// 놓은 수량 글.
pub(super) struct Card {
    pub text: String,
    pub c: Pt,
    pub w: f64,
    pub h: f64,
}

pub(super) struct Laid {
    pub w: f64,
    pub h: f64,
    pub boxes: Vec<ClassBox>,
    /// 상자의 가운데.
    pub at: Vec<Pt>,
    pub edges: Vec<EdgePath>,
    pub cards: Vec<Card>,
}

fn section(members: &[Member]) -> Section {
    members.iter().map(|m| (wrap_label(&m.text, MEMBER_WRAP), m.classifier)).collect()
}

fn section_h(s: &Section) -> f64 {
    let lines: usize = s.iter().map(|(l, _)| l.len()).sum();
    if lines == 0 { EMPTY_SECTION } else { lines as f64 * LINE_H + 2.0 * SECTION_PAD }
}

fn class_box(c: &Class) -> ClassBox {
    let title = if c.generic.is_empty() { c.name.clone() } else { format!("{}<{}>", c.name, c.generic) };
    let name = wrap_label(&title, NAME_WRAP);
    let annotation = c.annotation.as_ref().map_or_else(Vec::new, |a| wrap_label(&format!("«{}»", a.text), NAME_WRAP));
    let (attrs, methods) = (section(&c.attrs), section(&c.methods));
    let mut w = max(lines_w(&name) * BOLD, lines_w(&annotation));
    for (lines, _) in attrs.iter().chain(&methods) {
        w = max(w, lines_w(lines));
    }
    let name_h = (annotation.len() + name.len()) as f64 * LINE_H + 2.0 * PAD_Y;
    let attrs_h = section_h(&attrs);
    let h = (name_h + attrs_h + section_h(&methods)).ceil();
    ClassBox { w: max(w + 2.0 * PAD_X, MIN_W).ceil(), h, annotation, name, attrs, methods, name_h, attrs_h }
}

fn card_size(s: &str) -> (f64, f64) {
    ((text_w(s, FONT_SIZE) + 4.0).ceil(), LINE_H + 2.0)
}

/// 계층이 쌓이는 축. 세로 배치면 계층은 y, 순서는 x 다.
#[derive(Clone, Copy)]
struct Axis {
    vertical: bool,
}

impl Axis {
    /// (계층 축, 순서 축)의 값 — 점과 크기에 함께 쓴다.
    fn split(self, x: f64, y: f64) -> (f64, f64) {
        if self.vertical { (y, x) } else { (x, y) }
    }

    fn rank(self, p: Pt) -> f64 {
        self.split(p.x, p.y).0
    }

    fn point(self, rank: f64, cross: f64) -> Pt {
        let (x, y) = self.split(rank, cross);
        Pt::new(x, y)
    }
}

pub(super) fn layout(c: &Chart) -> Result<Laid, Error> {
    let axis = Axis { vertical: matches!(c.dir, Dir::Tb | Dir::Bt) };
    // 수량 글이 계층 사이에 들어가게 벌린다
    let cards = c.relations.iter().flat_map(|r| &r.cards).filter(|s| !s.is_empty());
    let extent = cards.fold(0.0, |e, s| {
        let (w, h) = card_size(s);
        max(e, axis.split(w, h).0)
    });
    let rank_sep = if extent > 0.0 { max(RANK_SEP, (4.0 * (extent + CARD_PAD) + 2.0).ceil()) } else { RANK_SEP };
    let boxes: Vec<ClassBox> = c.classes.iter().map(class_box).collect();
    let edges = c.relations.iter().map(|r| layered::Edge {
        from: r.from,
        to: r.to,
        length: 1,
        label: if r.label.is_empty() { Vec::new() } else { wrap_label(&r.label, LABEL_WRAP) },
        hidden: false,
    });
    let res = layered::layout(&layered::Graph {
        dir: c.dir,
        nodes: boxes.iter().map(|b| layered::Node { w: b.w, h: b.h, cluster: None }).collect(),
        edges: edges.collect(),
        clusters: Vec::new(),
        node_sep: NODE_SEP,
        rank_sep,
        loop_out: LOOP_OUT,
        clip: None,
    })?;
    let cards = if extent > 0.0 { place_cards(c, &res, axis) } else { Vec::new() };
    let at = res.nodes.iter().map(|n| n.c).collect();
    let mut l = Laid { w: res.w, h: res.h, boxes, at, edges: res.edges, cards };
    if extent > 0.0 {
        fit(&mut l);
    }
    Ok(l)
}

/// 수량 글이 붙는 계층마다 (가운데, 반 두께) — 그 계층에 놓인 상자·라벨·고리 가운데 가장 두꺼운 것.
fn bands(c: &Chart, l: &Layout, axis: Axis) -> Vec<(f64, f64)> {
    let ends = c.relations.iter().flat_map(|r| [(r.from, &r.cards[0]), (r.to, &r.cards[1])]);
    let mut centers: Vec<f64> = ends.filter(|(_, s)| !s.is_empty()).map(|(k, _)| axis.rank(l.nodes[k].c)).collect();
    centers.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    centers.dedup();
    let mut bands: Vec<(f64, f64)> = centers.into_iter().map(|c| (c, 0.0)).collect();
    let mut widen = |v: f64, half: &dyn Fn(f64) -> f64| {
        let from = bands.partition_point(|b| b.0 < v - 0.01);
        for b in bands[from..].iter_mut().take_while(|b| b.0 - v < 0.01).filter(|b| (v - b.0).abs() < 0.01) {
            b.1 = max(b.1, half(b.0));
        }
    };
    for n in &l.nodes {
        let half = axis.split(n.w, n.h).0 / 2.0;
        widen(axis.rank(n.c), &|_| half);
    }
    for e in &l.edges {
        if !e.label.is_empty() {
            let half = axis.split(e.lw, e.lh).0 / 2.0;
            widen(axis.rank(e.lc), &|_| half);
        }
        if e.own {
            let far = |center: f64| e.pts.iter().fold(0.0, |h, &p| max(h, (axis.rank(p) - center).abs() + 2.0));
            widen(axis.rank(e.lc), &far);
        }
    }
    bands
}

/// 수량 글 하나가 들어갈 자리.
struct Slot {
    /// 계층 띠의 가운데와 쪽(±1).
    key: (f64, f64),
    /// 바라는 순서 축의 가운데.
    want: f64,
    /// 계층 축 구간의 시작.
    rank: f64,
    card: usize,
}

/// 수량 글을 계층 띠 바로 밖, 관계 선 옆에 놓는다. 같은 띠·쪽의 글끼리는 순서 축으로 밀어 겹치지 않게 한다.
fn place_cards(c: &Chart, l: &Layout, axis: Axis) -> Vec<Card> {
    let bands = bands(c, l, axis);
    let mut cards: Vec<Card> = Vec::new();
    let mut slots: Vec<Slot> = Vec::new();
    for (r, e) in c.relations.iter().zip(&l.edges) {
        let n = e.pts.len();
        if n < 2 {
            continue;
        }
        let ends = [(r.from, e.pts[0], e.pts[1]), (r.to, e.pts[n - 1], e.pts[n - 2])];
        for ((node, p, q), text) in ends.into_iter().zip(&r.cards) {
            if text.is_empty() {
                continue;
            }
            let center = axis.rank(l.nodes[node].c);
            let (p, q) = (axis.split(p.x, p.y), axis.split(q.x, q.y));
            let sign = if q.0 < center { -1.0 } else { 1.0 };
            let half = bands[bands.partition_point(|b| b.0 < center)].1;
            let (w, h) = card_size(text);
            let (extent, breadth) = axis.split(w, h);
            let near = center + sign * half + sign * CARD_PAD;
            let far = near + sign * extent;
            // 계층 축 v 에서 선의 순서 축 자리
            let line = |v: f64| if q.0 == p.0 { p.1 } else { p.1 + (q.1 - p.1) * ((v - p.0) / (q.0 - p.0)) };
            let want = max(line(near), line(far)) + CARD_SIDE + breadth / 2.0;
            slots.push(Slot { key: (center, sign), want, rank: min(near, far), card: cards.len() });
            cards.push(Card { text: text.clone(), c: Pt::default(), w, h });
        }
    }
    // 같으면 관계 차례·왼끝 먼저(안정 정렬)
    slots.sort_by(|a, b| (a.key, a.want).partial_cmp(&(b.key, b.want)).unwrap_or(Ordering::Equal));
    let mut prev: Option<((f64, f64), f64)> = None;
    for s in &slots {
        let card = &mut cards[s.card];
        let (extent, breadth) = axis.split(card.w, card.h);
        let half = breadth / 2.0;
        let taken = prev.filter(|(key, _)| *key == s.key).map_or(f64::NEG_INFINITY, |(_, end)| end);
        let cross = max(s.want, taken + CARD_GAP + half);
        prev = Some((s.key, cross + half));
        card.c = axis.point(s.rank + extent / 2.0, cross);
    }
    cards
}

/// 수량 글까지 담게 모두 옮기고 크기를 다시 정한다.
fn fit(l: &mut Laid) {
    let (mut x0, mut y0, mut x1, mut y1) = (MARGIN, MARGIN, l.w - MARGIN, l.h - MARGIN);
    for c in &l.cards {
        (x0, y0) = (min(x0, c.c.x - c.w / 2.0), min(y0, c.c.y - c.h / 2.0));
        (x1, y1) = (max(x1, c.c.x + c.w / 2.0), max(y1, c.c.y + c.h / 2.0));
    }
    let (dx, dy) = (MARGIN - x0, MARGIN - y0);
    let points = l.at.iter_mut().chain(l.edges.iter_mut().flat_map(|e| e.pts.iter_mut().chain([&mut e.lc])));
    for p in points.chain(l.cards.iter_mut().map(|c| &mut c.c)) {
        p.x += dx;
        p.y += dy;
    }
    l.w = (x1 - x0 + 2.0 * MARGIN).ceil();
    l.h = (y1 - y0 + 2.0 * MARGIN).ceil();
}
