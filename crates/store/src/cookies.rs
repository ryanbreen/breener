//! Cookies after the draft that follows RFC 6265 (draft-ietf-httpbis-rfc6265bis, December 2025): who may set one, who
//! gets it back, and for how long it stays.
//!
//! Cookies of third parties are neither kept nor sent, whatever they say of themselves. Only the site whose page
//! is open can have any.

use crate::{Log, State};
use breener_url::{is_ending, registered, Url};
use breener_wire::{wire, Bytes};
use std::collections::HashMap;
use std::io;
use std::path::Path;

/// How many cookies a registered domain and all its hosts can have, and how many there can be in all.
const MOST_OF_ONE: usize = 180;
const MOST: usize = 3000;
/// The longest name and value together, the longest attribute, and the longest life in seconds.
const LONGEST: usize = 4096;
const ATTRIBUTE: usize = 1024;
const LIFE: i64 = 400 * 86_400;

/// Who gets a cookie when one site's page asks another site.
const DEFAULT: u8 = 0;
const NONE: u8 = 1;
const LAX: u8 = 2;
const STRICT: u8 = 3;

wire! {
    struct Cookie {
        name: Bytes,
        value: Bytes,
        /// Without a dot at its start.
        domain: String,
        /// Whether only this host gets it, and none below it.
        alone: bool,
        path: String,
        secure: bool,
        /// Whether no script may know of it.
        hidden: bool,
        same: u8,
        /// When it ends. None is at the end of the session.
        ends: Option<i64>,
        made: i64,
        used: i64,
    }
}
wire! {
    enum Change {
        Set { cookie: Cookie } = 1,
        Drop { name: Bytes, domain: String, alone: bool, path: String } = 2,
        /// All that were made or sent at this time or later.
        Clear { since: i64 } = 3,
    }
}

/// A request or a script that reads cookies or sets them.
pub struct Ask<'a> {
    pub url: &'a Url,
    /// Whether the page that asks is of the same site, and so is the page that is shown. Also so for what a person asks for
    /// themselves.
    pub own: bool,
    /// Whether the answer takes the place of the page that is shown.
    pub visit: bool,
    /// Whether the method only asks, as GET does.
    pub safe: bool,
    pub script: bool,
}
impl Ask<'_> {
    /// Whether nobody on the way can read along. What is on this machine never leaves it.
    fn secure(&self) -> bool {
        self.url.scheme == "https" || is_here(&self.url.host)
    }
}
/// Whether a host is this machine itself.
pub fn is_here(host: &str) -> bool {
    let four = host.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback());
    four || host == "[::1]" || host == "localhost" || host.ends_with(".localhost")
}

