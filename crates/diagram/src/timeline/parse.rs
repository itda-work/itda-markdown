//! 타임라인 읽기. 한 줄에 문장 하나이고, 원본의 엔티티 전처리를 본문 줄마다 먼저 한다.
//!
//! ```text
//! 머리 줄   timeline [LR]
//! 제목      title 글
//! 구역      section 이름(콜론 없음)
//! 시기      시기 · 시기 : 사건 : 사건
//! 이어 쓰기 : 사건(앞 시기에 더한다)
//! 접근성    accTitle: 글, accDescr: 글, accDescr { … }(대소문자 무시)
//! ```

use super::{Chart, MAX_EVENTS, MAX_EVENTS_PER_PERIOD, MAX_PERIODS, MAX_SECTIONS, Period, Section};
use crate::reader::{BLANK, Reader, chop_cr, need_header, source, split_word};
use crate::unicode::equal_fold;
use crate::{Error, Issue, acc_line, clip, encode_entities, gate, one_line, quote};

#[derive(Default)]
struct Parser {
    r: Reader,
    c: Chart,
    header: bool,
    /// 사건 합계.
    events: usize,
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

/// [`acc_line`] 과 같되 낱말의 대소문자를 가리지 않는다.
fn acc_of<'a>(s: &'a str, kw: &str) -> Option<(char, &'a str)> {
    let head = s.get(..kw.len()).filter(|h| h.eq_ignore_ascii_case(kw))?;
    acc_line(s, head)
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
            let raw = encode_entities(chop_cr(line));
            if self.r.in_acc() {
                self.r.acc_body(raw.trim_start_matches(BLANK))?; // 블록 글은 줄 끝 빈칸까지 값이다
                continue;
            }
            let t = encode_entities(line.trim());
            if !t.is_empty() {
                self.statement(&t, &raw)?;
            }
        }
        self.r.acc_end()?;
        need_header(self.header)?;
        if self.c.periods.is_empty() {
            return Err(Error::new(0, "그릴 시기가 없음"));
        }
        for (s, used) in self.c.sections.iter().zip(self.c.used_sections()) {
            if !used {
                self.r.issues.push(Issue { line: s.line, msg: format!("빈 section {} 는 그리지 않음", quote(&s.name)) });
            }
        }
        Ok(())
    }

    fn statement(&mut self, s: &str, raw: &str) -> Result<(), Error> {
        if !self.header {
            return self.header_line(s);
        }
        let (w, rest) = split_word(s);
        let rest = rest.trim();
        if equal_fold(w, "title") {
            if rest.is_empty() {
                return self.r.fail("title 뒤에 제목이 없음");
            }
            let name = self.r.label(rest)?;
            self.r.head.title = self.r.text(self.r.at(one_line(&name, "제목"))?);
            return Ok(());
        }
        if equal_fold(w, "section") {
            if rest.is_empty() {
                return self.r.fail("section 이름이 없음");
            }
            if rest.contains(':') {
                return self.r.fail(format!("section 이름에 콜론은 쓰지 못 함({})", quote(&clip(rest))));
            }
            let name = self.r.label(rest)?;
            if self.c.sections.len() >= MAX_SECTIONS {
                return self.r.fail(format!("section 이 {MAX_SECTIONS} 개를 넘음"));
            }
            self.c.sections.push(Section { name, line: self.r.line });
            return Ok(());
        }
        if let Some((':', v)) = acc_of(s, "accTitle") {
            return self.r.acc_title(v);
        }
        match acc_of(s, "accDescr") {
            Some((':', v)) => self.r.acc_descr(v),
            Some(_) => self.r.acc_start(raw.split_once('{').map_or("", |(_, rest)| rest)),
            None => self.data_line(s),
        }
    }

    fn header_line(&mut self, s: &str) -> Result<(), Error> {
        let f: Vec<&str> = s.split_whitespace().collect();
        if !equal_fold(f[0], "timeline") {
            let head = quote(&clip(split_word(s).0));
            return self.r.fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 timeline 이 아님({head})"));
        }
        match f[1..] {
            [] => {}
            [d] => match &*d.to_ascii_uppercase() {
                "LR" => {} // 가로 — 방향 없는 것과 같다
                d @ ("TD" | "TB") => {
                    return self.r.fail(format!("세로 방향(timeline {d})은 아직 그리지 않음 — 가로(방향 없음 또는 LR)만 그린다"));
                }
                _ => return self.r.fail(format!("머리 줄의 방향 낱말 {} 을 모름 — LR(가로)만", quote(&clip(d)))),
            },
            _ => return self.r.fail(format!("머리 줄의 낱말이 많음({}) — 방향은 하나만", quote(&clip(s)))),
        }
        self.header = true;
        Ok(())
    }

    /// 시기 줄과 이어 쓰기 줄.
    fn data_line(&mut self, s: &str) -> Result<(), Error> {
        let (name, events) = s.split_at(s.find(':').unwrap_or(s.len()));
        if name.contains('#') {
            return self.r.fail(
                "시기의 # 부터는 Mermaid 가 주석으로 버리는 자리다 — 이 판은 그리지 않는다(주석은 %%, 사건 안의 # 은 글자)",
            );
        }
        if name.is_empty() {
            let events = self.read_events(events)?;
            if self.c.periods.is_empty() {
                let first = quote(&clip(&events[0]));
                return self.r.fail(format!("사건({first})이 시기 없이 먼저 왔음 — “시기 : 사건” 순서로 쓴다"));
            }
            return self.add_events(events);
        }
        let name = self.r.label(name)?;
        let events = self.read_events(events)?;
        if name.is_empty() {
            return self.r.fail("시기 이름이 없음");
        }
        if self.c.periods.len() >= MAX_PERIODS {
            return self.r.fail(format!("시기가 {MAX_PERIODS} 개를 넘음"));
        }
        let section = self.c.sections.len().checked_sub(1);
        self.c.periods.push(Period { name, events: Vec::new(), section, line: self.r.line });
        self.add_events(events)
    }

    /// `: 사건 : 사건` 을 나눈다. 구분은 빈칸이 뒤따르는 콜론이고, 그 밖의 콜론은 사건의 글자다.
    fn read_events(&self, s: &str) -> Result<Vec<String>, Error> {
        let b = s.as_bytes();
        let blank = |i: usize| matches!(b.get(i), Some(b' ' | b'\t'));
        let mut out = Vec::new();
        let mut i = 0;
        while i < s.len() {
            if i + 1 >= s.len() {
                return self.r.fail("사건이 비었음");
            }
            if !blank(i + 1) {
                return self.r.fail(format!("콜론 뒤에 공백이 없음 — “시기 : 사건” 처럼 쓴다({})", quote(&clip(s))));
            }
            let end = (i + 2..s.len()).find(|&j| b[j] == b':' && blank(j + 1)).unwrap_or(s.len());
            let text = self.r.label(&s[i + 2..end])?;
            if text.is_empty() {
                return self.r.fail("사건이 비었음");
            }
            out.push(text);
            i = end;
        }
        Ok(out)
    }

    /// 마지막 시기에 사건을 더한다.
    fn add_events(&mut self, events: Vec<String>) -> Result<(), Error> {
        let Some(p) = self.c.periods.last_mut() else { return Ok(()) };
        if p.events.len() + events.len() > MAX_EVENTS_PER_PERIOD {
            return self.r.fail(format!("시기 하나의 사건이 {MAX_EVENTS_PER_PERIOD} 개를 넘음"));
        }
        self.events += events.len();
        if self.events > MAX_EVENTS {
            return self.r.fail(format!("사건 합계가 {MAX_EVENTS} 개를 넘음"));
        }
        p.events.extend(events.into_iter().map(|e| (e, self.r.line)));
        Ok(())
    }
}
