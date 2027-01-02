//! The network process. The window asks it for files by their addresses, and it alone opens connections and keeps
//! what came. It sends nothing that a page does not need: no name of this program, no cookie to a third party, and no more of
//! the page that one came from than that page allows. Cookies and logins stay here, where no page's process sees them.
//!
//! No page holds it. The workers are shared out by tab, every wait ends when nobody wants the answer any more, and an
//! answer comes no faster than its page reads it.

mod ask;
mod cache;
mod connect;
mod judge;
mod known;
mod people;
mod reach;
mod save;
#[cfg(test)]
mod tests;

use breener_url::{shown_origin, Url};
use breener_wire::{send, wire, Bytes, Wire};
use cache::Kept;
use connect::{Answer, Pool, Stop, LOOK};
use people::{People, Person};
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub use ask::{origin, policy, same_site, Need, Part, Post, Resume, Way};
pub use connect::Limits;
pub use save::{Reserve, PART};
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
    enum ToNet {
        /// RANK says what goes first: 0 for the page itself, then sheets, fonts, and pictures. SITE is the page that
        /// this is for, whose files are kept apart from those of others. TAB has a part of the workers, and WHO asks
        /// decides where the address may lead.
        Get { id: u32, url: String, site: String, rank: u8, mode: Mode, tab: u32, who: Who, way: Way } = 0,
        Stop { id: u32 } = 1,
        /// So many bytes of an answer arrived where they belong, so as many may follow.
        More { id: u32, bytes: u32 } = 2,
        /// What somebody said to a question: yes, with a name and a password if it was for those, or no.
        Answer { id: u32, yes: bool, name: String, password: String } = 3,
        /// Forget all that is kept for a private tab, as the last of them is closed.
        Forget { jar: u32 } = 4,
        /// Clear what was kept at this time or later: the sum of some of COOKIES, FILES, and SERVERS. `Cleared` is the answer.
        Clear { kinds: u8, since: i64 } = 5,
        /// Stop a file that is saved, and leave nothing of it.
        Drop { id: u32 } = 6,
    }
}
/// Cookies, logins, and what pages store for themselves.
pub const COOKIES: u8 = 1;
/// Files from the network.
pub const FILES: u8 = 2;
/// Which servers are to be asked in what way, which says where somebody was.
pub const SERVERS: u8 = 4;

wire! {
    enum Question {
        /// What was written on a page that came in secret goes to this origin so that anybody on the way can read it.
        Plain { origin: String } = 0,
        /// A server wants to know who asks. PLAIN says that anybody on the way can read the password, which somebody
        /// agreed to, and AGAIN that the last one was wrong.
        Login { origin: String, realm: String, plain: bool, again: bool } = 1,
        /// A server wants a password in a form that anybody on the way can read.
        Open { origin: String } = 2,
    }
}
wire! {
    enum FromNet {
        /// SPACE is where the answer came from, POLICY what the page wants to be told of it, and POSTED whether it is
        /// the answer to what was sent.
        Head { id: u32, url: String, status: u16, kind: String, space: Space, policy: String, posted: bool } = 0,
        Body { id: u32, part: Bytes } = 1,
        /// The reason is a line for a title, and then what there is to say.
        End { id: u32, error: Option<String> } = 2,
        /// It goes on after an answer, or never if it is stopped.
        Ask { id: u32, question: Question } = 3,
        /// It is no page, and goes into this file, which has another name until its end. SIZE is 0 if nobody knows it, and
        /// MARK is empty if it could not go on after a stop.
        Save { id: u32, url: String, path: String, part: String, size: u64, mark: String } = 4,
        /// So many bytes of the file are there. At the end, PATH is where it is, and LACKS is what could not be done for it.
        Saved { id: u32, bytes: u64, path: Option<String>, lacks: Option<String> } = 5,
        /// The server has nothing to show, so what is shown stays.
        Nothing { id: u32 } = 6,
        /// What was to be cleared is gone from the files too, but for these things.
        Cleared { failed: Vec<String> } = 7,
    }
}

