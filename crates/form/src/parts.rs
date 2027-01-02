//! Dates and times as a person writes them: part by part, in the order that Americans have, while the value stays in
//! the form of the standard. A part that is not there yet is `_`, as in `2027-__-05`.

use crate::number::{days_in, number, show_time, text, weeks_in, DAY};
use crate::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Year,
    Month,
    Day,
    Week,
    Hour,
    Minute,
    Second,
    /// Before noon, or after it.
    Half,
}
#[derive(Clone, Default, PartialEq, Debug)]
struct When {
    year: Option<i64>,
    month: Option<u32>,
    day: Option<u32>,
    week: Option<u32>,
    hour: Option<u32>,
    minute: Option<u32>,
    second: Option<u32>,
    milli: u32,
}
/// A part, or what stands between two: what is shown, and whether it is only a hint.
#[derive(Clone, PartialEq, Debug)]
pub struct Shown {
    pub unit: Option<Unit>,
    pub text: String,
    pub hint: bool,
}

fn has_day(kind: Kind) -> bool {
    matches!(kind, Kind::Date | Kind::Local)
}
fn has_time(kind: Kind) -> bool {
    matches!(kind, Kind::Time | Kind::Local)
}
fn read(kind: Kind, raw: &str) -> When {
    let mut w = When::default();
    let (date, time) = match kind {
        Kind::Local => raw.split_once(['T', ' ']).unwrap_or((raw, "")),
        Kind::Time => ("", raw),
        _ => (raw, ""),
    };
    let n = |t: Option<&str>| t.and_then(|t| t.parse::<u32>().ok());
    let mut d = date.split('-');
    w.year = d.next().and_then(|y| y.parse::<i64>().ok());
    match kind {
        Kind::Week => w.week = n(d.next().and_then(|t| t.strip_prefix('W'))),
        _ => (w.month, w.day) = (n(d.next()), n(d.next())),
    }
    let mut t = time.split(':');
    (w.hour, w.minute) = (n(t.next()), n(t.next()));
    if let Some(s) = t.next() {
        let (s, part) = s.split_once('.').unwrap_or((s, ""));
        w.second = s.parse().ok();
        w.milli = format!("{part:0<3}").parse().unwrap_or(0);
    }
    w
}
fn write(kind: Kind, w: &When) -> String {
    let n = |v: Option<u32>| v.map_or("__".into(), |v| format!("{v:02}"));
    let year = w.year.map_or("____".into(), |y| format!("{y:04}"));
    let time = || {
        let (h, m) = (n(w.hour), n(w.minute));
        match w.second {
            Some(s) if s != 0 || w.milli != 0 => {
                if let (Some(h), Some(m)) = (w.hour, w.minute) {
                    return show_time(i64::from((h * 60 + m) * 60 + s) * 1000 + i64::from(w.milli));
                }
                format!("{h}:{m}:{s:02}")
            }
            _ => format!("{h}:{m}"),
        }
    };
    match kind {
        Kind::Date => format!("{year}-{}-{}", n(w.month), n(w.day)),
        Kind::Month => format!("{year}-{}", n(w.month)),
        Kind::Week => format!("{year}-W{}", n(w.week)),
        Kind::Time => time(),
        _ => format!("{year}-{}-{}T{}", n(w.month), n(w.day), time()),
    }
}
/// Whether any part is there.
pub fn is_begun(raw: &str) -> bool {
    raw.bytes().any(|b| b.is_ascii_digit())
}

/// The months by their names.
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// What the field shows. SECONDS says whether those are asked for too.
pub fn shown(kind: Kind, raw: &str, seconds: bool) -> Vec<Shown> {
    let w = read(kind, raw);
    let mut out = Vec::new();
    let fixed = |out: &mut Vec<Shown>, t: &str| out.push(Shown { unit: None, text: t.into(), hint: false });
    let part = |out: &mut Vec<Shown>, unit, own: Option<String>, hint: &str| {
        out.push(Shown { unit: Some(unit), hint: own.is_none(), text: own.unwrap_or_else(|| hint.into()) });
    };
    let two = |v: Option<u32>| v.map(|v| format!("{v:02}"));
    let year = w.year.map(|y| format!("{y:04}"));
    match kind {
        Kind::Month => {
            part(&mut out, Unit::Month, w.month.and_then(|m| MONTHS.get((m as usize).wrapping_sub(1))).map(|m| (*m).into()), "month");
            fixed(&mut out, " ");
            part(&mut out, Unit::Year, year, "year");
        }
        Kind::Week => {
            fixed(&mut out, "Week ");
            part(&mut out, Unit::Week, two(w.week), "--");
            fixed(&mut out, ", ");
            part(&mut out, Unit::Year, year, "year");
        }
        _ => {
            if has_day(kind) {
                part(&mut out, Unit::Month, two(w.month), "mm");
                fixed(&mut out, "/");
                part(&mut out, Unit::Day, two(w.day), "dd");
                fixed(&mut out, "/");
                part(&mut out, Unit::Year, year, "yyyy");
            }
            if has_time(kind) {
                if has_day(kind) {
                    fixed(&mut out, ", ");
                }
                part(&mut out, Unit::Hour, two(w.hour.map(|h| (h + 11) % 12 + 1)), "--");
                fixed(&mut out, ":");
                part(&mut out, Unit::Minute, two(w.minute), "--");
                if seconds || w.second.is_some_and(|s| s != 0) {
                    fixed(&mut out, ":");
                    part(&mut out, Unit::Second, two(w.second.or(w.minute.map(|_| 0))), "--");
                }
                fixed(&mut out, " ");
                part(&mut out, Unit::Half, w.hour.map(|h| if h < 12 { "AM" } else { "PM" }.into()), "--");
            }
        }
    }
    out
}
/// A value as it is written in a sentence.
pub fn spoken(kind: Kind, value: &str) -> Option<String> {
    if !kind.is_dated() {
        return Some(value.to_owned());
    }
    number(kind, value)?;
    Some(shown(kind, value, false).into_iter().map(|s| s.text).collect())
}

