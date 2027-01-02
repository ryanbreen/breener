//! The tabs, and everything between them, their pages, and the network. It knows nothing of windows: the one on the
//! screen and the one that writes a picture to a file both look at this.
//!
//! What a tab names is what it shows. A page that a link leads to is on its way beside the one that is seen, with a
//! process of its own, and takes its place, its address, and its title all in one step when it has something to show.

use crate::account::Hold;
use crate::child::{self, File, Heard, Inbox, News, Process};
use crate::draw::Brush;
use crate::own::{self, Download, Own};
use breener_net::{may, origin, FromNet, Mode, Need, Part, Post, Question, Space, ToNet, Way, Who, LONGEST};
use breener_page::paths;
use breener_page::scene::{Edit, FromPage, Held, Item, Piece, Scene, ToPage, View, Want};
use breener_url::Url;
use breener_wire::Bytes;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::io::PipeReader;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// What a browser is started with.
#[derive(Clone, Default)]
pub struct Options {
    pub cache: Option<PathBuf>,
    /// What belongs to the person, and where files are saved.
    pub own: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub save: Option<PathBuf>,
    pub saved: Option<PathBuf>,
}

/// A page that somebody was on.
#[derive(Clone, Debug)]
pub struct Entry {
    pub url: Url,
    pub title: String,
    pub scroll: f32,
    /// Who led there, and how.
    who: Who,
    trip: Trip,
    /// Whether what is shown there is the answer to what was sent.
    posted: bool,
    written: Written,
}
impl Entry {
    /// Its address as it goes into a file: without what somebody wrote into a form with a password.
    fn kept_url(&self) -> String {
        bare(&self.url, self.trip.secret)
    }
}
/// An address without its fragment, and without what a form with a password has sent in it if it is SECRET.
fn bare(url: &Url, secret: bool) -> String {
    let url = url.bare();
    if secret { Url { query: None, ..url }.to_string() } else { url.to_string() }
}
/// What somebody wrote into a page, as the page itself put it, and the origin that gets it back.
type Written = Option<(String, Rc<Bytes>)>;
/// How somebody comes to a page.
#[derive(Clone, Default, Debug)]
pub struct Trip {
    /// The page that leads there, and what it wants to be told of itself.
    pub from: Option<String>,
    pub policy: String,
    pub post: Option<Rc<Post>>,
    /// Whether somebody wrote something for it, into a form.
    pub form: bool,
    /// Whether that form had a field for a password, so that one can be in the address.
    pub secret: bool,
    /// Whether Breener filled in a password there.
    pub bound: bool,
    /// Whether a person did something that led there, and not the page alone.
    pub acted: bool,
}
/// A field for a password, or the one for the name with it, got the keyboard.
#[derive(Clone, Debug)]
pub struct Asks {
    at: u32,
    pub what: u32,
    pub to: String,
    pub seen: bool,
}
/// What a page wants from the window, or what the window has to ask about it.
pub enum Wish {
    Copy(String),
    /// The keyboard leaves the page at its end, or at its start.
    Leave(bool),
    /// LOAD is the one that gets the files, and no page that comes after it.
    Pick { load: u64, what: u32, many: bool, accept: String },
    /// A name and a password went out of this origin's page.
    Keep { origin: String, name: String, password: String },
    /// A person went to a field for a password, for the first time on this page.
    Asks,
    /// The page did nothing with the key that went to it.
    Key(Pressed),
    /// Going there sends a form again. None for the page that is shown.
    Again(Option<isize>),
    /// Something to tell.
    Say(String),
}
/// A key that the window gave to a page.
#[derive(Clone, Debug)]
pub struct Pressed {
    pub key: libbui::Key,
    pub text: String,
    pub held: Held,
}
/// What a page listens to.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Hears {
    pub pointer: bool,
    pub field: bool,
    pub writes: bool,
    pub what: u32,
}

/// How a page came, for the figures.
#[derive(Clone, Copy, Default)]
pub struct Times {
    pub began: Option<Instant>,
    pub first: Option<Duration>,
    pub whole: Option<Duration>,
    /// As the page tells it: HTML, styles, boxes, and the list.
    pub parts: [u32; 4],
}

/// Where a page that is on its way will stand in the history.
#[derive(Clone, Copy)]
enum Step {
    New,
    To(usize),
}
/// One load of a page, which has a process of its own, and what the window keeps for it.
struct Load {
    /// The number of the process, and none for a tab that is empty or whose page ended.
    number: u64,
    page: Option<Process<ToPage>>,
    url: Option<Url>,
    who: Who,
    /// The page itself was asked for, which happens once: the answer says what the tab names, and where the page is from.
    begun: bool,
    /// Where the page came from, which decides what it may ask for.
    space: Space,
    /// The requests of this page that are not answered yet: the network's number, and the page's.
    asked: HashMap<u32, u32>,
    /// How many bytes came for it.
    came: usize,
    mode: Mode,
    /// Where to scroll as soon as the page is that long.
    wanted: Option<f32>,
    trip: Trip,
    posted: bool,
    /// Whether it is a page that the server has, and whether that was written into the history.
    good: bool,
    noted: bool,
    /// How much the page wants others to learn of its address.
    policy: String,
    hears: Hears,
    /// The files that somebody chose for it, by their numbers. It may send no others.
    files: HashMap<u32, (String, u64)>,
    /// The keys that it did not answer yet, and how often its text was asked for.
    keys: VecDeque<Pressed>,
    copies: u32,
    /// When somebody last did something in it.
    touched: Option<Instant>,
    /// When somebody last clicked or pressed a key, if nothing came of it yet. One file can be saved for it.
    act: Option<Instant>,
    /// Whether the page saved a file without such an act, which it may do once.
    spent: bool,
    asks: Option<Asks>,
    /// Whether a password was offered for it, and whether one was filled in.
    offered: bool,
    filled: bool,
    /// Whether the page asks for a password.
    secret: bool,
    written: Written,
}
impl Load {
    fn empty() -> Self {
        Self { number: 0, page: None, url: None, who: Who::Person, begun: false, space: Space::Public, asked: HashMap::new(), came: 0, mode: Mode::Usual, wanted: None,
            trip: Trip::default(), posted: false, good: true, noted: false, policy: String::new(), hears: Hears::default(), files: HashMap::new(), keys: VecDeque::new(), copies: 0, touched: None, act: None, spent: true, asks: None, offered: false, filled: false, secret: false, written: None }
    }
    /// For whom it asks.
    fn who(&self) -> Who {
        if self.url.as_ref().is_some_and(|u| u.scheme == "file") { Who::File } else { Who::Page { space: self.space.clone() } }
    }
    fn say(&self, m: ToPage) {
        if let Some(p) = &self.page {
            p.say(m);
        }
    }
    /// Whether a person did something in it just now, so that it may open a tab or a window of ours.
    fn is_touched(&self) -> bool {
        self.touched.is_some_and(|t| t.elapsed() < JUST_NOW)
    }
    /// Use what a person did for something that the page does.
    fn take_act(&mut self) -> bool {
        self.act.take().is_some_and(|t| t.elapsed() < JUST_NOW)
    }
    /// Its address as it goes into a file.
    fn kept_url(&self) -> Option<String> {
        self.url.as_ref().map(|u| bare(u, self.trip.secret))
    }
    /// The same as it is told to those that it leads to.
    fn from(&self) -> Option<String> {
        self.kept_url()
    }
}
/// A page that is on its way while another one is seen.
struct Coming {
    load: Load,
    step: Step,
    title: String,
    brush: Brush,
    times: Times,
}

