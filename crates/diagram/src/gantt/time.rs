//! UTC 시각 — Go `time.Time`·`time.Duration` 가운데 간트가 쓰는 만큼. 로캘·시간대·지금 시각은 쓰지 않는다.

/// 시각 사이의 길이(나노초, Go `time.Duration`).
pub(super) type Span = i64;

pub(super) const MILLI: Span = 1_000_000;
pub(super) const SECOND: Span = 1000 * MILLI;
pub(super) const MINUTE: Span = 60 * SECOND;
pub(super) const HOUR: Span = 60 * MINUTE;
pub(super) const DAY: Span = 24 * HOUR;

/// 시각 — 1970-01-01 부터의 나노초.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Time(i128);

/// 달력의 날짜.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Date {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

/// 1970-01-01 부터의 날 수. 달은 1~12 이고 날은 넘쳐도 된다(그레고리력을 앞뒤로 늘려 쓴다).
fn days(year: i64, month: i64, day: i64) -> i64 {
    // 3월에 시작하는 해로 센다
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

impl Time {
    /// Go `time.Date` — 범위를 넘는 달·날·시는 윗자리로 넘긴다.
    pub fn new(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> Time {
        let m = month - 1;
        let d = days(year + m.div_euclid(12), m.rem_euclid(12) + 1, day);
        Time(i128::from(d) * i128::from(DAY) + i128::from(hour) * i128::from(HOUR) + i128::from(minute) * i128::from(MINUTE))
    }

    /// 1970-01-01 부터의 날 수.
    fn day_number(self) -> i64 {
        self.0.div_euclid(i128::from(DAY)) as i64
    }

    /// 그날 0시부터.
    fn of_day(self) -> Span {
        self.0.rem_euclid(i128::from(DAY)) as i64
    }

    pub fn date(self) -> Date {
        let z = self.day_number() + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        Date { year: yoe + era * 400 + i64::from(month <= 2), month, day: doy - (153 * mp + 2) / 5 + 1 }
    }

    pub fn hour(self) -> i64 {
        self.of_day() / HOUR
    }

    pub fn minute(self) -> i64 {
        self.of_day() % HOUR / MINUTE
    }

    /// 요일 — 일요일이 0.
    pub fn weekday(self) -> usize {
        (self.day_number() + 4).rem_euclid(7) as usize
    }

    /// 1969-12-28(1970-01-01 앞의 일요일)부터 센 주 번호.
    pub fn week_number(self) -> i64 {
        (self.day_number() + 4).div_euclid(7)
    }

    /// 그날 0시.
    pub fn midnight(self) -> Time {
        Time(i128::from(self.day_number()) * i128::from(DAY))
    }

    pub fn add(self, d: Span) -> Time {
        Time(self.0 + i128::from(d))
    }

    /// Go `AddDate` — 없는 날(2월 31일)은 다음 달로 넘어간다.
    pub fn add_date(self, years: i64, months: i64, days: i64) -> Time {
        let d = self.date();
        Time::new(d.year + years, d.month + months, d.day + days, 0, 0).add(self.of_day())
    }

    /// Go `t.Sub(u)` — ±292년에서 포화한다.
    pub fn since(self, u: Time) -> Span {
        (self.0 - u.0).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        // 날마다 앞날의 다음 날이고 되돌리면 같다(0년 앞부터 두 주기)
        let mut prev = Time::new(-1, 12, 31, 0, 0);
        for year in 0..=801 {
            for month in 1..=12 {
                let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                let last = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month as usize - 1];
                for day in 1..=last {
                    let t = Time::new(year, month, day, 0, 0);
                    assert_eq!(t.since(prev), DAY);
                    assert_eq!(t.date(), Date { year, month, day });
                    prev = t;
                }
            }
        }
        assert_eq!(Time::new(1970, 1, 1, 0, 0), Time(0));
        assert_eq!(Time::new(2026, 12, 28, 0, 0).weekday(), 1);
        assert_eq!(Time::new(1969, 12, 28, 0, 0).week_number(), 0);
        assert_eq!(Time::new(1969, 12, 27, 0, 0).week_number(), -1);
    }

    #[test]
    fn overflow() {
        let t = Time::new(2026, 1, 31, 23, 59);
        assert_eq!(t.add_date(0, 1, 0), Time::new(2026, 3, 3, 23, 59));
        assert_eq!(t.add_date(0, -14, 0), Time::new(2024, 12, 1, 23, 59));
        assert_eq!(Time::new(2026, 13, 0, 24, 0), Time::new(2027, 1, 1, 0, 0));
        assert_eq!(t.add(-1).minute(), 58);
        assert_eq!(Time::new(3000, 1, 1, 0, 0).since(t), i64::MAX);
        assert_eq!(t.since(Time::new(3000, 1, 1, 0, 0)), i64::MIN);
    }
}
