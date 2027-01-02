//! The tabs, and everything between them, their pages, and the network. It knows nothing of windows: the one on the
//! screen and the one that writes a picture to a file both look at this.
//!
//! What a tab names is what it shows. A page that a link leads to is on its way beside the one that is seen, with a
//! process of its own, and takes its place, its address, and its title all in one step when it has something to show.

use crate::account::Hold;
use crate::child::{self, File, Heard, Inbox, News, Process};
use crate::draw::Brush;
use breener_net::{may, For, FromNet, Mode, Space, ToNet, Who, LONGEST};
use breener_page::paths;
use breener_page::scene::{FromPage, How, Item, Move, Rect, Scene, ToPage, View, Want};
use breener_url::policy::Origin;
use breener_url::Url;
use breener_wire::Bytes;
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::io::PipeReader;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What a browser is started with.
#[derive(Clone, Default)]
pub struct Options {
    pub cache: Option<PathBuf>,
    pub save: Option<PathBuf>,
    pub saved: Option<PathBuf>,
    /// Where the lines go that pages write for those who made them.
    pub console: Option<PathBuf>,
    pub page: child::PageOptions,
}

/// What a page says that the window has to do something about.
pub enum Said {
    /// Nobody in the page wanted the key, or the turn of the wheel, that it was asked about.
    Key(bool),
    Wheel(bool),
    Choose(Rect, Vec<(String, (bool, bool))>),
    Copy(String),
    Menu(bool),
}
/// What a page wants to hear of: the pointer and the keys, all that is typed, and the wheel before anything scrolls.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Hears {
    pub pointer: bool,
    pub field: bool,
    pub wheel: bool,
    pub menu: bool,
}

/// A page that somebody was on.
#[derive(Clone, Debug)]
pub struct Entry {
    pub url: Url,
    pub title: String,
    pub scroll: f32,
    /// Who led there.
    who: Who,
    /// The load of a page that this is a step of, and which one.
    load: u64,
    step: u32,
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
    begun: Cell<bool>,
    /// Where the page came from, which decides what it may ask for.
    space: Space,
    /// The requests of this page that are not answered yet: the network's number, and the page's.
    asked: HashMap<u32, u32>,
    /// How many bytes came for it.
    came: usize,
    mode: Mode,
    /// Where to scroll as soon as the page is that long.
    wanted: Option<f32>,
    /// What a form sends along, for the first request.
    post: Option<(String, Bytes)>,
    hears: Hears,
    /// The shape of the pointer that the page wants where it is.
    cursor: String,
    /// Whether somebody looks at it, and its window has the keyboard, as the page knows it.
    seen: Option<(bool, bool)>,
}
impl Load {
    fn empty() -> Self {
        Self {
            number: 0,
            page: None,
            url: None,
            who: Who::Person,
            begun: Cell::new(false),
            space: Space::Public,
            asked: HashMap::new(),
            came: 0,
            mode: Mode::Usual,
            wanted: None,
            post: None,
            hears: Hears::default(),
            cursor: String::new(),
            seen: None,
        }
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
    /// When somebody last did something in the page.
    acted: Option<Instant>,
}
impl Tab {
    pub fn hears(&self) -> Hears {
        self.now.hears
    }
    pub fn cursor(&self) -> &str {
        &self.now.cursor
    }
    /// The page has another address, which is a new step unless it takes the place of the one before. SAID is what the
    /// page says of that: the number of the step, and whether it does.
    fn step(&mut self, url: Url, said: Option<(u32, bool)>) {
        let (title, scroll) = (self.title.clone(), self.scroll.1);
        let Some(e) = self.history.get_mut(self.at) else { return };
        self.now.url = Some(url.clone());
        if said.is_some_and(|s| s.1) {
            e.url = url;
            return;
        }
        e.scroll = scroll;
        let (load, step, who) = (e.load, said.map_or(e.step + 1, |s| s.0), e.who.clone());
        self.history.truncate(self.at + 1);
        self.history.push(Entry { url, title, scroll: 0.0, who, load, step });
        self.at += 1;
    }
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
    fn load(&mut self, next: bool) -> Option<&mut Load> {
        if next { self.next.as_mut().map(|n| &mut n.load) } else { Some(&mut self.now) }
    }
}

/// A page cannot have more requests open than this, and no address is longer.
const REQUESTS: usize = 4096;
const ADDRESS: usize = 1 << 16;
/// But one that has all its data in itself.
const DATA: usize = 16 << 20;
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
    pub said: VecDeque<Said>,
    focused: bool,
}

