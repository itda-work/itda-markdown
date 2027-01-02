//! 타임라인·순서도·간트의 배치 성질 — 종류마다의 Go 시험 `TestLayoutProperties`(간트는 `TestExtremeDates` 까지)를 옮긴 것. 그린 SVG 만
//! 본다. 흐름도·ER·상태도·클래스도는 배치 결과를 함께 보므로 `src/<종류>/tests.rs` 에 있다. 끝의 두 시험은 무작위 원문이다.

mod common;

use common::{Area, El, Render, Rng, Svg, check_backed, check_inside, draws};
use diagram::{MAX_LABEL, MAX_SOURCE, classdiag, er, flowchart, gantt, sequence, state, timeline};

fn long(c: &str, rng: &mut Rng) -> String {
    c.repeat(1 + rng.below(MAX_LABEL))
}

/// 글자 줄의 어림 상자들.
fn texts<'a>(svg: &'a Svg, class: &'a str) -> impl Iterator<Item = Area> + 'a {
    svg.of(class).flat_map(|e| e.lines.iter().map(|(_, a)| *a))
}

/// 서로 겹치지 않는다.
fn apart(areas: &[Area], what: &str, src: &str) {
    for (i, a) in areas.iter().enumerate() {
        assert!(!areas[..i].iter().any(|b| a.overlaps(*b, 0.05)), "{what} 가 겹침 {a:?}\n{src}");
    }
}

fn position(svg: &Svg, f: impl Fn(&El) -> bool) -> Option<usize> {
    svg.els.iter().position(f)
}

fn last_position(svg: &Svg, f: impl Fn(&El) -> bool) -> Option<usize> {
    svg.els.iter().rposition(f)
}

/// 시기 상자는 한 줄에 등거리, 사건 상자는 제 열에 순서대로, 구역 머리는 제 시기들의 폭, 선은 모든 상자보다 먼저 그린다.
fn check_timeline(src: &str) {
    let svg = Svg::read(&draws(timeline::render, src));
    check_inside(&svg, src);
    let (line, rect) = (last_position(&svg, |e| e.tag == "line"), position(&svg, |e| e.tag == "rect"));
    assert!(line < rect, "선이 상자보다 나중에 그려짐\n{src}");
    for (i, e) in svg.els.iter().enumerate().filter(|(_, e)| e.is("tl-evn")) {
        let back = &svg.els[i - 1];
        assert!(back.is("tl-evn-bg") && back.area == e.area, "사건 상자 앞에 같은 자리의 바탕이 없음\n{src}");
    }
    let periods: Vec<Area> = svg.of("tl-per").map(|e| e.area).collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    for (i, p) in periods.iter().enumerate() {
        let (first, step) = (periods[0], periods.get(1).map_or(0.0, |q| q.0 - periods[0].0));
        assert!(near(p.1, first.1) && near(p.3, first.3) && near(p.2 - p.0, first.2 - first.0), "시기 상자의 크기가 다름\n{src}");
        assert!(near(p.0, first.0 + step * i as f64), "시기 상자의 간격이 다름\n{src}");
    }
    let events: Vec<Area> = svg.of("tl-evn").map(|e| e.area).collect();
    for p in &periods {
        let column: Vec<&Area> = events.iter().filter(|e| near(e.0, p.0)).collect();
        assert!(column.windows(2).all(|w| w[1].1 >= w[0].3 - 0.05), "사건 상자가 겹침\n{src}");
    }
    assert!(events.iter().all(|e| periods.iter().any(|p| near(e.0, p.0))), "사건 상자가 시기 열 밖\n{src}");
    let sections: Vec<Area> = svg.of("tl-sec").map(|e| e.area).collect();
    apart(&sections, "구역 머리", src);
    for s in &sections {
        assert!(near(s.1, sections[0].1) && near(s.3, sections[0].3), "구역 머리의 높이가 다름\n{src}");
        let own: Vec<&Area> = periods.iter().filter(|p| p.0 >= s.0 - 0.05 && p.2 <= s.2 + 0.05).collect();
        let fits = own.first().zip(own.last()).is_some_and(|(a, b)| (a.0 - s.0).abs() <= 0.05 && (b.2 - s.2).abs() <= 0.05);
        assert!(fits, "구역 머리의 폭이 제 시기들과 다름\n{src}");
    }
    for class in ["tl-per-t", "tl-evn-t", "tl-sec-t"] {
        apart(&texts(&svg, class).collect::<Vec<_>>(), class, src);
    }
}

