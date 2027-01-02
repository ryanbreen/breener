//! What servers said about themselves: that they are to be asked with TLS alone (RFC 6797), and that they speak HTTP/3
//! (RFC 7838). It lies in a small file, and a line that makes no sense there counts for nothing. Private tabs read that
//! list, and have one of their own for what they hear, which changes nothing for others and ends with them.

use crate::connect::Answer;
use crate::{header, lock, now};
use breener_url::Url;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
struct All {
    /// Until when, whether for the names below it too, and when it was said.
    secure: HashMap<String, (i64, bool, i64)>,
    /// The port of UDP for a name and a port, and until when.
    third: HashMap<String, (i64, u16)>,
}
/// One list for each jar, of which that of 0 is the one in the file.
type Lists = HashMap<u32, All>;
pub struct Known {
    path: Option<PathBuf>,
    all: Mutex<Lists>,
}
impl Known {
    /// Read the list, and write it only if the file is OURS.
    pub fn new(dir: Option<&Path>, ours: bool) -> Self {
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
        Self { path: path.filter(|_| ours), all: Mutex::new(HashMap::from([(0, all)])) }
    }
    /// Write it down as a whole. To be SURE of it takes longer.
    fn write(&self, all: &All, sure: bool) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let mut text = String::new();
        for (host, (end, below, since)) in &all.secure {
            text += &format!("tls {host} {end} {} {since}\n", u8::from(*below));
        }
        for (host, (end, port)) in &all.third {
            text += &format!("h3 {host} {end} {port}\n");
        }
        let part = path.with_extension("new");
        let done = breener_store::open(&part, true).and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| if sure { f.sync_all() } else { Ok(()) }));
        done.and_then(|()| std::fs::rename(&part, path)).or_else(|e| {
            let _ = std::fs::remove_file(&part);
            // To leave nothing takes no room.
            if sure && text.is_empty() { breener_store::open(path, true)?.sync_all() } else { Err(e) }
        })
    }
    pub fn secure(&self, host: &str, jar: u32) -> bool {
        let all = lock(&self.all);
        let lists = || [0, jar].into_iter().filter_map(|j| all.get(&j));
        let mut name = host;
        loop {
            if lists().filter_map(|l| l.secure.get(name)).any(|(end, below, _)| *end > now() && (*below || name == host)) {
                return true;
            }
            match name.split_once('.') {
                Some((_, rest)) => name = rest,
                None => return false,
            }
        }
    }
    pub fn third(&self, url: &Url, jar: u32) -> Option<u16> {
        let (all, name) = (lock(&self.all), format!("{}:{}", url.host, url.port()));
        // What the tab itself learned comes first.
        let found = [jar, 0].into_iter().find_map(|j| all.get(&j)?.third.get(&name));
        found.filter(|t| t.0 > now()).map(|t| t.1)
    }
    /// HTTP/3 did not work there, so it is not tried for a while.
    pub fn forget_third(&self, url: &Url, jar: u32) {
        lock(&self.all).entry(jar).or_default().third.insert(format!("{}:{}", url.host, url.port()), (0, 0));
    }
    /// Forget what private tabs heard.
    pub fn forget(&self, jar: u32) {
        lock(&self.all).retain(|j, _| *j == 0 || *j > jar);
    }

    /// Forget what was said at this time or later, and all ways that are only faster.
    pub fn clear(&self, since: i64) -> io::Result<()> {
        let mut all = lock(&self.all);
        let all = all.entry(0).or_default();
        all.secure.retain(|_, s| s.2 < since);
        all.third.clear();
        self.write(all, true)
    }

    /// Take up what an answer says. SECURE is false for a part of a page of another site, as such a site could write a name
    /// for somebody into this list, and read it on other pages.
    pub fn hear(&self, url: &Url, answer: &Answer, jar: u32, secure: bool) {
        if url.scheme != "https" {
            return;
        }
        let mut changed = false;
        let mut all = lock(&self.all);
        let all = all.entry(jar).or_default();
        // A name made of numbers is no name (section 8.1.1).
        let named = secure && url.host.bytes().any(|b| b.is_ascii_alphabetic()) && !url.host.contains(':');
        if let Some(field) = header(answer, "strict-transport-security").filter(|_| named) {
            let mut parts = field.split(';').map(str::trim);
            let age = parts.clone().find_map(|p| p.to_ascii_lowercase().strip_prefix("max-age=").and_then(|n| n.trim_matches('"').parse::<i64>().ok()));
            let below = parts.any(|p| p.eq_ignore_ascii_case("includesubdomains"));
            match age {
                Some(0) => changed |= all.secure.remove(&url.host).is_some(),
                Some(age) => {
                    let said = all.secure.get(&url.host).map_or_else(now, |o| o.2);
                    let new = (now() + age.clamp(0, 63_072_000), below, said);
                    let old = all.secure.insert(url.host.clone(), new);
                    // Each answer says it once more, and a day more or less is not worth a file.
                    changed |= old.is_none_or(|o| o.1 != below || new.0 - o.0 > 86400);
                }
                None => {}
            }
        }
        if let Some(field) = header(answer, "alt-svc").filter(|_| jar == 0) {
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
        if changed && jar == 0 {
            let _ = self.write(all, false);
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

/// What private tabs hear is theirs alone, and the list of all others is theirs to read.
#[test]
fn private_tabs_leave_the_list_alone() {
    let known = Known::new(None, true);
    let set = |jar: u32, host: &str, end: i64| {
        lock(&known.all).entry(jar).or_default().secure.insert(host.into(), (end, true, now()));
    };
    let far = now() + 999;
    set(0, "one.example", far);
    set(7, "two.example", far);
    let (one, two) = ("www.one.example", "www.two.example");
    assert_eq!([(one, 0), (one, 7), (two, 7), (two, 0), (two, 8)].map(|(h, j)| known.secure(h, j)), [true, true, true, false, false]);
    let url = Url::parse("https://one.example").unwrap();
    lock(&known.all).entry(0).or_default().third.insert("one.example:443".into(), (far, 443));
    known.forget_third(&url, 7);
    assert_eq!([0, 7, 8].map(|j| known.third(&url, j)), [Some(443), None, Some(443)]);
    known.forget(7);
    assert!(!known.secure(two, 7) && known.secure(one, 0) && known.third(&url, 7) == Some(443));
}

#[test]
fn offers_are_read() {
    assert_eq!(third("h3=\":443\"; ma=106400,h3-29=\":443\"; ma=106400"), Some((443, 106_400)));
    assert_eq!(third("h2=\"alt.example:8000\""), None);
    assert_eq!(third("clear"), None);
}
