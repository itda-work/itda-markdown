//! mermaid 타임라인(timeline)의 부분집합을 SVG 로 그린다. 시기는 위의 행, 사건은 시간축 아래에 쌓이는 상자이고 구역은 시기 위의 띠다.
//! 세로 방향(`timeline TD`)은 그리지 않는다.

mod parse;
mod svg;

use crate::{Diagram, Error, TextFn};

/// 시기 수의 상한.
pub const MAX_PERIODS: usize = 60;
/// 사건 합계의 상한.
pub const MAX_EVENTS: usize = 300;
/// 시기 하나의 사건 수 상한.
pub const MAX_EVENTS_PER_PERIOD: usize = 20;
pub const MAX_SECTIONS: usize = 20;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    let (c, r) = parse::parse(src)?;
    let svg = svg::draw(&c, &r.head);
    Ok(r.head.finish(svg, r.issues))
}

#[derive(Debug)]
struct Period {
    name: String,
    /// 사건 글과 그 줄(이어 쓴 사건은 시기의 줄과 다르다).
    events: Vec<(String, usize)>,
    /// 들어 있는 구역의 차례.
    section: Option<usize>,
    line: usize,
}

#[derive(Debug)]
struct Section {
    name: String,
    line: usize,
}

#[derive(Debug, Default)]
struct Chart {
    periods: Vec<Period>,
    sections: Vec<Section>,
}

impl Chart {
    /// 시기가 든 구역마다 참.
    fn used_sections(&self) -> Vec<bool> {
        let mut used = vec![false; self.sections.len()];
        for s in self.periods.iter().filter_map(|p| p.section) {
            used[s] = true;
        }
        used
    }

    /// SVG 로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다.
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        for p in &self.periods {
            f("시기", &p.name, p.line)?;
            for (text, line) in &p.events {
                f("사건", text, *line)?;
            }
        }
        self.sections.iter().try_for_each(|s| f("section 이름", &s.name, s.line))
    }
}

#[cfg(test)]
mod tests {
    /// policy_test.go TestGateCoversAllText
    #[test]
    fn gate_covers_text() {
        let src = "timeline\nsection 값1\n값2 : 값3 : 값4";
        let (c, _) = super::parse::parse(src.as_bytes()).unwrap();
        crate::testkit::check_gate(super::render, src, |f| c.each_text(f));
    }
}