#[test]
fn timelines() {
    let mut rng = Rng(2027);
    let mut ran = 0;
    for round in 0..80 {
        let mut b = String::from("timeline\n");
        match rng.below(4) {
            0 => b += &format!("title 제목 {round}\n"),
            1 => b += &format!("title 첫째 줄<br>둘째 줄 {round}\n"),
            2 => b += &format!("title {}\n", long("가", &mut rng)),
            _ => {}
        }
        for i in 0..1 + rng.below(8) {
            if i > 0 && rng.one_in(3) {
                let name = if rng.one_in(6) { long("가", &mut rng) } else { format!("구역 {i}") };
                b += &format!("section {name}\n");
            }
            b += &match rng.below(10) {
                0 => long("나", &mut rng),
                1 => format!("긴 이름 {}{i}", "word ".repeat(rng.below(20))),
                2 => format!("첫째<br>둘째{i}"),
                3 => format!("가<br><br>나{i}"),
                _ => format!("시기{i}"),
            };
            let events = match rng.below(12) {
                0 => timeline::MAX_EVENTS_PER_PERIOD,
                1 => 0,
                _ => rng.below(timeline::MAX_EVENTS_PER_PERIOD + 1),
            };
            for k in 0..events {
                b += " : ";
                b += &match rng.below(12) {
                    0 => long("다", &mut rng),
                    1 => format!("10:{}0 회의", k % 6),
                    2 => format!("첫째 줄<br>둘째 줄 {k}"),
                    _ => format!("사건{k}"),
                };
            }
            b += "\n";
        }
        if b.len() <= MAX_SOURCE {
            check_timeline(&b);
            ran += 1;
        }
    }
    assert!(ran >= 60, "원문 상한 때문에 {ran} 판만 그림");
    let many = |n: usize, item: fn(usize) -> String| format!("timeline\n{}", (0..n).map(item).collect::<String>());
    check_timeline(&many(timeline::MAX_PERIODS, |i| format!("{} : 사건\n", 2000 + i)));
    check_timeline(&many(timeline::MAX_SECTIONS, |i| format!("section 구역{i}\n{} : 사건\n{} : 사건\n", 2000 + i, 2100 + i)));
    check_timeline(&format!("timeline\n2026{}", " : 사건".repeat(timeline::MAX_EVENTS_PER_PERIOD)));
    check_timeline("timeline\n2026\n2027\n2028");
    let name = "가".repeat(MAX_LABEL);
    check_timeline(&format!("timeline\nsection {name}\n{name} : {name}\n2026 : 사건"));
}

