//! 간트 읽기 — 두 단계다. 먼저 줄을 차례로 훑어 설정을 정하고 작업은 구조(이름·태그·id·구역)만 읽는다. 그다음 마지막 설정으로 제외
//! 낱말을 가리고 작업의 날짜를 차례로 셈한다. 그래서 설정 줄이 작업 뒤에 와도 그림 전체에 듣는다.
//!
//! ```text
//! 머리 줄   gantt
//! 설정      dateFormat … · axisFormat … · tickInterval … · excludes … · inclusiveEndDates
//! 제목      title 글
//! 구역      section 이름
//! 작업      이름 : [태그…,] [id,] 시작, 끝 — 태그(active·done·crit·milestone)를 뺀 개수로 읽는다:
//!           1개 = 끝(시작은 바로 앞 작업의 끝), 2개 = 시작·끝, 3개 = id·시작·끝
//! 시작      날짜(dateFormat) · after id [id…](가장 늦은 끝)
//! 끝        날짜 · 기간(정수 + y·M·w·d·h·m·s·ms) · until id [id…](가장 이른 시작)
//! 접근성    accTitle: 글 · accDescr: 글 · accDescr { … }
//! 무시      todayMarker · topAxis · weekday · click · %%{…}%%
//! ```

use std::collections::HashMap;

use super::date::{AxisFormat, DateFormat, Duration, Step, WEEKDAYS};
use super::time::{HOUR, Time};
use super::{Chart, MAX_SECTIONS, MAX_TASKS, MAX_YEARS, Section, Task};
use crate::reader::{BLANK, Reader, chop_cr, need_header, source, split_word};
use crate::unicode::{equal_fold, lower_eq};
use crate::{Error, Issue, acc_line, clip, encode_entities, entity_tokens, gate, one_line, quote, style_cut};

/// 날짜를 셈하기 전의 작업 값.
struct Times {
    /// 시작(없으면 앞 작업의 끝).
    start: Option<String>,
    end: String,
}

#[derive(Default)]
struct Parser {
    r: Reader,
    c: Chart,
    /// 머리 줄.
    header: Option<usize>,
    saw_date_format: bool,
    axis_line: Option<usize>,
    inclusive: bool,
    /// excludes 줄마다의 낱말들.
    excludes: Vec<(Vec<String>, usize)>,
    by_id: HashMap<String, usize>,
    /// 작업마다의 값.
    times: Vec<Times>,
}

pub(super) fn parse(src: &[u8]) -> Result<(Chart, Reader), Error> {
    let mut p = Parser::default();
    p.read(&source(src)?)?;
    // 출력 관문 — 본문 오류가 먼저다
    gate(|f| {
        p.r.head.each_text(f)?;
        p.c.each_text(f)
    })?;
    Ok((p.c, p.r))
}

impl Parser {
    fn read(&mut self, src: &str) -> Result<(), Error> {
        let lines: Vec<&str> = src.split('\n').collect();
        let start = self.r.frontmatter(&lines)?;
        for (i, line) in lines.iter().enumerate().skip(start) {
            self.r.line = i + 1;
            self.r.no_control(line)?;
            self.r.no_odd(line, self.r.in_acc())?;
            if self.r.comment(line)? {
                continue;
            }
            if self.r.in_acc() {
                // 블록 글은 줄 끝 빈칸까지 값이다
                self.r.acc_body(&encode_entities(chop_cr(line).trim_start_matches(BLANK)))?;
                continue;
            }
            let t = line.trim();
            if !t.is_empty() {
                self.statement(t, line)?;
            }
        }
        self.r.acc_end()?;
        need_header(self.header.is_some())?;
        self.c.axis_line = self.axis_line.or(self.header).unwrap_or(0);

        let dated = self.resolve_excludes()?;
        // Mermaid 는 그 꼴로 쓴 글이 같은 「시각」만 제외해 하루 띠와 끝 미루기가 어긋난다
        if let Some(line) = dated.filter(|_| self.c.date_format.has_time()) {
            let msg = format!(
                "시각이 있는 dateFormat({})에서 날짜 제외(excludes 날짜)는 아직 그리지 않음 — weekends·요일 이름만",
                self.c.date_format.source
            );
            return Err(Error::new(line, msg));
        }
        if self.c.tasks.is_empty() {
            return self.r.fail("그릴 작업이 없음");
        }
        self.compute_times()?;
        let (lo, hi) = self.c.range();
        if hi.since(lo) > MAX_YEARS * 8766 * HOUR {
            return self.r.fail(format!("날짜 범위가 {MAX_YEARS}년을 넘음"));
        }
        for (s, used) in self.c.sections.iter().zip(self.c.used_sections()) {
            if !used {
                self.r.issues.push(Issue { line: s.line, msg: format!("빈 section {} 는 그리지 않음", quote(&s.name)) });
            }
        }
        Ok(())
    }