/// Where the process keeps its things. None of it is needed.
#[derive(Default)]
pub struct Places {
    /// For what came from the network.
    pub cache: Option<PathBuf>,
    /// For cookies, and for what pages store.
    pub own: Option<PathBuf>,
    /// For files that are saved.
    pub downloads: Option<PathBuf>,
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
    url: String,
    site: String,
    mode: Mode,
    tab: u32,
    who: Who,
    way: Way,
    open: Arc<Open>,
}
/// One step on the way to an answer, as each server can lead on to the next.
struct Hop<'a> {
    url: &'a Url,
    who: &'a Who,
    from: Option<&'a Url>,
    policy: &'a str,
    post: Option<&'a Post>,
    /// Whether another site led here with what was sent.
    led: bool,
    /// Whether some step before was of another site than the page, and whether this one or some before was of another origin.
    away: bool,
    crossed: bool,
    /// How often something was cleared before this.
    turn: u64,
}
impl Hop<'_> {
    /// Whether this and all before it is of the page's own site. What is not carries nothing that says who the person is.
    fn is_own(&self) -> bool {
        !self.away && self.from.is_some_and(|f| same_site(f, self.url))
    }
    /// Whether a login goes along that is known. Another site can lead to a page with it, and can send nothing with it.
    fn may_log_in(&self, way: &Way) -> bool {
        if way.is_page() { self.post.is_none() || self.from.is_none_or(|f| same_site(f, self.url)) } else { self.is_own() }
    }
}
enum Next {
    Done,
    /// The address, where the one before was, its status, and its policy.
    On(Url, Space, u16, Option<String>),
}
/// A request that somebody waits for.
#[derive(Default)]
struct Open {
    stop: Stop,
    /// How many bytes are on their way to the page.
    sent: Mutex<usize>,
    read: Condvar,
    /// What somebody said to a question.
    said: Mutex<Option<Said>>,
    jar: u32,
    /// Whether nothing is to stay of the file that it writes.
    dropped: AtomicBool,
}
struct Said {
    yes: bool,
    name: String,
    password: String,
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
    people: People,
    places: Places,
    reserve: Reserve,
    /// How often something was cleared. Whoever keeps something holds this, and what was asked for before is not kept after.
    cleared: RwLock<u64>,
    /// How many bytes of answers are held to be kept, of all that are on their way.
    keeping: AtomicUsize,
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

