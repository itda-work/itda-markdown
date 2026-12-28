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

    /// gantt_test.go TestReviewR1 — inclusiveEndDates 는 꼴의 가장 작은 단위(분)만큼이고, 뒤 작업은 그 끝에서 시작한다.
    #[test]
    fn inclusive_minutes() {
        let t = tasks("dateFormat YYYY-MM-DD HH:mm\ninclusiveEndDates\na :2026-01-01 09:00, 2026-01-01 09:30\nb :1h");
        assert_eq!((t[0].end, t[1].start), (Time::new(2026, 1, 1, 9, 31), Time::new(2026, 1, 1, 9, 31)));
    }

    /// gantt_test.go TestReviewR2 — 요일 이름만 적은 제외도 끝을 민다.
    #[test]
    fn excluded_weekdays() {
        for (head, end) in [
            ("excludes friday\n", 11),
            ("excludes tuesday, friday\n", 12),
            ("excludes tuesday\nexcludes friday\n", 12),
            ("excludes Friday\n", 11),
            ("", 10),
        ] {
            assert_eq!(tasks(&format!("{head}a :2026-01-05, 5d"))[0].end, day(2026, 1, end), "{head:?}");
        }
    }

    /// 0001-01-01 부터의 날 수 — 구현의 달력(`time::days`)과 따로 센다.
    fn day_number(year: i64, month: usize, day: i64) -> i64 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][month - 1] + i64::from(leap && month > 2);
        let y = year - 1;
        365 * y + y / 4 - y / 100 + y / 400 + before + day - 1
    }

    /// gantt_test.go TestReviewR2 — 1970년에서 먼 해에도 2주 눈금은 짝수 주의 일요일에 선다.
    #[test]
    fn even_weeks() {
        let epoch = day_number(1969, 12, 28);
        for year in ["1500", "0001", "2500", "9999", "1969", "2026"] {
            for head in ["tickInterval 2week\n", ""] {
                let src = format!("gantt\n{head}a :{year}-01-05, 12w");
                let svg = crate::testkit::Svg::read(&render(src.as_bytes()).unwrap().svg);
                let labels = svg.of("gt-alab").flat_map(|e| e.lines.iter().map(|(t, _)| t.clone()));
                let ticks: Vec<i64> = labels
                    .map(|t| {
                        let n: Vec<i64> = t.split('-').map(|n| n.parse().unwrap()).collect();
                        day_number(n[0], n[1] as usize, n[2])
                    })
                    .collect();
                assert!(ticks.len() >= 2, "{src}: 눈금 {} 개", ticks.len());
                assert!(ticks.iter().all(|t| (t - epoch).rem_euclid(14) == 0), "{src}: 짝수 주의 일요일이 아님 {ticks:?}");
                assert!(ticks.windows(2).all(|w| w[1] - w[0] == 14), "{src}: 간격이 2주가 아님 {ticks:?}");
            }
        }
    }

    /// gantt_test.go TestReviewR2 — 0년의 after 도 가장 늦은 끝에서 시작한다.
    #[test]
    fn after_in_year_zero() {
        let t = tasks(
            "a :a, 0000-01-01, 1d\nb :after a, 1d\nc :c, 0000-12-30, 1d\nd :d, 0000-06-01, 1d\ne :after d c, 1d\n\
             f :f, 0000-12-31, 2d\ng :after d f, 1d\nh :after d, 1d",
        );
        let starts = [1, 4, 6, 7].map(|i| t[i].start);
        assert_eq!(starts, [day(0, 1, 2), day(0, 12, 31), day(1, 1, 2), day(0, 6, 2)]);
    }

    /// gantt_test.go TestReviewR3 — 설정 줄은 작업의 앞뒤 어디에 있어도 같은 끝과 같은 그림을 낸다.
    #[test]
    fn settings_anywhere() {
        const A: &str = "a :2026-01-05, 5d\n";
        const CHAIN: &str = "a :a1, 2026-01-01, 2d\nb :b1, after a1, 3d\n";
        let times = |body: &str| tasks(body).iter().map(|t| (t.start, t.end)).collect::<Vec<_>>();
        let svg = |body: &str| render(format!("gantt\n{body}").as_bytes()).unwrap().svg;
        for (front, back, at, want) in [
            (format!("excludes friday\n{A}"), format!("{A}excludes friday"), 1, day(2026, 1, 11)),
            (
                "inclusiveEndDates\na :2026-01-05, 2026-01-10".into(),
                "a :2026-01-05, 2026-01-10\ninclusiveEndDates".into(),
                1,
                day(2026, 1, 11),
            ),
            (
                format!("excludes tuesday\nexcludes friday\n{A}b :3d\nc :3d"),
                format!("{A}excludes tuesday\nb :3d\nexcludes friday\nc :3d"),
                1,
                day(2026, 1, 12),
            ),
            (
                "dateFormat YYYY/MM/DD\na :2026/01/05, 5d".into(),
                "a :2026/01/05, 5d\ndateFormat YYYY/MM/DD".into(),
                1,
                day(2026, 1, 10),
            ),
            // b 의 시작은 밀린 a 의 끝이다
            (
                format!("dateFormat YYYY-MM-DD\nexcludes weekends\n{CHAIN}"),
                format!("{CHAIN}excludes weekends\ndateFormat YYYY-MM-DD"),
                2,
                day(2026, 1, 5),
            ),
        ] {
            let got = times(&back);
            assert_eq!(if at == 1 { got[0].1 } else { got[1].0 }, want, "{back}");
            assert_eq!(times(&front), got, "{back}");
            assert_eq!(svg(&front), svg(&back), "{back}");
        }
    }

    /// policy_test.go TestGateCoversAllText
    #[test]
    fn gate_covers_text() {
        let src = "gantt\nsection 값1\n값2 :2026-01-01, 1d\naxisFormat 값3";
        let (c, _) = super::parse::parse(src.as_bytes()).unwrap();
        crate::testkit::check_gate(super::render, src, |f| c.each_text(f));
    }
}