pub struct Tab {
    pub number: u64,
    /// Nothing of it is kept.
    pub private: bool,
    /// Whose cookies, logins, and files it has: 0, or the number of this round of private tabs.
    jar: u32,
    /// It was open the last time, and loads when somebody looks at it.
    asleep: bool,
    /// What the network has to know before it goes on.
    pub question: Option<(u32, Question)>,
    now: Load,
    next: Option<Coming>,
    pub history: Vec<Entry>,
    pub at: usize,
    pub title: String,
    pub scene: Rc<Scene>,
    _scene: Option<Hold>,
    pub loading: bool,
    /// The page's process ended by itself, or the window ended it for this reason.
    pub gone: bool,
    pub notice: Option<&'static str>,
    pub scroll: (f32, f32),
    pub scrollers: HashMap<u32, (f32, f32)>,
    pub brush: Brush,
    pub zoom: f32,
    pub times: Times,
    told: f32,
    /// Counts up with each scene.
    pub turn: u64,
}
impl Tab {
    /// The address of what is on the screen.
    pub fn url(&self) -> Option<&Url> {
        self.history.get(self.at).map(|e| &e.url)
    }
    /// Where the page leads that is on its way, if it is not the one that is seen.
    pub fn going(&self) -> Option<&Url> {
        self.next.as_ref().and_then(|n| n.load.url.as_ref())
    }
    pub fn pid(&self) -> Option<u32> {
        self.now.page.as_ref().map(Process::pid)
    }
    /// What the window keeps for this page, in bytes.
    pub fn held(&self) -> usize {
        self.now.page.as_ref().map_or(0, |p| p.account().held())
    }
    /// The number of the load that is seen.
    pub fn load_number(&self) -> u64 {
        self.now.number
    }
    /// The address of what is on the screen as it goes into a file.
    pub fn kept_url(&self) -> Option<String> {
        self.history.get(self.at).map(Entry::kept_url)
    }
    /// The field for a password that the field with the keyboard belongs to.
    pub fn asks(&self) -> Option<&Asks> {
        self.now.asks.as_ref().filter(|a| a.at == self.now.hears.what)
    }
    pub fn hears(&self) -> Hears {
        self.now.hears
    }
    /// Whether the page is of that origin and asks for a password.
    pub fn asks_at(&self, origin: &str) -> bool {
        self.now.secret && self.origin().as_deref() == Some(origin)
    }
    /// The origin of the page that is seen, if it is one of a server.
    pub fn origin(&self) -> Option<String> {
        self.now.url.as_ref().filter(|u| matches!(&*u.scheme, "http" | "https")).map(origin)
    }
    fn jar(&self) -> u32 {
        self.jar
    }
    fn load(&mut self, next: bool) -> Option<&mut Load> {
        if next { self.next.as_mut().map(|n| &mut n.load) } else { Some(&mut self.now) }
    }
}

/// How long after a click or a key a page may open something.
const JUST_NOW: Duration = Duration::from_secs(5);
/// What is sent is kept for going back to its answer, up to so many bytes.
const KEPT: u64 = 8 << 20;
/// How many bytes of what somebody wrote are kept for the pages that a tab was on.
const WRITTEN: usize = 16 << 20;
/// A page cannot have more requests open than this, and no address is longer.
const REQUESTS: usize = 4096;
const ADDRESS: usize = 1 << 16;
/// How many bytes may come for one page.
const FOR_ONE: usize = 4 * LONGEST;
/// The largest font of the system that a page gets as a whole, and how many bytes of them the window keeps at hand.
const FONT: usize = 64 << 20;
const FONTS: usize = 96 << 20;
/// How long the window listens before it looks at hands and eyes again.
const LISTENS: Duration = Duration::from_millis(12);

pub struct Browser {
    pub tabs: Vec<Tab>,
    pub shown: usize,
    /// The room for a page, in pixels of CSS at no zoom, and the pixels of the screen in one.
    size: (f32, f32),
    pub scale: f32,
    dark: bool,
    options: Options,
    net: Option<Process<ToNet>>,
    inbox: Inbox,
    hear: PipeReader,
    /// What was taken out of the box and not heard yet.
    later: VecDeque<News>,
    last: u64,
    last_ask: u32,
    /// Which load a request of the network belongs to.
    asked: HashMap<u32, u64>,
    fonts: HashMap<u16, Option<Rc<Vec<u8>>>>,
    /// A process that waits for the next page, so that it need not start then.
    spare: Option<(u64, Process<ToPage>)>,
    pub closed: Vec<Entry>,
    pub own: Own,
    /// What the pages want of the window, with the number of their tab.
    pub wishes: VecDeque<(u64, Wish)>,
    /// Files that somebody saves, of which the server said nothing yet.
    starting: HashMap<u32, Download>,
    last_file: u32,
    /// The number of this round of private tabs. The next one has nothing of it.
    jar: u32,
    /// How many answers to `clear` are still to come, and what failed so far.
    clearing: Option<(u32, Vec<String>)>,
    /// What is still in the files after all else was cleared.
    pub cleared: Option<Vec<String>>,
    /// Whether the tabs look different from what is written down.
    moved: bool,
}

