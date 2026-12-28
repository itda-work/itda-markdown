//! 날짜 꼴(dateFormat)·축 라벨 꼴(axisFormat)·기간·눈금 간격·제외 날짜. 오류는 까닭 글이고 줄은 부르는 쪽이 붙인다.

use std::collections::HashSet;
use std::fmt;

use super::time::{DAY, Date, HOUR, MILLI, MINUTE, SECOND, Span, Time};
use super::{MAX_TICKS, MAX_YEARS};
use crate::unicode::go_quote;

/// 오류에 넣을 값(12자까지, Go `%q` 꼴).
fn shown(s: &str) -> String {
    go_quote(&clip12(s))
}

fn clip12(s: &str) -> String {
    match s.char_indices().nth(12) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_owned(),
    }
}

/// 자릿수 모두 ASCII 숫자인 수(부호는 받지 않는다). 넘치면 Go 처럼 감싼다.
fn digits(s: &[u8]) -> Option<i64> {
    let all = !s.is_empty() && s.iter().all(u8::is_ascii_digit);
    all.then(|| s.iter().fold(0i64, |n, c| n.wrapping_mul(10).wrapping_add(i64::from(c - b'0'))))
}

// ---- 날짜 꼴

/// dateFormat 의 토큰 — 작은 단위부터.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Token {
    Minute,
    Hour,
    Day,
    Month,
    Year,
}

impl Token {
    const ALL: [(Token, &str); 5] =
        [(Token::Year, "YYYY"), (Token::Month, "MM"), (Token::Day, "DD"), (Token::Hour, "HH"), (Token::Minute, "mm")];