    fn statement(&mut self, s: &str, line: &str) -> Result<(), Error> {
        if self.header.is_none() {
            if s != "gantt" {
                let head = quote(&clip(split_word(s).0));
                return self.r.fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 gantt 가 아님({head})"));
            }
            self.header = Some(self.r.line);
            return Ok(());
        }
        let (word, rest) = split_word(s);
        let rest = rest.trim();
        match word {
            "dateFormat" => {
                if self.saw_date_format {
                    return self.r.fail("dateFormat 이 둘 이상 있음");
                }
                self.c.date_format = self.r.at(DateFormat::new(rest))?;
                self.saw_date_format = true;
            }
            "axisFormat" => {
                if self.axis_line.is_some() {
                    return self.r.fail("axisFormat 이 둘 이상 있음");
                }
                if rest.contains(['#', ';']) {
                    return self.r.fail("axisFormat 에 # 나 ; 가 있음 — 원본은 그 글자에서 값을 끊거나 엔티티로 풀어 이 판과 뜻이 갈린다(그 글자를 빼고 쓴다)");
                }
                self.c.axis_format = self.r.at(AxisFormat::new(rest))?;
                self.axis_line = Some(self.r.line);
            }
            "tickInterval" => {
                if self.c.tick.is_some() {
                    return self.r.fail("tickInterval 이 둘 이상 있음");
                }
                self.c.tick = Some((self.r.at(Step::parse(rest))?, self.r.line));
            }
            "excludes" => {
                let words: Vec<String> = rest.split([',', ' ', '\t']).filter(|w| !w.is_empty()).map(str::to_owned).collect();
                if words.is_empty() {
                    return self.r.fail("excludes 값이 없음");
                }
                self.excludes.push((words, self.r.line));
            }
            "includes" => return self.r.fail("includes 는 아직 그리지 않음 — 제외(excludes)만 그린다"),
            "weekend" => {
                let msg = format!("weekend {} 는 아직 그리지 않음 — 주말은 토·일로 그린다", quote(&clip(rest)));
                return self.r.fail(msg);
            }
            "todayMarker" => {
                if rest != "off" {
                    self.r.note(
                        "todayMarker",
                        "todayMarker 는 쓰지 않음 — 오늘 선을 그리지 않는다(기록 문서의 그림은 날짜에 의존하지 않는다)",
                    );
                }
            }
            "topAxis" => self.r.note("topAxis", "topAxis 는 쓰지 않음 — 눈금은 아래에 그린다"),
            "weekday" => self.r.note("weekday", "weekday 는 쓰지 않음 — 주 눈금은 일요일에 시작한다"),
            "click" => self.r.note("click", "click 줄(링크·스크립트)은 쓰지 않음"),
            "title" => self.r.head.title = self.r.text(self.text(rest)?),
            "section" => {
                let name = self.text(rest)?;
                if name.is_empty() {
                    return self.r.fail("section 이름이 없음");
                }
                if self.c.sections.len() >= MAX_SECTIONS {
                    return self.r.fail(format!("section 이 {MAX_SECTIONS} 개를 넘음"));
                }
                self.c.sections.push(Section { name, line: self.r.line });
            }
            "inclusiveEndDates" => {
                if !rest.is_empty() {
                    return self.r.fail(format!("inclusiveEndDates 뒤에 글이 있음({})", quote(&clip(rest))));
                }
                self.inclusive = true;
            }
            _ => return self.acc_or_task(s, line),
        }
        Ok(())
    }

