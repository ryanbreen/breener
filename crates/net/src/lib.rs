//! The network process. The window asks it for files by their addresses, and it alone opens connections and keeps
//! what came. It sends nothing that a page does not need: no name of this program, no cookies, and no page that one
//! came from.
//!
//! No page holds it. The workers are shared out by tab, every wait ends when nobody wants the answer any more, and an
//! answer comes no faster than its page reads it.

mod cache;
mod connect;
mod known;
mod reach;
mod rules;
#[cfg(test)]
mod tests;

use breener_url::policy::{Origin, Policy};
use breener_url::Url;
use breener_wire::{send, wire, Bytes, Wire};
use cache::{Cache, Kept};
use connect::{Answer, Ask, Pool, Stop, LOOK};
use rules::{Agreed, Trip, Way};
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

pub use connect::Limits;
pub use reach::{may, Space, Who};

/// No answer is longer, and no packed one grows to more.
pub const LONGEST: usize = 128 << 20;

wire! {
    enum Mode {
        Usual = 0,
        /// Ask the server, whatever is kept.
        Reload = 1,
        /// Take what is kept, however old, as somebody goes back to it.
        Back = 2,
    }
}
wire! {
    /// How a page asks, in the words of the Fetch standard.
    struct How {
        method: String,
        headers: Vec<(String, String)>,
        body: Option<Bytes>,
        mode: String,
        credentials: String,
        redirect: String,
        /// The address that the server hears as the one that asks, or nothing for that of the page, and a word of
        /// Referrer Policy for how much of it.
        referrer: String,
        policy: String,
    }
}
wire! {
    /// Who wants a file, and for what.
    struct For {
        /// The load of a page, and its address as the window knows it. What is kept is kept apart for each site.
        page: u64,
        url: String,
        /// It is the page itself.
        opens: bool,
        /// A script runs it, or reads it. Anything else is only used.
        runs: bool,
        reads: bool,
    }
}
wire! {
    enum ToNet {
        /// RANK says what goes first: 0 for the page itself, then sheets, scripts, fonts, and pictures. TAB has a part
        /// of the workers, and WHO asks decides where the address may lead.
        Get { id: u32, url: String, by: For, how: How, rank: u8, mode: Mode, tab: u32, who: Who } = 0,
        Stop { id: u32 } = 1,
        /// So many bytes of an answer arrived where they belong, so as many may follow.
        More { id: u32, bytes: u32 } = 2,
        /// This load of a page is over.
        Gone { page: u64 } = 3,
    }
}
wire! {
    enum FromNet {
        /// The fields are those that the page may know. `:type` and `:text` say how it may use the answer, and the
        /// words for its state. SPACE is where the answer came from.
        Head { id: u32, url: String, status: u16, kind: String, headers: Vec<(String, String)>, space: Space } = 0,
        Body { id: u32, part: Bytes } = 1,
        /// The reason is a line for a title, and then what there is to say.
        End { id: u32, error: Option<String> } = 2,
    }
}