    fn width(self) -> usize {
        if self == Token::Year { 4 } else { 2 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DatePart {
    Token(Token),
    /// 구분자 — 꼴과 같은 글자여야 한다.
    Sep(u8),
}

/// 읽은 dateFormat.
#[derive(Clone, Debug)]
pub(super) struct DateFormat {
    parts: Vec<DatePart>,
    pub source: String,
}

impl Default for DateFormat {
    /// `YYYY-MM-DD`
    fn default() -> DateFormat {
        let token = |t| DatePart::Token(t);
        let sep = DatePart::Sep(b'-');
        DateFormat {
            parts: vec![token(Token::Year), sep, token(Token::Month), sep, token(Token::Day)],
            source: "YYYY-MM-DD".into(),
        }
    }
}

impl DateFormat {
    pub fn new(s: &str) -> Result<DateFormat, String> {
        if s.trim().is_empty() {
            return Err("dateFormat 값이 비어 있음".into());
        }
        let mut parts = Vec::new();
        let mut rest = s;
        while !rest.is_empty() {
            if let Some((t, name)) = Token::ALL.into_iter().find(|(_, name)| rest.starts_with(name)) {
                if parts.contains(&DatePart::Token(t)) {
                    return Err(format!("dateFormat 토큰 {name} 가 두 번 있음"));
                }
                parts.push(DatePart::Token(t));
                rest = &rest[name.len()..];
            } else if rest.starts_with(['-', '/', '.', ':', ' ', '\t']) {
                parts.push(DatePart::Sep(rest.as_bytes()[0]));
                rest = &rest[1..];
            } else {
                return Err(format!("dateFormat 토큰 {} 를 지원하지 않음(YYYY·MM·DD·HH·mm 와 구분자 -·/·.·공백·:)", shown(rest)));
            }
        }
        Ok(DateFormat { parts, source: s.to_owned() })
    }

    /// 꼴대로 날짜 값을 읽는다. 남는 글자·없는 날짜도 오류다.
    pub fn parse(&self, v: &str) -> Result<Time, String> {
        self.read(v).ok_or_else(|| format!("dateFormat {} 와 맞지 않는 날짜 {}", self.source, shown(v)))
    }

    fn read(&self, v: &str) -> Option<Time> {
        let mut at = [0, 0, 1, 1, 1]; // Token 차례 — 분·시·일·월·년
        let mut rest = v.as_bytes();
        for p in &self.parts {
            match *p {
                DatePart::Sep(c) => rest = rest.strip_prefix(&[c])?,
                DatePart::Token(t) => {
                    let (num, tail) = rest.split_at_checked(t.width())?;
                    at[t as usize] = digits(num)?;
                    rest = tail;
                }
            }
        }
        let [minute, hour, day, month, year] = at;
        // 읽은 부분은 모두 ASCII 라 글자 경계에서 자른다
        if !v[v.len() - rest.len()..].trim().is_empty() || !(1..=12).contains(&month) || hour > 23 || minute > 59 {
            return None;
        }
        let t = Time::new(year, month, day, hour, minute);
        (t.date() == Date { year, month, day }).then_some(t)
    }

    /// 시각을 꼴대로 쓴다.
    pub fn format(&self, t: Time) -> String {
        let d = t.date();
        let mut out = String::new();
        for p in &self.parts {
            match *p {
                DatePart::Sep(c) => out.push(c as char),
                DatePart::Token(Token::Year) => out.push_str(&format!("{:04}", d.year)),
                DatePart::Token(Token::Month) => out.push_str(&format!("{:02}", d.month)),
                DatePart::Token(Token::Day) => out.push_str(&format!("{:02}", d.day)),
                DatePart::Token(Token::Hour) => out.push_str(&format!("{:02}", t.hour())),
                DatePart::Token(Token::Minute) => out.push_str(&format!("{:02}", t.minute())),
            }
        }
        out
    }

    pub fn has(&self, t: Token) -> bool {
        self.parts.contains(&DatePart::Token(t))
    }

    /// 시각(시·분) 토큰이 있는지.
    pub fn has_time(&self) -> bool {
        self.has(Token::Hour) || self.has(Token::Minute)
    }

    /// 시각부(첫 시각 토큰부터 뒤 전부와 그 앞의 구분자)를 뺀 꼴.
    pub fn date_only(&self) -> DateFormat {
        let time = |p: &DatePart| matches!(p, DatePart::Token(Token::Hour | Token::Minute));
        let mut parts: Vec<DatePart> = self.parts.iter().take_while(|p| !time(p)).copied().collect();
        if let Some(DatePart::Sep(_)) = parts.last() {
            parts.pop();
        }
        DateFormat { parts, source: self.source.clone() }
    }

    /// inclusiveEndDates — 꼴의 가장 작은 단위 하나를 더한다.
    pub fn inclusive(&self, t: Time) -> Time {
        let least = self.parts.iter().filter_map(|p| if let DatePart::Token(t) = p { Some(*t) } else { None }).min();
        match least {
            Some(Token::Minute) => t.add(MINUTE),
            Some(Token::Hour) => t.add(HOUR),
            Some(Token::Month) => t.add_date(0, 1, 0),
            Some(Token::Year) => t.add_date(1, 0, 0),
            _ => t.add_date(0, 0, 1),
        }
    }
}

// ---- 축 라벨 꼴

#[derive(Clone, Debug, PartialEq)]
pub(super) enum AxisPart {
    Text(String),
    /// `%` 뒤의 지시자 — Y·y·m·d·e·H·M.
    Field(char),
}

/// 읽은 axisFormat.
#[derive(Clone, Debug)]
pub(super) struct AxisFormat {
    pub parts: Vec<AxisPart>,
}

impl Default for AxisFormat {
    /// `%Y-%m-%d`
    fn default() -> AxisFormat {
        let sep = || AxisPart::Text("-".into());
        AxisFormat { parts: vec![AxisPart::Field('Y'), sep(), AxisPart::Field('m'), sep(), AxisPart::Field('d')] }
    }
}

impl AxisFormat {
    pub fn new(s: &str) -> Result<AxisFormat, String> {
        let mut parts = Vec::new();
        let mut rest = s;
        while !rest.is_empty() {
            let Some(field) = rest.strip_prefix('%') else {
                let (text, tail) = rest.split_at(rest.find('%').unwrap_or(rest.len()));
                parts.push(AxisPart::Text(text.to_owned()));
                rest = tail;
                continue;
            };
            match field.chars().next() {
                None => return Err("axisFormat 의 % 뒤가 비어 있음".into()),
                Some(c @ ('Y' | 'y' | 'm' | 'd' | 'e' | 'H' | 'M')) => parts.push(AxisPart::Field(c)),
                Some(c) => return Err(format!("axisFormat 지시자 %{c} 를 지원하지 않음(%Y·%y·%m·%d·%e·%H·%M)")),
            }
            rest = &field[1..];
        }
        Ok(AxisFormat { parts })
    }

    pub fn has(&self, field: char) -> bool {
        self.parts.contains(&AxisPart::Field(field))
    }

    pub fn format(&self, t: Time) -> String {
        let d = t.date();
        let mut out = String::new();
        for p in &self.parts {
            match p {
                AxisPart::Text(s) => out.push_str(s),
                AxisPart::Field('Y') => out.push_str(&d.year.to_string()),
                AxisPart::Field('y') => out.push_str(&format!("{:02}", d.year % 100)),
                AxisPart::Field('m') => out.push_str(&format!("{:02}", d.month)),
                AxisPart::Field('d') => out.push_str(&format!("{:02}", d.day)),
                AxisPart::Field('e') => out.push_str(&d.day.to_string()),
                AxisPart::Field('H') => out.push_str(&format!("{:02}", t.hour())),
                AxisPart::Field(_) => out.push_str(&format!("{:02}", t.minute())),
            }
        }
        out
    }
}

// ---- 기간

/// 기간의 단위.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Milli,
    Year,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
}

/// 단위와 받는 가장 큰 수 — 날짜 범위의 상한(1년 = 365.25일)을 그 단위로 잰 값이다. `ms` 는 `s` 보다 먼저 본다.
const UNITS: [(&str, Unit, i64); 8] = [
    ("ms", Unit::Milli, MAX_YEARS * 8766 * 3600 * 1000),
    ("y", Unit::Year, MAX_YEARS),
    ("M", Unit::Month, MAX_YEARS * 12),
    ("w", Unit::Week, MAX_YEARS * 36525 / 700),
    ("d", Unit::Day, MAX_YEARS * 36525 / 100),
    ("h", Unit::Hour, MAX_YEARS * 8766),
    ("m", Unit::Minute, MAX_YEARS * 8766 * 60),
    ("s", Unit::Second, MAX_YEARS * 8766 * 3600),
];

/// 기간(정수 + 단위).
#[derive(Clone, Copy, Debug)]
pub(super) struct Duration {
    n: i64,
    unit: Unit,
}

impl Duration {
    /// 기간 꼴이 아니면 `None`, 꼴이지만 너무 길면 오류다.
    pub fn parse(s: &str) -> Result<Option<Duration>, String> {
        let Some((num, unit, max)) = UNITS.iter().find_map(|&(u, unit, max)| Some((s.strip_suffix(u)?, unit, max))) else {
            return Ok(None);
        };
        // 상한을 넘는 자릿수는 숫자인지 보기 전에 막는다
        let n = if num.len() > 16 { i64::MAX } else { digits(num.as_bytes()).unwrap_or(-1) };
        if n > max {
            return Err(format!("기간 {} 이 {MAX_YEARS}년을 넘음", shown(s)));
        }
        Ok((n >= 0).then_some(Duration { n, unit }))
    }

    /// 년·달·주·일은 달력으로, 그 아래는 시간으로 더한다.
    pub fn after(self, t: Time) -> Time {
        let n = self.n;
        match self.unit {
            Unit::Year => t.add_date(n, 0, 0),
            Unit::Month => t.add_date(0, n, 0),
            Unit::Week => t.add_date(0, 0, 7 * n),
            Unit::Day => t.add_date(0, 0, n),
            Unit::Hour => t.add(n * HOUR),
            Unit::Minute => t.add(n * MINUTE),
            Unit::Second => t.add(n * SECOND),
            Unit::Milli => t.add(n * MILLI),
        }
    }
}

// ---- 눈금

/// tickInterval 의 수 상한.
const MAX_TICK_EVERY: i64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TickUnit {
    Minute,
    Hour,
    Day,
    /// 일요일 시작.
    Week,
    Month,
    Year,
}

/// 눈금 간격(단위 × n). 눈금은 d3 `scaleTime().ticks()` 처럼 그 간격의 달력 경계에 선다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Step {
    pub unit: TickUnit,
    pub n: i64,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = match self.unit {
            TickUnit::Minute => "minute",
            TickUnit::Hour => "hour",
            TickUnit::Day => "day",
            TickUnit::Week => "week",
            TickUnit::Month => "month",
            TickUnit::Year => "year",
        };
        write!(f, "{}{unit}", self.n)
    }
}