/// 메시지는 원문 순서대로 내려가고, 글 상자끼리 겹치지 않으며, 묶음은 안의 메시지를 감싸고, 글 바탕은 선·막대·테두리를 덮는다.
fn check_sequence(src: &str) {
    let svg = Svg::read(&draws(sequence::render, src));
    check_inside(&svg, src);
    let lifes: Vec<f64> = svg.of("sq-life").map(|e| e.area.0).collect();
    assert!(!lifes.is_empty(), "{src}");
    let arrows: Vec<Area> = svg.of("sq-msg").filter(|e| e.tag == "line").map(|e| e.area).collect();
    assert!(arrows.iter().all(|a| a.1 == a.3), "메시지 선이 가로가 아님\n{src}");
    assert!(arrows.windows(2).all(|w| w[1].1 >= w[0].1 - 0.05), "메시지의 차례가 거꾸로\n{src}");

    let under = last_position(&svg, |e| ["sq-life", "sq-div", "sq-act", "sq-frame"].iter().any(|c| e.is(c)));
    let back = position(&svg, |e| e.is("sq-tbg"));
    assert!(back.is_none() || under < back, "글 바탕이 선·막대보다 먼저 그려짐\n{src}");
    let over_lines = ["sq-msg-t", "sq-sec-t"];
    check_backed(&svg, "sq-tbg", &over_lines, src);
    for (i, _) in svg.els.iter().enumerate().filter(|(_, e)| over_lines.iter().any(|c| e.is(c))) {
        assert!(i > 0 && svg.els[i - 1].is("sq-tbg"), "글자 앞에 바탕이 없음\n{src}");
    }

    let holders: Vec<Area> = svg.of("sq-tbg").chain(svg.of("sq-note")).map(|e| e.area).collect();
    apart(&holders, "글 바탕·메모", src);
    let lines: Vec<Area> = svg.els.iter().flat_map(|e| e.lines.iter().map(|(_, a)| *a)).collect();
    apart(&lines, "글자", src);

    let frames: Vec<Area> = svg.of("sq-frame").map(|e| e.area).collect();
    for t in texts(&svg, "sq-sec-t") {
        assert!(frames.iter().any(|f| f.contains(t, 0.05)), "조건 글이 묶음 밖\n{src}");
    }
    for f in &frames {
        for a in arrows.iter().filter(|a| f.1 <= a.1 && a.1 <= f.3) {
            assert!(a.0 >= f.0 - 0.05 && a.2 <= f.2 + 0.05, "메시지가 묶음 밖으로 나감\n{src}");
        }
        for g in frames.iter().filter(|g| f.overlaps(**g, 0.05)) {
            let within = |a: &Area, b: &Area| a.0 <= b.0 + 0.05 && a.2 >= b.2 - 0.05;
            assert!(within(f, g) || within(g, f), "묶음이 걸쳐 겹침\n{src}");
        }
    }
    for a in svg.of("sq-act").map(|e| e.area) {
        // 막대는 참여자의 생명선에서 겹친 만큼(폭의 반씩) 오른쪽이다
        let (x, w) = ((a.0 + a.2) / 2.0, a.2 - a.0);
        assert!(lifes.iter().any(|l| (x - l).abs() <= w * 3.0), "활성 막대가 생명선에서 멂\n{src}");
    }
}