impl Browser {
    pub fn new(options: Options, size: (f32, f32), scale: f32, dark: bool) -> io::Result<Self> {
        let (inbox, hear) = Inbox::new()?;
        let own = Own::open(options.own.as_deref());
        let mut new = Self {
            tabs: Vec::new(),
            shown: 0,
            size,
            scale,
            dark,
            options,
            net: None,
            inbox,
            hear,
            later: VecDeque::new(),
            last: 0,
            last_ask: 0,
            asked: HashMap::new(),
            fonts: HashMap::new(),
            spare: None,
            closed: Vec::new(),
            own,
            wishes: VecDeque::new(),
            starting: HashMap::new(),
            last_file: 0,
            jar: 1,
            clearing: None,
            cleared: None,
            moved: false,
        };
        new.prepare();
        Ok(new)
    }
    #[cfg(test)]
    pub(crate) fn inbox(&self) -> &Inbox {
        &self.inbox
    }
    /// What has a byte waiting when there is news.
    pub fn bell(&self) -> &PipeReader {
        &self.hear
    }
    pub fn net_pid(&self) -> Option<u32> {
        self.net.as_ref().map(Process::pid)
    }
    fn prepare(&mut self) {
        if self.spare.is_none() {
            self.last += 1;
            self.spare = child::page(self.last, &self.inbox).ok().map(|p| (self.last, p));
        }
    }
    fn net(&mut self) -> Option<&Process<ToNet>> {
        if self.net.is_none() {
            let mut a = Vec::new();
            for (name, path) in [("--cache", &self.options.cache), ("--own", &self.options.own), ("--downloads", &self.options.downloads), ("--save", &self.options.save), ("--saved", &self.options.saved)] {
                if let Some(p) = path {
                    a.extend([name.to_owned(), p.to_string_lossy().into_owned()]);
                }
            }
            self.net = child::net(&a, &self.inbox).ok();
        }
        self.net.as_ref()
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.shown)
    }
    pub fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.shown)
    }
    fn blank(&self) -> Rc<Scene> {
        let canvas = if self.dark { [28, 28, 30, 255] } else { [255; 4] };
        Rc::new(Scene { w: 0.0, h: 0.0, canvas, items: Vec::new(), links: Vec::new(), apart: Vec::new(), done: true, boxes: 0, nodes: 0 })
    }
    /// Open a tab behind the one that is seen, at an address that somebody chose. Without one it is empty.
    pub fn open(&mut self, url: Option<Url>, show: bool, private: bool) {
        let at = self.add(private);
        if show {
            self.show(at);
        }
        if let Some(url) = url {
            self.go(at, url);
        }
    }
    /// Look at another tab.
    pub fn show(&mut self, at: usize) {
        if at >= self.tabs.len() {
            return;
        }
        if at != self.shown {
            self.seen(false);
        }
        self.shown = at;
        self.moved = true;
        self.seen(true);
        if std::mem::take(&mut self.tabs[at].asleep) {
            self.reload_as(at, Mode::Usual);
        }
    }
    /// Say to the page whether somebody looks at it with the keyboard in hand.
    pub fn seen(&self, focus: bool) {
        if let Some(t) = self.tab() {
            t.now.say(ToPage::Seen { shown: focus, focus });
        }
    }
    /// The tabs of the last time. False if there were none.
    pub fn open_again(&mut self) -> bool {
        let Some(w) = self.own.before().filter(|w| !w.tabs.is_empty()) else { return false };
        for (n, k) in w.tabs.into_iter().enumerate() {
            let history: Vec<Entry> = k.steps.into_iter().filter_map(|s| {
                Some(Entry { url: Url::parse(&s.url)?, title: s.title, scroll: s.scroll, who: Who::Person, trip: Trip::default(), posted: false, written: None })
            }).collect();
            self.shown = n.saturating_sub(1);
            let at = self.add(false);
            let tab = &mut self.tabs[at];
            tab.at = (k.at as usize).min(history.len().saturating_sub(1));
            tab.title = history.get(tab.at).map(|e| e.title.clone()).unwrap_or_default();
            tab.asleep = !history.is_empty();
            tab.history = history;
        }
        self.show((w.shown as usize).min(self.tabs.len().saturating_sub(1)));
        !self.tabs.is_empty()
    }
    /// Whether `keep_tabs` has something to write.
    pub fn is_moved(&self) -> bool {
        self.moved
    }
    /// Write down what is open, for the next start.
    pub fn keep_tabs(&mut self) {
        if std::mem::take(&mut self.moved) {
            // A disk that is full costs the tabs of the next start, and nothing now.
            let _ = self.write_tabs(false);
        }
    }
    fn write_tabs(&mut self, forget: bool) -> io::Result<()> {
        use breener_store::past::{Kept, Step};
        let whole = |e: &Entry| e.url.to_string().len() <= ADDRESS;
        let shown = self.tabs.iter().take(self.shown).filter(|t| !t.private).count();
        let tabs: Vec<Kept> = self.tabs.iter().filter(|t| !t.private && !t.history.is_empty()).map(|t| {
            // So much of the way is enough.
            let from = t.at.saturating_sub(20);
            let scroll = |n: usize, e: &Entry| if n == t.at && !t.asleep { t.scroll.1 } else { e.scroll };
            let steps = t.history.iter().enumerate().skip(from).take(40).filter(|(_, e)| whole(e)).map(|(n, e)| Step { url: if e.trip.secret { e.kept_url() } else { e.url.to_string() }, title: e.title.clone(), scroll: scroll(n, e) });
            Kept { at: (t.at - from) as u32, steps: steps.collect() }
        }).collect();
        self.own.keep_tabs(shown, tabs, forget)
    }
    /// Open a tab again that was closed, for whoever led there.
    pub fn reopen(&mut self, e: Entry) {
        let at = self.add(false);
        self.show(at);
        self.visit(at, e.url, e.who, Trip { post: None, form: false, acted: true, ..e.trip });
    }
    fn add(&mut self, private: bool) -> usize {
        self.last += 1;
        self.moved = true;
        let tab = Tab {
            number: self.last,
            private,
            jar: if private { self.jar } else { 0 },
            asleep: false,
            question: None,
            now: Load::empty(),
            next: None,
            history: Vec::new(),
            at: 0,
            title: String::new(),
            scene: self.blank(),
            _scene: None,
            loading: false,
            gone: false,
            notice: None,
            scroll: (0.0, 0.0),
            scrollers: HashMap::new(),
            brush: Brush::default(),
            zoom: self.tab().map_or(1.0, |t| t.zoom),
            times: Times::default(),
            told: 0.0,
            turn: 0,
        };
        let at = if self.tabs.is_empty() { 0 } else { self.shown + 1 };
        self.tabs.insert(at, tab);
        at
    }
    pub fn close(&mut self, at: usize) {
        if at >= self.tabs.len() {
            return;
        }
        self.leave(at);
        let tab = self.tabs.remove(at);
        self.moved = true;
        if !tab.private {
            self.closed.extend(tab.history.get(tab.at).cloned());
        } else if !self.tabs.iter().any(|t| t.private) {
            self.end_private();
        }
        if self.shown > at || self.shown == self.tabs.len() {
            self.shown = self.shown.saturating_sub(1);
        }
        if !self.tabs.is_empty() {
            self.show(self.shown);
        }
    }
    /// The last private tab is closed: nothing of any of them stays, here or in the network, but the files that somebody
    /// saved as a whole.
    fn end_private(&mut self) {
        let jar = self.jar;
        self.jar += 1;
        self.starting.retain(|_, d| d.jar != jar);
        self.drop_parts(jar);
        if let Some(net) = &self.net {
            net.say(ToNet::Forget { jar });
        }
    }
    fn drop_parts(&mut self, jar: u32) {
        let gone: Vec<Download> = self.own.downloads.extract_if(.., |d| d.jar == jar).collect();
        for d in gone.iter().filter(|d| d.state != own::State::Done) {
            self.drop_file(d.id, &d.part);
        }
    }
    /// Stop a file, and leave nothing of it.
    fn drop_file(&self, id: Option<u32>, part: &str) {
        if let (Some(id), Some(net)) = (id, &self.net) {
            net.say(ToNet::Drop { id });
        }
        if part.ends_with(breener_net::PART) {
            let _ = std::fs::remove_file(part);
        }
    }
    /// Nobody waits for these answers any more.
    fn forget(&mut self, asked: HashMap<u32, u32>) {
        for id in asked.into_keys() {
            self.asked.remove(&id);
            if let Some(net) = &self.net {
                net.say(ToNet::Stop { id });
            }
        }
    }
    /// Give up the page that is on its way in a tab. Where it would have stood.
    fn drop_next(&mut self, at: usize) -> Option<Step> {
        let next = self.tabs[at].next.take()?;
        self.tabs[at].question.take_if(|q| next.load.asked.contains_key(&q.0));
        self.forget(next.load.asked);
        self.tabs[at].loading = !self.tabs[at].scene.done;
        Some(next.step)
    }
    /// End what the page of a tab still waits for, and remember how far down it is.
    fn leave(&mut self, at: usize) {
        self.drop_next(at);
        let tab = &mut self.tabs[at];
        if let Some(e) = tab.history.get_mut(tab.at) {
            e.scroll = tab.scroll.1;
            e.written = tab.now.written.take();
        }
        // The oldest of it goes when there is too much.
        let mut room = WRITTEN;
        for e in tab.history.iter_mut().rev() {
            match e.written.as_ref().map(|w| w.1.0.len()) {
                Some(n) if n > room => e.written = None,
                n => room -= n.unwrap_or(0),
            }
        }
        let asked = std::mem::take(&mut tab.now.asked);
        tab.question = None;
        self.forget(asked);
    }

    /// Go to an address that somebody typed or chose outside of any page. The page before is covered at once.
    pub fn go(&mut self, at: usize, url: Url) {
        self.visit(at, url, Who::Person, Trip::default());
    }
    /// Go where the page that is seen leads, in a tab of its own if it is BEHIND. Why not, if it may not lead there.
    pub fn follow(&mut self, url: Url, behind: bool, quiet: bool, acted: bool) -> Result<(), &'static str> {
        let Some(tab) = self.tab() else { return Ok(()) };
        // An address has room for a password that Breener filled in.
        let trip = Trip { policy: tab.now.policy.clone(), secret: tab.now.filled, acted, ..Trip::default() };
        self.lead(url, if behind { Aside::Behind } else { Aside::Here }, quiet, trip)
    }
    /// Go where the page that is seen leads, with what it sends.
    fn lead(&mut self, url: Url, aside: Aside, quiet: bool, mut trip: Trip) -> Result<(), &'static str> {
        let Some(tab) = self.tab() else { return Ok(()) };
        let (who, private) = (tab.now.who(), tab.private);
        may(&who, &url.scheme, None)?;
        if !matches!(&*url.scheme, "http" | "https" | "file" | "data" | "about") {
            return Err("This leads to another program\nBreener does not start one for a page.");
        }
        trip.from = tab.now.from();
        if quiet {
            trip.policy = "no-referrer".into();
        }
        let at = if aside == Aside::Here { self.shown } else { self.add(private) };
        self.visit(at, url, who, trip);
        if aside == Aside::Before {
            self.show(at);
        }
        Ok(())
    }
    /// Go to an address, and forget what was ahead in the history.
    fn visit(&mut self, at: usize, url: Url, who: Who, mut trip: Trip) {
        let secret = |t: &Tab| t.now.trip.secret && url.query.is_some() && t.now.url.as_ref().is_some_and(|u| u.query == url.query);
        trip.secret |= [self.tabs.get(at), self.tab()].into_iter().flatten().any(secret);
        let Some(tab) = self.tabs.get_mut(at) else { return };
        // A place in the page that is there already.
        if let (Some(now), Some(name)) = (tab.url(), &url.fragment) {
            if now.bare() == url.bare() && !tab.gone && tab.now.page.is_some() && trip.post.is_none() {
                let name = name.clone();
                self.drop_next(at);
                let tab = &mut self.tabs[at];
                let title = tab.title.clone();
                if let Some(e) = tab.history.get_mut(tab.at) {
                    e.scroll = tab.scroll.1;
                }
                if tab.url() != Some(&url) {
                    let (who, trip, posted) = tab.history.get(tab.at).map_or((who, trip, false), |e| (e.who.clone(), e.trip.clone(), e.posted));
                    tab.history.truncate(tab.at + 1);
                    tab.history.push(Entry { url, title, scroll: 0.0, who, trip, posted, written: None });
                    tab.at += 1;
                }
                return tab.now.say(ToPage::Anchor { name });
            }
        }
        // What is empty has nothing to show meanwhile.
        let cover = who == Who::Person || tab.history.is_empty();
        self.load(at, url, who, trip, Step::New, Mode::Usual, None);
        if cover {
            self.arrive(at, None);
        }
    }
    /// Go this far in the history, from where the last such step leads. What would send a form again asks first, unless
    /// somebody is SURE.
    pub fn travel(&mut self, at: usize, by: isize, sure: bool) {
        let Some(tab) = self.tabs.get(at) else { return };
        let from = match tab.next.as_ref().map(|n| n.step) {
            Some(Step::To(n)) => n,
            _ => tab.at,
        };
        let Some(to) = from.checked_add_signed(by).filter(|t| *t < tab.history.len()) else { return };
        self.drop_next(at);
        let tab = &mut self.tabs[at];
        if to == tab.at && !tab.gone {
            return;
        }
        self.moved = true;
        let Entry { url, scroll, who, trip, posted, .. } = tab.history[to].clone();
        if tab.url().map(Url::bare) == Some(url.bare()) && tab.now.page.is_some() && !tab.gone {
            if let Some(e) = tab.history.get_mut(tab.at) {
                e.scroll = tab.scroll.1;
            }
            tab.at = to;
            self.scroll_to(at, scroll);
            return;
        }
        if posted && trip.post.is_some() && !sure {
            let by = to as isize - tab.at as isize;
            return self.wishes.push_back((tab.number, Wish::Again(Some(by))));
        }
        let trip = Trip { post: trip.post.filter(|_| posted), acted: true, ..trip };
        self.load(at, url, who, trip, Step::To(to), Mode::Back, Some(scroll));
    }
    pub fn reload(&mut self, at: usize, sure: bool) {
        let Some(tab) = self.tabs.get(at) else { return };
        if !sure && tab.history.get(tab.at).is_some_and(|e| e.posted && e.trip.post.is_some()) {
            return self.wishes.push_back((tab.number, Wish::Again(None)));
        }
        self.reload_as(at, Mode::Reload);
    }
    fn reload_as(&mut self, at: usize, mode: Mode) {
        let Some(tab) = self.tabs.get(at) else { return };
        let Some(Entry { url, who, trip, posted, scroll, .. }) = tab.history.get(tab.at).cloned() else { return };
        let (step, scroll) = (Step::To(tab.at), if mode == Mode::Reload { tab.scroll.1 } else { scroll });
        let trip = Trip { post: trip.post.filter(|_| posted), acted: true, ..trip };
        self.load(at, url, who, trip, step, mode, Some(scroll));
    }
    pub fn stop(&mut self, at: usize) {
        if at >= self.tabs.len() || self.drop_next(at).is_some() {
            return;
        }
        let tab = &mut self.tabs[at];
        (tab.loading, tab.question) = (false, None);
        let asked = std::mem::take(&mut tab.now.asked);
        for id in asked.values() {
            tab.now.say(ToPage::End { id: *id, error: Some("You stopped this page\nIt was still on its way.".into()) });
        }
        self.forget(asked);
    }

    fn view(&self, zoom: f32) -> View {
        View { w: self.size.0 / zoom, h: self.size.1 / zoom, scale: self.scale * zoom, dark: self.dark }
    }
    /// Start a page beside the one that is seen.
    #[allow(clippy::too_many_arguments)]
    fn load(&mut self, at: usize, url: Url, who: Who, trip: Trip, step: Step, mode: Mode, scroll: Option<f32>) {
        self.drop_next(at);
        self.prepare();
        let started = self.spare.take();
        let view = self.view(self.tabs[at].zoom);
        // Somebody who comes back, or whose page ended, finds what they wrote.
        let tab = &mut self.tabs[at];
        let written = match step {
            Step::To(n) if mode == Mode::Back && n != tab.at => tab.history.get(n).and_then(|e| e.written.clone()),
            Step::To(_) if mode == Mode::Back || tab.gone => tab.now.written.clone(),
            _ => None,
        };
        // What came without a person has no more than what led there.
        let spent = tab.now.spent && !(trip.acted || who == Who::Person);
        let mut load = Load { mode, wanted: scroll.filter(|s| *s > 0.0), who, trip, written, spent, ..Load::empty() };
        let mut brush = Brush::default();
        let failed = started.is_none();
        if let Some((number, page)) = started {
            page.say(ToPage::Open { url: url.to_string(), view });
            let inbox = self.inbox.clone();
            brush = Brush::of(page.account().clone(), Arc::new(move || inbox.put(News::Ready(number))));
            (load.number, load.page) = (number, Some(page));
        }
        load.url = Some(url);
        let times = Times { began: Some(Instant::now()), ..Times::default() };
        let tab = &mut self.tabs[at];
        tab.next = Some(Coming { load, step, title: String::new(), brush, times });
        tab.loading = true;
        if failed {
            self.fail(at, true, Some("No process could be started for it."));
        }
        self.prepare();
    }
    /// The page that was on its way is the one that is seen from now on, with its address and its title. It has a
    /// SCENE, or shows nothing yet.
    fn arrive(&mut self, at: usize, scene: Option<(Scene, Hold)>) {
        let Some(Coming { load, step, title, brush, times }) = self.tabs[at].next.take() else { return };
        let question = self.tabs[at].question.take_if(|q| load.asked.contains_key(&q.0));
        self.leave(at);
        self.moved = true;
        let blank = self.blank();
        let tab = &mut self.tabs[at];
        let Some(url) = load.url.clone() else { return };
        match step {
            Step::New => {
                if !tab.history.is_empty() {
                    tab.history.truncate(tab.at + 1);
                    tab.at += 1;
                }
                let mut trip = load.trip.clone();
                // What is too large to keep cannot be sent again.
                trip.post.take_if(|p| p.size() > KEPT);
                tab.history.push(Entry { url, title: title.clone(), scroll: 0.0, who: load.who.clone(), trip, posted: load.posted, written: None });
            }
            Step::To(n) => {
                tab.at = n.min(tab.history.len().saturating_sub(1));
                if let Some(e) = tab.history.get_mut(tab.at) {
                    (e.url, e.title, e.posted) = (url, title.clone(), load.posted);
                }
            }
        }
        (tab.now, tab.title, tab.brush, tab.times, tab.question) = (load, title, brush, times, question);
        (tab.gone, tab.notice, tab.loading, tab.told, tab.scroll) = (false, None, true, 0.0, (0.0, 0.0));
        tab.scrollers.clear();
        (tab.scene, tab._scene) = match scene {
            Some((s, h)) => (Rc::new(s), Some(h)),
            None => (blank, None),
        };
        tab.turn += 1;
    }
    /// A page's process ended, or never began: its tab says so, and names what is not there.
    fn fail(&mut self, at: usize, next: bool, why: Option<&'static str>) {
        if next {
            self.arrive(at, None);
        } else if self.tabs[at].now.page.is_none() {
            return;
        }
        let asked = std::mem::take(&mut self.tabs[at].now.asked);
        self.forget(asked);
        let tab = &mut self.tabs[at];
        tab.now.page = None;
        (tab.gone, tab.notice) = (true, why);
        tab.loading = tab.next.is_some();
    }

    pub fn resize(&mut self, size: (f32, f32), scale: f32, dark: bool) {
        if (self.size, self.scale, self.dark) == (size, scale, dark) {
            return;
        }
        (self.size, self.scale, self.dark) = (size, scale, dark);
        for n in 0..self.tabs.len() {
            self.tell_view(n);
        }
    }
    /// Only the page that is shown has anything on the graphics device.
    pub fn rest_others(&mut self) {
        let shown = self.shown;
        self.tabs.iter_mut().enumerate().filter(|t| t.0 != shown).for_each(|t| t.1.brush.rest());
    }
    /// The graphics device was lost, and every picture that it had.
    pub fn again(&mut self) {
        self.tabs.iter_mut().for_each(|t| t.brush.rest());
    }
    fn tell_view(&self, at: usize) {
        let tab = &self.tabs[at];
        for load in [Some(&tab.now), tab.next.as_ref().map(|n| &n.load)].into_iter().flatten() {
            load.say(ToPage::View { view: self.view(tab.zoom) });
        }
    }
    pub fn zoom(&mut self, at: usize, zoom: f32) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        let zoom = zoom.clamp(0.3, 5.0);
        // What is at the top stays there as well as one can say.
        let part = tab.scroll.1 / tab.scene.h.max(1.0);
        tab.now.wanted = None;
        tab.zoom = zoom;
        tab.scroll.1 = part * tab.scene.h;
        self.tell_view(at);
    }
    /// The size of the part of a page that is seen, in its own pixels.
    pub fn room(&self, at: usize) -> (f32, f32) {
        let zoom = self.tabs.get(at).map_or(1.0, |t| t.zoom);
        (self.size.0 / zoom, self.size.1 / zoom)
    }
    /// Say something to the page that is seen which a person did.
    pub fn touch(&mut self, m: ToPage) {
        let Some(t) = self.tab_mut() else { return };
        if matches!(m, ToPage::Touch { .. }) {
            // Places are counted from what is seen.
            if t.scroll.1 != t.told {
                t.told = t.scroll.1;
                t.now.say(ToPage::Scroll { x: t.scroll.0, y: t.scroll.1 });
            }
        }
        if !matches!(&m, ToPage::Touch { on: breener_page::scene::Move::Move | breener_page::scene::Move::Leave, .. }) {
            t.now.touched = Some(Instant::now());
        }
        if matches!(&m, ToPage::Touch { on: breener_page::scene::Move::Down, .. }) {
            t.now.act = Some(Instant::now());
        }
        // The next key is for whatever has the keyboard then, which the page says a moment later.
        if matches!(&m, ToPage::Touch { on: breener_page::scene::Move::Down, what, .. } if *what != 0) || matches!(m, ToPage::Enter { .. }) {
            t.now.hears.field = true;
        }
        if let ToPage::Do { what: Edit::Copy | Edit::Cut } = m {
            t.now.copies += 1;
        }
        t.now.say(m);
    }
    /// A key for the page that is seen. It comes back as a wish if the page does nothing with it.
    pub fn press(&mut self, k: Pressed, key: String) {
        let Some(t) = self.tab_mut() else { return };
        (t.now.touched, t.now.act) = (Some(Instant::now()), Some(Instant::now()));
        // One that does not answer gets no more, and none of them is done twice.
        if t.now.keys.len() < 1000 {
            t.now.say(ToPage::Key { down: true, key, code: String::new(), held: k.held.clone(), again: false });
            t.now.keys.push_back(k);
        }
    }
    /// A part of the page that is seen was scrolled.
    pub fn scrolled(&mut self, id: u32, to: (f32, f32)) {
        if let Some(t) = self.tab_mut() {
            t.scrollers.insert(id, to);
            t.now.say(ToPage::Part { id, to });
        }
    }
    /// Give the page of this LOAD these files of this computer for its field WHAT. It learns their names, and no more of
    /// their paths.
    pub fn give(&mut self, load: u64, what: u32, paths: Vec<(PathBuf, String)>) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.now.number == load) else { return };
        let mut files = Vec::new();
        for (path, kind) in paths {
            let Some(size) = std::fs::metadata(&path).ok().filter(std::fs::Metadata::is_file).map(|m| m.len()) else { continue };
            self.last_file += 1;
            let id = self.last_file;
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            t.now.files.insert(id, (path.to_string_lossy().into_owned(), size));
            files.push(breener_page::scene::File { id, name, kind, size });
        }
        t.now.say(ToPage::Files { what, files });
    }
    /// Answer what the network asked for a tab.
    pub fn answer(&mut self, tab: u64, id: u32, yes: Option<(String, String)>) {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.number == tab) {
            t.question.take_if(|q| q.0 == id);
        }
        if let Some(net) = &self.net {
            let is = yes.is_some();
            let (name, password) = yes.unwrap_or_default();
            net.say(ToNet::Answer { id, yes: is, name, password });
        }
    }
    /// Give the page a password of its origin for its form. From then on the page sends nothing to other sites by itself.
    pub fn fill(&mut self, what: u32, to: &str, name: &str, password: String) {
        let Some(t) = self.tab_mut() else { return };
        // It was no click on the page.
        (t.now.filled, t.now.touched, t.now.act) = (true, None, None);
        t.now.say(ToPage::Fill { what, to: to.to_owned(), name: name.to_owned(), password });
    }
    /// A form of the page that is seen goes out. It can go nowhere that a link could not.
    fn submit(&mut self, url: &str, post: Option<(String, Vec<Piece>)>, target: &str, quiet: bool, secret: bool) -> Result<(), &'static str> {
        let Some(tab) = self.tab_mut() else { return Ok(()) };
        let Some(url) = Url::parse(url) else { return Err("This form leads nowhere\nIts address makes no sense.") };
        if tab.now.filled && tab.now.url.as_ref().map(origin) != Some(origin(&url)) {
            return Err("Nothing was sent\nBreener filled in a password on this page, and the form goes to another site.");
        }
        let acted = tab.now.take_act();
        let target = target.trim().to_ascii_lowercase();
        let here = matches!(&*target, "" | "_self" | "_top" | "_parent");
        if !here && !tab.now.is_touched() {
            return Err("This page wanted to open a tab\nIt may do that only when you click on something.");
        }
        let post = match post {
            Some((kind, pieces)) => {
                let file = |id: u32| tab.now.files.get(&id).map(|(path, size)| Part::File { path: path.clone(), size: *size });
                let parts: Option<Vec<Part>> = pieces.into_iter().map(|p| match p {
                    Piece::Bytes { bytes } => Some(Part::Here { own: bytes }),
                    Piece::File { id } => file(id),
                }).collect();
                let Some(parts) = parts else { return Err("This page wanted to send a file\nNobody chose that one.") };
                Some(Rc::new(Post { kind, parts }))
            }
            None => None,
        };
        let trip = Trip { policy: tab.now.policy.clone(), post, form: true, secret: secret || tab.now.filled, bound: tab.now.filled, acted, ..Trip::default() };
        self.lead(url, if here { Aside::Here } else { Aside::Before }, quiet, trip)
    }

    // ---- Files that are saved ----

    fn ask(&mut self) -> u32 {
        self.last_ask = self.last_ask.wrapping_add(1);
        self.last_ask
    }
    /// Save what is at an address, whatever it is, as the page that is seen leads there.
    pub fn save(&mut self, url: &Url) -> Result<(), &'static str> {
        let Some(t) = self.tab() else { return Ok(()) };
        let who = t.now.who();
        may(&who, &url.scheme, None)?;
        if !matches!(&*url.scheme, "http" | "https") {
            return Err("This cannot be saved\nBreener saves what comes from a server.");
        }
        let way = Way { save: true, from: t.now.from(), policy: t.now.policy.clone(), jar: t.jar(), ..Way::person() };
        let d = Download { id: None, url: url.bare().to_string(), who, jar: way.jar, path: String::new(), part: String::new(), size: 0, bytes: 0, mark: String::new(), state: own::State::Going, at: breener_store::now(), lacks: None };
        self.start(d, way);
        Ok(())
    }
    /// Go on with a download that stopped, from where it is, or anew if the server does not know it again.
    pub fn go_on(&mut self, n: usize) {
        let Some(d) = self.own.downloads.get(n).filter(|d| d.state != own::State::Going).cloned() else { return };
        let way = own::again(&d);
        if way.resume.is_some() {
            self.own.downloads.remove(n);
        }
        self.start(Download { state: own::State::Going, ..d }, way);
    }
    fn start(&mut self, mut d: Download, way: Way) {
        let id = self.ask();
        d.id = Some(id);
        let (url, who) = (d.url.clone(), d.who.clone());
        if let Some(net) = self.net() {
            // The downloads of all tabs share the workers of a tab that is none, and private ones have another.
            net.say(ToNet::Get { id, site: url.clone(), url, rank: 4, mode: Mode::Reload, tab: u32::MAX - way.jar, who, way });
            self.starting.insert(id, d);
        }
    }
    pub fn stop_download(&mut self, n: usize) {
        let Some(d) = self.own.downloads.get_mut(n) else { return };
        // It keeps its number: when the last of it came just now, the network says so after this, and then it is whole.
        if let (Some(id), own::State::Going) = (d.id, &d.state) {
            d.state = own::State::Stopped;
            if let Some(net) = &self.net {
                net.say(ToNet::Stop { id });
            }
        }
    }
    /// Forget one, with what is there of it if it is not whole.
    pub fn drop_download(&mut self, n: usize) {
        self.stop_download(n);
        if n < self.own.downloads.len() {
            let d = self.own.downloads.remove(n);
            if d.state != own::State::Done {
                self.drop_file(d.id, &d.part);
            }
        }
    }
    /// What the network says of a file that it writes. None if it is about none.
    fn hear_save(&mut self, m: &FromNet) -> Option<bool> {
        match m {
            FromNet::Save { id, url, path, part, size, mark } => {
                let (path, part, size, mark) = (path.clone(), part.clone(), *size, mark.clone());
                if let Some(d) = self.starting.remove(id) {
                    self.own.download(Download { path, part, size, mark, url: url.clone(), ..d });
                    return Some(true);
                }
                let Some((at, next)) = self.asked.remove(id).and_then(|l| self.of_load(l)) else {
                    // Its tab was closed while this was on its way.
                    self.drop_file(Some(*id), &part);
                    return Some(false);
                };
                let load = self.tabs[at].load(next)?;
                load.asked.remove(id);
                let who = load.who.clone();
                if !(load.trip.acted || who == Who::Person) {
                    let spent = std::mem::replace(&mut load.spent, true);
                    self.tabs[at].now.spent = true;
                    if spent {
                        self.drop_file(Some(*id), &part);
                        self.turn_back(at, next);
                        self.say("This page wanted to save one more file. It may do that only when you click on something".into());
                        return Some(true);
                    }
                }
                let jar = self.tabs[at].jar();
                self.own.download(Download { id: Some(*id), url: url.clone(), who, jar, path, part, size, mark, bytes: 0, state: own::State::Going, at: breener_store::now(), lacks: None });
                self.turn_back(at, next);
                Some(true)
            }
            FromNet::Saved { id, bytes, path, lacks } => {
                let Some(d) = self.own.of(*id) else {
                    // It was whole just before nobody wanted it any more.
                    if let Some(p) = path {
                        let _ = std::fs::remove_file(p);
                    }
                    return Some(false);
                };
                d.bytes = *bytes;
                if let Some(p) = path {
                    (d.path, d.state) = (p.clone(), own::State::Done);
                    d.lacks.clone_from(lacks);
                    let text = match lacks {
                        Some(why) => format!("Saved {}, but be careful. {why}", d.name()),
                        None => format!("Saved {}", d.name()),
                    };
                    self.say(text);
                }
                Some(true)
            }
            // It is shown after all, which is an error.
            FromNet::Head { id, status, .. } => {
                let d = self.starting.remove(id)?;
                if let Some(net) = &self.net {
                    net.say(ToNet::Stop { id: *id });
                }
                self.failed(d, format!("The server answered with the error {status}"));
                Some(true)
            }
            FromNet::End { id, error } => {
                let why = error.clone().unwrap_or_else(|| "The server sent nothing".into());
                if let Some(d) = self.starting.remove(id) {
                    self.failed(d, why);
                    return Some(true);
                }
                let d = self.own.of(*id)?;
                d.id = None;
                if d.state == own::State::Going {
                    d.state = own::State::Failed(why.clone());
                    let text = format!("{} was not saved as a whole. {}", d.name(), why.replace('\n', ". "));
                    self.say(text);
                }
                Some(true)
            }
            FromNet::Nothing { id } => {
                if let Some(d) = self.starting.remove(id) {
                    self.failed(d, "The server sent nothing".into());
                    return Some(true);
                }
                let (at, next) = self.asked.remove(id).and_then(|l| self.of_load(l))?;
                self.tabs[at].load(next)?.asked.remove(id);
                self.turn_back(at, next);
                Some(true)
            }
            FromNet::Cleared { failed } => {
                self.hear_cleared(failed.clone());
                Some(true)
            }
            FromNet::Ask { .. } | FromNet::Body { .. } => None,
        }
    }
    fn failed(&mut self, d: Download, why: String) {
        let text = format!("This was not saved. {}", why.replace('\n', ". "));
        if !d.path.is_empty() {
            self.own.download(Download { id: None, state: own::State::Failed(why), ..d });
        }
        self.say(text);
    }
    fn say(&mut self, text: String) {
        let Some(t) = self.tab() else { return };
        self.wishes.push_back((t.number, Wish::Say(text)));
    }
    /// A page that was on its way is none: what was seen before it stays, or comes back.
    fn turn_back(&mut self, at: usize, next: bool) {
        if next {
            self.drop_next(at);
            return;
        }
        let asked = std::mem::take(&mut self.tabs[at].now.asked);
        self.forget(asked);
        self.last += 1;
        let blank = self.blank();
        let tab = &mut self.tabs[at];
        // Nothing that its process draws or says stands below the address of another page.
        (tab.loading, tab.scene, tab._scene, tab.brush) = (false, blank, None, Brush::default());
        tab.scrollers.clear();
        tab.turn += 1;
        tab.now = Load { number: self.last, ..Load::empty() };
        tab.title.clear();
        if tab.at > 0 {
            tab.history.truncate(tab.at);
            tab.at -= 1;
            // It is not there any more, so this is no way in the history. What would send a form again asks first.
            match tab.history.get(tab.at) {
                Some(e) if e.posted && e.trip.post.is_some() => self.wishes.push_back((tab.number, Wish::Again(None))),
                _ => self.reload_as(at, Mode::Back),
            }
        } else {
            tab.history.clear();
        }
        self.moved = true;
    }

    /// Clear what was kept since then: the sum of COOKIES, FILES, and SERVERS for the network, and where somebody was. What
    /// came of it is in `cleared` when it is done everywhere.
    pub fn clear(&mut self, kinds: u8, history: bool, since: i64) {
        let mut failed = Vec::new();
        if history {
            failed.extend(self.clear_history(since));
        }
        let (mut waits, before) = self.clearing.take().unwrap_or_default();
        failed.extend(before);
        if kinds != 0 {
            match self.net() {
                Some(net) => {
                    net.say(ToNet::Clear { kinds, since });
                    waits += 1;
                }
                None => failed.push(NO_NET.into()),
            }
        }
        if waits > 0 { self.clearing = Some((waits, failed)) } else { self.cleared = Some(failed) }
    }
    fn clear_history(&mut self, since: i64) -> Vec<String> {
        self.own.downloads.retain(|d| d.at < since || d.state == own::State::Going);
        self.closed.clear();
        let history = self.own.history.clear(since).err().map(|e| format!("The history: {e}"));
        for at in 0..self.tabs.len() {
            if self.tabs[at].next.as_ref().is_some_and(|n| matches!(n.step, Step::To(_))) {
                self.drop_next(at);
            }
            // The way back and forward is a history too. The page that is open stays.
            let Tab { history, at, private, .. } = &mut self.tabs[at];
            let mut n = 0;
            let (mut now, mut kept) = (0, 0);
            history.retain(|e| {
                let stays = n == *at || *private || since > 0 && self.own.history.has(&e.kept_url());
                if n == *at {
                    now = kept;
                }
                (n, kept) = (n + 1, kept + usize::from(stays));
                stays
            });
            *at = now;
        }
        self.moved = false;
        let tabs = self.write_tabs(true).err().map(|e| format!("The list of tabs: {e}"));
        history.into_iter().chain(tabs).collect()
    }
    fn hear_cleared(&mut self, more: Vec<String>) {
        let Some((waits, mut failed)) = self.clearing.take() else { return };
        failed.extend(more);
        if waits > 1 { self.clearing = Some((waits - 1, failed)) } else { self.cleared = Some(failed) }
    }
    /// Scroll a page to a place, as far as it goes. Whether that is another one than before.
    pub fn scroll_to(&mut self, at: usize, y: f32) -> bool {
        let room = self.room(at);
        let Some(tab) = self.tabs.get_mut(at) else { return false };
        let y = y.clamp(0.0, (tab.scene.h - room.1).max(0.0));
        let moved = y != tab.scroll.1;
        tab.scroll.1 = y;
        if (y - tab.told).abs() > room.1 / 4.0 {
            tab.told = y;
            tab.now.say(ToPage::Scroll { x: tab.scroll.0, y });
        }
        moved
    }
    pub fn scroll_across(&mut self, at: usize, x: f32) -> bool {
        let room = self.room(at);
        let Some(tab) = self.tabs.get_mut(at) else { return false };
        let x = x.clamp(0.0, (tab.scene.w - room.0).max(0.0));
        std::mem::replace(&mut tab.scroll.0, x) != x
    }

    /// Take the news, and say whether the tab that is seen looks different, or the row of tabs does. If there is much,
    /// the rest of it is heard after whatever else the window has to do.
    pub fn listen(&mut self) -> bool {
        self.later.extend(self.inbox.take(&mut self.hear));
        let (mut changed, start) = (false, Instant::now());
        while let Some(news) = self.later.pop_front() {
            changed |= self.hear(news);
            if start.elapsed() > LISTENS && !self.later.is_empty() {
                self.inbox.ring();
                break;
            }
        }
        changed
    }
    /// The tab of a load, and whether it is the one that is on its way there.
    fn of_load(&self, load: u64) -> Option<(usize, bool)> {
        self.tabs.iter().enumerate().find_map(|(n, t)| {
            if t.now.number == load { Some((n, false)) } else { t.next.as_ref().filter(|c| c.load.number == load).map(|_| (n, true)) }
        })
    }
    fn hear(&mut self, news: News) -> bool {
        match news {
            News::Net(m) => self.hear_net(m),
            News::NetGone => {
                self.net = None;
                for d in self.own.downloads.iter_mut().filter(|d| d.state == own::State::Going) {
                    (d.id, d.state) = (None, own::State::Stopped);
                }
                self.starting.clear();
                if let Some((_, mut failed)) = self.clearing.take() {
                    failed.push(NO_NET.into());
                    self.cleared = Some(failed);
                }
                self.tabs.iter_mut().for_each(|t| t.question = None);
                let all: Vec<(u32, u64)> = self.asked.drain().collect();
                for (id, load) in all {
                    let Some((at, next)) = self.of_load(load) else { continue };
                    let Some(load) = self.tabs[at].load(next) else { continue };
                    if let Some(own) = load.asked.remove(&id) {
                        load.say(ToPage::End { id: own, error: Some("The network stopped\nThe part of Breener that talks to the network ended. Load the page again to start it anew.".into()) });
                    }
                }
                false
            }
            News::File(load, id, file) => {
                let Some((at, next)) = self.of_load(load) else { return false };
                let Some(load) = self.tabs[at].load(next) else { return false };
                let (Some(p), Some(url)) = (&load.page, &load.url) else { return false };
                match file {
                    File::Begin => {
                        let (url, kind) = if id == 0 { (url.to_string(), kind_of(&url.path).to_owned()) } else { Default::default() };
                        p.say(ToPage::Head { id, url, status: 200, kind });
                    }
                    File::Part(part, ticket) => p.hand(ToPage::Body { id, part: Bytes(part) }, Some(Box::new(ticket))),
                    File::End(error) => p.say(ToPage::End { id, error }),
                }
                false
            }
            News::PageGone(load, why) => {
                if self.spare.as_ref().is_some_and(|s| s.0 == load) {
                    self.spare = None;
                }
                let Some((at, next)) = self.of_load(load) else { return false };
                self.fail(at, next, why);
                true
            }
            News::Ready(load) => self.tab().is_some_and(|t| t.now.number == load),
            News::Page(load, m, _door) => {
                // The one that waits asks for fonts before it has a page.
                let Some((at, next)) = self.of_load(load) else { return false };
                // One that the window ended has said this before, and nobody hears it any more.
                if self.tabs[at].load(next).is_none_or(|l| l.page.is_none()) {
                    return false;
                }
                self.hear_page(at, next, m)
            }
        }
    }
    fn hear_net(&mut self, m: FromNet) -> bool {
        if let Some(changed) = self.hear_save(&m) {
            return changed;
        }
        let id = match &m {
            FromNet::Head { id, .. } | FromNet::Body { id, .. } | FromNet::End { id, .. } | FromNet::Ask { id, .. } | FromNet::Save { id, .. } | FromNet::Saved { id, .. } | FromNet::Nothing { id } => *id,
            FromNet::Cleared { .. } => return false,
        };
        let Some((at, next)) = self.asked.get(&id).and_then(|l| self.of_load(*l)) else { return false };
        let Self { tabs, net, asked, .. } = self;
        let tab = &mut tabs[at];
        let (now, history) = (tab.at, &mut tab.history);
        let load = match &mut tab.next {
            Some(n) if next => &mut n.load,
            _ => &mut tab.now,
        };
        let Some(own) = load.asked.get(&id).copied() else { return false };
        match m {
            FromNet::Head { url, status, kind, space, policy, posted, .. } => {
                if own == 0 {
                    load.space = space;
                    (load.good, load.posted) = (status < 400, posted);
                    load.policy = breener_net::policy(&policy).unwrap_or_default();
                    if let Some(e) = history.get_mut(now).filter(|_| !next) {
                        e.posted = posted;
                    }
                    // The address line says where the page is from in the end.
                    if let Some(u) = Url::parse(&url) {
                        let fragment = u.fragment.clone().or(load.url.take().and_then(|u| u.fragment));
                        let to = Url { fragment, ..u };
                        if let Some(e) = history.get_mut(now).filter(|_| !next) {
                            e.url = to.clone();
                        }
                        load.url = Some(to);
                    }
                }
                if let (0, Some((_, w))) = (own, load.written.take_if(|w| load.url.as_ref().map(origin) == Some(w.0.clone()))) {
                    load.say(ToPage::Back { fields: (*w).clone() });
                }
                load.say(ToPage::Head { id: own, url, status, kind });
                own == 0
            }
            FromNet::Body { part, .. } => {
                let bytes = part.0.len();
                load.came = load.came.saturating_add(bytes);
                if load.came > FOR_ONE {
                    load.asked.remove(&id);
                    asked.remove(&id);
                    load.say(ToPage::End { id: own, error: Some(format!("This page is too large\nIt brings more than {} MB with it.", FOR_ONE >> 20)) });
                    if let Some(net) = net {
                        net.say(ToNet::Stop { id });
                    }
                } else if let Some(p) = &load.page {
                    // The network goes on when the page has read this.
                    p.hand(ToPage::Body { id: own, part }, net.as_ref().map(|n| n.receipt(id, bytes)));
                }
                false
            }
            FromNet::End { error, .. } => {
                load.asked.remove(&id);
                asked.remove(&id);
                load.good &= own != 0 || error.is_none();
                // Why a part of a page did not come can tell of other sites, and of this computer.
                let error = error.map(|e| if own == 0 { e } else { "This part of the page did not come\nThe page does not learn why.".into() });
                load.say(ToPage::End { id: own, error });
                tab.question.take_if(|q| q.0 == id).is_some()
            }
            FromNet::Ask { question, .. } => {
                tab.question = Some((id, question));
                true
            }
            FromNet::Save { .. } | FromNet::Saved { .. } | FromNet::Nothing { .. } | FromNet::Cleared { .. } => false,
        }
    }
    fn hear_page(&mut self, at: usize, next: bool, m: Heard) -> bool {
        let shown = at == self.shown && !next;
        let tab = &mut self.tabs[at];
        let (brush, title) = match &mut tab.next {
            Some(n) if next => (&mut n.brush, &mut n.title),
            _ => (&mut tab.brush, &mut tab.title),
        };
        let m = match m {
            Heard::Say(m) => m,
            Heard::Picture(id, image, hold) => {
                match image {
                    Some(i) => brush.put_picture(id, i, Some(hold), shown),
                    None => brush.forget(id),
                }
                return shown;
            }
            Heard::Font(number, font, hold) => {
                if let Some(f) = font {
                    brush.put_font(number, f, Some(hold));
                }
                return shown;
            }
            Heard::Scene(scene, hold) => return self.hear_scene(at, next, *scene, hold),
        };
        match m {
            FromPage::Fetch { id, url, what } => {
                self.fetch(at, next, id, &url, &what);
                false
            }
            FromPage::Font { number, part: Some((from, len)) } => {
                let bytes = paths(usize::from(number)).iter().find_map(|p| part(p, from, len));
                if let Some(load) = self.tabs[at].load(next) {
                    load.say(ToPage::Font { number, bytes: bytes.map(Bytes) });
                }
                false
            }
            FromPage::Font { number, part: None } => {
                let there = self.fonts.get(&number).cloned();
                let bytes = there.unwrap_or_else(|| {
                    let usual = |p: &&String| std::fs::metadata(p).is_ok_and(|m| m.len() <= FONT as u64);
                    let new = paths(usize::from(number)).iter().filter(usual).find_map(|p| std::fs::read(p).ok()).map(Rc::new);
                    let size = |f: &Option<Rc<Vec<u8>>>| f.as_ref().map_or(0, |b| b.len());
                    if self.fonts.values().map(size).sum::<usize>() + size(&new) > FONTS {
                        self.fonts.clear();
                    }
                    self.fonts.insert(number, new.clone());
                    new
                });
                if let Some(load) = self.tabs[at].load(next) {
                    load.say(ToPage::Font { number, bytes: bytes.map(|b| Bytes(b.to_vec())) });
                }
                false
            }
            FromPage::Title { text } => {
                title.clone_from(&text);
                if !next {
                    if let Some(e) = tab.history.get_mut(tab.at) {
                        e.title.clone_from(&text);
                    }
                    self.moved = true;
                    if let Some(u) = tab.now.kept_url().filter(|_| tab.now.noted) {
                        let _ = self.own.history.title(&u, &text);
                    }
                }
                !next
            }
            FromPage::Forget { id } => {
                brush.forget(id);
                false
            }
            FromPage::ScrollTo { y } => {
                if tab.load(next).is_some_and(|l| l.wanted.is_none()) && !next {
                    self.scroll_to(at, y);
                }
                shown
            }
            FromPage::Times { parts } => {
                if !next {
                    tab.times.parts = parts;
                }
                false
            }
            FromPage::Hears { pointer, field, writes, what } => {
                if let Some(l) = tab.load(next) {
                    l.hears = Hears { pointer, field, writes, what };
                }
                shown
            }
            FromPage::Secret {} => {
                if let Some(l) = tab.load(next) {
                    l.secret = true;
                }
                false
            }
            FromPage::Kept { fields } => {
                if let Some(l) = tab.load(next).filter(|_| fields.0.len() <= breener_page::WRITTEN) {
                    let origin = l.url.as_ref().map(origin);
                    l.written = origin.filter(|_| !fields.0.is_empty()).map(|o| (o, Rc::new(fields)));
                }
                false
            }
            FromPage::Policy { text } => {
                if let (Some(l), Some(p)) = (tab.load(next), breener_net::policy(&text)) {
                    l.policy = p;
                }
                false
            }
            FromPage::PartTo { id, to } => {
                let fits = |v: f32| v.is_finite() && v >= 0.0;
                if !next && fits(to.0) && fits(to.1) && (tab.scrollers.len() < 10_000 || tab.scrollers.contains_key(&id)) {
                    tab.scrollers.insert(id, to);
                }
                shown
            }
            FromPage::Taken { taken } => {
                let key = if next { None } else { tab.now.keys.pop_front() };
                if let Some(k) = key.filter(|_| !taken && shown) {
                    self.wishes.push_back((tab.number, Wish::Key(k)));
                }
                shown
            }
            // From here on only the page that is seen may say something.
            _ if !shown => false,
            FromPage::Go { url, aside, quiet } => {
                let Some(url) = Url::parse(&url).filter(|_| tab.now.is_touched()) else { return true };
                // An address has room for a password.
                if tab.now.filled && tab.now.url.as_ref().map(origin) != Some(origin(&url)) {
                    self.say("This leads to another site, and Breener filled in a password on this page. Click on the link if you want to go there".into());
                    return true;
                }
                let acted = tab.now.take_act();
                // At once: a moment later another page can be there, in whose name this would go out.
                if let Err(why) = self.follow(url, aside, quiet, acted) {
                    self.say(why.replace('\n', ". "));
                }
                true
            }
            FromPage::Copy { text } => {
                if tab.now.copies > 0 {
                    tab.now.copies -= 1;
                    self.wishes.push_back((tab.number, Wish::Copy(text)));
                }
                true
            }
            FromPage::Leave { back } => {
                self.wishes.push_back((tab.number, Wish::Leave(back)));
                true
            }
            FromPage::Pick { what, many, accept } => {
                if tab.now.is_touched() {
                    self.wishes.push_back((tab.number, Wish::Pick { load: tab.now.number, what, many, accept }));
                }
                true
            }
            FromPage::Asks { at, what, to, seen } => {
                if to.len() > ADDRESS {
                    return true;
                }
                tab.now.asks = Some(Asks { at, what, to, seen });
                if at == what && tab.now.is_touched() && !std::mem::replace(&mut tab.now.offered, true) {
                    self.wishes.push_back((tab.number, Wish::Asks));
                }
                true
            }
            FromPage::Submit { url, post, target, quiet, keep, secret } => {
                let (number, origin) = (tab.number, tab.origin().filter(|_| !tab.private));
                match self.submit(&url, post, &target, quiet, secret || keep.is_some()) {
                    Ok(()) => {
                        if let (Some(origin), Some((name, password))) = (origin, keep) {
                            self.wishes.push_back((number, Wish::Keep { origin, name, password }));
                        }
                    }
                    Err(why) => self.say(why.replace('\n', ". ")),
                }
                true
            }
            // They came as something else.
            FromPage::Scene { .. } | FromPage::Picture { .. } | FromPage::OwnFont { .. } => false,
        }
    }
    fn hear_scene(&mut self, at: usize, next: bool, scene: Scene, hold: Hold) -> bool {
        if next {
            self.arrive(at, Some((scene, hold)));
        } else {
            let tab = &mut self.tabs[at];
            (tab.scene, tab._scene) = (Rc::new(scene), Some(hold));
            tab.turn += 1;
        }
        let tab = &mut self.tabs[at];
        let since = tab.times.began.map(|b| b.elapsed());
        if tab.times.first.is_none() && tab.scene.items.iter().any(|i| matches!(i, Item::Text { .. })) {
            tab.times.first = since;
        }
        if tab.scene.done && tab.times.whole.is_none() {
            tab.times.whole = since;
        }
        // A page is somewhere a person has been as soon as they see something of it.
        if tab.times.first.is_some() && !tab.now.noted && tab.now.good && !tab.private {
            tab.now.noted = true;
            if let (Some(u), Mode::Usual) = (&tab.now.url, &tab.now.mode) {
                let _ = self.own.history.visit(&bare(u, tab.now.trip.secret), &tab.title, breener_store::now(), tab.now.who == Who::Person);
            }
        }
        tab.loading = !tab.scene.done || tab.next.is_some();
        if let Some(y) = tab.now.wanted {
            let fits = tab.scene.h >= y + self.size.1 / tab.zoom;
            if fits || tab.scene.done {
                tab.now.wanted = None;
            }
            self.scroll_to(at, y);
        } else {
            let y = tab.scroll.1;
            self.scroll_to(at, y);
        }
        // The address of a tab that is not seen stands in the row.
        at == self.shown || next
    }

    /// A page asks for a file. Whether it gets it is for `may` to say, which the network asks again when it knows where
    /// the address leads.
    fn fetch(&mut self, at: usize, next: bool, id: u32, text: &str, what: &Want) {
        let Some(load) = self.tabs[at].load(next) else { return };
        let refuse = |why: &str| load.say(ToPage::End { id, error: Some(why.to_owned()) });
        if text.len() > ADDRESS || load.asked.len() >= REQUESTS {
            return refuse("This page asks for too much\nBreener does not go on with it.");
        }
        let (Some(url), Some(top)) = (Url::parse(text), load.url.clone()) else { return refuse("This is not an address\nBreener cannot read it.") };
        // The first request is for the page itself, which the window chose. Another answer to it would be another page.
        if id == 0 && (load.begun || url.bare() != top.bare()) {
            return refuse("The page asked for another one\nThat is for you to do.");
        }
        // Nothing else of a page is a page of its own.
        let need = match what {
            _ if id == 0 => Need::Page,
            Want::Document => return refuse("The page asked for another one\nThat is for you to do."),
            Want::Style => Need::Sheet,
            Want::Font => Need::Font,
            Want::Picture => Need::Picture,
        };
        // An address has room for a password.
        if load.filled && origin(&url) != origin(&top) {
            return refuse("The page asked for something of another site\nBreener filled in a password there.");
        }
        let who = if id == 0 { load.who.clone() } else { load.who() };
        if let Err(why) = may(&who, &url.scheme, None) {
            return refuse(why);
        }
        load.begun |= id == 0;
        let number = load.number;
        if url.scheme == "file" {
            let path = PathBuf::from(String::from_utf8_lossy(&breener_url::unescape(&url.path)).into_owned());
            return child::read(path, number, id, &self.inbox);
        }
        let site = origin(&top);
        let rank = match need {
            Need::Page => 0,
            Need::Sheet => 1,
            Need::Font => 2,
            Need::Picture => 3,
        };
        let mode = load.mode.clone();
        let mut way = if id == 0 {
            let t = &load.trip;
            Way { post: t.post.as_deref().cloned(), from: t.from.clone(), policy: t.policy.clone(), form: t.form, bound: t.bound, ..Way::person() }
        } else {
            Way { need, from: load.from(), policy: load.policy.clone(), ..Way::person() }
        };
        way.secret = load.trip.secret;
        self.last_ask = self.last_ask.wrapping_add(1);
        let ask = self.last_ask;
        load.asked.insert(ask, id);
        self.asked.insert(ask, number);
        way.jar = self.tabs[at].jar();
        let (tab, url) = (self.tabs[at].number as u32, url.to_string());
        if let Some(net) = self.net() {
            net.say(ToNet::Get { id: ask, url, site, rank, mode, tab, who, way });
        }
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        self.keep_tabs();
        self.drop_parts(self.jar);
    }
}
/// What is said of what the network's process has to clear, if it ended before it said that this is done.
const NO_NET: &str = "Cookies and files from the network: the part of Breener that has them ended before it was done";
/// Where a page is shown that another one leads to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Aside {
    Here,
    /// In a tab of its own, which waits or is seen at once.
    Behind,
    Before,
}

