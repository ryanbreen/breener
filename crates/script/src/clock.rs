//! What time it is where this machine is: the offsets of its zone, from the file that the system has (RFC 9636).

use std::sync::OnceLock;

#[derive(Default)]
struct Zone {
    /// When each offset begins, in seconds since 1970, and which one it is.
    steps: Vec<(i64, usize)>,
    /// Each with its seconds and its name.
    kinds: Vec<(i32, String)>,
}

fn number(b: &[u8], at: usize, size: usize) -> Option<i64> {
    let own = b.get(at..at + size)?;
    let n = own.iter().fold(0i64, |n, b| n << 8 | i64::from(*b));
    Some(if size == 4 { i64::from(n as i32) } else { n })
}
fn read(b: &[u8]) -> Option<Zone> {
    let head = |at: usize| -> Option<[usize; 6]> {
        if b.get(at..at + 4)? != b"TZif" {
            return None;
        }
        let mut out = [0; 6];
        for (n, o) in out.iter_mut().enumerate() {
            *o = usize::try_from(number(b, at + 20 + 4 * n, 4)?).ok()?;
        }
        Some(out)
    };
    // The first part has times of 4 bytes, and a second one those of 8 bytes.
    let (mut at, mut size) = (0, 4);
    let [mut utc, mut std, mut leap, mut times, mut kinds, mut chars] = head(0)?;
    if *b.get(4)? >= b'2' {
        at = 44 + times * 5 + kinds * 6 + chars + leap * 8 + std + utc;
        size = 8;
        [utc, std, leap, times, kinds, chars] = head(at)?;
    }
    let _ = (utc, std, leap);
    at += 44;
    let (index, types) = (at + times * size, at + times * (size + 1));
    let names = b.get(types + kinds * 6..types + kinds * 6 + chars)?;
    let mut out = Zone::default();
    for n in 0..times {
        out.steps.push((number(b, at + n * size, size)?, usize::from(*b.get(index + n)?)));
    }
    for n in 0..kinds {
        let from = usize::from(*b.get(types + n * 6 + 5)?);
        let name = names.get(from..)?.split(|c| *c == 0).next()?;
        out.kinds.push((number(b, types + n * 6, 4)? as i32, String::from_utf8_lossy(name).into_owned()));
    }
    (!out.kinds.is_empty()).then_some(out)
}
fn here() -> &'static Zone {
    static ZONE: OnceLock<Zone> = OnceLock::new();
    ZONE.get_or_init(|| std::fs::read("/etc/localtime").ok().and_then(|b| read(&b)).unwrap_or_default())
}
fn at(z: &Zone, utc: f64) -> Option<&(i32, String)> {
    let mut s = (utc / 1000.0).floor() as i64;
    // A file that ends before this year says how it goes on in a rule. The same day of an earlier year is as good: the
    // calendar comes again every 400 years, and the days of the week every 28 within a century.
    if let Some(last) = z.steps.last() {
        const YEARS: i64 = 28 * 1461 * 86400 / 4;
        while s > last.0 && last.0 > 1_900_000_000 {
            s -= YEARS;
        }
    }
    let n = z.steps.partition_point(|t| t.0 <= s);
    let kind = if n == 0 { 0 } else { z.steps[n - 1].1 };
    z.kinds.get(kind).or_else(|| z.kinds.first())
}
/// Milliseconds that are added to UTC.
pub fn offset(utc: f64) -> f64 {
    at(here(), utc).map_or(0.0, |k| f64::from(k.0) * 1000.0)
}
pub fn zone(utc: f64) -> String {
    at(here(), utc).map_or_else(|| "UTC".to_owned(), |k| k.1.clone())
}
/// The offset and the short name of a zone that is named, if the system knows it.
pub fn named(name: &str, utc: f64) -> Option<(f64, String)> {
    thread_local!(static KNOWN: std::cell::RefCell<std::collections::HashMap<String, Option<Zone>>> = std::cell::RefCell::default());
    // The name comes from a page and becomes the name of a file, so nothing else may be in it.
    let plain = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'));
    if name.len() > 60 || name.split('/').count() > 3 || !name.split('/').all(plain) {
        return None;
    }
    KNOWN.with_borrow_mut(|known| {
        if known.len() > 1000 {
            known.clear();
        }
        let z = known.entry(name.to_owned()).or_insert_with(|| std::fs::read(format!("/usr/share/zoneinfo/{name}")).ok().and_then(|b| read(&b)));
        at(z.as_ref()?, utc).map(|k| (f64::from(k.0) * 1000.0, k.1.clone()))
    })
}
/// The name of the zone as `Intl` gives it.
pub fn name() -> String {
    let link = std::fs::read_link("/etc/localtime").map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    link.split_once("zoneinfo/").map_or_else(|| "UTC".to_owned(), |p| p.1.to_owned())
}