/// All cookies by the registered domain that they belong to, and those of one in the order in which they were made.
#[derive(Default)]
pub struct Cookies {
    all: HashMap<String, Vec<Cookie>>,
    count: usize,
}
impl Cookies {
    fn of(&self, domain: &str) -> &[Cookie] {
        self.all.get(registered(domain)).map_or(&[], |v| v)
    }
    fn place(&self, name: &[u8], domain: &str, alone: bool, path: &str) -> Option<usize> {
        self.of(domain).iter().position(|c| c.name.0 == name && c.domain == domain && c.alone == alone && c.path == path)
    }
    fn retain(&mut self, keep: impl Fn(&Cookie) -> bool) {
        self.all.values_mut().for_each(|v| v.retain(&keep));
        self.all.retain(|_, v| !v.is_empty());
        self.count = self.all.values().map(Vec::len).sum();
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    /// The one to go when there are too many: one that is over, then one that anybody on the way could have set, and
    /// among those of one kind the one that was not sent for the longest time.
    fn worst<'a>(of: impl Iterator<Item = &'a Cookie>, now: i64, by_kind: bool) -> Option<Change> {
        let c = of.min_by_key(|c| (c.ends.is_none_or(|e| e > now), by_kind && c.secure, c.used))?;
        Some(Change::Drop { name: c.name.clone(), domain: c.domain.clone(), alone: c.alone, path: c.path.clone() })
    }
}
impl State for Cookies {
    type Change = Change;
    fn apply(&mut self, c: Change) {
        match c {
            Change::Set { mut cookie } => {
                let at = self.place(&cookie.name.0, &cookie.domain, cookie.alone, &cookie.path);
                let own = self.all.entry(registered(&cookie.domain).to_owned()).or_default();
                match at {
                    // It keeps its place and its age.
                    Some(n) => {
                        cookie.made = own[n].made;
                        own[n] = cookie;
                    }
                    None => {
                        own.push(cookie);
                        self.count += 1;
                    }
                }
            }
            Change::Drop { name, domain, alone, path } => {
                if let Some(n) = self.place(&name.0, &domain, alone, &path) {
                    let site = registered(&domain);
                    if let Some(v) = self.all.get_mut(site) {
                        v.remove(n);
                        self.count -= 1;
                        if v.is_empty() {
                            self.all.remove(site);
                        }
                    }
                }
            }
            Change::Clear { since } => self.retain(|c| c.made < since && c.used < since),
        }
    }
    fn whole(&self) -> Vec<Change> {
        let kept = self.all.values().flatten().filter(|c| c.ends.is_some());
        kept.map(|c| Change::Set { cookie: c.clone() }).collect()
    }
}