fn limits(w: &When, unit: Unit) -> (i64, i64) {
    match unit {
        Unit::Year => (1, 9999),
        Unit::Month => (1, 12),
        Unit::Day => (1, i64::from(w.month.map_or(31, |m| days_in(w.year.unwrap_or(2000), m)))),
        Unit::Week => (1, i64::from(w.year.map_or(53, weeks_in))),
        Unit::Hour => (0, 23),
        Unit::Minute | Unit::Second => (0, 59),
        Unit::Half => (0, 1),
    }
}
fn get(w: &When, unit: Unit) -> Option<i64> {
    match unit {
        Unit::Year => w.year,
        Unit::Month => w.month.map(i64::from),
        Unit::Day => w.day.map(i64::from),
        Unit::Week => w.week.map(i64::from),
        Unit::Hour => w.hour.map(i64::from),
        Unit::Minute => w.minute.map(i64::from),
        Unit::Second => w.second.map(i64::from),
        Unit::Half => w.hour.map(|h| i64::from(h >= 12)),
    }
}
fn set(w: &mut When, unit: Unit, n: Option<i64>) {
    let small = n.map(|n| n.clamp(0, 99) as u32);
    match unit {
        Unit::Year => w.year = n,
        Unit::Month => w.month = small,
        Unit::Day => w.day = small,
        Unit::Week => w.week = small,
        Unit::Hour => w.hour = small,
        Unit::Minute => w.minute = small,
        Unit::Second => (w.second, w.milli) = (small, 0),
        Unit::Half => w.hour = w.hour.map(|h| h % 12 + if n == Some(1) { 12 } else { 0 }),
    }
    // The thirty-first goes along to a shorter month.
    if matches!(unit, Unit::Month) {
        let most = limits(w, Unit::Day).1 as u32;
        w.day = w.day.map(|d| d.min(most));
    }
}
/// A part goes up or down, and around at its end. An empty one begins at the year YEAR, or at its first or last value.
pub fn turn(kind: Kind, raw: &str, unit: Unit, by: i64, year: i64) -> String {
    let mut w = read(kind, raw);
    let (low, high) = limits(&w, unit);
    let n = match get(&w, unit) {
        Some(n) => (n + by - low).rem_euclid(high - low + 1) + low,
        None if unit == Unit::Year => year,
        None => if by > 0 { low } else { high },
    };
    set(&mut w, unit, Some(n));
    write(kind, &w)
}
pub fn clear(kind: Kind, raw: &str, unit: Unit) -> String {
    let mut w = read(kind, raw);
    if unit != Unit::Half {
        set(&mut w, unit, None);
    }
    write(kind, &w)
}
/// A digit or a letter for a part. DIGITS are those that this part got before, and they are cleared once it is done.
/// Given back is what the field holds, and whether the next part has the turn.
pub fn typed(kind: Kind, raw: &str, unit: Unit, digits: &mut String, c: char) -> Option<(String, bool)> {
    let mut w = read(kind, raw);
    if unit == Unit::Half {
        let n = match c.to_ascii_lowercase() {
            'a' => 0,
            'p' => 1,
            _ => return None,
        };
        set(&mut w, unit, Some(n));
        return Some((write(kind, &w), false));
    }
    if unit == Unit::Month && c.is_ascii_alphabetic() {
        // The first month from here on that begins with this letter.
        let now = w.month.unwrap_or(0) as usize;
        let m = (0..12).map(|n| (now + n) % 12).find(|n| MONTHS[*n].starts_with(c.to_ascii_uppercase()))?;
        set(&mut w, unit, Some(m as i64 + 1));
        return Some((write(kind, &w), false));
    }
    if !c.is_ascii_digit() {
        return None;
    }
    digits.push(c);
    let wide = if unit == Unit::Year { 4 } else { 2 };
    let mut n = digits.parse::<i64>().unwrap_or(0);
    let clock = unit == Unit::Hour;
    let (low, high) = if clock { (1, 12) } else { limits(&When { month: None, year: None, ..w.clone() }, unit) };
    let full = digits.len() >= wide;
    if full && n > high || clock && full && n == 0 {
        // Twenty-five is no month, but five is.
        *digits = c.to_string();
        n = digits.parse().unwrap_or(0);
    }
    let done = digits.len() >= wide || unit != Unit::Year && n * 10 > high;
    if done {
        digits.clear();
    }
    if n < low {
        set(&mut w, unit, None);
        return Some((write(kind, &w), false));
    }
    if clock {
        let after = w.hour.is_some_and(|h| h >= 12);
        n = n % 12 + if after { 12 } else { 0 };
    }
    set(&mut w, unit, Some(n));
    Some((write(kind, &w), done))
}