    /// Keep something of an answer, unless it was asked for before a person cleared such things.
    fn unless_cleared(&self, hop: &Hop, keep: impl FnOnce()) {
        let turn = self.cleared.read().unwrap_or_else(PoisonError::into_inner);
        if *turn == hop.turn {
            keep();
        }
    }
    /// Ask whoever sits before the window, and wait. None if they said no.
    fn question(&self, job: &Job, question: Question) -> Result<Option<Said>, Broken> {
        *lock(&job.open.said) = None;
        self.say(&FromNet::Ask { id: job.id, question }).map_err(|_| Broken(String::new()))?;
        let mut said = lock(&job.open.said);
        loop {
            if let Some(s) = said.take() {
                return Ok(Some(s).filter(|s| s.yes));
            }
            job.open.stop.check().map_err(|_| Broken(String::new()))?;
            said = job.open.read.wait_timeout(said, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn get(&self, job: &Job) -> Result<(), Broken> {
        let mut url = Url::parse(&job.url).ok_or_else(|| Broken::new("This is not an address", "Breener cannot read it."))?;
        let mut who = job.who.clone();
        let from = job.way.from.as_deref().and_then(Url::parse);
        let (mut post, mut policy, mut led, mut asked) = (job.way.post.as_ref(), job.way.policy.clone(), false, false);
        let (mut away, mut crossed) = (false, false);
        for _ in 0..TURNS {
            // What a page has in it comes as the page does.
            let secret = !job.way.is_page() && job.site.starts_with("https:");
            if url.scheme == "http" && (self.pool.known.secure(&url.host, job.way.jar) || secret) && self.places.saved.is_none() {
                url.scheme = "https".into();
                url.port = url.port.filter(|p| *p != 80);
            }
            may(&who, &url.scheme, None).map_err(|why| Broken(why.into()))?;
            if !matches!(&*url.scheme, "http" | "https") {
                return Err(Broken::new("Breener does not open this kind of address", &format!("It can read http and https, and this one is for \u{201c}{}\u{201d}.", url.scheme)));
            }
            if job.way.form && !asked && url.scheme == "http" && from.as_ref().is_some_and(|f| f.scheme == "https") {
                if self.question(job, Question::Plain { origin: origin(&url) })?.is_none() {
                    return Err(Broken::new("Nothing was sent", "You said no, as anybody on the way could have read it."));
                }
                asked = true;
            }
            crossed |= from.as_ref().is_none_or(|f| origin(f) != origin(&url));
            let turn = *self.cleared.read().unwrap_or_else(PoisonError::into_inner);
            let hop = Hop { url: &url, who: &who, from: from.as_ref(), policy: &policy, post, led, away, crossed, turn };
            match self.one(job, &hop)? {
                // Whoever sends on leads no nearer to this computer than it is, and no nearer than who asked it may.
                Next::On(next, space, status, new) => {
                    let other = origin(&next) != origin(&url);
                    if job.way.bound && post.is_some() && matches!(status, 307 | 308) && other {
                        return Err(Broken::new("Nothing more was sent", &format!("{} wanted what was written to go on to {}, and a password that Breener filled in goes to no other site.", shown_origin(&origin(&url)), shown_origin(&origin(&next)))));
                    }
                    led |= other && from.as_ref().is_some_and(|f| origin(f) != origin(&url));
                    away |= from.as_ref().is_none_or(|f| !same_site(f, &url));
                    url = Url { fragment: next.fragment.clone().or(url.fragment), ..next };
                    who = who.through(space);
                    policy = new.unwrap_or(policy);
                    // Only these two say that the same goes to the next address.
                    if !matches!(status, 307 | 308) {
                        post = None;
                    }
                }
                Next::Done => return Ok(()),
            }
        }
        Err(Broken::new("This page leads in a circle", &format!("{} sends on to one address after the other, and none of them has a page.", url.shown_host())))
    }

    /// One request and its answer.
    fn one(&self, job: &Job, hop: &Hop) -> Result<Next, Broken> {
        let url = hop.url;
        let bare = url.bare().to_string();
        if let Some(dir) = &self.places.saved {
            let kept = Kept::open(&dir.join(cache::name("", &bare))).filter(|k| k.url == bare);
            match kept {
                Some(kept) if hop.post.is_none() => return self.give(job, hop, &kept),
                Some(_) => return Err(Broken::new("Nothing was sent", "Breener was started with saved pages alone.")),
                // With a place to save to, what is missing there comes from the network after all.
                None if self.places.save.is_none() => {
                    return Err(Broken::new("This address was not saved", "Breener was started with saved pages alone, and this is none of them."));
                }
                None => {}
            }
        }
        let person = self.people.find(job.way.jar);
        let cookies = person.cookies(hop, &job.way, now());
        let sign = ask::seal(&cookies);
        let old = person.cache.find(&job.site, &bare).filter(|k| hop.post.is_none() && job.way.resume.is_none() && !job.way.secret && !(job.way.is_page() && self.is_file(job, k)));
        if let Some(kept) = &old {
            let good = match job.mode {
                Mode::Usual => kept.fresh(now()) && kept.is_for(&sign),
                Mode::Reload => false,
                Mode::Back => true,
            };
            if good {
                return self.give(job, hop, kept);
            }
        }
        let asked = now();
        let mut extra: Vec<(&str, Vec<u8>)> = Vec::new();
        if let Some(kept) = old.as_ref().filter(|k| k.is_for(&sign)) {
            extra.extend(kept.header("etag").map(|t| ("If-None-Match", t.into())));
            extra.extend(kept.header("last-modified").map(|t| ("If-Modified-Since", t.into())));
        }
        if job.mode == Mode::Reload {
            extra.push(("Cache-Control", b"no-cache".into()));
        }
        extra.extend(ask::referer(hop.from, url, hop.policy).map(|r| ("Referer", r.into())));
        if hop.post.is_some() {
            extra.push(("Origin", ask::sender(hop.from, url, hop.policy, hop.led).into()));
        }
        if !cookies.is_empty() {
            extra.push(("Cookie", cookies));
        }
        let mut have = 0;
        if let Some(r) = &job.way.resume {
            have = std::fs::metadata(&r.part).map_or(0, |m| m.len());
            extra.push(("Accept-Encoding", b"identity".into()));
            if have > 0 {
                extra.extend([("Range", format!("bytes={have}-").into()), ("If-Range", r.mark.clone().into())]);
            }
        }
        let stop = &job.open.stop;
        let answer = self.ask(job, hop, &person, &mut extra)?;
        self.unless_cleared(hop, || self.pool.known.hear(url, &answer, job.way.jar, job.way.is_page() || hop.is_own()));
        if answer.status == 304 {
            if let Some(old) = old {
                let kept = old.renewed(&answer, asked, now());
                self.unless_cleared(hop, || person.cache.keep(&job.site, &kept));
                answer.finish();
                return self.give(job, hop, &kept);
            }
        }
        let mut kept = Kept::new(&bare, &answer, asked, now());
        kept.belongs(sign);
        // What was sent can have changed what is there (section 4.4).
        if hop.post.is_some() && answer.status < 400 {
            person.cache.forget(&job.site, &bare);
        }
        let keep = hop.post.is_none() && !job.way.secret && kept.may_stay() && (job.mode != Mode::Back || old.is_none());
        if let Some(next) = kept.onward(url) {
            if keep {
                self.unless_cleared(hop, || person.cache.keep(&job.site, &kept));
            }
            if let Some(dir) = self.places.save.as_ref().filter(|_| !job.way.secret) {
                kept.write(&dir.join(cache::name("", &bare)));
            }
            let (space, status) = (answer.space.clone(), answer.status);
            answer.finish();
            return Ok(Next::On(next, space, status, kept.policy()));
        }
        if job.way.is_page() && matches!(answer.status, 204 | 205) {
            answer.finish();
            return self.say(&FromNet::Nothing { id: job.id }).map(|()| Next::Done).map_err(|_| Broken(String::new()));
        }
        if job.way.is_page() && answer.status < 300 && (job.way.save || job.way.resume.is_some() || save::is_attached(&answer) || self.is_file(job, &kept)) {
            return self.save(job, url, answer, &kept, have).map(|()| Next::Done);
        }
        let save = self.places.save.as_ref().filter(|_| !job.way.secret);
        let all = keep || save.is_some();
        let mut sink = Sink { shared: self, job, part: Vec::new(), all: all.then(Vec::new), held: 0, came: 0, gate: Some(Gate::new(job, hop, &kept)) };
        // What needs no look goes on at once, before anything of it came.
        let opened = sink.pass(false);
        let done = opened.and_then(|()| answer.copy(&mut sink));
        let sent = if done.is_ok() { sink.pass(true) } else { Ok(()) };
        let body = sink.all.take();
        let (came, shut) = (sink.came, sink.gate.is_some());
        drop(sink);
        done.and(sent).map_err(|e| {
            if stop.is_set() {
                Broken(String::new())
            } else if shut && e.kind() == REFUSED {
                refused()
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
            if let Some(dir) = save {
                kept.write(&dir.join(cache::name("", &bare)));
            }
            if keep {
                self.unless_cleared(hop, || person.cache.keep(&job.site, &kept));
            }
        }
        Ok(Next::Done)
    }
    /// Whether this is nothing that a page's process could show.
    fn is_file(&self, job: &Job, kept: &Kept) -> bool {
        job.way.is_page() && !save::is_shown(kept.header("content-type").unwrap_or("")) && self.places.downloads.is_some()
    }
    /// Ask a server, and log in where it wants that: with what is known already, and then with what somebody says.
    fn ask(&self, job: &Job, hop: &Hop, person: &Person, extra: &mut Vec<(&str, Vec<u8>)>) -> Result<Answer, Broken> {
        let (url, usual) = (hop.url, extra.len());
        // Whether somebody gave the login for this very request, and whether they let it go out for all to read.
        let (mut tries, mut told, mut open) = (0, false, false);
        loop {
            extra.truncate(usual);
            let known = told || hop.may_log_in(&job.way);
            extra.extend(person.login(url, hop.post).filter(|_| known).map(|l| ("Authorization", l)));
            let answer = self.pool.ask(url, extra, hop.post, (job.tab, job.way.jar), hop.who, &job.open.stop)?;
            self.unless_cleared(hop, || person.hear(hop, &job.way, &answer, now()));
            let Some(offer) = people::offer(url, &answer).filter(|_| self.places.saved.is_none()) else { return Ok(answer) };
            if known && person.again(url, &answer, tries) {
                tries += 1;
                answer.finish();
                continue;
            }
            // No picture of a page asks for a password.
            if !job.way.is_page() || tries > 20 {
                return Ok(answer);
            }
            // What counts is how the password would really go: as it is, over a connection that is really open.
            let plain = offer.basic && url.scheme != "https";
            if plain && !open {
                if self.question(job, Question::Open { origin: origin(url) })?.is_none() {
                    return Ok(answer);
                }
                open = true;
            }
            let question = Question::Login { origin: origin(url), realm: offer.realm, plain, again: told };
            let Some(said) = self.question(job, question)? else {
                // What the server shows to those who are not logged in.
                return Ok(answer);
            };
            (told, tries) = (true, 1);
            if !person.log_in(url, &answer, offer.basic, said.name, said.password) {
                return Ok(answer);
            }
            answer.finish();
        }
    }
    /// Write an answer into a file.
    fn save(&self, job: &Job, url: &Url, answer: Answer, kept: &Kept, have: u64) -> Result<(), Broken> {
        let Some(dir) = &self.places.downloads else { return Err(Broken::new("There is no place for this file", "Breener has no folder for downloads here.")) };
        let host = url.shown_host();
        let full = |why: String| Broken::new("There is not enough room on the disk", &why);
        let packed = header(&answer, "content-encoding").is_some_and(|c| !c.trim().eq_ignore_ascii_case("identity"));
        let length = header(&answer, "content-length").and_then(|l| l.trim().parse::<u64>().ok()).filter(|_| !packed).unwrap_or(0);
        // A mark that says the same only of the same bytes (RFC 9110, section 13.1.5).
        let strong = header(&answer, "etag").filter(|t| t.starts_with('"')).or_else(|| header(&answer, "last-modified"));
        let mark = strong.filter(|_| !packed && length > 0 && job.way.post.is_none()).unwrap_or("").to_owned();
        std::fs::create_dir_all(dir).map_err(failed)?;
        let place = job.way.resume.as_ref().map_or_else(|| dir.join("file"), |r| PathBuf::from(&r.part));
        let mut room = save::Room::new(&place, self.reserve);
        room.all(length).map_err(full)?;
        let (file, part, path, before) = match &job.way.resume {
            Some(r) => {
                let goes_on = answer.status == 206 && header(&answer, "content-range").is_some_and(|c| c.trim().starts_with(&format!("bytes {have}-")));
                if answer.status == 206 && !goes_on {
                    return Err(Broken::new("This file could not go on", &format!("{host} sent another part of it.")));
                }
                let file = std::fs::OpenOptions::new().append(goes_on).write(true).truncate(!goes_on).create(true).open(&r.part).map_err(failed)?;
                (file, PathBuf::from(&r.part), PathBuf::from(&r.path), if goes_on { have } else { 0 })
            }
            None => {
                let name = save::name(&answer, url, kept.header("content-type").unwrap_or(""));
                let (file, part, path) = save::begin(dir, &name).map_err(failed)?;
                (file, part, path, 0)
            }
        };
        // Whether it has the mark is looked at again when all of it is there.
        let _ = save::mark(&file, now());
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let gone = |_| Broken(String::new());
        let size = if length > 0 { before + length } else { 0 };
        // A password in the address stays out of the list of what was saved, and then it cannot go on where it stopped.
        let (shown, mark) = if job.way.secret { (Url { query: None, ..url.clone() }, String::new()) } else { (url.clone(), mark) };
        let once = mark.is_empty();
        self.say(&FromNet::Save { id: job.id, url: shown.to_string(), path: text(&path), part: text(&part), size, mark }).map_err(gone)?;
        let mut writer = Writer { shared: self, job, file, bytes: before, told: Instant::now(), failed: None, room: &mut room };
        let done = answer.copy(&mut writer);
        let Writer { file, bytes, failed: why, .. } = writer;
        let dropped = || job.open.dropped.load(Relaxed);
        if job.open.stop.is_set() {
            if dropped() {
                let _ = std::fs::remove_file(&part);
            }
            return Err(Broken(String::new()));
        }
        if let Some(e) = why {
            // What could not go on takes no room, and the rest waits for some.
            if once {
                let _ = std::fs::remove_file(&part);
            }
            return Err(e);
        }
        done.map_err(|e| Broken::new("The file broke off", &format!("The connection to {host} ended too early: {e}.")))?;
        file.sync_all().map_err(failed)?;
        drop(file);
        let path = save::finish(&part, &path).map_err(failed)?;
        if dropped() {
            let _ = std::fs::remove_file(&path);
            return Err(Broken(String::new()));
        }
        let lacks = save::lacks(&path, now());
        self.say(&FromNet::Saved { id: job.id, bytes, path: Some(text(&path)), lacks }).map_err(gone)
    }
    fn give(&self, job: &Job, hop: &Hop, kept: &Kept) -> Result<Next, Broken> {
        let Hop { url, who, .. } = *hop;
        may(who, &url.scheme, Some(&kept.space())).map_err(|why| Broken(why.into()))?;
        if let Some(next) = kept.onward(url) {
            return Ok(Next::On(next, kept.space(), kept.status, kept.policy()));
        }
        let gate = Gate::new(job, hop, kept);
        if gate.fits(&kept.body.0, true) != Some(true) {
            return Err(refused());
        }
        self.say(&gate.head).map_err(|_| Broken(String::new()))?;
        for part in kept.body.0.chunks(1 << 18) {
            let gone = |_| Broken(String::new());
            job.open.pass(part.len()).map_err(gone)?;
            self.say(&FromNet::Body { id: job.id, part: Bytes(part.to_vec()) }).map_err(gone)?;
        }
        Ok(Next::Done)
    }
    /// Nobody wants an answer any more, and if it is DROPPED, nothing that was written of it.
    fn stop(&self, id: u32, dropped: bool) {
        let open = lock(&self.open).get(&id).cloned();
        if let Some(open) = open {
            open.dropped.fetch_or(dropped, Relaxed);
            open.stop.set();
            open.read.notify_all();
        }
        if lock(&self.queue).remove(id) {
            lock(&self.open).remove(&id);
            let _ = self.say(&FromNet::End { id, error: None });
        }
    }
    /// Clear it from the memory and from the files, and say what is not gone from those.
    fn clear(&self, kinds: u8, since: i64) -> Vec<String> {
        let mut turn = self.cleared.write().unwrap_or_else(PoisonError::into_inner);
        *turn += 1;
        let mut failed = Vec::new();
        let mut note = |what: &str, done: io::Result<()>| failed.extend(done.err().map(|e| format!("{what}: {e}")));
        // Another Breener that is open has the folder, and what is in it.
        let ours = || self.people.barred.clone().map_or(Ok(()), |why| Err(io::Error::other(why)));
        if kinds & COOKIES != 0 {
            note("Cookies", self.people.find(0).clear(since));
            if let Some(dir) = &self.places.own {
                let since = UNIX_EPOCH + std::time::Duration::from_secs(since.max(0) as u64);
                note("What sites stored", breener_store::web::Areas::open(dir.join("web")).clear(since));
            }
        }
        if kinds & FILES != 0 {
            note("Files from the network", self.people.find(0).cache.clear(since).and_then(|()| ours()));
        }
        if kinds & SERVERS != 0 {
            note("The list of servers", self.pool.known.clear(since).and_then(|()| ours()));
        }
        failed
    }
}
/// Why a file could not be written.
fn failed(e: io::Error) -> Broken {
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Broken::new("The disk is full", "There is no room for the rest of this file."),
        _ => Broken::new("This file could not be written", &format!("{e}.")),
    }
}
/// What another site sent instead of what a page asked for stays here.
fn refused() -> Broken {
    Broken::new("This is not what the page asked for", "Another site sent something else, which the page does not get.")
}
const REFUSED: io::ErrorKind = io::ErrorKind::InvalidData;
/// Where a file goes that is saved.
struct Writer<'a> {
    shared: &'a Shared,
    job: &'a Job,
    file: std::fs::File,
    bytes: u64,
    told: Instant,
    /// Why the disk did not take it.
    failed: Option<Broken>,
    room: &'a mut save::Room,
}
impl Write for Writer<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.job.open.stop.check()?;
        let room = self.room.take(data.len() as u64).map_err(|why| Broken::new("There is not enough room on the disk", &why));
        if let Err(e) = room.and_then(|()| self.file.write_all(data).map_err(failed)) {
            self.failed = Some(e);
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.bytes += data.len() as u64;
        // A few times in a second is enough to see it grow.
        if self.told.elapsed() > std::time::Duration::from_millis(200) {
            self.told = Instant::now();
            self.shared.say(&FromNet::Saved { id: self.job.id, bytes: self.bytes, path: None, lacks: None })?;
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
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

/// What stands before an answer until it is clear that the page may have it.
struct Gate {
    head: FromNet,
    /// None if it is for the page without a look.
    need: Option<Need>,
    kind: String,
    strict: bool,
}
impl Gate {
    fn new(job: &Job, hop: &Hop, kept: &Kept) -> Self {
        let kind = kept.header("content-type").unwrap_or("").to_owned();
        let need = Some(&job.way.need).filter(|n| hop.crossed && **n != Need::Page).cloned();
        // Where another site leads in the end is not for the page to know. Only a sheet has addresses that count from there.
        let url = if need.as_ref().is_some_and(|n| *n != Need::Sheet) { job.url.clone() } else { hop.url.to_string() };
        let head = FromNet::Head { id: job.id, url, status: kept.status, kind: kind.clone(), space: kept.space(), policy: kept.policy().unwrap_or_default(), posted: hop.post.is_some() };
        Self { head, need, kind, strict: kept.header("x-content-type-options").is_some_and(|v| v.trim().eq_ignore_ascii_case("nosniff")) }
    }
    fn fits(&self, start: &[u8], ends: bool) -> Option<bool> {
        self.need.as_ref().map_or(Some(true), |n| judge::fits(n, &self.kind, self.strict, start, ends))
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
    gate: Option<Gate>,
}
impl Sink<'_> {
    /// Give the page what there is, once the gate is open. ENDS says that no more comes.
    fn pass(&mut self, ends: bool) -> io::Result<()> {
        if let Some(gate) = &self.gate {
            match gate.fits(&self.part, ends) {
                None => return Ok(()),
                Some(false) => return Err(REFUSED.into()),
                Some(true) => self.shared.say(&gate.head)?,
            }
            self.gate = None;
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
        if self.part.len() >= 16384 || self.gate.is_some() {
            self.pass(false)?;
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.pass(false)
    }
}
impl Drop for Sink<'_> {
    fn drop(&mut self) {
        self.shared.keeping.fetch_sub(self.held, Relaxed);
    }
}

/// Answer what comes, until the window hangs up.
pub fn serve(from: impl Read, to: impl Write + Send + 'static, places: Places) {
    serve_with(from, to, places, Limits::default(), Reserve::default());
}
/// The same, with other limits for servers, and for what stays free on a disk.
pub fn serve_with(mut from: impl Read, to: impl Write + Send + 'static, places: Places, limits: Limits, reserve: Reserve) {
    // The folder is for one program at a time, as another one would write what was cleared here.
    let held = places.cache.as_ref().map(|d| breener_store::folder(d).and_then(|()| breener_store::lock(&d.join("all"))));
    let barred = held.as_ref().and_then(|h| h.as_ref().err()).map(breener_store::barred);
    let shared = Arc::new(Shared {
        queue: Mutex::default(),
        more: Condvar::new(),
        out: Mutex::new(Box::new(to)),
        open: Mutex::default(),
        pool: Arc::new(Pool::new(places.cache.as_deref(), barred.is_none(), limits)),
        people: People::new(&places, barred),
        places,
        reserve,
        cleared: RwLock::default(),
        keeping: AtomicUsize::new(0),
    });
    while let Ok(Some(m)) = breener_wire::receive::<ToNet>(&mut from) {
        match m {
            ToNet::Get { id, url, site, rank, mode, tab, who, way } => {
                let open = Arc::new(Open { jar: way.jar, ..Open::default() });
                lock(&shared.open).insert(id, open.clone());
                let mut q = lock(&shared.queue);
                let line = q.tabs.entry(tab).or_default();
                line.lists[usize::from(rank).min(4)].push_back(Job { id, url, site, mode, tab, who, way, open });
                // Each tab can have its few, whatever the others do.
                if q.ready() > q.idle && q.threads < TOGETHER + FEW * q.tabs.len() {
                    let own = shared.clone();
                    let new = std::thread::Builder::new().stack_size(1 << 20).spawn(move || own.work());
                    q.threads += usize::from(new.is_ok());
                }
                drop(q);
                shared.more.notify_one();
            }
            ToNet::Stop { id } => shared.stop(id, false),
            ToNet::Drop { id } => shared.stop(id, true),
            ToNet::Answer { id, yes, name, password } => {
                if let Some(open) = lock(&shared.open).get(&id) {
                    *lock(&open.said) = Some(Said { yes, name, password });
                    open.read.notify_all();
                }
            }
            ToNet::Forget { jar } => {
                let all: Vec<u32> = lock(&shared.open).iter().filter(|o| jar != 0 && o.1.jar != 0 && o.1.jar <= jar).map(|o| *o.0).collect();
                all.into_iter().for_each(|id| shared.stop(id, true));
                shared.people.forget(jar);
                shared.pool.known.forget(jar);
            }
            ToNet::Clear { kinds, since } => {
                let failed = shared.clear(kinds, since);
                let _ = shared.say(&FromNet::Cleared { failed });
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
