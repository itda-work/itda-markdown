//! 간선을 그리는 종류가 함께 쓰는 모양 — 다각형, 화살촉, 간선 라벨, 줄 여럿인 글.

use crate::layered::{EdgePath, Pt, hyp};
use crate::svg::BASELINE;
use crate::{FONT_SIZE, LINE_H, Writer, f1};

/// 닫힌 다각형의 경로.
pub(crate) fn poly_path(ps: &[Pt]) -> String {
    let points: Vec<String> = ps.iter().map(|&p| p2(p)).collect();
    format!("M{} Z", points.join(" L"))
}

/// 좌표 둘.
pub(crate) fn p2(p: Pt) -> String {
    format!("{} {}", f1(p.x), f1(p.y))
}

/// `from` 쪽에서 온 선의 끝 `tip` 에 놓는 화살촉 삼각형(길이 `len`, 반 너비 `half`).
pub(crate) fn arrow_head(tip: Pt, from: Pt, len: f64, half: f64) -> String {
    let (mut dx, mut dy) = (tip.x - from.x, tip.y - from.y);
    let mut d = hyp(dx, dy);
    if d == 0.0 {
        (dx, dy, d) = (0.0, 1.0, 1.0);
    }
    let (ux, uy) = (dx / d, dy / d);
    let (bx, by) = (tip.x - ux * len, tip.y - uy * len);
    poly_path(&[tip, Pt::new(bx - uy * half, by + ux * half), Pt::new(bx + uy * half, by - ux * half)])
}

/// 선 끝을 화살촉 안쪽으로 당긴다. 짧은 선은 그대로.
pub(crate) fn pull_back(tip: Pt, from: Pt, by: f64) -> Pt {
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let d = hyp(dx, dy);
    if d <= by * 2.0 { tip } else { Pt::new(tip.x - dx / d * by, tip.y - dy / d * by) }
}

impl Writer {
    /// 위쪽 `top` 부터 줄들을 쓴다(여러 줄이면 줄마다 tspan). `anchor` 는 `text-anchor` 값이다.
    pub(crate) fn top_lines(&mut self, class: &str, x: f64, top: f64, lines: &[String], anchor: &str) {
        let size = f1(FONT_SIZE);
        if let [line] = lines {
            let (x, y) = (f1(x), f1(top + LINE_H / 2.0 + BASELINE));
            self.open("text", &[("class", class), ("x", &x), ("y", &y), ("text-anchor", anchor), ("font-size", &size)]);
            self.text(line);
        } else {
            self.open("text", &[("class", class), ("text-anchor", anchor), ("font-size", &size)]);
            for (i, line) in lines.iter().enumerate() {
                self.span(x, top + LINE_H * (i as f64 + 0.5) + BASELINE, line);
            }
        }
        self.close("text");
    }

    /// 가운데 `c` 에 줄들을 쓴다.
    pub(crate) fn center_lines(&mut self, class: &str, c: Pt, lines: &[String]) {
        self.top_lines(class, c.x, c.y - lines.len() as f64 * LINE_H / 2.0, lines, "middle");
    }

    /// 간선 라벨 묶음(바탕 상자와 글). 라벨이 하나도 없으면 묶음도 쓰지 않는다.
    pub(crate) fn edge_labels<'a>(&mut self, [group, back, text]: [&str; 3], edges: impl Iterator<Item = &'a EdgePath>) {
        let mut edges = edges.filter(|e| !e.label.is_empty()).peekable();
        if edges.peek().is_none() {
            return;
        }
        self.open("g", &[("class", group)]);
        for e in edges {
            self.round_rect(back, [e.lc.x - e.lw / 2.0, e.lc.y - e.lh / 2.0, e.lw, e.lh], 2.0);
            self.center_lines(text, e.lc, &e.label);
        }
        self.close("g");
    }
}