fn random_sequence(rng: &mut Rng) -> String {
    fn message(rng: &mut Rng, k: usize) -> String {
        match rng.below(12) {
            0 => long("다", rng),
            1 => format!("{}{k}", "long message text ".repeat(rng.below(12))),
            2 => format!("첫째 줄<br>둘째 줄 {k}"),
            3 => String::new(),
            _ => format!("메시지{k}"),
        }
    }
    fn condition(rng: &mut Rng) -> String {
        match rng.below(6) {
            0 => format!("조건 {}", rng.below(100)),
            1 => "긴 조건 ".repeat(rng.below(20)),
            2 => "가".repeat(1 + rng.below(60)),
            _ => rng.pick(&["매번", "선택", "갈림", "병렬"]).into(),
        }
    }
    const ARROWS: [&str; 10] = ["->>", "-->>", "->", "-->", "-x", "--x", "-)", "--)", "<<->>", "<<-->>"];
    let mut b = String::from("sequenceDiagram\n");
    if rng.one_in(3) {
        b += "title 순서도\n";
    }
    let n = 1 + rng.below(8);
    for i in 0..n {
        b += &format!("{} P{i}", rng.pick(&["participant", "participant", "actor"]));
        if rng.one_in(4) {
            let name = match rng.below(6) {
                0 => long("가", rng),
                1 => format!("긴 이름 word {}{i}", "name ".repeat(rng.below(15))),
                2 => format!("첫째<br>둘째{i}"),
                3 => format!("가<br><br>나{i}"),
                4 => format!("별명#35;{i}"),
                _ => format!("참여자{i}"),
            };
            b += &format!(" as {name}");
        }
        b += "\n";
    }
    b += rng.pick(&["", "", "", "", "autonumber 10 5\n", "autonumber\n", "autonumber 90000 90\n", "autonumber 990 3\n"]);
    let mut open: Vec<&str> = Vec::new();
    let mut active = 0;
    if rng.one_in(3) {
        b += "activate P0\n";
        active += 1;
    }
    for k in 0..8 + rng.below(24) {
        match rng.below(15) {
            0 if open.len() < 4 => {
                let kind = rng.pick(&["loop", "opt", "alt", "par", "critical", "break", "rect"]);
                let text = if kind == "rect" { "rgb(1,2,3)".into() } else { condition(rng) };
                b += &format!("{kind} {text}\n");
                open.push(kind);
            }
            1 if !open.is_empty() => {
                let part = match open[open.len() - 1] {
                    "alt" => "else 나머지\n",
                    "par" => "and 함께\n",
                    "critical" => "option 대안\n",
                    _ => "",
                };
                if !part.is_empty() && rng.one_in(4) {
                    b += part;
                } else {
                    b += "end\n";
                    open.pop();
                }
            }
            2 | 3 => b += &format!("Note {} of P{}: {}\n", rng.pick(&["left", "right"]), rng.below(n), message(rng, k)),
            4 => {
                b += &format!("P0->>+P0: {}\n", message(rng, k));
                active += 1;
            }
            5 if active > 0 => {
                b += &format!("P0-->>-P0: {}\n", message(rng, k));
                active -= 1;
            }
            // 좁은 묶음 — 자기 메시지 하나만 감싼다
            6 if open.len() < 4 => {
                b += &format!("{} {}\nP0->>P0: {}\nend\n", rng.pick(&["loop", "opt", "par"]), condition(rng), message(rng, k));
            }
            7 => {
                let name = match rng.below(3) {
                    0 => "서버".into(),
                    1 => "가".repeat(1 + rng.below(120)),
                    _ => format!("rgb(1,2,3) {}", "무리 ".repeat(rng.below(30))),
                };
                b += &format!("box {name}\nparticipant Q{k}\nend\n");
                if rng.one_in(2) {
                    b += &format!("box {name}\nparticipant R{k}\nend\nQ{k}->>R{k}: {}\n", message(rng, k));
                }
            }
            _ => {
                b += &format!("P{}{}P{}: {}\n", rng.below(n), rng.pick(&ARROWS), rng.below(n), message(rng, k));
            }
        }
    }
    b += &"P0-->>-P0: 닫기\n".repeat(active);
    b + &"end\n".repeat(open.len())
}

#[test]
fn sequences() {
    let mut rng = Rng(2029);
    let mut ran = 0;
    for _ in 0..80 {
        let src = random_sequence(&mut rng);
        if src.len() <= MAX_SOURCE {
            check_sequence(&src);
            ran += 1;
        }
    }
    assert!(ran >= 70, "원문 상한 때문에 {ran} 판만 그림");
    let head = "sequenceDiagram\n";
    check_sequence(&format!("{head}{}", (0..sequence::MAX_ACTORS).map(|i| format!("P{i}->>P{i}: x\n")).collect::<String>()));
    let depth = sequence::MAX_DEPTH;
    check_sequence(&format!("{head}A->>B: x\n{}A->>B: 안\n{}", "loop 층\n".repeat(depth), "end\n".repeat(depth)));
    let name = "가".repeat(MAX_LABEL);
    for body in [
        "A->>B: x\nNote left of A: 왼쪽 끝 메모\nNote right of B: 오른쪽 끝 메모",
        "A->>A: 하나\nA->>A: 둘\nA-->>A: 셋",
        "participant A\nparticipant B",
        "A->>B: x\nloop\nend",
        &format!("participant A as {name}\nA->>B: {name}"),
        // sequence_test.go TestReviewR1 — 띠보다 긴 무리 이름, 큰 번호
        &format!("box {}\nparticipant A\nend\nA->>A: x", "가".repeat(100)),
        "autonumber 9999 33\nA->>A: x\nA->>A: y\nA->>A: z",
    ] {
        check_sequence(&format!("{head}{body}"));
    }
}

