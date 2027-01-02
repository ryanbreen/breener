//! Numbers, dates, and times as the values of fields write them (HTML, section 2.3).
//!
//! Every kind of field with a number has one scale: a date is its milliseconds since 1970, a month is its months since
//! then, and a time is its milliseconds since midnight.

use crate::Kind;

/// A floating-point number by the rules for values that have to be right: no blank, no plus, and nothing behind it.
pub fn strict(text: &str) -> Option<f64> {
    let t = text.strip_prefix('-').unwrap_or(text);
    let (digits, power) = match t.find(['e', 'E']) {
        Some(n) => (&t[..n], Some(&t[n + 1..])),
        None => (t, None),
    };
    let all = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let good = match digits.split_once('.') {
        Some((whole, part)) => (whole.is_empty() || all(whole)) && all(part),
        None => all(digits),
    };
    let power = power.is_none_or(|p| all(p.strip_prefix(['+', '-']).unwrap_or(p)));
    if !good || !power {
        return None;
    }
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}
/// The number that a text begins with, as attributes are read.
pub fn loose(text: &str) -> Option<f64> {
    let t = text.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
    let t = t.strip_prefix('+').unwrap_or(t);
    let b = t.as_bytes();
    let mut n = usize::from(b.first() == Some(&b'-'));
    let digits = |mut n: usize| {
        let from = n;
        while b.get(n).is_some_and(u8::is_ascii_digit) {
            n += 1;
        }
        (n, n > from)
    };
    let (end, whole) = digits(n);
    n = end;
    let mut some = whole;
    if b.get(n) == Some(&b'.') {
        let (end, part) = digits(n + 1);
        if part {
            (n, some) = (end, true);
        }
    }
    if !some {
        return None;
    }
    if matches!(b.get(n), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(n + 1), Some(b'+' | b'-')));
        let (end, part) = digits(n + 1 + sign);
        if part {
            n = end;
        }
    }
    t[..n].parse::<f64>().ok().filter(|n| n.is_finite())
}
/// The whole number that a text begins with.
pub fn whole(text: &str) -> Option<i64> {
    let t = text.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
    let (sign, t) = match t.as_bytes().first()? {
        b'-' => (-1, &t[1..]),
        b'+' => (1, &t[1..]),
        _ => (1, t),
    };
    let end = t.bytes().position(|b| !b.is_ascii_digit()).unwrap_or(t.len());
    if end == 0 {
        return None;
    }
    Some(sign * t[..end].parse::<i64>().unwrap_or(i64::MAX))
}
/// A number in the shortest way that comes back as itself.
pub fn shown(n: f64) -> String {
    let n = if n == 0.0 { 0.0 } else { n };
    let (size, plain) = (n.abs(), format!("{n}"));
    if size != 0.0 && !(1e-6..1e21).contains(&size) { format!("{n:e}").replace("e", if size >= 1.0 { "e+" } else { "e" }) } else { plain }
}

/// A day, and a minute of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Date {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}
/// The last year that a date here can have, which is that of a script's `Date`.
const LAST: i64 = 275_760;