/// What somebody pastes, in any of the ways that people write a day.
pub fn pasted(kind: Kind, t: &str) -> Option<String> {
    let t = t.trim();
    if let Some(n) = number(kind, t) {
        return text(kind, n);
    }
    let parts: Vec<i64> = t.split(['/', '.', '-']).map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let [m, d, y] = parts[..] else { return None };
    let own = format!("{y:04}-{m:02}-{d:02}");
    (kind == Kind::Date && number(kind, &own).is_some()).then_some(own)
}
/// The day that a calendar opens at, in days since 1970.
pub fn day(kind: Kind, raw: &str) -> Option<i64> {
    let n = number(kind, raw)?;
    Some(match kind {
        Kind::Date | Kind::Week | Kind::Local => (n as i64).div_euclid(DAY),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(kind: Kind, raw: &str) -> String {
        shown(kind, raw, false).into_iter().map(|s| s.text).collect()
    }
    /// Type into the parts of a field, one after the other.
    fn write_in(kind: Kind, keys: &str) -> String {
        let units: Vec<Unit> = shown(kind, "", false).into_iter().filter_map(|s| s.unit).collect();
        let (mut raw, mut at, mut digits) = (String::new(), 0, String::new());
        for c in keys.chars() {
            if c == '>' {
                (at, digits) = (at + 1, String::new());
            } else if let Some((new, done)) = typed(kind, &raw, units[at], &mut digits, c) {
                raw = new;
                at = (at + usize::from(done)).min(units.len() - 1);
            }
        }
        raw
    }

    #[test]
    fn digits_find_their_part() {
        let cases = [
            (Kind::Date, "01052027", "2027-01-05"),
            (Kind::Date, "1>52027", "2027-01-05"),
            (Kind::Date, "252027", "2027-02-05"),
            (Kind::Date, "13", "____-03-__"),
            (Kind::Date, "0", "____-__-__"),
            (Kind::Time, "930p", "21:30"),
            (Kind::Time, "1200a", "00:00"),
            (Kind::Time, "0305", "03:05"),
            (Kind::Local, "123120270915p", "2027-12-31T21:15"),
            (Kind::Month, "jj", "____-06"),
            (Kind::Month, "f>2027", "2027-02"),
            (Kind::Week, "5>2027", "2027-W05"),
            (Kind::Week, "62027", "2027-W06"),
        ];
        for (kind, keys, want) in cases {
            assert_eq!(write_in(kind, keys), want, "{keys}");
        }
    }

    #[test]
    fn parts_go_around() {
        assert_eq!(turn(Kind::Date, "2024-01-31", Unit::Month, 1, 2027), "2024-02-29");
        assert_eq!(turn(Kind::Date, "2024-02-29", Unit::Day, 1, 2027), "2024-02-01");
        assert_eq!(turn(Kind::Date, "", Unit::Year, 1, 2027), "2027-__-__");
        assert_eq!(turn(Kind::Time, "23:30", Unit::Hour, 1, 2027), "00:30");
        assert_eq!(turn(Kind::Time, "23:30", Unit::Half, 1, 2027), "11:30");
        assert_eq!(clear(Kind::Local, "2024-02-29T10:00:05", Unit::Minute), "2024-02-29T10:__:05");
        assert_eq!((all(Kind::Local, "2024-02-09T13:05"), all(Kind::Date, ""), all(Kind::Week, "2024-W07")), ("02/09/2024, 01:05 PM".into(), "mm/dd/yyyy".into(), "Week 07, 2024".into()));
        assert_eq!((pasted(Kind::Date, " 2/9/2024 "), pasted(Kind::Date, "2024-02-09"), pasted(Kind::Date, "31/12/2024")), (Some("2024-02-09".into()), Some("2024-02-09".into()), None));
        assert_eq!(spoken(Kind::Month, "2024-02").as_deref(), Some("February 2024"));
    }
}