    fn acc_or_task(&mut self, s: &str, line: &str) -> Result<(), Error> {
        if let Some((':', v)) = acc_line(s, "accTitle") {
            return self.r.acc_title(&encode_entities(v));
        }
        match acc_line(s, "accDescr") {
            Some((':', v)) => self.r.acc_descr(&encode_entities(v)),
            // { 뒤의 글은 줄 끝 빈칸까지 값이다 — 원래 줄에서 자른다
            Some(_) => self.r.acc_start(&encode_entities(chop_cr(line).split_once('{').map_or("", |(_, rest)| rest))),
            None => self.task(s),
        }
    }

    /// 라벨 글(제목·구역·작업 이름) — 한 줄로 그려 줄바꿈은 빈칸 하나가 된다.
    fn text(&self, s: &str) -> Result<String, Error> {
        let v = self.r.label(&encode_entities(s))?;
        self.r.at(one_line(&v, "라벨"))
    }

    /// 작업 줄 — `이름 : 값, …`.
    fn task(&mut self, s: &str) -> Result<(), Error> {
        let Some((name, values)) = s.split_once(':') else {
            return self.r.fail(format!("알 수 없는 문장({})", quote(&clip(s))));
        };
        // 이 판은 라벨 글만 전처리한다 — 줄 전체를 전처리하는 원본과 값이 갈리는 줄은 받지 않는다
        if style_cut(s) {
            return self.r.fail("style…:…#…; 꼴이 든 작업 줄 — 원본 전처리는 줄 끝 ; 를 자르고 엔티티를 지켜 이 판(라벨 글만 전처리)과 뜻이 갈린다");
        }
        if entity_tokens(s) != entity_tokens(name) {
            return self.r.fail("엔티티 #…; 가 작업 이름 밖(콜론 뒤)에 있음 — 원본은 줄 전체를 전처리해 이 판과 뜻이 갈린다");
        }
        let name = self.text(name.trim())?;
        if name.is_empty() {
            return self.r.fail("작업 이름이 없음");
        }
        let shown = quote(&clip(&name));
        let section = self.c.sections.len().checked_sub(1);
        let mut t = Task { name, section, line: self.r.line, ..Task::default() };
        let mut values = values.split(',').map(str::trim).filter(|v| !v.is_empty()).peekable();
        // 태그는 앞에서부터 뗀다 — 중간의 태그는 값으로 읽는다
        while let Some(&tag) = values.peek() {
            match tag {
                "done" => t.done = true,
                "active" => t.active = true,
                "crit" => t.crit = true,
                "milestone" => t.milestone = true,
                "vert" => return self.r.fail("vert 태그(세로 표식)는 아직 그리지 않음"),
                _ => break,
            }
            values.next();
        }
        let values: Vec<&str> = values.collect();
        let (id, start, end) = match *values {
            [] => return self.r.fail(format!("작업의 시작·끝이 없음({shown})")),
            [end] => ("", None, end),
            [start, end] => ("", Some(start.to_owned()), end),
            [id, start, end] => (id, Some(start.to_owned()), end),
            _ => return self.r.fail(format!("작업의 값이 너무 많음(태그를 빼고 1~3개){shown}")),
        };
        if !id.is_empty() && self.by_id.contains_key(id) {
            return self.r.fail(format!("작업 id {} 가 겹침", quote(&clip(id))));
        }
        let k = self.c.tasks.len();
        if k >= MAX_TASKS {
            return self.r.fail(format!("작업이 {MAX_TASKS} 개를 넘음"));
        }
        if !id.is_empty() {
            self.by_id.insert(id.to_owned(), k);
            t.id = id.to_owned();
        }
        self.c.tasks.push(t);
        self.times.push(Times { start, end: end.to_owned() });
        Ok(())
    }

    // ---- 2단계

