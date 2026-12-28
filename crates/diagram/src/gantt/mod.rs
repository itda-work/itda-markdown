//! mermaid 간트 차트(gantt)의 부분집합을 SVG 로 그린다. 왼쪽에 구역 이름, 시간 영역에 작업 막대, 아래에 시간 축이다.
//! todayMarker·topAxis·weekday·click 은 쓰지 않는다(경고). 오늘 선은 그리지 않는다.

mod date;
mod parse;
mod svg;
mod time;

use crate::{Diagram, Error, TextFn};
use date::{AxisFormat, AxisPart, DateFormat, Excludes, Step};
use time::Time;

/// 작업 수의 상한.
pub const MAX_TASKS: usize = 150;
pub const MAX_SECTIONS: usize = 30;
/// 날짜 범위의 상한(년).
pub const MAX_YEARS: i64 = 100;
/// 눈금 수의 상한. 제외 날짜 띠도 이만큼까지 그린다.
pub const MAX_TICKS: usize = 400;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    let (c, mut r) = parse::parse(src)?;
    let (svg, issues) = svg::draw(&c, &r.head)?;
    r.issues.extend(issues);
    Ok(r.head.finish(svg, r.issues))
}

#[derive(Debug, Default)]
struct Task {
    name: String,
    /// 참조에 쓰는 id(없으면 빈 글).
    id: String,
    done: bool,
    active: bool,
    crit: bool,
    milestone: bool,
    start: Time,
    /// 제외 날짜를 밀어낸 뒤의 끝.
    end: Time,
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
    date_format: DateFormat,
    axis_format: AxisFormat,
    /// axisFormat 줄(없으면 머리 줄).
    axis_line: usize,
    /// tickInterval 과 그 줄.
    tick: Option<(Step, usize)>,
    excludes: Excludes,
    tasks: Vec<Task>,
    sections: Vec<Section>,
}

impl Chart {
    /// SVG 로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다.
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        for p in &self.axis_format.parts {
            if let AxisPart::Text(s) = p {
                f("axisFormat", s, self.axis_line)?;
            }
        }
        for t in &self.tasks {
            f("작업 이름", &t.name, t.line)?;
            f("작업 id", &t.id, t.line)?;
        }
        for s in &self.sections {
            f("section 이름", &s.name, s.line)?;
        }
        Ok(())
    }

    /// 작업 전체의 시각 범위. 작업은 하나 이상이다.
    fn range(&self) -> (Time, Time) {
        let times = || self.tasks.iter().flat_map(|t| [t.start, t.end]);
        (times().min().unwrap_or_default(), times().max().unwrap_or_default())
    }

    /// 구역마다 작업이 있는지.
    fn used_sections(&self) -> Vec<bool> {
        let mut used = vec![false; self.sections.len()];
        for s in self.tasks.iter().filter_map(|t| t.section) {
            used[s] = true;
        }
        used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tasks(body: &str) -> Vec<Task> {
        parse::parse(format!("gantt\n{body}").as_bytes()).unwrap().0.tasks
    }

    fn day(year: i64, month: i64, day: i64) -> Time {
        Time::new(year, month, day, 0, 0)
    }

    /// gantt_test.go TestInclusiveEnd — dateFormat 의 최소 단위만큼 끝을 포함한다.
    #[test]
    fn inclusive_end() {
        assert_eq!(tasks("inclusiveEndDates\na :2026-01-05, 2026-01-09")[0].end, day(2026, 1, 10));
        assert_eq!(tasks("dateFormat YYYY-MM\ninclusiveEndDates\na :2026-01, 2026-02")[0].end, day(2026, 3, 1));
    }

    /// gantt_test.go TestAfterUntil — 여럿이면 가장 늦은 끝, 가장 이른 시작이다.
    #[test]
    fn after_until() {
        let t = tasks("a :a1, 2026-01-01, 2d\nb :b1, 2026-01-05, 2d\nc :c1, after a1 b1, 1d\nd :2026-01-01, until c1 b1");
        assert_eq!(t[2].start, day(2026, 1, 7));
        assert_eq!(t[3].end, day(2026, 1, 5));
    }

    /// gantt_test.go TestMilestone — 마름모는 시작과 끝의 가운데다.
    #[test]
    fn milestone_middle() {
        let t = &tasks("m :milestone, 2026-01-05, 4d")[0];
        assert!(t.milestone);
        assert_eq!(t.start.add(t.end.since(t.start) / 2), day(2026, 1, 7));
    }

    /// policy_test.go TestGateCoversAllText
    #[test]
    fn gate_covers_text() {
        let src = "gantt\nsection 값1\n값2 :2026-01-01, 1d\naxisFormat 값3";
        let (c, _) = super::parse::parse(src.as_bytes()).unwrap();
        crate::testkit::check_gate(super::render, src, |f| c.each_text(f));
    }
}