impl Step {
    /// tickInterval 값을 읽는다.
    pub fn parse(s: &str) -> Result<Step, String> {
        let v = s.trim();
        for (name, unit) in [("day", TickUnit::Day), ("week", TickUnit::Week), ("month", TickUnit::Month)] {
            let Some(num) = v.strip_suffix(name) else { continue };
            let n = digits(num.as_bytes()).filter(|&n| n >= 1);
            let n = n.ok_or_else(|| format!("tickInterval 값 {} 이 숫자+단위가 아님", shown(v)))?;
            if num.len() > 4 || n > MAX_TICK_EVERY {
                return Err(format!("tickInterval 의 수 {} 가 {MAX_TICK_EVERY} 을 넘음", clip12(num)));
            }
            return Ok(Step { unit, n });
        }
        if let Some(u) = ["millisecond", "second", "minute", "hour"].into_iter().find(|u| v.ends_with(u)) {
            return Err(format!("tickInterval 단위 {u} 를 지원하지 않음(day·week·month)"));
        }
        Err(format!("tickInterval 값 {} 을 지원하지 않음(숫자 + day·week·month)", shown(v)))
    }

    /// 어림 길이 — 사다리에서 칸을 고를 때만 쓴다.
    fn approx(self) -> Span {
        self.n
            * match self.unit {
                TickUnit::Minute => MINUTE,
                TickUnit::Hour => HOUR,
                TickUnit::Day => DAY,
                TickUnit::Week => 7 * DAY,
                TickUnit::Month => 30 * DAY,
                TickUnit::Year => 365 * DAY,
            }
    }