/// The type of a file that somebody sends, by its name.
pub fn type_of(name: &str) -> &'static str {
    const KINDS: [(&str, &str); 24] = [
        ("txt", "text/plain"), ("csv", "text/csv"), ("css", "text/css"), ("js", "text/javascript"), ("json", "application/json"), ("xml", "application/xml"),
        ("pdf", "application/pdf"), ("zip", "application/zip"), ("gz", "application/gzip"), ("tar", "application/x-tar"), ("mp3", "audio/mpeg"), ("wav", "audio/wav"), ("ogg", "audio/ogg"),
        ("mp4", "video/mp4"), ("webm", "video/webm"), ("mov", "video/quicktime"), ("avif", "image/avif"), ("bmp", "image/bmp"), ("rtf", "application/rtf"), ("md", "text/markdown"),
        ("woff2", "font/woff2"), ("ttf", "font/ttf"), ("epub", "application/epub+zip"), ("ics", "text/calendar"),
    ];
    let end = name.rsplit_once('.').map(|e| e.1.to_ascii_lowercase()).unwrap_or_default();
    KINDS.iter().find(|k| k.0 == end).map(|k| k.1).unwrap_or_else(|| match kind_of(name) {
        "text/plain" => "application/octet-stream",
        k => k,
    })
}
/// The endings of names that a field for files wants, as its `accept` has them. None for any.
pub fn endings(accept: &str) -> Vec<String> {
    const ALL: [&str; 37] = ["html", "htm", "xhtml", "png", "jpg", "jpeg", "gif", "webp", "svg", "txt", "csv", "css", "js", "json", "xml", "pdf", "zip", "gz", "tar", "mp3", "wav", "ogg", "mp4", "webm", "mov", "avif",
        "bmp", "rtf", "md", "woff2", "ttf", "epub", "ics", "heic", "tiff", "m4a", "flac"];
    let mut out: Vec<String> = Vec::new();
    for word in accept.split(',').map(|w| w.trim().to_ascii_lowercase()).filter(|w| !w.is_empty()) {
        if let Some(end) = word.strip_prefix('.') {
            out.push(end.to_owned());
            continue;
        }
        let before = out.len();
        let group = word.strip_suffix('*');
        out.extend(ALL.iter().filter(|e| {
            let own = type_of(&format!("x.{e}"));
            group.map_or(own == word, |g| own.starts_with(g))
        }).map(|e| (*e).to_owned()));
        // One that is not known here is no reason to hide files.
        if out.len() == before {
            return Vec::new();
        }
    }
    out.truncate(200);
    out
}

/// The type of a file by its name.
pub fn kind_of(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "xhtml" | "xht" => "application/xhtml+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "text/plain",
    }
}

/// Some bytes of a file of fonts.
fn part(path: &str, from: u32, len: u32) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(from.into())).ok()?;
    let mut out = vec![0; len.min(1 << 22) as usize];
    file.read_exact(&mut out).ok()?;
    Some(out)
}