/// The cookies of one person, or of one private window.
#[derive(Default)]
pub struct Jar(Log<Cookies>);
impl Jar {
    pub fn open(path: &Path, now: i64) -> Self {
        let mut log = Log::<Cookies>::open(path);
        log.state.retain(|c| c.ends.is_some_and(|e| e > now));
        Self(log)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Forget those that were made or used since then.
    pub fn clear(&mut self, since: i64) -> io::Result<()> {
        self.0.change_here(Change::Clear { since });
        self.0.renew()
    }

    /// What goes behind `Cookie:`, or what a script gets to read. Empty if there is none.
    pub fn get(&mut self, ask: &Ask, now: i64) -> Vec<u8> {
        // To a site that somebody comes to from another one. With a form that changes something only those go that say so.
        if !ask.own && (!ask.visit || ask.script) {
            return Vec::new();
        }
        let (host, secure) = (&ask.url.host, ask.secure());
        let path = if ask.url.path.starts_with('/') { &ask.url.path } else { "/" };
        let Some(list) = self.0.state.all.get_mut(registered(host)) else { return Vec::new() };
        let fits = |c: &&mut Cookie| {
            let here = if c.alone { c.domain == *host } else { is_below(host, &c.domain) };
            here && is_path_of(path, &c.path) && (secure || !c.secure) && !(ask.script && c.hidden)
                && (ask.own || c.same == NONE || ask.safe && c.same != STRICT) && c.ends.is_none_or(|e| e > now)
        };
        let mut found: Vec<&mut Cookie> = list.iter_mut().filter(fits).collect();
        // The longer path comes first, and then the older cookie, which is their order already.
        found.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        let mut out = Vec::new();
        for c in found {
            c.used = now;
            if !out.is_empty() {
                out.extend(b"; ");
            }
            if !c.name.0.is_empty() {
                out.extend(&c.name.0);
                out.push(b'=');
            }
            out.extend(&c.value.0);
        }
        out
    }

    /// What one `Set-Cookie:` says, or a script. False if there is a reason not to keep it.
    pub fn set(&mut self, ask: &Ask, text: &[u8], now: i64) -> bool {
        let Some(cookie) = self.read(ask, text, now) else { return false };
        // Those that are over are gone, and with them their place and their age.
        let drop = |c: &Cookie| Change::Drop { name: c.name.clone(), domain: c.domain.clone(), alone: c.alone, path: c.path.clone() };
        let gone: Vec<Change> = self.0.of(&cookie.domain).iter().filter(|c| c.ends.is_some_and(|e| e <= now)).map(drop).collect();
        for c in gone {
            let _ = self.0.change(c);
        }
        let mut all = Vec::new();
        let over = cookie.ends.is_some_and(|e| e <= now);
        let old = self.0.place(&cookie.name.0, &cookie.domain, cookie.alone, &cookie.path).map(|n| &self.0.of(&cookie.domain)[n]);
        match old {
            Some(c) if c.hidden && ask.script => return false,
            // Whoever sets it to the past removes it. The same again is nothing new.
            Some(c) if over => all.push(drop(c)),
            None if over => return true,
            None => {
                let own = self.0.of(&cookie.domain);
                if own.len() >= MOST_OF_ONE {
                    all.extend(Cookies::worst(own.iter(), now, true));
                } else if self.0.count >= MOST {
                    all.extend(Cookies::worst(self.0.all.values().flatten(), now, false));
                }
                all.push(Change::Set { cookie });
            }
            Some(_) => all.push(Change::Set { cookie }),
        }
        for c in all {
            // One for this session only is not written down, and what was written before under its name goes.
            if let Change::Set { cookie: Cookie { ends: None, name, domain, alone, path, .. } } = &c {
                let kept = old_is_kept(&self.0, name, domain, *alone, path);
                if kept {
                    let _ = self.0.write_only(Change::Drop { name: name.clone(), domain: domain.clone(), alone: *alone, path: path.clone() });
                }
                self.0.change_here(c);
            } else {
                // A full disk is no reason to log somebody out. The next change tries again.
                let _ = self.0.change(c);
            }
        }
        true
    }

    fn read(&self, ask: &Ask, text: &[u8], now: i64) -> Option<Cookie> {
        if text.iter().any(|b| b.is_ascii_control() && *b != b'\t') {
            return None;
        }
        // Nothing of a third party, and a page of another site sets nothing through a picture of ours.
        if !ask.own && !ask.visit {
            return None;
        }
        let mut parts = text.split(|b| *b == b';');
        let (name, value) = halves(parts.next()?);
        let (name, value) = name.map_or((&b""[..], value), |n| (n, value));
        if name.len() + value.len() > LONGEST || name.is_empty() && value.is_empty() {
            return None;
        }
        let (mut age, mut date, mut domain, mut path) = (None, None, "", None);
        let (mut secure, mut hidden, mut same) = (false, false, DEFAULT);
        for part in parts {
            let (key, own) = match halves(part) {
                (Some(key), own) => (key, own),
                (None, key) => (key, &b""[..]),
            };
            if own.len() > ATTRIBUTE {
                continue;
            }
            match key.to_ascii_lowercase().as_slice() {
                b"expires" => date = when(own).map(|t| t.min(now + LIFE)).or(date),
                b"max-age" => age = seconds(own).map(|n| if n <= 0 { i64::MIN } else { now + n.min(LIFE) }).or(age),
                // A name with other signs than ASCII can be none that came from the network.
                b"domain" => domain = std::str::from_utf8(own).ok().filter(|d| d.is_ascii())?,
                b"path" => path = Some(std::str::from_utf8(own).ok().filter(|p| p.starts_with('/'))),
                b"secure" => secure = true,
                b"httponly" => hidden = true,
                b"samesite" => {
                    same = match own.to_ascii_lowercase().as_slice() {
                        b"strict" => STRICT,
                        b"lax" => LAX,
                        b"none" => NONE,
                        _ => DEFAULT,
                    }
                }
                _ => {}
            }
        }
        let host = &ask.url.host;
        let mut domain = domain.strip_prefix('.').unwrap_or(domain).to_ascii_lowercase();
        if !domain.is_empty() && is_ending(&domain) {
            if domain != *host {
                return None;
            }
            domain.clear();
        }
        let alone = domain.is_empty();
        if !alone && !is_below(host, &domain) {
            return None;
        }
        let usual = || match ask.url.path.rfind('/') {
            Some(n) if n > 0 && ask.url.path.starts_with('/') => ask.url.path[..n].to_owned(),
            _ => "/".to_owned(),
        };
        let whole = path.flatten() == Some("/");
        let cookie = Cookie {
            name: Bytes(name.to_vec()),
            value: Bytes(value.to_vec()),
            domain: if alone { host.clone() } else { domain },
            alone,
            path: path.flatten().map_or_else(usual, str::to_owned),
            secure, hidden, same,
            ends: age.or(date),
            made: now,
            used: now,
        };
        let bad = secure && !ask.secure() || hidden && ask.script || same == NONE && !secure;
        // Somebody on the way cannot put theirs over one that came in secret.
        let over = !secure && !ask.secure() && self.0.of(host).iter().any(|c| {
            c.secure && c.name == cookie.name && c.ends.is_none_or(|e| e > now) && is_path_of(&cookie.path, &c.path) && (is_below(&c.domain, &cookie.domain) || is_below(&cookie.domain, &c.domain))
        });
        let says = |sign: &[u8]| {
            let own = if name.is_empty() { value } else { name };
            own.get(..sign.len()).is_some_and(|p| p.eq_ignore_ascii_case(sign))
        };
        let signs = (says(b"__Secure-") || says(b"__Host-")) && (name.is_empty() || !secure) || says(b"__Host-") && !(alone && whole);
        (!bad && !over && !signs).then_some(cookie)
    }
}
fn old_is_kept(log: &Log<Cookies>, name: &Bytes, domain: &str, alone: bool, path: &str) -> bool {
    log.place(&name.0, domain, alone, path).is_some_and(|n| log.of(domain)[n].ends.is_some())
}

/// What stands before the first `=` and behind it, without the space around them.
fn halves(part: &[u8]) -> (Option<&[u8]>, &[u8]) {
    let bare = |b: &[u8]| -> (usize, usize) {
        let space = |b: &u8| matches!(b, b' ' | b'\t');
        let from = b.iter().position(|b| !space(b)).unwrap_or(b.len());
        (from, b.iter().rposition(|b| !space(b)).map_or(from, |n| n + 1))
    };
    let cut = |b| { let (from, to) = bare(b); &b[from..to] };
    match part.iter().position(|b| *b == b'=') {
        Some(n) => (Some(cut(&part[..n])), cut(&part[n + 1..])),
        None => (None, cut(part)),
    }
}
/// Whether a host is a domain or a name below it.
fn is_below(host: &str, domain: &str) -> bool {
    let Some(rest) = host.strip_suffix(domain) else { return false };
    rest.is_empty() || rest.ends_with('.') && !is_address(host)
}
fn is_address(host: &str) -> bool {
    host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok()
}
fn is_path_of(path: &str, of: &str) -> bool {
    path.strip_prefix(of).is_some_and(|rest| rest.is_empty() || of.ends_with('/') || rest.starts_with('/'))
}
/// A number of seconds. One that is too large for us is a very large one.
fn seconds(text: &[u8]) -> Option<i64> {
    let (minus, digits) = text.strip_prefix(b"-").map_or((false, text), |d| (true, d));
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = digits.iter().fold(0i64, |n, d| n.saturating_mul(10).saturating_add(i64::from(d - b'0')));
    Some(if minus { -n } else { n })
}

/// A date as cookies have it, in many forms, as seconds since 1970.
fn when(text: &[u8]) -> Option<i64> {
    let between = |b: &u8| matches!(b, b'\t' | 0x20..=0x2f | 0x3b..=0x40 | 0x5b..=0x60 | 0x7b..=0x7e);
    // A number of so many digits at the start, and what stands behind it, which is no digit.
    let number = |t: &[u8], least: usize, most: usize| -> Option<(i64, usize)> {
        let n = t.iter().take_while(|b| b.is_ascii_digit()).count();
        (least <= n && n <= most).then(|| (t[..n].iter().fold(0, |v, d| v * 10 + i64::from(d - b'0')), n))
    };
    let clock = |t: &[u8]| -> Option<[i64; 3]> {
        let (h, n) = number(t, 1, 2)?;
        let t = t[n..].strip_prefix(b":")?;
        let (m, n) = number(t, 1, 2)?;
        let t = t[n..].strip_prefix(b":")?;
        Some([h, m, number(t, 1, 2)?.0])
    };
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    for t in text.split(between).filter(|t| !t.is_empty()) {
        if time.is_none() && clock(t).is_some() {
            time = clock(t);
        } else if day.is_none() && number(t, 1, 2).is_some() {
            day = number(t, 1, 2);
        } else if let Some(n) = month_of(t).filter(|_| month.is_none()) {
            month = Some(n);
        } else if year.is_none() {
            year = number(t, 2, 4);
        }
    }
    let ([h, m, s], day, month, year) = (time?, day?.0, month?, year?.0);
    let year = match year {
        70..=99 => year + 1900,
        0..=69 => year + 2000,
        _ => year,
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if year < 1601 || h > 23 || m > 59 || s > 59 || day < 1 || day > days[month] {
        return None;
    }
    let before = year - 1;
    let all = before * 365 + before / 4 - before / 100 + before / 400 + days[..month].iter().sum::<i64>() + day - 1;
    Some((all - 719_162) * 86_400 + h * 3600 + m * 60 + s)
}
fn month_of(t: &[u8]) -> Option<usize> {
    let three = t.get(..3)?.to_ascii_lowercase();
    b"janfebmaraprmayjunjulaugsepoctnovdec".chunks(3).position(|m| m == three)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }
    /// A request that a person made.
    fn own(url: &Url) -> Ask<'_> {
        Ask { url, own: true, visit: true, safe: true, script: false }
    }
    fn set(jar: &mut Jar, at: &str, text: &str) -> bool {
        jar.set(&own(&url(at)), text.as_bytes(), NOW)
    }
    fn get(jar: &mut Jar, at: &str) -> String {
        String::from_utf8(jar.get(&own(&url(at)), NOW)).unwrap()
    }