    /// `t` 이하에서 가장 늦은 눈금 자리. 분·시·일·달은 윗단위 안에서, 주는 기준 일요일부터, 년은 0년부터 n 의 배수다.
    fn floor(self, t: Time) -> Time {
        let Date { year, month, day } = t.date();
        let n = self.n;
        match self.unit {
            TickUnit::Minute => Time::new(year, month, day, t.hour(), t.minute() / n * n),
            TickUnit::Hour => Time::new(year, month, day, t.hour() / n * n, 0),
            TickUnit::Day => Time::new(year, month, (day - 1) / n * n + 1, 0, 0),
            TickUnit::Week => {
                let past = t.week_number().rem_euclid(n);
                t.midnight().add_date(0, 0, -(t.weekday() as i64) - 7 * past)
            }
            TickUnit::Month => Time::new(year, (month - 1) / n * n + 1, 1, 0, 0),
            TickUnit::Year => Time::new(year.div_euclid(n) * n, 1, 1, 0, 0),
        }
    }

    /// 다음 눈금 — 윗단위의 경계에서 다시 센다(2일 간격은 1·3·…·31 일 뒤 다음 달 1일). 앞으로 나아가지 않으면 오류다.
    fn next(self, t: Time) -> Result<Time, String> {
        let Date { year, month, day } = t.date();
        let n = self.n;
        let next = match self.unit {
            TickUnit::Minute => t.add(n * MINUTE).min(Time::new(year, month, day, t.hour() + 1, 0)),
            TickUnit::Hour => t.add(n * HOUR).min(Time::new(year, month, day + 1, 0, 0)),
            TickUnit::Day => t.add_date(0, 0, n).min(Time::new(year, month + 1, 1, 0, 0)),
            TickUnit::Week => t.add_date(0, 0, 7 * n),
            TickUnit::Month => t.add_date(0, n, 0).min(Time::new(year + 1, 1, 1, 0, 0)),
            TickUnit::Year => t.add_date(n, 0, 0),
        };
        if next > t { Ok(next) } else { Err(format!("눈금 간격 {self} 이 앞으로 나아가지 않음")) }
    }

    /// `lo..=hi` 의 눈금. 많아야 [`MAX_TICKS`]+1 개다(넘었는지는 부르는 쪽이 길이로 본다).
    pub fn ticks(self, lo: Time, hi: Time) -> Result<Vec<Time>, String> {
        let mut t = self.floor(lo);
        if t < lo {
            t = self.next(t)?;
        }
        let mut out = Vec::new();
        while t <= hi {
            out.push(t);
            if out.len() > MAX_TICKS {
                break;
            }
            t = self.next(t)?;
        }
        Ok(out)
    }
}

/// 후보 간격의 사다리 — d3 의 간격에 2주와 년의 1·2·5 배수를 더한 것. 분·시 칸은 꼴에 그 단위가 있을 때만 넣는다.
pub(super) fn ladder(minutes: bool, hours: bool) -> Vec<Step> {
    let steps = |unit, ns: &'static [i64]| ns.iter().map(move |&n| Step { unit, n });
    let mut out = Vec::new();
    if minutes {
        out.extend(steps(TickUnit::Minute, &[1, 5, 15, 30]));
    }
    if minutes || hours {
        out.extend(steps(TickUnit::Hour, &[1, 3, 6, 12]));
    }
    out.extend(steps(TickUnit::Day, &[1, 2]));
    out.extend(steps(TickUnit::Week, &[1, 2]));
    out.extend(steps(TickUnit::Month, &[1, 3]));
    out.extend(steps(TickUnit::Year, &[1, 2, 5, 10, 20, 50, 100]));
    out
}