pub fn is_leap(y: i64) -> bool {
    y % 4 == 0 && y % 100 != 0 || y % 400 == 0
}
pub fn days_in(y: i64, m: u32) -> u32 {
    match m {
        2 => 28 + u32::from(is_leap(y)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
impl Date {
    /// Days since the first of January 1970.
    pub fn days(self) -> i64 {
        // A year that starts in March has its leap day at its end.
        let y = self.year - i64::from(self.month <= 2);
        let m = (i64::from(self.month) + 9) % 12;
        let of_year = (153 * m + 2) / 5 + i64::from(self.day) - 1;
        y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + of_year - 719_468
    }
    pub fn of_days(days: i64) -> Self {
        let n = days + 719_468;
        let era = n.div_euclid(146_097);
        let of_era = n.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let m = (5 * of_year + 2) / 153;
        let (day, month) = ((of_year - (153 * m + 2) / 5 + 1) as u32, ((m + 2) % 12 + 1) as u32);
        Self { year: year + era * 400 + i64::from(month <= 2), month, day }
    }
    /// 0 for Monday.
    pub fn weekday(self) -> u32 {
        (self.days() + 3).rem_euclid(7) as u32
    }
    pub fn read(t: &str) -> Option<Self> {
        let (rest, day) = t.rsplit_once('-')?;
        let (year, month) = month(rest)?;
        let day = two(day)?;
        (day >= 1 && day <= days_in(year, month)).then_some(Self { year, month, day })
    }
}
impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}
fn two(t: &str) -> Option<u32> {
    (t.len() == 2 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse().ok()).flatten()
}
fn year(t: &str) -> Option<i64> {
    (t.len() >= 4 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<i64>().ok()).flatten().filter(|y| (1..=LAST).contains(y))
}
fn month(t: &str) -> Option<(i64, u32)> {
    let (y, m) = t.rsplit_once('-')?;
    Some((year(y)?, two(m).filter(|m| (1..=12).contains(m))?))
}
/// The weeks of a year as ISO 8601 counts them: the first has the first Thursday.
pub fn weeks_in(y: i64) -> u32 {
    let first = Date { year: y, month: 1, day: 1 }.weekday();
    52 + u32::from(first == 3 || first == 2 && is_leap(y))
}
/// The Monday of a week, in days since 1970.
fn monday(y: i64, week: u32) -> i64 {
    let fourth = Date { year: y, month: 1, day: 4 };
    fourth.days() - i64::from(fourth.weekday()) + 7 * (i64::from(week) - 1)
}
/// The week of a day, with the year that it belongs to.
pub fn week_of(days: i64) -> (i64, u32) {
    let thursday = days - i64::from(Date::of_days(days).weekday()) + 3;
    let year = Date::of_days(thursday).year;
    (year, ((thursday - Date { year, month: 1, day: 1 }.days()) / 7 + 1) as u32)
}
/// Milliseconds since midnight.
pub fn time(t: &str) -> Option<i64> {
    let (head, rest) = t.split_at_checked(5)?;
    let (h, m) = head.split_once(':')?;
    let (h, m) = (two(h).filter(|h| *h < 24)?, two(m).filter(|m| *m < 60)?);
    let mut ms = 0;
    if !rest.is_empty() {
        let rest = rest.strip_prefix(':')?;
        let (s, part) = rest.split_once('.').map_or((rest, None), |(s, p)| (s, Some(p)));
        ms = i64::from(two(s).filter(|s| *s < 60)?) * 1000;
        if let Some(p) = part {
            if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            ms += p.parse::<i64>().ok()? * [100, 10, 1][p.len() - 1];
        }
    }
    Some((i64::from(h) * 60 + i64::from(m)) * 60_000 + ms)
}
/// A time in its shortest form.
pub fn show_time(ms: i64) -> String {
    let (s, part) = (ms / 1000, ms % 1000);
    let mut out = format!("{:02}:{:02}", s / 3600, s / 60 % 60);
    if s % 60 != 0 || part != 0 {
        out += &format!(":{:02}", s % 60);
    }
    if part != 0 {
        out += format!(".{part:03}").trim_end_matches('0');
    }
    out
}
pub const DAY: i64 = 86_400_000;

/// The value of a field on its scale. None for a text that is none of its kind.
pub fn number(kind: Kind, t: &str) -> Option<f64> {
    Some(match kind {
        Kind::Number | Kind::Range => strict(t)?,
        Kind::Date => (Date::read(t)?.days() * DAY) as f64,
        Kind::Month => {
            let (y, m) = month(t)?;
            ((y - 1970) * 12 + i64::from(m) - 1) as f64
        }
        Kind::Week => {
            let (y, w) = t.split_once("-W")?;
            let y = year(y)?;
            (monday(y, two(w).filter(|w| (1..=weeks_in(y)).contains(w))?) * DAY) as f64
        }
        Kind::Time => time(t)? as f64,
        Kind::Local => {
            let (d, t) = t.split_once(['T', ' '])?;
            (Date::read(d)?.days() * DAY + time(t)?) as f64
        }
        _ => return None,
    })
}
/// The text of a number on that scale. None if it has none, as before the first year.
pub fn text(kind: Kind, n: f64) -> Option<String> {
    let whole = n.round() as i64;
    let in_days = |ms: i64| {
        let d = Date::of_days(ms.div_euclid(DAY));
        (1..=LAST).contains(&d.year).then_some(d)
    };
    Some(match kind {
        Kind::Number | Kind::Range => shown(n),
        Kind::Date => in_days(whole)?.to_string(),
        Kind::Month => {
            let (y, m) = (whole.div_euclid(12) + 1970, whole.rem_euclid(12) + 1);
            (1..=LAST).contains(&y).then(|| format!("{y:04}-{m:02}"))?
        }
        Kind::Week => {
            in_days(whole)?;
            let (y, w) = week_of(whole.div_euclid(DAY));
            (1..=LAST).contains(&y).then(|| format!("{y:04}-W{w:02}"))?
        }
        Kind::Time => show_time(whole.rem_euclid(DAY)),
        Kind::Local => format!("{}T{}", in_days(whole)?, show_time(whole.rem_euclid(DAY))),
        _ => return None,
    })
}

/// How far the steps of a field go when it says nothing, and what one is on its scale.
pub(crate) fn steps(kind: Kind) -> (f64, f64) {
    match kind {
        Kind::Date => (1.0, DAY as f64),
        Kind::Month => (1.0, 1.0),
        Kind::Week => (1.0, 7.0 * DAY as f64),
        Kind::Time | Kind::Local => (60.0, 1000.0),
        _ => (1.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_that_are_some_and_that_are_none() {
        for (t, n) in [("0", 0.0), ("-1.5", -1.5), (".5", 0.5), ("1e3", 1000.0), ("2E-1", 0.2), ("007", 7.0)] {
            assert_eq!(strict(t), Some(n), "{t}");
        }
        for t in ["", "+1", " 1", "1 ", "1.", "e3", "1e", "--1", "0x1", "inf", "NaN", "1e999", "1,5"] {
            assert_eq!(strict(t), None, "{t}");
        }
        for (t, n) in [(" +3px", Some(3.0)), ("1.x", Some(1.0)), ("-.5e1e", Some(-5.0)), ("2e", Some(2.0)), ("-", None), (".", None), ("x1", None)] {
            assert_eq!(loose(t), n, "{t}");
        }
        assert_eq!((whole("-12a"), whole(" +7"), whole("x"), whole("")), (Some(-12), Some(7), None, None));
        assert_eq!((shown(0.1 + 0.2), shown(1e21), shown(1e-7), shown(-0.0)), ("0.30000000000000004".into(), "1e+21".into(), "1e-7".into(), "0".into()));
    }

    #[test]
    fn days_go_there_and_back() {
        let mut known = Date { year: 1, month: 1, day: 1 };
        let first = known.days();
        for n in 0..1_200_000 {
            assert_eq!((known.days(), Date::of_days(first + n)), (first + n, known));
            known.day += 1;
            if known.day > days_in(known.year, known.month) {
                (known.day, known.month) = (1, known.month + 1);
            }
            if known.month > 12 {
                (known.month, known.year) = (1, known.year + 1);
            }
        }
        assert_eq!(Date { year: 1970, month: 1, day: 1 }.days(), 0);
        assert_eq!(Date { year: 2027, month: 1, day: 1 }.weekday(), 4);
    }

    #[test]
    fn each_kind_has_its_texts() {
        let all = [
            (Kind::Date, "2024-02-29", Some("2024-02-29")),
            (Kind::Date, "2023-02-29", None),
            (Kind::Date, "2023-2-09", None),
            (Kind::Date, "0000-01-01", None),
            (Kind::Date, "10000-01-01", Some("10000-01-01")),
            (Kind::Month, "1969-12", Some("1969-12")),
            (Kind::Month, "2024-13", None),
            (Kind::Week, "2020-W53", Some("2020-W53")),
            (Kind::Week, "2021-W53", None),
            (Kind::Week, "2026-W01", Some("2026-W01")),
            (Kind::Week, "2026-W00", None),
            (Kind::Time, "23:59", Some("23:59")),
            (Kind::Time, "23:59:00.000", Some("23:59")),
            (Kind::Time, "00:00:01.5", Some("00:00:01.5")),
            (Kind::Time, "24:00", None),
            (Kind::Time, "1:00", None),
            (Kind::Time, "01:00:00.1234", None),
            (Kind::Local, "2024-01-01 10:30", Some("2024-01-01T10:30")),
            (Kind::Local, "2024-01-01T10:30:00", Some("2024-01-01T10:30")),
            (Kind::Local, "2024-01-01", None),
        ];
        for (kind, t, want) in all {
            assert_eq!(number(kind, t).and_then(|n| text(kind, n)).as_deref(), want, "{t}");
        }
    }
}