    #[test]
    fn dates() {
        for (text, is) in [
            ("Thu, 01 Jan 1970 00:00:00 GMT", Some(0)), ("Wed, 09 Jun 2021 10:18:14 GMT", Some(1_623_233_894)),
            ("09-Jun-21 10:18:14", Some(1_623_233_894)), ("Jun 9 10:18:14 2021", Some(1_623_233_894)), ("29 feb 2000 1:2:3", Some(951_786_123)),
            ("29 Feb 2001 1:2:3", None), ("31 Apr 2001 1:2:3", None), ("1 Jan 1600 0:0:0", None), ("1 Jan 2001 24:0:0", None),
            ("1 Jan 2001 0:0:0pm", Some(978_307_200)), ("1 Jan 2001", None), ("1 January 2001 0:0:0", Some(978_307_200)), ("", None),
            ("1 Jan 69 0:0:0", Some(3_124_224_000)), ("1 Jan 20010 0:0:0", None),
        ] {
            assert_eq!(when(text.as_bytes()), is, "{text}");
        }
    }

    /// The cases that the standard speaks of: an address that sets, what it says, and who gets it back.
    #[test]
    fn who_gets_it() {
        let site = "https://www.site.example/a/b/c?q";
        for (at, text, ask, is) in [
            (site, "a=1", site, "a=1"),
            (site, "a=1", "https://www.site.example/", ""),
            (site, "a=1", "https://www.site.example/a/b", "a=1"),
            (site, "a=1", "https://www.site.example/a/bc", ""),
            (site, "a=1; path=/", "https://www.site.example/", "a=1"),
            (site, "a=1; path=", "https://www.site.example/a/b/d", "a=1"),
            (site, "a=1; path=b", "https://www.site.example/a/b/d", "a=1"),
            (site, "a=1; path=/; path=/x", "https://www.site.example/x", "a=1"),
            (site, "a=1; path=/", "https://site.example/", ""),
            (site, "a=1; path=/", "https://x.www.site.example/", ""),
            (site, "a=1; path=/; domain=site.example", "https://site.example/", "a=1"),
            (site, "a=1; path=/; domain=.SITE.example", "https://other.site.example/", "a=1"),
            (site, "a=1; path=/; domain=site.example; domain=", "https://other.site.example/", ""),
            (site, "a=1; path=/; domain=other.site.example", "https://other.site.example/", ""),
            (site, "a=1; path=/; domain=example", "https://www.site.example/", ""),
            (site, "a=1; path=/; domain=ite.example", "https://www.site.example/", ""),
            ("https://me.github.io/", "a=1; domain=github.io", "https://me.github.io/", ""),
            ("https://github.io/", "a=1; domain=github.io", "https://github.io/", "a=1"),
            ("https://github.io/", "a=1; domain=github.io", "https://me.github.io/", ""),
            ("https://10.0.0.1/", "a=1; domain=0.0.1", "https://10.0.0.1/", ""),
            ("https://10.0.0.1/", "a=1; domain=10.0.0.1", "https://10.0.0.1/", "a=1"),
            (site, "a=1; path=/; secure", "http://www.site.example/", ""),
            (site, "a=1; path=/", "http://www.site.example/", "a=1"),
            ("http://www.site.example/", "a=1; secure", site, ""),
            ("http://localhost/", "a=1; secure", "http://localhost/", "a=1"),
            (site, " a = 1 2 ;path=/", site, "a=1 2"),
            (site, "a", site, "a"),
            (site, "=a", site, "a"),
            (site, "a=", site, "a="),
            (site, "a=b=c", site, "a=b=c"),
            (site, "=", site, ""),
            (site, "; path=/", site, ""),
            (site, "a=\x01", site, ""),
            (site, "a=1\t2", site, "a=1\t2"),
            (site, "a=1; samesite=none", site, ""),
            (site, "a=1; samesite=none; secure", site, "a=1"),
            (site, "__Secure-a=1", site, ""),
            (site, "__secUre-a=1; secure", site, "__secUre-a=1"),
            (site, "__Host-a=1; secure", site, ""),
            (site, "__Host-a=1; secure; path=/", site, "__Host-a=1"),
            (site, "__host-a=1; secure; path=/; domain=site.example", site, ""),
            (site, "=__Host-a=1; secure; path=/", site, ""),
            (site, "a=1; max-age=0", site, ""),
            (site, "a=1; max-age=-5; expires=Wed, 09 Jun 2100 10:18:14 GMT", site, ""),
            (site, "a=1; max-age=5; expires=Wed, 09 Jun 2021 10:18:14 GMT", site, "a=1"),
            (site, "a=1; max-age=5x; expires=Wed, 09 Jun 2021 10:18:14 GMT", site, ""),
            (site, "a=1; max-age=99999999999999999999999", site, "a=1"),
        ] {
            let mut jar = Jar::default();
            set(&mut jar, at, text);
            assert_eq!(get(&mut jar, ask), is, "{at} sets {text:?}, and {ask} asks");
        }
        let mut jar = Jar::default();
        let long = "x".repeat(LONGEST - 1);
        assert!(set(&mut jar, site, &format!("a={long}")) && !set(&mut jar, site, &format!("ab={long}")));
        // An attribute that is too long does not count.
        assert!(set(&mut jar, site, &format!("b=1; path=/{}", "y".repeat(ATTRIBUTE))));
        assert!(get(&mut jar, site).ends_with("; b=1"));
    }