/// 구역 띠가 겹치지 않고, 작업 이름·구역 이름·축 라벨이 저마다 겹치지 않으며, 격자선이 축 라벨과 같은 수로 오른쪽으로 나아간다.
fn check_gantt(src: &str) {
    let svg = Svg::read(&draws(gantt::render, src));
    check_inside(&svg, src);
    apart(&svg.of("gt-band").map(|e| e.area).collect::<Vec<_>>(), "구역 띠", src);
    for class in ["gt-tname", "gt-sname", "gt-alab"] {
        apart(&texts(&svg, class).collect::<Vec<_>>(), class, src);
    }
    let grid: Vec<f64> = svg.of("gt-grid").map(|e| e.area.0).collect();
    assert_eq!(grid.len(), svg.of("gt-alab").count(), "격자선과 축 라벨의 수가 다름\n{src}");
    assert!(grid.windows(2).all(|w| w[0] < w[1]), "눈금이 나아가지 않음\n{src}");
}

#[test]
fn gantts() {
    let mut rng = Rng(2026);
    let mut ran = 0;
    for round in 0..60 {
        let mut b = String::from("gantt\ndateFormat YYYY-MM-DD\n");
        b += rng.pick(&["", "excludes weekends\n"]);
        if rng.one_in(3) {
            b += &format!("title 제목 {round}\n");
        }
        let (mut day, mut sections) = (rng.below(90), 0);
        for i in 0..2 + rng.below(gantt::MAX_TASKS - 2) {
            if i > 0 && sections < gantt::MAX_SECTIONS - 5 && rng.one_in(4) {
                let name = if rng.one_in(5) { long("가", &mut rng) } else { format!("구역 {i}") };
                b += &format!("section {name}\n");
                sections += 1;
            }
            day += rng.below(10);
            let name = match rng.below(8) {
                0 => long("나", &mut rng),
                1 => format!("긴 이름 {}{i}", "낱말 ".repeat(rng.below(30))),
                _ => format!("작업{i}"),
            };
            let date = format!("{}-{:02}-{:02}", 2026 + day / 336, day / 28 % 12 + 1, day % 28 + 1);
            b += &match rng.below(4) {
                0 => format!("{name} :done, {date}, {}d\n", 1 + rng.below(30)),
                1 => format!("{name} :crit, {date}, {}d\n", 1 + rng.below(30)),
                2 => format!("{name} :milestone, {date}, 0d\n"),
                _ => format!("{name} :{date}, {}d\n", 1 + rng.below(30)),
            };
        }
        if b.len() <= MAX_SOURCE {
            check_gantt(&b);
            ran += 1;
        }
    }
    assert!(ran >= 30, "원문 상한 때문에 {ran} 판만 그림");
}

