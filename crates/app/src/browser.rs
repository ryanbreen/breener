//! The tabs, and everything between them, their pages, and the network. It knows nothing of windows: the one on the
//! screen and the one that writes a picture to a file both look at this.
//!
//! What a tab names is what it shows. A page that a link leads to is on its way beside the one that is seen, with a
//! process of its own, and takes its place, its address, and its title all in one step when it has something to show.

use crate::account::Hold;
use crate::child::{self, File, Heard, Inbox, News, Process};
use crate::draw::Brush;
use crate::list::List;
use breener_net::{may, FromNet, Mode, Space, ToNet, Who, LONGEST};
use breener_page::scene::{FromPage, Item, Scene, ToPage, View, Want};
use breener_url::Url;
use breener_wire::Bytes;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::io::PipeReader;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What a browser is started with.
#[derive(Clone, Default)]
pub struct Options {
    /// Somebody looks at a window: what the next frames need is made ready beside them.
    pub window: bool,
    pub cache: Option<PathBuf>,
    pub save: Option<PathBuf>,
    pub saved: Option<PathBuf>,
}

/// A page that somebody was on.
#[derive(Clone, Debug)]
pub struct Entry {
    pub url: Url,
    pub title: String,
    pub scroll: f32,
    /// Who led there.
    who: Who,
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

/// What of a page was on the screen already, for the one that asked to know it.
#[derive(Clone, Copy, Default)]
pub struct Drawn {
    /// How many scenes there were before its own.
    pub from: u64,
    pub first: bool,
    /// The area of the largest thing that was seen.
    pub most: f32,
    pub whole: bool,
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
    /// Whether the page knows that it is seen.
    shown: bool,
}
impl Load {
    fn empty() -> Self {
        Self { number: 0, page: None, url: None, who: Who::Person, begun: false, space: Space::Public, asked: HashMap::new(), came: 0, mode: Mode::Usual, wanted: None, shown: true }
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
    /// Tell the page whether it is seen now, if that is new.
    fn show(&mut self, now: bool) {
        if std::mem::replace(&mut self.shown, now) != now {
            self.say(ToPage::Shown { now });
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
    pub scene: Arc<List>,
    _scene: Option<Hold>,
    /// Whether nothing more of this page is on its way.
    pub done: bool,
    pub loading: bool,
    /// The page's process ended by itself, or the window ended it for this reason.
    pub gone: bool,
    pub notice: Option<&'static str>,
    pub scroll: (f32, f32),
    pub scrollers: HashMap<u32, (f32, f32)>,
    pub brush: Brush,
    pub zoom: f32,
    pub times: Times,
    pub drawn: Drawn,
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
    /// The list stays as it is, and maybe it is the last one.
    fn still(&mut self, done: bool) {
        if done {
            let since = self.times.began.map(|b| b.elapsed());
            self.times.whole = self.times.whole.or(since);
            self.now.wanted = None;
        }
        self.done = done;
        self.loading = !done || self.next.is_some();
    }
    fn load(&mut self, next: bool) -> Option<&mut Load> {
        if next { self.next.as_mut().map(|n| &mut n.load) } else { Some(&mut self.now) }
    }
}

/// A page cannot have more requests open than this, and no address is longer.
const REQUESTS: usize = 4096;
const ADDRESS: usize = 1 << 16;
/// How many bytes may come for one page.
const FOR_ONE: usize = 4 * LONGEST;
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
    /// A process that waits for the next page, so that it need not start then.
    spare: Option<(u64, Process<ToPage>)>,
    pub closed: Vec<Entry>,
    /// What another program said, and where the elements of the page stand, if it asked for that.
    pub told: Vec<String>,
    pub places: Option<String>,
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
            spare: None,
            closed: Vec::new(),
            told: Vec::new(),
            places: None,
        };
        new.prepare();
        Ok(new)
    }
    /// What has a byte waiting when there is news.
    pub fn bell(&self) -> &PipeReader {
        &self.hear
    }
    /// Take lines from the standard input from now on, and what its end means.
    pub fn obey(&self) {
        let inbox = self.inbox.clone();
        std::thread::spawn(move || {
            let lines = std::io::stdin().lines().map_while(Result::ok).map(|line| inbox.put(News::Told(line))).count();
            if lines > 0 {
                inbox.put(News::Told("quit".into()));
            }
        });
    }
    pub fn ask_places(&self) {
        if let Some(t) = self.tab() {
            t.now.say(ToPage::Places);
        }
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
    fn blank(&self) -> Arc<List> {
        let canvas = if self.dark { [28, 28, 30, 255] } else { [255; 4] };
        Arc::new(List::of(Scene { w: 0.0, h: 0.0, canvas, items: Vec::new(), links: Vec::new(), done: true, boxes: 0, nodes: 0 }))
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
            done: true,
            loading: false,
            gone: false,
            notice: None,
            scroll: (0.0, 0.0),
            scrollers: HashMap::new(),
            brush: Brush::default(),
            zoom: self.tab().map_or(1.0, |t| t.zoom),
            times: Times::default(),
            drawn: Drawn::default(),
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
        self.closed.extend(tab.history.get(tab.at).cloned());
        if self.shown > at || self.shown == self.tabs.len() {
            self.shown = self.shown.saturating_sub(1);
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
        self.forget(next.load.asked);
        self.tabs[at].loading = !self.tabs[at].done;
        Some(next.step)
    }
    /// End what the page of a tab still waits for, and remember how far down it is.
    fn leave(&mut self, at: usize) {
        self.drop_next(at);
        let tab = &mut self.tabs[at];
        if let Some(e) = tab.history.get_mut(tab.at) {
            e.scroll = tab.scroll.1;
        }
        let asked = std::mem::take(&mut tab.now.asked);
        self.forget(asked);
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
                let title = tab.title.clone();
                if let Some(e) = tab.history.get_mut(tab.at) {
                    e.scroll = tab.scroll.1;
                }
                if tab.url() != Some(&url) {
                    let who = tab.history.get(tab.at).map_or(who, |e| e.who.clone());
                    tab.history.truncate(tab.at + 1);
                    tab.history.push(Entry { url, title, scroll: 0.0, who });
                    tab.at += 1;
                }
                return tab.now.say(ToPage::Anchor { name });
            }
        }
        // What is empty has nothing to show meanwhile.
        let cover = who == Who::Person || tab.history.is_empty();
        self.load(at, url, who, Step::New, Mode::Usual, None);
        if cover {
            self.arrive(at, None);
        }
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
        let Entry { url, scroll, who, .. } = tab.history[to].clone();
        if tab.url().map(Url::bare) == Some(url.bare()) && tab.now.page.is_some() && !tab.gone {
            if let Some(e) = tab.history.get_mut(tab.at) {
                e.scroll = tab.scroll.1;
            }
            tab.at = to;
            self.scroll_to(at, scroll);
            return;
        }
        self.load(at, url, who, Step::To(to), Mode::Back, Some(scroll));
    }
    pub fn reload(&mut self, at: usize) {
        let Some(tab) = self.tabs.get(at) else { return };
        let Some(Entry { url, who, .. }) = tab.history.get(tab.at).cloned() else { return };
        let (step, scroll) = (Step::To(tab.at), tab.scroll.1);
        self.load(at, url, who, step, Mode::Reload, Some(scroll));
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
    fn load(&mut self, at: usize, url: Url, who: Who, step: Step, mode: Mode, scroll: Option<f32>) {
        self.drop_next(at);
        self.prepare();
        let started = self.spare.take();
        let view = self.view(self.tabs[at].zoom);
        let mut load = Load { mode, wanted: scroll.filter(|s| *s > 0.0), who, ..Load::empty() };
        let mut brush = Brush::default();
        let failed = started.is_none();
        if let Some((number, page)) = started {
            page.ahead().look(view.scale, 0.0, view.h, self.options.window && at == self.shown);
            page.say(ToPage::Open { url: url.to_string(), view });
            load.shown = at == self.shown;
            if !load.shown {
                page.say(ToPage::Shown { now: false });
            }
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
    fn arrive(&mut self, at: usize, scene: Option<(Arc<List>, Hold)>) {
        let Some(Coming { load, step, title, brush, times }) = self.tabs[at].next.take() else { return };
        self.leave(at);
        let blank = self.blank();
        let tab = &mut self.tabs[at];
        let Some(url) = load.url.clone() else { return };
        match step {
            Step::New => {
                if !tab.history.is_empty() {
                    tab.history.truncate(tab.at + 1);
                    tab.at += 1;
                }
                tab.history.push(Entry { url, title: title.clone(), scroll: 0.0, who: load.who.clone() });
            }
            Step::To(n) => {
                tab.at = n.min(tab.history.len().saturating_sub(1));
                if let Some(e) = tab.history.get_mut(tab.at) {
                    (e.url, e.title) = (url, title.clone());
                }
            }
        }
        (tab.now, tab.title, tab.brush, tab.times) = (load, title, brush, times);
        // What is empty until the page comes is not the page.
        tab.drawn = Drawn { from: tab.turn + u64::from(scene.is_none()), ..Drawn::default() };
        (tab.gone, tab.notice, tab.loading, tab.told, tab.scroll) = (false, None, true, 0.0, (0.0, 0.0));
        tab.scrollers.clear();
        (tab.scene, tab._scene) = match scene {
            Some((s, h)) => (s, Some(h)),
            None => (blank, None),
        };
        tab.done = tab.scene.done;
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
        for (n, t) in self.tabs.iter_mut().enumerate() {
            let (scale, high, own) = (self.scale * t.zoom, self.size.1 / t.zoom, n == shown && self.options.window);
            t.now.show(n == shown);
            if let Some(next) = &mut t.next {
                next.load.show(n == shown);
            }
            if let Some(p) = &t.now.page {
                if p.ahead().look(scale, t.scroll.1, high, own) {
                    p.letters();
                }
            }
            if let Some(p) = t.next.as_ref().and_then(|n| n.load.page.as_ref()) {
                p.ahead().look(scale, 0.0, high, own);
            }
        }
        self.tabs.iter_mut().enumerate().filter(|t| t.0 != shown).for_each(|t| t.1.brush.rest());
    }
    /// The graphics device was lost, and every picture that it had.
    pub fn again(&mut self) {
        for t in &mut self.tabs {
            t.brush.rest();
            t.now.say(ToPage::Shown { now: t.now.shown });
            if let Some(n) = &mut t.next {
                n.brush.rest();
                n.load.say(ToPage::Shown { now: n.load.shown });
            }
        }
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
        if let Some(p) = tab.now.page.as_ref().filter(|p| moved && p.ahead().is_far(y)) {
            p.letters();
        }
        if (y - tab.told).abs() > room.1 / 4.0 {
            tab.told = y;
            tab.now.say(ToPage::Scroll { y });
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
            News::Told(line) => {
                self.told.push(line);
                false
            }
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
            News::Letters(load, made) => {
                if let Some((at, false)) = self.of_load(load).filter(|t| t.0 == self.shown) {
                    self.tabs[at].brush.letters(made);
                }
                false
            }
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
            FromNet::Head { url, status, kind, space, .. } => {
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
            Heard::Picture(id, picture) => {
                match picture {
                    // A tab behind has none, and gets them when it is seen.
                    Some(p) if at == self.shown => brush.put_picture(id, p),
                    _ => brush.forget(id),
                }
                return shown;
            }
            Heard::Font(number, font, hold) => {
                if let Some(f) = font {
                    brush.put_font(number, f, Some(hold));
                }
                return shown;
            }
            Heard::Scene(scene, types, letters, hold) => {
                brush.types = types;
                brush.letters(letters);
                return self.hear_scene(at, next, scene, hold);
            }
        };
        match m {
            FromPage::Fetch { id, url, what } => {
                self.fetch(at, next, id, &url, &what);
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
            FromPage::ScrollTo { y } => {
                if tab.load(next).is_some_and(|l| l.wanted.is_none()) && !next {
                    self.scroll_to(at, y);
                }
                shown
            }
            FromPage::Places { text } => {
                self.places = Some(text);
                false
            }
            FromPage::Still { done } => {
                if !next {
                    tab.still(done);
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
            FromPage::Scene { .. } | FromPage::Picture { .. } | FromPage::OwnFont { .. } | FromPage::Font { .. } => false,
        }
    }
    fn hear_scene(&mut self, at: usize, next: bool, scene: Arc<List>, hold: Hold) -> bool {
        if next {
            self.arrive(at, Some((scene, hold)));
        } else {
            let tab = &mut self.tabs[at];
            let old = std::mem::replace(&mut tab.scene, scene);
            tab._scene = Some(hold);
            // A long one takes long to take apart.
            if old.items.len() > 10_000 {
                std::thread::spawn(move || drop(old));
            }
            tab.turn += 1;
        }
        let tab = &mut self.tabs[at];
        let since = tab.times.began.map(|b| b.elapsed());
        if tab.times.first.is_none() && tab.scene.items.iter().any(|i| matches!(i, Item::Text { .. })) {
            tab.times.first = since;
        }
        if let Some(y) = tab.now.wanted {
            let fits = tab.scene.h >= y + self.size.1 / tab.zoom;
            if fits {
                tab.now.wanted = None;
            }
            self.scroll_to(at, y);
        } else {
            let y = tab.scroll.1;
            self.scroll_to(at, y);
        }
        let tab = &mut self.tabs[at];
        tab.still(tab.scene.done);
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
        let site = format!("{}://{}", top.scheme, top.authority());
        let rank = match what {
            Want::Document => 0,
            Want::Style => 1,
            Want::Font => 2,
            Want::Picture => 3,
        };
        let mode = load.mode.clone();
        self.last_ask = self.last_ask.wrapping_add(1);
        let ask = self.last_ask;
        load.asked.insert(ask, id);
        self.asked.insert(ask, number);
        let (tab, url) = (self.tabs[at].number as u32, url.to_string());
        if let Some(net) = self.net() {
            net.say(ToNet::Get { id: ask, url, site, rank, mode, tab, who });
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
        _ => "text/plain",
    }
}
