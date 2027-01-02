//! What came from the network before (RFC 9111), in memory and in a directory. Nobody else uses it, so what is for
//! one user alone is kept as well.

use crate::connect::Answer;
use crate::{header, lock, Space};
use breener_url::Url;
use breener_wire::{wire, Bytes, Reader, Wire};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use bu_http::date;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// No single file is kept that is larger.
pub const MOST: usize = 64 << 20;
const MEMORY: usize = 96 << 20;
const DISK: u64 = 512 << 20;
/// How much of what was kept is on its way to pages at once. What is more comes from the network instead.
const GIVEN: usize = 256 << 20;
/// The field in which the place of the server stands, which no server can send.
const SPACE: &str = ":space";
/// The field with a sum of the cookies that an answer was for.
const SIGN: &str = ":sign";

wire! {
    struct Kept {
        url: String,
        status: u16,
        /// The fields that matter later, with their names in small letters.
        headers: Vec<(String, String)>,
        asked: u64,
        came: u64,
        body: Arc<Bytes>,
    }
}

/// The fields that are kept. All others say nothing about a later use.
const FIELDS: [&str; 13] = ["x-content-type-options", "referrer-policy", "content-disposition", "content-type", "location", "cache-control", "expires", "date", "age", "last-modified", "etag", "vary", "pragma"];

/// The name of a file for an address, as one site uses it.
pub fn name(site: &str, url: &str) -> String {
    let sum = bu_cipher::hash(256, format!("{site}\n{url}").as_bytes());
    sum.iter().take(20).map(|b| format!("{b:02x}")).collect()
}

/// The parts of a Cache-Control field (section 5.2).
fn parts(field: &str) -> impl Iterator<Item = (String, Option<&str>)> {
    field.split(',').map(|p| {
        let (name, value) = p.split_once('=').map_or((p, None), |(n, v)| (n, Some(v.trim().trim_matches('"'))));
        (name.trim().to_ascii_lowercase(), value)
    })
}