/// TestExtremeDates — 1년부터 9999년, 1분부터 100년. 설정 줄은 어디에 두어도 결과가 같다.
#[test]
fn gantt_extreme_dates() {
    let mut rng = Rng(40_903);
    let (mut drew, mut failed) = (0, 0);
    for round in 0..300 {
        // 20판마다 100년 칸 둘에 긴 축 라벨을 둔다
        let boundary = round % 20 == 0;
        let year = if boundary { 100 * (1 + rng.below(98)) } else { 1 + rng.below(9999) };
        let (mo, d) = if boundary { (1, 1) } else { (1 + rng.below(12), 1 + rng.below(26)) };
        let (h, mi) = if boundary { (0, 0) } else { (rng.below(24), rng.below(60)) };
        let format = rng.pick(&["YYYY-MM-DD", "YYYY-MM-DD HH:mm", "YYYY/MM/DD", "YYYY.MM.DD", "YYYY-MM", "YYYY"]);
        let date = |d: usize| {
            let mut s = format.to_owned();
            for (key, v) in [("YYYY", format!("{year:04}")), ("MM", format!("{mo:02}")), ("DD", format!("{d:02}"))] {
                s = s.replace(key, &v);
            }
            s.replace("HH", &format!("{h:02}")).replace("mm", &format!("{mi:02}"))
        };
        let max = 100 * 525_960; // 100년(분)
        let tasks = if boundary { 1 } else { 1 + rng.below(6) };
        // 분 수를 로그에 고르게
        let minutes = if boundary { max } else { (max >> rng.below(26)).max(1) } / tasks;
        let mut length = |m: usize| match m {
            1_051_920.. => format!("{}y", m / 525_960),
            86_400.. if rng.one_in(2) => format!("{}M", m / 43_830),
            20_160.. if rng.one_in(2) => format!("{}w", m / 10_080),
            1440.. => format!("{}d", m / 1440),
            60.. => format!("{}h", m / 60),
            _ => format!("{}m", m.max(1)),
        };
        let (len, quarter) = (length(minutes), length(minutes / 4));

        let mut settings = vec![format!("dateFormat {format}")];
        let axis = rng.pick(&["", "%Y-%m-%d", "%Y", "%y.%m", "%H:%M", "%d일 %H시", "%m월 %d일", "LONG"]);
        if boundary || axis == "LONG" {
            settings.push(format!("axisFormat {} %Y", "가".repeat(100 + rng.below(101))));
        } else if !axis.is_empty() {
            settings.push(format!("axisFormat {axis}"));
        }
        if !boundary {
            if rng.one_in(3) {
                settings.push(format!("tickInterval {}{}", (1000 >> rng.below(10)).max(1), rng.pick(&["day", "week", "month"])));
            }
            let excludes = rng.pick(&["", "weekends", "friday", "monday, saturday", "DATE", "weekends, tuesday, DATE"]);
            if !excludes.is_empty() {
                settings.push(format!("excludes {}", excludes.replace("DATE", &date(d + 2))));
            }
        }
        let mut body = vec![format!("작업0 :{}a0, {}, {len}", rng.pick(&["", "done, ", "active, ", "crit, "]), date(d))];
        for k in 1..tasks {
            if k % 3 == 0 && rng.one_in(2) {
                body.push(format!("section 구역 {k}"));
            }
            let before = k - 1;
            match rng.below(4) {
                0 => body.push(format!("작업{k} :done, a{k}, after a{before}, {len}")),
                1 => body.push(format!("작업{k} :a{k}, after a0 a{before}, {len}")),
                2 => body.extend([format!("작업{k} :a{k}, after a{before}, {len}"), format!("이음{k} :{quarter}")]),
                _ => body.push(format!("점{k} :milestone, a{k}, after a{before}, 0d")),
            }
        }
        if tasks > 1 && rng.one_in(2) {
            body.push(format!("마감 :{}, until a1 a{}", date(d), tasks - 1));
        }
        let front = format!("gantt\n{}\n{}", settings.join("\n"), body.join("\n"));
        let mut mixed = body;
        for s in settings {
            mixed.insert(rng.below(mixed.len() + 1), s);
        }
        let src = format!("gantt\n{}", mixed.join("\n"));
        match (gantt::render(src.as_bytes()), gantt::render(front.as_bytes())) {
            (Ok(a), Ok(b)) => {
                assert!(a.svg == b.svg, "설정 줄의 자리에 따라 그림이 다름\n{src}\n{front}");
                assert!(a.svg.matches("gt-grid").count() <= gantt::MAX_TICKS, "{src}");
                check_gantt(&src);
                drew += 1;
            }
            (Err(a), Err(b)) => {
                assert_eq!(a.msg, b.msg, "{src}\n{front}");
                failed += 1;
            }
            (a, b) => panic!("설정 줄의 자리에 따라 성패가 다름 {:?} {:?}\n{src}\n{front}", a.err(), b.err()),
        }
    }
    assert!(drew >= 150 && failed > 0, "표본이 모자람: 그림 {drew}·오류 {failed}");
}

const SOURCES: [(Render, &str); 7] = [
    (
        flowchart::render,
        "flowchart LR\naccTitle: §\nsubgraph s [\"§\"]\nA[\"§\"] -->|§| B(§)\nend\nB -. § .-> B & C{{x}}\nstyle A fill:#fff\n%% 끝",
    ),
    (timeline::render, "timeline\ntitle §\naccDescr {\n§\n}\nsection §\n2026 : § : 사건<br>둘\n2027\n  : §"),
    (
        sequence::render,
        "sequenceDiagram\nautonumber 3 2\nparticipant A as §\nbox rgb(1,2,3) §\nactor B\nend\nA->>+B: §\nloop §\nNote over A,B: §\nend\nB--x-A: §",
    ),
    (er::render, "erDiagram\ndirection LR\nA[\"§\"] {\n  int(1) a PK, FK \"§\"\n}\nA ||--o{ B : \"§\"\nB }|..|| B : r"),
    (
        state::render,
        "stateDiagram-v2\n[*] --> A\nstate \"§\" as B {\nC --> D : §\n}\nA --> C : §\nstate F <<fork>>\nA : §\nD --> [*]",
    ),
    (
        classdiag::render,
        "classDiagram\nclass A~T~ {\n<<interface>>\n+§ List~int~\n+f(§) bool*\n}\nA \"§\" <|--o \"1\" B : §\nB : +x$",
    ),
    (
        gantt::render,
        "gantt\ntitle §\ndateFormat YYYY-MM-DD HH:mm\naxisFormat %m-%d\nexcludes weekends\nsection §\n§ :crit, a, 2026-01-01 09:00, 3d\n둘 :after a, 2w",
    ),
];