    #[test]
    fn other_sites_and_scripts() {
        let u = url("https://site.example/");
        let mut jar = Jar::default();
        for c in ["d=1", "s=1; samesite=strict", "l=1; samesite=lax; httponly", "n=1; samesite=none; secure"] {
            assert!(set(&mut jar, "https://site.example/", c));
        }
        let mut get = |own, visit, safe, script| String::from_utf8(jar.get(&Ask { url: &u, own, visit, safe, script }, NOW)).unwrap();
        assert_eq!(get(true, false, false, false), "d=1; s=1; l=1; n=1");
        assert_eq!(get(false, true, true, false), "d=1; l=1; n=1");
        // A form that one site sends to another, as a shared login does.
        assert_eq!(get(false, true, false, false), "n=1");
        assert_eq!(get(false, false, true, false), "");
        assert_eq!(get(true, false, true, true), "d=1; s=1; n=1");
        let script = Ask { url: &u, own: true, visit: false, safe: true, script: true };
        assert!(!jar.set(&script, b"l=2", NOW) && !jar.set(&script, b"x=2; httponly", NOW) && jar.set(&script, b"d=2", NOW));
        let third = Ask { url: &u, own: false, visit: false, safe: true, script: false };
        assert!(!jar.set(&third, b"t=1; samesite=none; secure", NOW));
        // Nobody on the way sets one over one that is secure.
        assert!(!set(&mut jar, "http://site.example/", "n=2") && !set(&mut jar, "http://www.site.example/", "n=2; domain=site.example"));
        assert!(set(&mut jar, "http://site.example/", "d=3"));
    }