    /// 모은 excludes 낱말을 마지막 dateFormat 으로 가린다. 날짜 낱말이 처음 나온 줄을 돌려준다.
    fn resolve_excludes(&mut self) -> Result<Option<usize>, Error> {
        let mut dated = None;
        let format = &self.c.date_format;
        let ex = &mut self.c.excludes;
        for (words, line) in std::mem::take(&mut self.excludes) {
            self.r.line = line;
            for w in words {
                ex.any = true;
                if equal_fold(&w, "weekends") {
                    ex.weekdays[0] = true;
                    ex.weekdays[6] = true;
                } else if let Some(d) = WEEKDAYS.iter().position(|d| lower_eq(&w, d)) {
                    ex.weekdays[d] = true;
                } else if format.parse(&w).is_ok() || format.has_time() && format.date_only().parse(&w).is_ok() {
                    ex.dates.insert(w);
                    dated = dated.or(Some(line));
                } else {
                    return self
                        .r
                        .fail(format!("excludes 의 {} 은 weekends·요일 이름·dateFormat 꼴 날짜가 아님", quote(&clip(&w))));
                }
            }
        }
        Ok(dated)
    }

    /// 작업의 시작·끝을 차례로 셈한다.
    fn compute_times(&mut self) -> Result<(), Error> {
        for (i, v) in std::mem::take(&mut self.times).into_iter().enumerate() {
            self.r.line = self.c.tasks[i].line;
            let start = match (&v.start, i.checked_sub(1)) {
                (Some(s), _) => self.start(s, i)?,
                (None, Some(prev)) => self.c.tasks[prev].end,
                (None, None) => {
                    return self.r.fail("첫 작업의 시작을 알 수 없음 — 값 하나(끝)는 바로 앞 작업의 끝에서 시작한다");
                }
            };
            let end = self.end(&v.end, start, i)?;
            if end < start {
                return self.r.fail(format!("끝이 시작보다 앞({})", quote(&clip(&self.c.tasks[i].name))));
            }
            let end = self.push_end(start, end);
            let t = &mut self.c.tasks[i];
            (t.start, t.end) = (start, end);
        }
        Ok(())
    }

    /// `after`·`until` 뒤의 id 가 가리키는 작업들. 앞에 정의된 id 만 받는다.
    fn tasks_of(&self, word: &str, ids: &str, this: usize) -> Result<Vec<&Task>, Error> {
        let mut out = Vec::new();
        for id in ids.split_whitespace() {
            let Some(&k) = self.by_id.get(id).filter(|&&k| k < this) else {
                return self.r.fail(format!("{word} 의 작업 id {} 를 모름(앞에 정의된 id)", quote(&clip(id))));
            };
            out.push(&self.c.tasks[k]);
        }
        if out.is_empty() {
            return self.r.fail(format!("{word} 뒤에 작업 id 가 없음"));
        }
        Ok(out)
    }

    fn start(&self, s: &str, this: usize) -> Result<Time, Error> {
        if let Some(ids) = s.strip_prefix("after") {
            return Ok(self.tasks_of("after", ids, this)?.iter().map(|t| t.end).max().unwrap_or_default());
        }
        self.r.at(self.c.date_format.parse(s))
    }

    fn end(&self, s: &str, start: Time, this: usize) -> Result<Time, Error> {
        if let Some(ids) = s.strip_prefix("until") {
            return Ok(self.tasks_of("until", ids, this)?.iter().map(|t| t.start).min().unwrap_or_default());
        }
        if let Some(d) = self.r.at(Duration::parse(s))? {
            return Ok(d.after(start));
        }
        let format = &self.c.date_format;
        let t = self.r.at(format.parse(s))?;
        Ok(if self.inclusive { format.inclusive(t) } else { t })
    }

    /// 제외 날짜만큼 끝을 하루씩 민다(Mermaid `checkTaskDates` 와 같다).
    fn push_end(&self, start: Time, mut end: Time) -> Time {
        let ex = &self.c.excludes;
        if !ex.any {
            return end;
        }
        let mut t = start;
        for _ in 0..=10_000 {
            t = t.add_date(0, 0, 1);
            if t > end {
                break;
            }
            if ex.has(t, &self.c.date_format) {
                end = end.add_date(0, 0, 1);
            }
        }
        end
    }
}