/// TestRandomXMLValid — 위험한 글자를 섞은 값은 받지 않거나, 그리면 XML 로 읽힌다.
#[test]
fn risky_characters() {
    let mut rng = Rng(1172);
    let risky: Vec<char> =
        "\0\u{1}\u{8}\u{B}\u{C}\u{1F}\u{7F}\u{85}\u{D7FF}\u{E000}\u{FFFD}\u{FFFE}\u{FFFF}\u{10000}\u{10FFFF}<&\"'a가"
            .chars()
            .collect();
    for (render, template) in SOURCES {
        let mut drawn = 0;
        for _ in 0..1000 {
            let mut src = String::new();
            if rng.one_in(2) {
                src += &format!("---\ntitle: \"\\U{:08X}\"\n---\n", risky[rng.below(risky.len())] as u32);
            }
            for (i, part) in template.split('§').enumerate() {
                if i > 0 {
                    // 대부분은 평범한 글자로 두어 그려지는 판을 남긴다
                    let c = risky[rng.below(risky.len())];
                    src += &match rng.below(12) {
                        0 => format!("#{};", c as u32),
                        1 => c.to_string(),
                        _ => "가".into(),
                    };
                }
                src += part;
            }
            if let Ok(d) = render(src.as_bytes()) {
                Svg::read(&d.svg);
                assert!(!d.caption.chars().any(|c| c < ' ' || c == '\u{FFFE}' || c == '\u{FFFF}'), "{src:?}");
                drawn += 1;
            }
        }
        assert!((40..1000).contains(&drawn), "그린 그림 {drawn} 개\n{template}");
    }
}

/// FuzzRender — 어떤 원문에도 패닉하지 않고, 그리면 허용 목록 안의 SVG 다.
#[test]
fn mutated_sources() {
    let mut rng = Rng(11);
    let bits: Vec<&[u8]> =
        "\n|:|;|#|%%|---|-->|{|}|[|]|(|)|\"|~|<br>|\t|end|:::|<<|#35;|가|0|99999999999|  |,|&|\\|direction|accDescr {"
            .split('|')
            .map(str::as_bytes)
            .chain([&b"|"[..], b"\xFF", b"\xED\xA0\x80", b"\0"])
            .collect();
    for (render, template) in SOURCES {
        let base = template.replace('§', "글 a");
        for _ in 0..2000 {
            let mut src = base.clone().into_bytes();
            for _ in 0..1 + rng.below(4) {
                let at = rng.below(src.len() + 1);
                let cut = rng.below(4).min(src.len() - at);
                let new: &[u8] = if rng.one_in(3) { b"" } else { rng.pick(&bits) };
                src.splice(at..at + cut, new.iter().copied());
            }
            if let Ok(d) = render(&src) {
                Svg::read(&d.svg);
            }
        }
    }
}

/// Go 판의 `FuzzRender` 가 찾아낸 흐름도 원문 — 패닉하지 않고, 그리면 허용 목록 안의 SVG 이며 두 번 그려도 같다.
#[test]
fn sources_found_by_fuzzing() {
    for src in ["flowchart\n0-->|\u{ffff}|0".as_bytes(), b"flowchart\n0{{\xa8}}"] {
        if let Ok(d) = flowchart::render(src) {
            Svg::read(&d.svg);
            assert!(flowchart::render(src).is_ok_and(|again| again.svg == d.svg));
        }
    }
}