impl Browser {
    pub fn new(options: Options, size: (f32, f32), scale: f32, dark: bool) -> io::Result<Self> {
        let (inbox, hear) = Inbox::new()?;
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
            said: VecDeque::new(),
            focused: true,
        };
        new.prepare();
        Ok(new)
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
            self.spare = child::page(self.last, self.options.page, &self.inbox).ok().map(|p| (self.last, p));
        }
    }
    fn net(&mut self) -> Option<&Process<ToNet>> {
        if self.net.is_none() {
            let mut a = Vec::new();
            for (name, path) in [("--cache", &self.options.cache), ("--save", &self.options.save), ("--saved", &self.options.saved)] {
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
        Rc::new(Scene { w: 0.0, h: 0.0, canvas, items: Vec::new(), links: Vec::new(), done: true, boxes: 0, nodes: 0, still: [false; 2] })
    }
    /// Open a tab behind the one that is seen, at an address that somebody chose. Without one it is empty.
    pub fn open(&mut self, url: Option<Url>, show: bool) {
        let at = self.add();
        if show {
            self.shown = at;
        }
        if let Some(url) = url {
            self.go(at, url);
        }
    }
    /// Open a tab again that was closed, for whoever led there.
    pub fn reopen(&mut self, e: Entry) {
        self.shown = self.add();
        self.visit(self.shown, e.url, e.who);
    }
    fn add(&mut self) -> usize {
        self.last += 1;
        let tab = Tab {
            number: self.last,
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
            acted: None,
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
        self.closed.extend(tab.history.get(tab.at).cloned());
        if self.shown > at || self.shown == self.tabs.len() {
            self.shown = self.shown.saturating_sub(1);
        }
    }
    /// This load of a page is over, and nobody waits for its answers any more.
    fn end(&mut self, load: u64, asked: HashMap<u32, u32>) {
        self.forget(asked);
        if let Some(net) = &self.net {
            net.say(ToNet::Gone { page: load });
        }
    }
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
        self.end(next.load.number, next.load.asked);
        self.tabs[at].loading = !self.tabs[at].scene.done;
        Some(next.step)
    }
    /// End what the page of a tab still waits for, and remember how far down it is.
    fn leave(&mut self, at: usize) {
        self.drop_next(at);
        let tab = &mut self.tabs[at];
        if let Some(e) = tab.history.get_mut(tab.at) {
            e.scroll = tab.scroll.1;
        }
        let (number, asked) = (tab.now.number, std::mem::take(&mut tab.now.asked));
        self.end(number, asked);
    }

    /// Go to an address that somebody typed or chose outside of any page. The page before is covered at once.
    pub fn go(&mut self, at: usize, url: Url) {
        self.visit(at, url, Who::Person);
    }
    /// Go where the page that is seen leads, in a tab of its own if it is BEHIND. Why not, if it may not lead there.
    pub fn follow(&mut self, url: Url, behind: bool) -> Result<(), &'static str> {
        let Some(who) = self.tab().map(|t| t.now.who()) else { return Ok(()) };
        may(&who, &url.scheme, None)?;
        let at = if behind { self.add() } else { self.shown };
        self.visit(at, url, who);
        Ok(())
    }
    /// Go to an address, and forget what was ahead in the history.
    fn visit(&mut self, at: usize, url: Url, who: Who) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        // A place in the page that is there already.
        if let (Some(now), Some(name)) = (tab.url(), &url.fragment) {
            if now.bare() == url.bare() && !tab.gone && tab.now.page.is_some() {
                let name = name.clone();
                self.drop_next(at);
                let tab = &mut self.tabs[at];
                if tab.url() != Some(&url) {
                    tab.step(url, None);
                }
                return tab.now.say(ToPage::Anchor { name });
            }
        }
        // What is empty has nothing to show meanwhile.
        let cover = who == Who::Person || tab.history.is_empty();
        self.load(at, url, who, Step::New, Mode::Usual, None, None);
        if cover {
            self.arrive(at, None);
        }
    }
    /// A page sends somebody elsewhere. It goes where a link of it could lead, and nowhere else. NEXT is for a page that
    /// is on its way itself.
    fn send(&mut self, at: usize, next: bool, url: &str, replace: bool, aside: bool, post: Option<(String, Bytes)>) {
        let tab = &mut self.tabs[at];
        let step = match &tab.next {
            Some(n) if next => n.step,
            _ if replace => Step::To(tab.at),
            _ => Step::New,
        };
        let Some(load) = tab.load(next) else { return };
        let (Some(url), who) = (Url::parse(url), load.who()) else { return };
        if url.scheme != "http" && url.scheme != "https" && who != Who::File || may(&who, &url.scheme, None).is_err() {
            return;
        }
        if aside {
            // Only who just did something in a page gets another one from it.
            if tab.acted.take().is_some_and(|a| a.elapsed() < Duration::from_secs(5)) {
                let shown = self.shown;
                self.shown = at;
                let new = self.add();
                self.shown = if at == shown { new } else { shown + usize::from(shown > at) };
                self.visit(new, url, who);
            }
            return;
        }
        if post.is_none() && !replace && !next {
            return self.visit(at, url, who);
        }
        self.load(at, url, who, step, Mode::Usual, None, post);
    }
    /// Go this far in the history, from where the last such step leads.
    pub fn travel(&mut self, at: usize, by: isize) {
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
        let Entry { url, scroll, who, load, step, .. } = tab.history[to].clone();
        // Another step of the page that is there.
        if load == tab.now.number && tab.now.page.is_some() && !tab.gone {
            if let Some(e) = tab.history.get_mut(tab.at) {
                e.scroll = tab.scroll.1;
            }
            tab.at = to;
            tab.now.url = Some(url);
            tab.now.say(ToPage::Step { at: step });
            self.scroll_to(at, scroll);
            return;
        }
        self.load(at, url, who, Step::To(to), Mode::Back, Some(scroll), None);
    }
    pub fn reload(&mut self, at: usize) {
        let Some(tab) = self.tabs.get(at) else { return };
        let Some(Entry { url, who, .. }) = tab.history.get(tab.at).cloned() else { return };
        let (step, scroll) = (Step::To(tab.at), tab.scroll.1);
        self.load(at, url, who, step, Mode::Reload, Some(scroll), None);
    }
    pub fn stop(&mut self, at: usize) {
        if at >= self.tabs.len() || self.drop_next(at).is_some() {
            return;
        }
        let tab = &mut self.tabs[at];
        tab.loading = false;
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
    fn load(&mut self, at: usize, url: Url, who: Who, step: Step, mode: Mode, scroll: Option<f32>, post: Option<(String, Bytes)>) {
        self.drop_next(at);
        self.prepare();
        let started = self.spare.take();
        let view = self.view(self.tabs[at].zoom);
        let mut load = Load { mode, wanted: scroll.filter(|s| *s > 0.0), who, post, ..Load::empty() };
        let before = match step {
            Step::To(n) => n,
            Step::New => (self.tabs[at].at + 1).min(self.tabs[at].history.len()),
        };
        let mut brush = Brush::default();
        let failed = started.is_none();
        if let Some((number, page)) = started {
            page.say(ToPage::History { before: before as u32 });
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
        self.tell_seen();
    }
    /// Each page knows whether somebody looks at it.
    pub fn tell_seen(&mut self) {
        let (shown, focused) = (self.shown, self.focused);
        for (n, t) in self.tabs.iter_mut().enumerate() {
            let now = (n == shown, n == shown && focused);
            for load in [Some(&mut t.now), t.next.as_mut().map(|n| &mut n.load)].into_iter().flatten() {
                if load.seen != Some(now) {
                    load.seen = Some(now);
                    load.say(ToPage::Seen { shown: now.0, focus: now.1 });
                }
            }
        }
    }
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.tell_seen();
    }
    /// Somebody did something in the page that is seen.
    pub fn act(&mut self, m: ToPage) {
        if let Some(t) = self.tab_mut() {
            if !matches!(m, ToPage::Pointer { what: Move::Move | Move::Leave, .. } | ToPage::Wheel { .. }) {
                t.acted = Some(Instant::now());
            }
            t.now.say(m);
        }
    }
    /// The page that was on its way is the one that is seen from now on, with its address and its title. It has a
    /// SCENE, or shows nothing yet.
    fn arrive(&mut self, at: usize, scene: Option<(Scene, Hold)>) {
        let Some(Coming { load, step, title, brush, times }) = self.tabs[at].next.take() else { return };
        self.leave(at);
        let blank = self.blank();
        let tab = &mut self.tabs[at];
        let Some(url) = load.url.clone() else { return };
        let (number, who) = (load.number, load.who.clone());
        match step {
            Step::New => {
                if !tab.history.is_empty() {
                    tab.history.truncate(tab.at + 1);
                    tab.at += 1;
                }
                tab.history.push(Entry { url, title: title.clone(), scroll: 0.0, who, load: number, step: 0 });
            }
            Step::To(n) => {
                tab.at = n.min(tab.history.len().saturating_sub(1));
                if let Some(e) = tab.history.get_mut(tab.at) {
                    (e.url, e.title, e.who, e.load, e.step) = (url, title.clone(), who, number, 0);
                }
            }
        }
        (tab.now, tab.title, tab.brush, tab.times) = (load, title, brush, times);
        (tab.gone, tab.notice, tab.loading, tab.told, tab.scroll) = (false, None, true, 0.0, (0.0, 0.0));
        tab.scrollers.clear();
        tab.acted = None;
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
    /// A click on something that the page shown can change.
    pub fn press(&self, what: u32) {
        if let Some(t) = self.tab() {
            t.now.say(ToPage::Press { what });
        }
    }
    /// Scroll a page to a place, as far as it goes. Whether that is another one than before.
    pub fn scroll_to(&mut self, at: usize, y: f32) -> bool {
        let room = self.room(at);
        let Some(tab) = self.tabs.get_mut(at) else { return false };
        let y = y.clamp(0.0, (tab.scene.h - room.1).max(0.0));
        let moved = y != tab.scroll.1;
        tab.scroll.1 = y;
        // A page with scripts wants to know it exactly.
        if (y - tab.told).abs() > if tab.now.hears.pointer { 0.0 } else { room.1 / 4.0 } {
            tab.told = y;
            tab.now.say(ToPage::Scroll { x: tab.scroll.0, y });
        }
        moved
    }
    /// Scroll a part of a page that does so by itself.
    pub fn scroll_part(&mut self, at: usize, id: u32, to: (f32, f32)) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        tab.scrollers.insert(id, to);
        if tab.now.hears.pointer {
            tab.now.say(ToPage::Part { id, to });
        }
    }
    pub fn scroll_across(&mut self, at: usize, x: f32) -> bool {
        let room = self.room(at);
        let Some(tab) = self.tabs.get_mut(at) else { return false };
        let x = x.clamp(0.0, (tab.scene.w - room.0).max(0.0));
        let moved = std::mem::replace(&mut tab.scroll.0, x) != x;
        if moved && tab.now.hears.pointer {
            tab.now.say(ToPage::Scroll { x, y: tab.scroll.1 });
        }
        moved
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
                        p.say(ToPage::Head { id, url, status: 200, kind, headers: Vec::new() });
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
                self.hear_page(at, next, m)
            }
        }
    }
    fn hear_net(&mut self, m: FromNet) -> bool {
        let id = match &m {
            FromNet::Head { id, .. } | FromNet::Body { id, .. } | FromNet::End { id, .. } => *id,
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
            FromNet::Head { url, status, kind, headers, space, .. } => {
                if own == 0 {
                    load.space = space;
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
                load.say(ToPage::Head { id: own, url, status, kind, headers });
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
                load.say(ToPage::End { id: own, error });
                false
            }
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
            Heard::Change(part, (from, gone, links), hold) => {
                let Some(page) = tab.now.page.as_ref().filter(|_| !next) else { return false };
                let account = page.account().clone();
                let scene = Rc::make_mut(&mut tab.scene);
                let good = scene.change(*part, from, gone, links);
                let all = scene.weight();
                // The whole is counted anew, without what went away.
                (tab._scene, _) = (None, hold);
                let Some(hold) = good.and_then(|()| account.take(all)) else {
                    self.fail(at, false, Some(if good.is_some() { child::TOO_MUCH } else { child::NO_SENSE }));
                    return true;
                };
                tab._scene = Some(hold);
                tab.brush.anew();
                return self.saw(at, next);
            }
        };
        match m {
            FromPage::Fetch { id, url, what, how } => {
                self.fetch(at, next, id, &url, &what, how);
                false
            }
            FromPage::Stop { id } => {
                let Some(load) = tab.load(next) else { return false };
                let ask = load.asked.iter().find(|a| *a.1 == id).map(|a| *a.0);
                if let (Some(ask), Some(net)) = (ask, &self.net) {
                    load.asked.remove(&ask);
                    self.asked.remove(&ask);
                    net.say(ToNet::Stop { id: ask });
                }
                false
            }
            FromPage::Hears { pointer, field, wheel, menu } => {
                if let Some(load) = tab.load(next) {
                    load.hears = Hears { pointer, field, wheel, menu };
                }
                false
            }
            FromPage::Go { url, replace, aside, post } => {
                self.send(at, next, &url, replace, aside, post);
                true
            }
            // One that is on its way goes nowhere else in the history.
            FromPage::Travel { .. } if next => false,
            FromPage::Travel { by: 0 } => {
                self.reload(at);
                true
            }
            FromPage::Travel { by } => {
                self.travel(at, by as isize);
                true
            }
            FromPage::Address { url, replace, step } => {
                let Some(load) = tab.load(next) else { return false };
                let (Some(to), Some(now)) = (Url::parse(&url).filter(|_| url.len() <= ADDRESS), &load.url) else { return false };
                let web = Origin::of(&to).is(&Origin::of(now));
                if web || to.scheme == now.scheme && to.host == now.host && to.path == now.path {
                    if next {
                        // It is no step that somebody could go back to before it is seen.
                        load.url = Some(to);
                    } else {
                        let of_step = tab.history.get(tab.at).is_some_and(|e| e.step == step);
                        tab.step(to, Some(step).filter(|_| !replace || of_step).map(|s| (s, replace)));
                    }
                }
                true
            }
            FromPage::Say { text } => {
                if let Some(path) = &self.options.console {
                    use std::io::Write;
                    let to = std::fs::OpenOptions::new().create(true).append(true).open(path);
                    if let Ok(mut f) = to {
                        let url = tab.load(next).and_then(|l| l.url.as_ref()).map(|u| u.to_string().chars().take(200).collect::<String>()).unwrap_or_default();
                        let _ = writeln!(f, "{url}\t{}", text.replace('\n', "\n\t"));
                    }
                }
                false
            }
            FromPage::PartTo { id, to } => {
                if !next {
                    tab.scrollers.insert(id, to);
                }
                shown
            }
            FromPage::Cursor { name } => {
                if let Some(load) = tab.load(next) {
                    load.cursor = name;
                }
                false
            }
            FromPage::Taken { key, taken } => {
                if shown {
                    self.said.push_back(if key { Said::Key(taken) } else { Said::Wheel(taken) });
                }
                shown
            }
            FromPage::Menu { taken } => {
                if shown {
                    self.said.push_back(Said::Menu(taken));
                }
                shown
            }
            FromPage::Choose { at: place, options } => {
                if shown {
                    self.said.push_back(Said::Choose(place, options));
                }
                shown
            }
            FromPage::Copy { text } => {
                // Nothing of a page comes to the clipboard unless somebody just did something in it.
                if shown && tab.acted.is_some_and(|a| a.elapsed() < Duration::from_secs(5)) {
                    self.said.push_back(Said::Copy(text));
                }
                shown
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
                        e.title = text;
                    }
                }
                !next
            }
            FromPage::Forget { id } => {
                brush.forget(id);
                false
            }
            FromPage::ScrollTo { x, y } => {
                if next {
                    // It is seen there as soon as it is seen at all.
                    if let Some(l) = tab.load(next).filter(|l| l.wanted.is_none() || x.is_some()) {
                        l.wanted = Some(y).filter(|y| *y > 0.0);
                    }
                    return false;
                }
                let free = tab.now.wanted.is_none();
                // The page can be longer already than what was drawn of it.
                if x.is_some() && y > tab.scene.h - self.size.1 / tab.zoom && !tab.scene.done {
                    tab.now.wanted = Some(y);
                }
                if let Some(x) = x {
                    self.scroll_across(at, x);
                    self.scroll_to(at, y);
                } else if free {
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
            // They came as something else.
            FromPage::Scene { .. } | FromPage::Change { .. } | FromPage::Picture { .. } | FromPage::OwnFont { .. } => false,
        }
    }
    fn hear_scene(&mut self, at: usize, next: bool, scene: Scene, hold: Hold) -> bool {
        if next {
            self.arrive(at, Some((scene, hold)));
        } else {
            let tab = &mut self.tabs[at];
            (tab.scene, tab._scene) = (Rc::new(scene), Some(hold));
        }
        self.saw(at, next)
    }
    /// A tab has another scene. It is the first one of its page, if that was NEXT.
    fn saw(&mut self, at: usize, next: bool) -> bool {
        let tab = &mut self.tabs[at];
        tab.turn += u64::from(!next);
        let since = tab.times.began.map(|b| b.elapsed());
        if tab.times.first.is_none() && tab.scene.items.iter().any(|i| matches!(i, Item::Text { .. })) {
            tab.times.first = since;
        }
        if tab.scene.done && tab.times.whole.is_none() {
            tab.times.whole = since;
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
    fn fetch(&mut self, at: usize, next: bool, id: u32, text: &str, what: &Want, how: Option<How>) {
        let Some(load) = self.tabs[at].load(next) else { return };
        let refuse = |why: &str| load.say(ToPage::End { id, error: Some(why.to_owned()) });
        if text.len() > if text.starts_with("data:") { DATA } else { ADDRESS } || load.asked.len() >= REQUESTS {
            return refuse("This page asks for too much\nBreener does not go on with it.");
        }
        let (Some(url), Some(top)) = (Url::parse(text), load.url.clone()) else { return refuse("This is not an address\nBreener cannot read it.") };
        // The first request is for the page itself, which the window chose. Another answer to it would be another page.
        if id == 0 && (load.begun.get() || url.bare() != top.bare()) {
            return refuse("The page asked for another one\nThat is for you to do.");
        }
        let who = if id == 0 { load.who.clone() } else { load.who() };
        if let Err(why) = may(&who, &url.scheme, None) {
            return refuse(why);
        }
        load.begun.set(load.begun.get() || id == 0);
        let number = load.number;
        if url.scheme == "file" {
            if matches!(what, Want::Data) {
                return refuse("A script asked for a file of this computer\nIt does not get it.");
            }
            let path = PathBuf::from(String::from_utf8_lossy(&breener_url::unescape(&url.path)).into_owned());
            return child::read(path, number, id, &self.inbox);
        }
        let by = For { page: number, url: top.to_string(), opens: id == 0, runs: matches!(what, Want::Script), reads: matches!(what, Want::Data) };
        let rank = match what {
            Want::Document => 0,
            Want::Style | Want::Script => 1,
            Want::Font | Want::Data => 2,
            Want::Picture => 3,
        };
        let plain = |mode: &str| breener_net::How { method: "GET".into(), headers: vec![], body: None, mode: mode.into(), credentials: "same-origin".into(), redirect: "follow".into(), referrer: String::new(), policy: String::new() };
        let how = match (how, what) {
            (_, Want::Document) => plain("navigate"),
            (Some(h), Want::Script | Want::Data) => breener_net::How { method: h.method, headers: h.headers, body: h.body, mode: h.mode, credentials: h.credentials, redirect: h.redirect, referrer: h.referrer, policy: h.policy },
            (h, Want::Font) => breener_net::How { policy: h.map_or_else(String::new, |h| h.policy), ..plain("cors") },
            (h, _) => breener_net::How { policy: h.map_or_else(String::new, |h| h.policy), ..plain("no-cors") },
        };
        let how = match load.post.take().filter(|_| id == 0) {
            Some((kind, body)) => breener_net::How { method: "POST".into(), headers: vec![("content-type".into(), kind)], body: Some(body), ..how },
            None => how,
        };
        let mode = load.mode.clone();
        self.last_ask = self.last_ask.wrapping_add(1);
        let ask = self.last_ask;
        load.asked.insert(ask, id);
        self.asked.insert(ask, number);
        let (tab, url) = (self.tabs[at].number as u32, url.to_string());
        if let Some(net) = self.net() {
            net.say(ToNet::Get { id: ask, url, by, how, rank, mode, tab, who });
        }
    }
}

/// The type of a file by its name.
fn kind_of(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "xhtml" | "xht" => "application/xhtml+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "js" | "mjs" => "text/javascript",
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