/// Where the process keeps its things. None of it is needed.
#[derive(Default)]
pub struct Places {
    /// For what came from the network.
    pub cache: Option<PathBuf>,
    /// Write down every file as it came.
    pub save: Option<PathBuf>,
    /// Answer from such a directory alone, and never from the network.
    pub saved: Option<PathBuf>,
}

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// A lock that some thread left in a panic is still good: each of them guards plain values.
pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Job {
    id: u32,
    page: u64,
    url: String,
    site: String,
    /// The address of the page.
    from: Option<Url>,
    origin: Origin,
    opens: bool,
    runs: bool,
    reads: bool,
    how: How,
    mode: Mode,
    tab: u32,
    who: Who,
    open: Arc<Open>,
}
/// A request that somebody waits for.
#[derive(Default)]
struct Open {
    stop: Stop,
    /// How many bytes are on their way to the page.
    sent: Mutex<usize>,
    read: Condvar,
}
/// How much of one answer is on its way at once.
const ON_THE_WAY: usize = 2 << 20;
impl Open {
    /// Wait until there is room for more, and count it.
    fn pass(&self, bytes: usize) -> io::Result<()> {
        let mut sent = lock(&self.sent);
        while *sent > 0 && *sent + bytes > ON_THE_WAY {
            self.stop.check()?;
            sent = self.read.wait_timeout(sent, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
        *sent += bytes;
        self.stop.check()
    }
}
/// What one tab wants.
#[derive(Default)]
struct Line {
    /// One list for each rank.
    lists: [VecDeque<Job>; 5],
    busy: usize,
}
#[derive(Default)]
struct Queue {
    tabs: HashMap<u32, Line>,
    idle: usize,
    threads: usize,
    closed: bool,
}
/// A tab has so many workers at most, and all tabs together so many, but for a FEW that each tab always gets.
const THREADS: usize = 48;
const TOGETHER: usize = 64;
const FEW: usize = 6;
impl Queue {
    /// How many requests could go on now if there were workers.
    fn ready(&self) -> usize {
        let most = self.most();
        self.tabs.values().map(|t| t.lists.iter().map(VecDeque::len).sum::<usize>().min(most.saturating_sub(t.busy))).sum()
    }
    fn most(&self) -> usize {
        let all: usize = self.tabs.values().map(|t| t.busy).sum();
        if all < TOGETHER { THREADS } else { FEW }
    }
    /// The next one of the tab that has the fewest workers, among those that may have one more.
    fn next(&mut self) -> Option<Job> {
        let most = self.most();
        let line = self.tabs.values_mut().filter(|t| t.busy < most && t.lists.iter().any(|l| !l.is_empty())).min_by_key(|t| t.busy)?;
        let job = line.lists.iter_mut().find_map(VecDeque::pop_front)?;
        line.busy += 1;
        Some(job)
    }
    fn done(&mut self, tab: u32) {
        if let Some(line) = self.tabs.get_mut(&tab) {
            line.busy -= 1;
            if line.busy == 0 && line.lists.iter().all(VecDeque::is_empty) {
                self.tabs.remove(&tab);
            }
        }
    }
    /// Take a request away that no worker has yet.
    fn remove(&mut self, id: u32) -> bool {
        self.tabs.values_mut().flat_map(|t| &mut t.lists).any(|l| {
            let at = l.iter().position(|j| j.id == id);
            at.is_some_and(|n| l.remove(n).is_some())
        })
    }
}
struct Shared {
    queue: Mutex<Queue>,
    more: Condvar,
    out: Mutex<Box<dyn Write + Send>>,
    open: Mutex<HashMap<u32, Arc<Open>>>,
    pool: Arc<Pool>,
    cache: Cache,
    places: Places,
    /// How many bytes of answers are held to be kept, of all that are on their way.
    keeping: AtomicUsize,
    /// What each page allows itself, as its server said.
    policies: Mutex<HashMap<u64, Policy>>,
    agreed: Mutex<Agreed>,
}
/// What is more than this on its way is not kept.
const KEEPING: usize = 128 << 20;
/// No address leads through more others than this.
const TURNS: usize = 20;

impl Shared {
    fn say(&self, m: &impl Wire) -> io::Result<()> {
        send(&mut *lock(&self.out), m)
    }
    fn work(&self) {
        let mut before = None;
        loop {
            let job = {
                let mut q = lock(&self.queue);
                if let Some(tab) = before {
                    q.done(tab);
                }
                loop {
                    if let Some(job) = q.next() {
                        break job;
                    }
                    if q.closed {
                        return;
                    }
                    q.idle += 1;
                    q = self.more.wait(q).unwrap_or_else(PoisonError::into_inner);
                    q.idle -= 1;
                }
            };
            before = Some(job.tab);
            let error = self.get(&job).err().map(|e| e.0).filter(|_| !job.open.stop.is_set());
            lock(&self.open).remove(&job.id);
            if self.say(&FromNet::End { id: job.id, error }).is_err() {
                return;
            }
        }
    }

    fn get(&self, job: &Job) -> Result<(), Broken> {
        let mut url = Url::parse(&job.url).ok_or_else(|| Broken::new("This is not an address", "Breener cannot read it."))?;
        let mut who = job.who.clone();
        let mut trip = Trip::new(&job.how)?;
        for _ in 0..TURNS {
            if url.scheme == "http" && (self.pool.known.secure(&url.host) || job.site.starts_with("https:")) && self.places.saved.is_none() {
                url.scheme = "https".into();
                url.port = url.port.filter(|p| *p != 80);
            }
            may(&who, &url.scheme, None).map_err(|why| Broken(why.into()))?;
            if !matches!(&*url.scheme, "http" | "https") {
                return Err(Broken::new("Breener does not open this kind of address", &format!("It can read http and https, and this one is for \u{201c}{}\u{201d}.", url.scheme)));
            }
            self.may_go(job, &url, &who, &mut trip)?;
            let Some((status, next, space)) = self.one(job, &url, &who, &trip)? else { return Ok(()) };
            match &*job.how.redirect {
                "error" => return Err(Broken::new("This address leads to another one", "The page asked for none that does.")),
                "manual" if !job.opens => {
                    let headers = vec![(":type".to_owned(), "opaqueredirect".to_owned())];
                    return self.say(&FromNet::Head { id: job.id, url: url.to_string(), status: 0, kind: String::new(), headers, space }).map_err(|_| Broken(String::new()));
                }
                _ => {}
            }
            trip.onward(job, &url, &next, status)?;
            // Whoever sends on leads no nearer to this computer than it is, and no nearer than who asked it may.
            url = Url { fragment: next.fragment.clone().or(url.fragment), ..next };
            who = who.through(space);
        }
        Err(Broken::new("This page leads in a circle", &format!("{} sends on to one address after the other, and none of them has a page.", url.shown_host())))
    }

    /// One request and its answer. An answer that sends on to another address gives that one, and where it came from.
    fn one(&self, job: &Job, url: &Url, who: &Who, trip: &Trip) -> Result<Option<(u16, Url, Space)>, Broken> {
        let bare = trip.name(&url.bare().to_string());
        if let Some(dir) = &self.places.saved {
            let kept = Kept::open(&dir.join(cache::name("", &bare))).filter(|k| k.url == bare);
            match kept {
                Some(kept) => return self.give(job, url, who, trip, &kept),
                // With a place to save to, what is missing there comes from the network after all.
                None if self.places.save.is_none() => {
                    return Err(Broken::new("This address was not saved", "Breener was started with saved pages alone, and this is none of them."));
                }
                None => {}
            }
        }
        let usual = trip.is_usual();
        let old = if usual { self.cache.find(&job.site, &bare) } else { None };
        if let Some(kept) = &old {
            let good = match job.mode {
                Mode::Usual => kept.fresh(now()),
                Mode::Reload => false,
                Mode::Back => true,
            };
            if good {
                return self.give(job, url, who, trip, kept);
            }
        }
        let asked = now();
        let mut extra: Vec<(&str, String)> = trip.fields(job, url);
        if let Some(kept) = &old {
            extra.extend(kept.header("etag").map(|t| ("If-None-Match", t.to_owned())));
            extra.extend(kept.header("last-modified").map(|t| ("If-Modified-Since", t.to_owned())));
        }
        if job.mode == Mode::Reload {
            extra.push(("Cache-Control", "no-cache".into()));
        }
        let stop = &job.open.stop;
        let answer = self.pool.ask(url, &Ask { method: &trip.method, extra: &extra, body: trip.body.as_deref(), tab: job.tab, who, stop })?;
        self.pool.known.hear(url, &answer);
        if answer.status == 304 {
            if let Some(old) = old {
                let kept = old.renewed(&answer, asked, now());
                self.cache.keep(&job.site, &kept);
                answer.finish();
                return self.give(job, url, who, trip, &kept);
            }
        }
        let mut kept = Kept::new(&bare, &answer, asked, now());
        let keep = usual && kept.may_stay() && (job.mode != Mode::Back || old.is_none());
        if let Some(next) = kept.onward(url) {
            self.heard(job, url, trip, kept.status, &kept.headers)?;
            if keep {
                self.cache.keep(&job.site, &kept);
            }
            if let Some(dir) = &self.places.save {
                kept.write(&dir.join(cache::name("", &bare)));
            }
            let space = answer.space.clone();
            answer.finish();
            return Ok(Some((kept.status, next, space)));
        }
        self.head(job, url, trip, &kept)?;
        let all = keep || self.places.save.is_some();
        let mut sink = Sink { shared: self, job, part: Vec::new(), all: all.then(Vec::new), held: 0, came: 0, silent: job.reads && trip.way == Way::Closed };
        let done = answer.copy(&mut sink);
        let sent = sink.pass();
        let body = sink.all.take();
        let came = sink.came;
        drop(sink);
        done.and(sent).map_err(|e| {
            if stop.is_set() {
                Broken(String::new())
            } else if came > LONGEST {
                Broken::new("This is too large", &format!("Breener reads up to {} MB of one file, and {} sent more.", LONGEST >> 20, url.shown_host()))
            } else if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
                Broken::new("The page broke off", &format!("{} stopped in the middle of it.", url.shown_host()))
            } else {
                Broken::new("The page broke off", &format!("The connection to {} ended too early: {e}.", url.shown_host()))
            }
        })?;
        if let Some(body) = body {
            kept.body = Arc::new(Bytes(body));
            if let Some(dir) = &self.places.save {
                kept.write(&dir.join(cache::name("", &bare)));
            }
            if keep {
                self.cache.keep(&job.site, &kept);
            }
        }
        Ok(None)
    }
    fn head(&self, job: &Job, url: &Url, trip: &Trip, kept: &Kept) -> Result<(), Broken> {
        let (status, headers) = self.heard(job, url, trip, kept.status, &kept.headers)?;
        if job.opens {
            let mut policy = Policy::default();
            kept.headers.iter().filter(|h| h.0 == "content-security-policy").for_each(|h| policy.add(&h.1, url));
            lock(&self.policies).insert(job.page, policy);
        }
        let kind = if job.reads { String::new() } else { kept.header("content-type").unwrap_or("").to_owned() };
        self.say(&FromNet::Head { id: job.id, url: url.to_string(), status, kind, headers, space: kept.space() }).map_err(|_| Broken(String::new()))
    }
    fn give(&self, job: &Job, url: &Url, who: &Who, trip: &Trip, kept: &Kept) -> Result<Option<(u16, Url, Space)>, Broken> {
        may(who, &url.scheme, Some(&kept.space())).map_err(|why| Broken(why.into()))?;
        if let Some(next) = kept.onward(url) {
            self.heard(job, url, trip, kept.status, &kept.headers)?;
            return Ok(Some((kept.status, next, kept.space())));
        }
        self.head(job, url, trip, kept)?;
        if job.reads && trip.way == Way::Closed {
            return Ok(None);
        }
        for part in kept.body.0.chunks(1 << 18) {
            let gone = |_| Broken(String::new());
            job.open.pass(part.len()).map_err(gone)?;
            self.say(&FromNet::Body { id: job.id, part: Bytes(part.to_vec()) }).map_err(gone)?;
        }
        Ok(None)
    }
}

/// Why there is no page, as it is shown.
#[derive(Debug)]
pub(crate) struct Broken(pub String);
impl Broken {
    pub fn new(title: &str, reason: &str) -> Self {
        Self(format!("{title}\n{reason}"))
    }
}

/// Where a body goes: to the window, and to what is kept.
struct Sink<'a> {
    shared: &'a Shared,
    job: &'a Job,
    part: Vec<u8>,
    all: Option<Vec<u8>>,
    /// How much of what is held to be kept is this.
    held: usize,
    came: usize,
    /// The page may not read it.
    silent: bool,
}
impl Sink<'_> {
    fn pass(&mut self) -> io::Result<()> {
        if self.silent {
            self.part.clear();
        }
        if self.part.is_empty() {
            return Ok(());
        }
        let part = Bytes(std::mem::take(&mut self.part));
        self.job.open.pass(part.0.len())?;
        self.shared.say(&FromNet::Body { id: self.job.id, part })
    }
}
impl Write for Sink<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.job.open.stop.check()?;
        self.came = self.came.saturating_add(data.len());
        if self.came > LONGEST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        if let Some(all) = &mut self.all {
            self.held += data.len();
            let together = self.shared.keeping.fetch_add(data.len(), Relaxed);
            all.extend_from_slice(data);
            if all.len() > cache::MOST || together > KEEPING {
                self.all = None;
            }
        }
        self.part.extend_from_slice(data);
        if self.part.len() >= 16384 {
            self.pass()?;
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.pass()
    }
}
impl Drop for Sink<'_> {
    fn drop(&mut self) {
        self.shared.keeping.fetch_sub(self.held, Relaxed);
    }
}