    #[test]
    fn order_age_and_limits() {
        let mut jar = Jar::default();
        let site = "https://site.example/a/b";
        for c in ["a=1; path=/", "b=1; path=/a", "c=1; path=/", "a=2; path=/", "d=1; path=/a"] {
            set(&mut jar, site, c);
        }
        assert_eq!(get(&mut jar, site), "b=1; d=1; a=2; c=1");
        // Too many of one site: those that are not secure go first, and among them the one that was unused for the longest time.
        let mut jar = Jar::default();
        assert!(jar.set(&own(&url(site)), b"first=1; secure; path=/", NOW - 9));
        for n in 0..MOST_OF_ONE + 10 {
            assert!(jar.set(&own(&url(site)), format!("n{n}=1; path=/x").as_bytes(), NOW + n as i64));
        }
        assert_eq!((jar.len(), get(&mut jar, site).as_str()), (MOST_OF_ONE, "first=1"));
        assert!(get(&mut jar, "https://site.example/x").starts_with("n11=1; "));
        let mut jar = Jar::default();
        for n in 0..MOST + 10 {
            set(&mut jar, &format!("https://s{n}.example/"), "a=1");
        }
        assert_eq!(jar.len(), MOST);
    }

    #[test]
    fn what_stays_for_the_next_start() {
        let dir = crate::tests::place("cookies");
        let path = dir.join("cookies");
        let site = "https://site.example/";
        let mut jar = Jar::open(&path, NOW);
        for c in ["session=1", "kept=1; max-age=100", "gone=1; max-age=100", "gone=; max-age=0", "turned=1; max-age=100", "turned=2", "short=1; max-age=5"] {
            assert!(set(&mut jar, site, c));
        }
        assert_eq!(get(&mut jar, site), "session=1; kept=1; turned=2; short=1");
        drop(jar);
        let mut jar = Jar::open(&path, NOW + 6);
        assert_eq!(get(&mut jar, site), "kept=1");
        jar.clear(NOW + 7).unwrap();
        assert_eq!(get(&mut jar, site), "kept=1");
        jar.clear(NOW).unwrap();
        assert!(jar.is_empty());
        drop(jar);
        let left = std::fs::read(&path).unwrap();
        assert!(!left.windows(4).any(|w| w == b"kept"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