/// 사다리에서 `target` 에 가장 가까운 칸(비율로 잰다).
pub(super) fn nearest(ladder: &[Step], target: Span) -> usize {
    let i = ladder.iter().take_while(|s| s.approx() <= target).count();
    if i == 0 || i == ladder.len() {
        return i.min(ladder.len() - 1);
    }
    let below = target as f64 / ladder[i - 1].approx() as f64;
    let above = ladder[i].approx() as f64 / target as f64;
    if below < above { i - 1 } else { i }
}

// ---- 제외 날짜

/// 요일 이름 — 일요일부터.
pub(super) const WEEKDAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

#[derive(Debug, Default)]
pub(super) struct Excludes {
    /// 값이 하나라도 있는지.
    pub any: bool,
    pub weekdays: [bool; 7],
    /// dateFormat 꼴의 날짜 글.
    pub dates: HashSet<String>,
}

impl Excludes {
    /// 그 시각이 제외인지 — 날짜는 dateFormat 으로 쓴 글이 같은지로 본다(Mermaid 와 같다).
    pub fn has(&self, t: Time, format: &DateFormat) -> bool {
        self.any && (self.weekdays[t.weekday()] || !self.dates.is_empty() && self.dates.contains(&format.format(t)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Rng;

    /// gantt_test.go TestTickLadder 의 무작위 범위 — 사다리의 모든 칸에서 눈금은 범위 안의 간격 경계에서 앞으로만 나아가고, 많아야
    /// [`MAX_TICKS`]+1 개다.
    #[test]
    fn random_ticks() {
        let mut rng = Rng(409);
        for _ in 0..300 {
            let mut n = |max: usize| rng.below(max) as i64;
            let lo = Time::new(2000 + n(50), 1 + n(12), 1 + n(28), n(24), n(60));
            let hi = lo.add(n(80 * 365 * 24 * 60) * MINUTE + n(60) * SECOND);
            for step in ladder(true, true) {
                let ticks = step.ticks(lo, hi).unwrap();
                assert!(ticks.len() <= MAX_TICKS + 1, "{step}: {} 개", ticks.len());
                assert!(ticks.iter().all(|&t| lo <= t && t <= hi), "{step} {lo:?}..{hi:?}: 범위 밖");
                assert!(ticks.windows(2).all(|w| w[0] < w[1]), "{step} {lo:?}..{hi:?}: 앞으로 가지 않음");
                assert!(ticks.first().is_none_or(|&t| step.floor(t) == t), "{step} {lo:?}: 첫 눈금이 간격 경계가 아님");
                // 첫 눈금 앞에 빠뜨린 경계가 없다
                assert!(step.next(step.floor(lo)).unwrap() > hi || !ticks.is_empty(), "{step} {lo:?}..{hi:?}: 눈금이 없음");
            }
        }
    }

    /// gantt_test.go TestReviewR1 — 나아가지 않는 간격은 오류이고, 너무 많은 눈금은 상한 바로 뒤에서 멈춘다. Go 시험은 넘쳐서 뒤로 가는 큰 수를
    /// 준다. 여기 시각은 128비트라 그 가운데 날 간격은 넘치지 않고 나아가므로 뒤로 가는 수를 바로 준다. 년·달의 큰 수(`1 << 62`)는 여기서도
    /// 넘쳐 개발 빌드에서 panic 하므로 넣지 않는다. 문서로는 닿지 않는다 — [`Step`] 은 [`Step::parse`](1000 이하)와 [`ladder`] 만 만든다.
    #[test]
    fn stuck_or_many_ticks() {
        let from = Time::new(2026, 1, 1, 0, 0);
        for unit in [TickUnit::Day, TickUnit::Week, TickUnit::Month, TickUnit::Year] {
            let got = Step { unit, n: -1 }.ticks(from, from.add_date(1, 0, 0));
            assert!(got.is_err_and(|e| e.contains("앞으로 나아가지 않음")));
        }
        let minutes = Step { unit: TickUnit::Minute, n: 1 };
        assert_eq!(minutes.ticks(from, from.add_date(MAX_YEARS, 0, 0)).unwrap().len(), MAX_TICKS + 1);
    }

    /// gantt_test.go TestReviewR1 — axisFormat 의 지시자 밖 글자는 그대로 남는다.
    #[test]
    fn axis_text() {
        let f = AxisFormat::new("주 %e일 · %H시").unwrap();
        assert_eq!(f.format(Time::new(2026, 1, 1, 9, 0)), "주 1일 · 09시");
    }
}