/// Answer what comes, until the window hangs up.
pub fn serve(from: impl Read, to: impl Write + Send + 'static, places: Places) {
    serve_with(from, to, places, Limits::default());
}
/// The same, with other limits for servers.
pub fn serve_with(mut from: impl Read, to: impl Write + Send + 'static, places: Places, limits: Limits) {
    let shared = Arc::new(Shared {
        queue: Mutex::default(),
        more: Condvar::new(),
        out: Mutex::new(Box::new(to)),
        open: Mutex::default(),
        pool: Arc::new(Pool::new(places.cache.as_deref(), limits)),
        cache: Cache::new(places.cache.clone()),
        places,
        keeping: AtomicUsize::new(0),
        policies: Mutex::default(),
        agreed: Mutex::default(),
    });
    while let Ok(Some(m)) = breener_wire::receive::<ToNet>(&mut from) {
        match m {
            ToNet::Gone { page } => drop(lock(&shared.policies).remove(&page)),
            ToNet::Get { id, url, by, how, rank, mode, tab, who } => {
                let top = Url::parse(&by.url);
                let site = top.as_ref().map_or(String::new(), |t| format!("{}://{}", t.scheme, t.authority()));
                let origin = top.as_ref().map_or(Origin(None), Origin::of);
                let open = Arc::new(Open::default());
                lock(&shared.open).insert(id, open.clone());
                let mut q = lock(&shared.queue);
                let line = q.tabs.entry(tab).or_default();
                line.lists[usize::from(rank).min(4)].push_back(Job { id, page: by.page, url, site, from: top, origin, opens: by.opens, runs: by.runs, reads: by.reads, how, mode, tab, who, open });
                // Each tab can have its few, whatever the others do.
                if q.ready() > q.idle && q.threads < TOGETHER + FEW * q.tabs.len() {
                    let own = shared.clone();
                    let new = std::thread::Builder::new().stack_size(1 << 20).spawn(move || own.work());
                    q.threads += usize::from(new.is_ok());
                }
                drop(q);
                shared.more.notify_one();
            }
            ToNet::Stop { id } => {
                let open = lock(&shared.open).get(&id).cloned();
                if let Some(open) = open {
                    open.stop.set();
                    open.read.notify_all();
                }
                if lock(&shared.queue).remove(id) {
                    lock(&shared.open).remove(&id);
                    let _ = shared.say(&FromNet::End { id, error: None });
                }
            }
            ToNet::More { id, bytes } => {
                if let Some(open) = lock(&shared.open).get(&id) {
                    let mut sent = lock(&open.sent);
                    *sent = sent.saturating_sub(bytes as usize);
                    open.read.notify_all();
                }
            }
        }
    }
    lock(&shared.queue).closed = true;
    shared.more.notify_all();
}

pub(crate) fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.headers.iter().find(|h| h.0 == name).map(|h| &*h.1)
}
