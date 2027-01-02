//! What servers said about themselves: that they are to be asked with TLS alone (RFC 6797), and that they speak HTTP/3
//! (RFC 7838). It lies in a small file, and a line that makes no sense there counts for nothing.

use crate::connect::Answer;
use crate::{header, lock, now};
use breener_url::Url;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
struct All {
    /// Until when, whether for the names below it too, and when it was said. That is 0 if a private tab heard it, and
    /// then it is not written down.
    secure: HashMap<String, (i64, bool, i64)>,
    /// The port of UDP for a name and a port, and until when.
    third: HashMap<String, (i64, u16)>,
}
pub struct Known {
    path: Option<PathBuf>,
    all: Mutex<All>,
}
impl Known {
    pub fn new(dir: Option<&Path>) -> Self {
        let path = dir.map(|d| d.join("servers"));
        let mut all = All::default();
        let text = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        for line in text.lines() {
            let mut w = line.split(' ');
            let (Some(kind), Some(host), Some(end), Some(more)) = (w.next(), w.next(), w.next().and_then(|e| e.parse().ok()), w.next()) else { continue };
            if end < now() {
                continue;
            }
            match kind {
                "tls" => drop(all.secure.insert(host.into(), (end, more == "1", w.next().and_then(|t| t.parse().ok()).unwrap_or(1)))),
                "h3" => drop(more.parse().map(|p| all.third.insert(host.into(), (end, p)))),
                _ => {}
            }
        }
        Self { path, all: Mutex::new(all) }
    }
    fn write(&self, all: &All) {
        let Some(path) = &self.path else { return };
        let mut text = String::new();
        for (host, (end, below, since)) in all.secure.iter().filter(|s| s.1 .2 != 0) {
            text += &format!("tls {host} {end} {} {since}\n", u8::from(*below));
        }
        for (host, (end, port)) in &all.third {
            text += &format!("h3 {host} {end} {port}\n");
        }
        let part = path.with_extension("new");
        let _ = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, path));
    }
    pub fn secure(&self, host: &str) -> bool {
        let all = lock(&self.all);
        let mut name = host;
        loop {
            if all.secure.get(name).is_some_and(|(end, below, _)| *end > now() && (*below || name == host)) {
                return true;
            }
            match name.split_once('.') {
                Some((_, rest)) => name = rest,
                None => return false,
            }
        }
    }
    pub fn third(&self, url: &Url) -> Option<u16> {
        lock(&self.all).third.get(&format!("{}:{}", url.host, url.port())).filter(|t| t.0 > now()).map(|t| t.1)
    }
    /// HTTP/3 did not work there, so it is not tried for a while.
    pub fn forget_third(&self, url: &Url) {
        lock(&self.all).third.insert(format!("{}:{}", url.host, url.port()), (0, 0));
    }

    /// Forget what was said at this time or later, and all ways that are only faster.
    pub fn clear(&self, since: i64) {
        let mut all = lock(&self.all);
        all.secure.retain(|_, s| s.2 < since);
        all.third.clear();
        self.write(&all);
    }

    pub fn hear(&self, url: &Url, answer: &Answer, private: bool) {
        if url.scheme != "https" {
            return;
        }
        let mut changed = false;
        let mut all = lock(&self.all);
        // A name made of numbers is no name (section 8.1.1).
        let named = url.host.bytes().any(|b| b.is_ascii_alphabetic()) && !url.host.contains(':');
        if let Some(field) = header(answer, "strict-transport-security").filter(|_| named) {
            let mut parts = field.split(';').map(str::trim);
            let age = parts.clone().find_map(|p| p.to_ascii_lowercase().strip_prefix("max-age=").and_then(|n| n.trim_matches('"').parse::<i64>().ok()));
            let below = parts.any(|p| p.eq_ignore_ascii_case("includesubdomains"));
            match age {
                Some(0) => changed |= all.secure.remove(&url.host).is_some(),
                Some(age) => {
                    let before = all.secure.get(&url.host).map(|o| o.2);
                    let said = if private { before.unwrap_or(0) } else { before.filter(|b| *b != 0).unwrap_or_else(now) };
                    let new = (now() + age.clamp(0, 63_072_000), below, said);
                    let old = all.secure.insert(url.host.clone(), new);
                    // Each answer says it once more, and a day more or less is not worth a file.
                    changed |= said != 0 && old.is_none_or(|o| o.1 != below || o.2 != said || new.0 - o.0 > 86400);
                }
                None => {}
            }
        }
        if let Some(field) = header(answer, "alt-svc").filter(|_| !private) {
            let key = format!("{}:{}", url.host, url.port());
            if let Some((port, age)) = third(field) {
                let old = all.third.get(&key).copied();
                let end = now() + age;
                // One that failed is left alone until the next start.
                if old.is_none_or(|o| o.0 != 0 && (o.1 != port || end - o.0 > 3600)) {
                    all.third.insert(key, (end, port));
                    changed = true;
                }
            }
        }
        if changed {
            self.write(&all);
        }
    }
}

/// The port and the time of an offer of HTTP/3 on the same host.
fn third(field: &str) -> Option<(u16, i64)> {
    field.split(',').find_map(|offer| {
        let mut parts = offer.split(';').map(str::trim);
        let place = parts.next()?.strip_prefix("h3=")?.trim_matches('"');
        let port = place.strip_prefix(':')?.parse().ok()?;
        let age = parts.find_map(|p| p.strip_prefix("ma=")?.trim_matches('"').parse().ok()).unwrap_or(86400);
        (port > 0).then_some((port, i64::clamp(age, 0, 2_592_000)))
    })
}

#[test]
fn offers_are_read() {
    assert_eq!(third("h3=\":443\"; ma=106400,h3-29=\":443\"; ma=106400"), Some((443, 106_400)));
    assert_eq!(third("h2=\"alt.example:8000\""), None);
    assert_eq!(third("clear"), None);
}