impl Kept {
    pub fn new(url: &str, answer: &Answer, asked: i64, came: i64) -> Self {
        let mut headers: Vec<(String, String)> = answer.headers.iter().filter(|h| FIELDS.contains(&&*h.0)).cloned().collect();
        let space = match answer.space {
            Space::Public => "public",
            Space::Private => "private",
            Space::Own => "own",
        };
        headers.push((SPACE.into(), space.into()));
        Self { url: url.to_owned(), status: answer.status, headers, asked: asked.max(0) as u64, came: came.max(0) as u64, body: Arc::default() }
    }
    /// Say with which cookies somebody asked.
    pub fn belongs(&mut self, sign: String) {
        self.headers.push((SIGN.into(), sign));
    }
    /// Whether it is an answer for somebody with these cookies. Most are for everybody.
    pub fn is_for(&self, sign: &str) -> bool {
        let varies = self.headers.iter().filter(|h| h.0 == "vary").any(|h| h.1.to_ascii_lowercase().contains("cookie"));
        !varies || self.header(SIGN) == Some(sign)
    }
    pub fn policy(&self) -> Option<String> {
        self.headers.iter().filter(|h| h.0 == "referrer-policy").filter_map(|h| crate::policy(&h.1)).next_back()
    }
    /// Where the server was.
    pub fn space(&self) -> Space {
        match self.header(SPACE) {
            Some("own") => Space::Own,
            Some("private") => Space::Private,
            _ => Space::Public,
        }
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0 == name).map(|h| &*h.1)
    }
    fn says(&self, name: &str) -> Option<Option<&str>> {
        self.headers.iter().filter(|h| h.0 == "cache-control").flat_map(|h| parts(&h.1)).find(|p| p.0 == name).map(|p| p.1)
    }
    /// Where this answer sends to.
    pub fn onward(&self, url: &Url) -> Option<Url> {
        if !matches!(self.status, 301 | 302 | 303 | 307 | 308) {
            return None;
        }
        self.header("location").and_then(|l| url.join(l))
    }
    fn date(&self, name: &str) -> Option<i64> {
        self.header(name).and_then(|d| date::parse(d.as_bytes()))
    }
    /// For how long it is good (section 4.2.1).
    fn life(&self) -> Option<i64> {
        if let Some(age) = self.says("max-age") {
            return Some(age.and_then(|a| a.parse().ok()).unwrap_or(0));
        }
        let date = self.date("date").unwrap_or(self.came as i64);
        if let Some(expires) = self.header("expires") {
            return Some(date::parse(expires.as_bytes()).map_or(0, |e| e - date));
        }
        // Section 4.2.2: a tenth of the time since it changed last, and not more than a day.
        let usual = matches!(self.status, 200 | 203 | 301 | 308 | 404 | 410);
        let changed = self.date("last-modified")?;
        usual.then(|| ((date - changed) / 10).clamp(0, 86400))
    }
    /// How old it is (section 4.2.3).
    fn age(&self, now: i64) -> i64 {
        let (asked, came) = (self.asked as i64, self.came as i64);
        let apparent = self.date("date").map_or(0, |d| (came - d).max(0));
        let told = self.header("age").and_then(|a| a.trim().parse::<i64>().ok()).unwrap_or(0).max(0);
        apparent.max(told.saturating_add(came - asked)).saturating_add((now - came).max(0))
    }
    pub fn fresh(&self, now: i64) -> bool {
        if self.says("no-cache").is_some() || self.says("max-age").is_none() && self.header("pragma").is_some_and(|p| p.contains("no-cache")) {
            return false;
        }
        self.life().is_some_and(|l| self.age(now) < l)
    }
    /// Whether it may be kept at all (section 3). A request has always the same fields, so `Vary` matters only when
    /// it says that nothing else is like this one.
    pub fn may_stay(&self) -> bool {
        let usual = matches!(self.status, 200 | 203 | 301 | 308 | 404 | 410);
        let useful = self.life().is_some() || self.header("etag").is_some() || self.header("last-modified").is_some() || self.status == 200;
        (usual || self.life().is_some()) && useful && !matches!(self.status, 206 | 304) && self.says("no-store").is_none() && self.header("vary").is_none_or(|v| v.trim() != "*")
    }
    /// The server says that it is still the same (section 4.3.4).
    pub fn renewed(&self, answer: &Answer, asked: i64, came: i64) -> Self {
        let mut new = self.clone();
        for name in FIELDS.iter().filter(|n| **n != "content-type") {
            if header(answer, name).is_some() {
                new.headers.retain(|h| h.0 != *name);
                new.headers.extend(answer.headers.iter().filter(|h| h.0 == *name).cloned());
            }
        }
        (new.asked, new.came) = (asked.max(0) as u64, came.max(0) as u64);
        new
    }
    pub fn open(path: &Path) -> Option<Self> {
        if std::fs::metadata(path).ok()?.len() > 2 * MOST as u64 {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let mut r = Reader(&bytes, 4 * MOST);
        Self::take(&mut r).filter(|_| r.0.is_empty())
    }
    /// A file is there as a whole, or not at all.
    pub fn write(&self, path: &Path) {
        let mut out = Vec::new();
        self.put(&mut out);
        let part = path.with_extension(format!("{:?}", std::thread::current().id()).replace(['(', ')'], ""));
        if std::fs::write(&part, out).and_then(|()| std::fs::rename(&part, path)).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
}

#[derive(Default)]
struct Memory {
    all: HashMap<String, (u64, Arc<Kept>)>,
    size: usize,
    clock: u64,
}
pub struct Cache {
    dir: Option<PathBuf>,
    memory: Mutex<Memory>,
    given: Arc<AtomicUsize>,
}
/// Something that was kept, as long as somebody needs it.
pub struct Found(Arc<Kept>, Arc<AtomicUsize>, usize);
impl std::ops::Deref for Found {
    type Target = Kept;
    fn deref(&self) -> &Kept {
        &self.0
    }
}
impl Drop for Found {
    fn drop(&mut self) {
        self.1.fetch_sub(self.2, Relaxed);
    }
}
impl Cache {
    pub fn new(dir: Option<PathBuf>) -> Self {
        let dir = dir.map(|d| d.join("files"));
        if let Some(dir) = dir.clone() {
            let _ = breener_store::folder(&dir);
            std::thread::spawn(move || sweep(&dir));
        }
        Self { dir, memory: Mutex::default(), given: Arc::default() }
    }
    /// Count so many bytes as given, if there is room.
    fn room(&self, n: usize) -> Option<usize> {
        self.given.fetch_update(Relaxed, Relaxed, |g| (g == 0 || g + n <= GIVEN).then_some(g + n)).ok().map(|_| n)
    }
    pub fn find(&self, site: &str, url: &str) -> Option<Found> {
        let name = name(site, url);
        {
            let mut m = lock(&self.memory);
            m.clock += 1;
            let clock = m.clock;
            if let Some((used, kept)) = m.all.get_mut(&name) {
                *used = clock;
                let kept = kept.clone();
                let n = self.room(kept.body.0.len())?;
                return Some(Found(kept, self.given.clone(), n));
            }
        }
        let path = self.dir.as_ref()?.join(&name);
        // Twice, as the file is read before it is taken apart.
        let n = self.room(usize::try_from(std::fs::metadata(&path).ok()?.len()).ok()?.checked_mul(2)?)?;
        let Some(kept) = Kept::open(&path).filter(|k| k.url == url).map(Arc::new) else {
            self.given.fetch_sub(n, Relaxed);
            return None;
        };
        self.hold(name, &kept);
        Some(Found(kept, self.given.clone(), n))
    }
    fn hold(&self, name: String, kept: &Arc<Kept>) {
        let mut m = lock(&self.memory);
        m.clock += 1;
        let clock = m.clock;
        m.size += kept.body.0.len();
        if let Some((_, old)) = m.all.insert(name, (clock, kept.clone())) {
            m.size -= old.body.0.len();
        }
        while m.size > MEMORY {
            let Some(oldest) = m.all.iter().min_by_key(|(_, k)| k.0).map(|(n, _)| n.clone()) else { break };
            if let Some((_, old)) = m.all.remove(&oldest) {
                m.size -= old.body.0.len();
            }
        }
    }
    pub fn forget(&self, site: &str, url: &str) {
        let name = name(site, url);
        let mut m = lock(&self.memory);
        if let Some((_, old)) = m.all.remove(&name) {
            m.size -= old.body.0.len();
        }
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    /// Forget what came at this time or later. The first thing that could not be removed is what this tells.
    pub fn clear(&self, since: i64) -> io::Result<()> {
        let mut m = lock(&self.memory);
        m.all.retain(|_, k| (k.1.came as i64) < since);
        m.size = m.all.values().map(|k| k.1.body.0.len()).sum();
        drop(m);
        let Some(dir) = &self.dir else { return Ok(()) };
        let gone = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
        let list = match std::fs::read_dir(dir) {
            Err(e) if gone(&e) => return Ok(()),
            l => l?,
        };
        let mut out = Ok(());
        for e in list {
            let e = e?;
            let came = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            if came.is_none_or(|t| t.as_secs() as i64 >= since) {
                out = out.and(std::fs::remove_file(e.path()).or_else(|e| if gone(&e) { Ok(()) } else { Err(e) }));
            }
        }
        out
    }
    pub fn keep(&self, site: &str, kept: &Kept) {
        let name = name(site, &kept.url);
        if let Some(dir) = &self.dir {
            kept.write(&dir.join(&name));
        }
        self.hold(name, &Arc::new(kept.clone()));
    }
}

/// Take the oldest files away once there are too many.
fn sweep(dir: &Path) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<_> = list.flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        Some((m.modified().ok()?, m.len(), e.path()))
    }).collect();
    let mut size: u64 = all.iter().map(|f| f.1).sum();
    all.sort();
    for (_, n, path) in all {
        if size <= DISK {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            size -= n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kept(status: u16, headers: &[(&str, &str)]) -> Kept {
        let headers = headers.iter().map(|h| (h.0.to_owned(), h.1.to_owned())).collect();
        Kept { url: String::new(), status, headers, asked: 1000, came: 1000, body: Arc::default() }
    }
    #[test]
    fn a_file_is_good_for_as_long_as_it_says() {
        assert!(kept(200, &[("cache-control", "public, max-age=60")]).fresh(1059));
        assert!(!kept(200, &[("cache-control", "max-age=60")]).fresh(1060));
        assert!(!kept(200, &[("cache-control", "max-age=60"), ("age", "50")]).fresh(1010));
        assert!(!kept(200, &[("cache-control", "max-age=60, no-cache")]).fresh(1001));
        assert!(!kept(200, &[]).fresh(1000));
        assert!(!kept(200, &[("expires", "0")]).fresh(1000));
        let month = "Thu, 01 Jan 1970 00:00:00 GMT";
        assert!(kept(200, &[("last-modified", month)]).fresh(1099));
        assert!(!kept(200, &[("last-modified", month)]).fresh(1101));
        assert!(!kept(200, &[("cache-control", "no-store")]).may_stay());
        assert!(!kept(200, &[("vary", "*")]).may_stay());
        assert!(!kept(302, &[]).may_stay());
    }
}
