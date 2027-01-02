//! The tabs, and everything between them, their pages, and the network. It knows nothing of windows: the one on the
//! screen and the one that writes a picture to a file both look at this.

use crate::child::{self, Inbox, News, Process};
use crate::draw::Brush;
use breener_net::{For, FromNet, Mode, ToNet};
use breener_page::paths;
use breener_page::scene::{FromPage, How, Item, Rect, Scene, ToPage, View, Want};
use breener_url::policy::Origin;
use breener_url::Url;
use breener_wire::Bytes;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::io::PipeReader;
use std::path::PathBuf;
use std::rc::Rc;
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
}
/// What a page wants to hear of: the pointer and the keys, all that is typed, and the wheel before anything scrolls.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Hears {
    pub pointer: bool,
    pub field: bool,
    pub wheel: bool,
}

/// A page that somebody was on.
#[derive(Clone, Debug)]
pub struct Entry {
    pub url: Url,
    pub title: String,
    pub scroll: f32,
    /// The load of a page that this is a step of, and which one.
    load: u64,
    step: u32,
}
impl Entry {
    fn new(url: Url, title: String) -> Self {
        Self { url, title, scroll: 0.0, load: 0, step: 0 }
    }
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

pub struct Tab {
    pub number: u64,
    /// This load of a page. Each has a process of its own.
    load: u64,
    page: Option<Process<ToPage>>,
    pub history: Vec<Entry>,
    pub at: usize,
    pub title: String,
    pub scene: Rc<Scene>,
    /// Whether the scene is of the page before.
    old: bool,
    pub loading: bool,
    /// The page's process ended by itself.
    pub gone: bool,
    pub scroll: (f32, f32),
    /// Where to scroll as soon as the page is that long.
    wanted: Option<f32>,
    pub scrollers: HashMap<u32, (f32, f32)>,
    pub brush: Brush,
    pub zoom: f32,
    pub times: Times,
    told: f32,
    /// The requests of this page that are not answered yet: the network's number, and the page's.
    asked: HashMap<u32, u32>,
    mode: Mode,
    /// Counts up with each scene.
    pub turn: u64,
    pub hears: Hears,
    /// The shape of the pointer that the page wants where it is.
    pub cursor: String,
    /// What a form sends along, for the first request of the next load.
    post: Option<(String, Bytes)>,
    /// Whether somebody looks at it, and its window has the keyboard, as the page knows it.
    seen: Option<(bool, bool)>,
    /// When somebody last did something in the page.
    acted: Option<Instant>,
}
impl Tab {
    /// Say something to the page.
    fn tell(&self, m: ToPage) {
        if let Some(p) = &self.page {
            p.say(m);
        }
    }
    /// The page has another address, which is a new step unless it takes the place of the one before. SAID is what the
    /// page says of that: the number of the step, and whether it does.
    fn step(&mut self, url: Url, said: Option<(u32, bool)>) {
        let (title, scroll) = (self.title.clone(), self.scroll.1);
        let Some(e) = self.history.get_mut(self.at) else { return };
        if said.is_some_and(|s| s.1) {
            e.url = url;
            return;
        }
        e.scroll = scroll;
        let (load, step) = (e.load, said.map_or(e.step + 1, |s| s.0));
        self.history.truncate(self.at + 1);
        self.history.push(Entry { url, title, scroll: 0.0, load, step });
        self.at += 1;
    }
    pub fn url(&self) -> Option<&Url> {
        self.history.get(self.at).map(|e| &e.url)
    }
    pub fn pid(&self) -> Option<u32> {
        self.page.as_ref().map(Process::pid)
    }
}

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
    /// Open a tab behind the one that is seen. Without an address it is empty.
    pub fn open(&mut self, url: Option<Url>, show: bool) {
        self.last += 1;
        let blank = Scene { w: 0.0, h: 0.0, canvas: if self.dark { [28, 28, 30, 255] } else { [255; 4] }, items: Vec::new(), links: Vec::new(), done: true, boxes: 0, nodes: 0 };
        let tab = Tab {
            number: self.last,
            load: 0,
            page: None,
            history: Vec::new(),
            at: 0,
            title: String::new(),
            scene: Rc::new(blank),
            old: false,
            loading: false,
            gone: false,
            scroll: (0.0, 0.0),
            wanted: None,
            scrollers: HashMap::new(),
            brush: Brush::default(),
            zoom: self.tab().map_or(1.0, |t| t.zoom),
            times: Times::default(),
            told: 0.0,
            asked: HashMap::new(),
            mode: Mode::Usual,
            turn: 0,
            hears: Hears::default(),
            cursor: String::new(),
            post: None,
            seen: None,
            acted: None,
        };
        let at = if self.tabs.is_empty() { 0 } else { self.shown + 1 };
        self.tabs.insert(at, tab);
        if show {
            self.shown = at;
        }
        if let Some(url) = url {
            self.go(at, url);
        }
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
    /// End what the page of a tab still waits for.
    fn leave(&mut self, at: usize) {
        let ids: Vec<u32> = self.tabs[at].asked.drain().map(|a| a.0).collect();
        for id in ids {
            self.asked.remove(&id);
            if let Some(net) = &self.net {
                net.say(ToNet::Stop { id });
            }
        }
        if let Some(net) = &self.net {
            net.say(ToNet::Gone { page: self.tabs[at].load });
        }
        let tab = &mut self.tabs[at];
        if let Some(e) = tab.history.get_mut(tab.at) {
            e.scroll = tab.scroll.1;
        }
    }
    /// Go to an address, and forget what was ahead in the history.
    pub fn go(&mut self, at: usize, url: Url) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        // A place in the page that is there already.
        if let (Some(now), Some(name)) = (tab.url(), &url.fragment) {
            if now.bare() == url.bare() && !tab.gone && tab.page.is_some() {
                let name = name.clone();
                if tab.url() != Some(&url) {
                    tab.step(url, None);
                }
                if let Some(p) = &tab.page {
                    p.say(ToPage::Anchor { name });
                }
                return;
            }
        }
        self.leave(at);
        let tab = &mut self.tabs[at];
        if !tab.history.is_empty() {
            tab.history.truncate(tab.at + 1);
            tab.at += 1;
        }
        tab.history.push(Entry::new(url, String::new()));
        self.load(at, Mode::Usual, None);
    }
    /// A page sends somebody elsewhere. It goes where the web is, and to nothing of this computer that is not the
    /// page's own.
    fn send(&mut self, at: usize, url: &str, replace: bool, aside: bool, post: Option<(String, Bytes)>) {
        let (Some(url), Some(from)) = (Url::parse(url), self.tabs[at].url()) else { return };
        let may = match &*url.scheme {
            "http" | "https" => true,
            "file" | "data" => from.scheme == "file",
            _ => false,
        };
        if !may {
            return;
        }
        if aside {
            // Only who just did something in a page gets another one from it.
            if self.tabs[at].acted.is_some_and(|a| a.elapsed() < Duration::from_secs(5)) {
                self.tabs[at].acted = None;
                let shown = self.shown;
                self.shown = at;
                self.open(Some(url), at == shown);
                if at != shown {
                    self.shown = shown + usize::from(shown > at);
                }
            }
            return;
        }
        if replace || post.is_some() && self.tabs[at].url().is_none() {
            self.leave(at);
            let tab = &mut self.tabs[at];
            if let Some(e) = tab.history.get_mut(tab.at) {
                *e = Entry::new(url, String::new());
            }
            tab.post = post;
            return self.load(at, Mode::Usual, None);
        }
        if post.is_none() {
            return self.go(at, url);
        }
        self.leave(at);
        let tab = &mut self.tabs[at];
        tab.history.truncate(tab.at + 1);
        tab.history.push(Entry::new(url, String::new()));
        tab.at += 1;
        tab.post = post;
        self.load(at, Mode::Usual, None);
    }
    /// Go this far in the history.
    pub fn travel(&mut self, at: usize, by: isize) {
        let Some(tab) = self.tabs.get(at) else { return };
        let Some(to) = tab.at.checked_add_signed(by).filter(|t| *t < tab.history.len()) else { return };
        // Another step of the page that is there.
        if tab.history[to].load == tab.load && tab.page.is_some() && !tab.gone {
            let tab = &mut self.tabs[at];
            if let Some(e) = tab.history.get_mut(tab.at) {
                e.scroll = tab.scroll.1;
            }
            tab.at = to;
            let (step, scroll) = (tab.history[to].step, tab.history[to].scroll);
            tab.tell(ToPage::Step { at: step });
            self.scroll_to(at, scroll);
            return;
        }
        self.leave(at);
        self.tabs[at].at = to;
        let scroll = self.tabs[at].history[to].scroll;
        self.load(at, Mode::Back, Some(scroll));
    }
    pub fn reload(&mut self, at: usize) {
        if self.tabs.get(at).is_some_and(|t| t.url().is_some()) {
            self.leave(at);
            let scroll = self.tabs[at].scroll.1;
            self.load(at, Mode::Reload, Some(scroll));
        }
    }
    pub fn stop(&mut self, at: usize) {
        if at < self.tabs.len() {
            let ids: Vec<(u32, u32)> = self.tabs[at].asked.iter().map(|a| (*a.0, *a.1)).collect();
            self.leave(at);
            let tab = &mut self.tabs[at];
            tab.loading = false;
            for (_, id) in ids {
                if let Some(p) = &tab.page {
                    p.say(ToPage::End { id, error: Some("You stopped this page\nIt was still on its way.".into()) });
                }
            }
        }
    }

    fn view(&self, zoom: f32) -> View {
        View { w: self.size.0 / zoom, h: self.size.1 / zoom, scale: self.scale * zoom, dark: self.dark }
    }
    fn load(&mut self, at: usize, mode: Mode, scroll: Option<f32>) {
        self.prepare();
        let Some((load, page)) = self.spare.take() else { return };
        let view = self.view(self.tabs[at].zoom);
        let tab = &mut self.tabs[at];
        let Some(url) = tab.url().cloned() else { return };
        page.say(ToPage::History { before: tab.at as u32 });
        page.say(ToPage::Open { url: url.to_string(), view });
        if let Some(e) = tab.history.get_mut(tab.at) {
            (e.load, e.step) = (load, 0);
        }
        (tab.hears, tab.seen, tab.acted) = (Hears::default(), None, None);
        tab.cursor.clear();
        // The page before stays on the screen until this one has something to show.
        (tab.page, tab.load) = (Some(page), load);
        (tab.old, tab.loading, tab.gone) = (true, true, false);
        (tab.mode, tab.wanted) = (mode, scroll.filter(|s| *s > 0.0));
        tab.title = String::new();
        tab.times = Times { began: Some(Instant::now()), ..Times::default() };
        tab.told = 0.0;
        self.prepare();
        self.tell_seen();
    }
    /// Each page knows whether somebody looks at it.
    pub fn tell_seen(&mut self) {
        let (shown, focused) = (self.shown, self.focused);
        for (n, t) in self.tabs.iter_mut().enumerate() {
            let now = (n == shown, n == shown && focused);
            if t.seen != Some(now) {
                t.seen = Some(now);
                t.tell(ToPage::Seen { shown: now.0, focus: now.1 });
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
            if !matches!(m, ToPage::Pointer { what: breener_page::scene::Move::Move | breener_page::scene::Move::Leave, .. } | ToPage::Wheel { .. }) {
                t.acted = Some(Instant::now());
            }
            t.tell(m);
        }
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
        if let Some(p) = &tab.page {
            p.say(ToPage::View { view: self.view(tab.zoom) });
        }
    }
    pub fn zoom(&mut self, at: usize, zoom: f32) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        let zoom = zoom.clamp(0.3, 5.0);
        // What is at the top stays there as well as one can say.
        let part = tab.scroll.1 / tab.scene.h.max(1.0);
        tab.wanted = None;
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
        if let Some(p) = self.tab().and_then(|t| t.page.as_ref()) {
            p.say(ToPage::Press { what });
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
        if (y - tab.told).abs() > if tab.hears.pointer { 0.0 } else { room.1 / 4.0 } {
            tab.told = y;
            tab.tell(ToPage::Scroll { x: tab.scroll.0, y });
        }
        moved
    }
    /// Scroll a part of a page that does so by itself.
    pub fn scroll_part(&mut self, at: usize, id: u32, to: (f32, f32)) {
        let Some(tab) = self.tabs.get_mut(at) else { return };
        tab.scrollers.insert(id, to);
        if tab.hears.pointer {
            tab.tell(ToPage::Part { id, to });
        }
    }
    pub fn scroll_across(&mut self, at: usize, x: f32) -> bool {
        let room = self.room(at);
        let Some(tab) = self.tabs.get_mut(at) else { return false };
        let x = x.clamp(0.0, (tab.scene.w - room.0).max(0.0));
        let moved = std::mem::replace(&mut tab.scroll.0, x) != x;
        if moved && tab.hears.pointer {
            tab.tell(ToPage::Scroll { x, y: tab.scroll.1 });
        }
        moved
    }

    /// Take all news, and say whether the tab that is seen looks different, or the row of tabs does.
    pub fn listen(&mut self) -> bool {
        let mut changed = false;
        for news in self.inbox.take(&mut self.hear) {
            changed |= self.hear(news);
        }
        changed
    }
    fn of_load(&self, load: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.load == load)
    }
    fn hear(&mut self, news: News) -> bool {
        match news {
            News::Net(m) => {
                let id = match &m {
                    FromNet::Head { id, .. } | FromNet::Body { id, .. } | FromNet::End { id, .. } => *id,
                };
                let Some(at) = self.asked.get(&id).and_then(|l| self.of_load(*l)) else { return false };
                let tab = &mut self.tabs[at];
                let Some(own) = tab.asked.get(&id).copied() else { return false };
                let (to, ended) = match m {
                    FromNet::Head { url, status, kind, headers, .. } => {
                        if own == 0 {
                            // The address line says where the page is from in the end.
                            if let (Some(u), Some(e)) = (Url::parse(&url), tab.history.get_mut(tab.at)) {
                                let fragment = u.fragment.clone().or(e.url.fragment.take());
                                e.url = Url { fragment, ..u };
                            }
                        }
                        (ToPage::Head { id: own, url, status, kind, headers }, false)
                    }
                    FromNet::Body { part, .. } => (ToPage::Body { id: own, part }, false),
                    FromNet::End { error, .. } => (ToPage::End { id: own, error }, true),
                };
                let changed = matches!(to, ToPage::Head { id: 0, .. });
                if let Some(p) = &tab.page {
                    p.say(to);
                }
                if ended {
                    tab.asked.remove(&id);
                    self.asked.remove(&id);
                }
                changed
            }
            News::NetGone => {
                self.net = None;
                let all: Vec<(u32, u64)> = self.asked.drain().collect();
                for (id, load) in all {
                    let Some(at) = self.of_load(load) else { continue };
                    let tab = &mut self.tabs[at];
                    if let (Some(own), Some(p)) = (tab.asked.remove(&id), &tab.page) {
                        p.say(ToPage::End { id: own, error: Some("The network stopped\nThe part of Breener that talks to the network ended. Load the page again to start it anew.".into()) });
                    }
                }
                false
            }
            News::File(load, id, read) => {
                let Some(tab) = self.of_load(load).map(|at| &self.tabs[at]) else { return false };
                let (Some(p), Some(url)) = (&tab.page, tab.url()) else { return false };
                match read {
                    Ok(bytes) => {
                        let kind = if id == 0 { kind_of(&url.path).to_owned() } else { String::new() };
                        p.say(ToPage::Head { id, url: if id == 0 { url.to_string() } else { String::new() }, status: 200, kind, headers: Vec::new() });
                        p.say(ToPage::Body { id, part: Bytes(bytes) });
                        p.say(ToPage::End { id, error: None });
                    }
                    Err(e) => p.say(ToPage::End { id, error: Some(format!("This file cannot be read\n{e}.")) }),
                }
                false
            }
            News::PageGone(load) => {
                if self.spare.as_ref().is_some_and(|s| s.0 == load) {
                    self.spare = None;
                }
                let Some(at) = self.of_load(load) else { return false };
                self.leave(at);
                let tab = &mut self.tabs[at];
                tab.page = None;
                (tab.gone, tab.loading) = (true, false);
                at == self.shown
            }
            News::Page(load, m) => {
                let Some(at) = self.of_load(load) else {
                    // The one that waits asks for fonts before it has a page.
                    return false;
                };
                self.hear_page(at, m)
            }
        }
    }
    fn hear_page(&mut self, at: usize, m: FromPage) -> bool {
        let shown = at == self.shown;
        match m {
            FromPage::Fetch { id, url, what, how } => {
                self.fetch(at, id, &url, &what, how);
                false
            }
            FromPage::Stop { id } => {
                let ask = self.tabs[at].asked.iter().find(|a| *a.1 == id).map(|a| *a.0);
                if let (Some(ask), Some(net)) = (ask, &self.net) {
                    self.tabs[at].asked.remove(&ask);
                    self.asked.remove(&ask);
                    net.say(ToNet::Stop { id: ask });
                }
                false
            }
            FromPage::Hears { pointer, field, wheel } => {
                self.tabs[at].hears = Hears { pointer, field, wheel };
                false
            }
            FromPage::Go { url, replace, aside, post } => {
                self.send(at, &url, replace, aside, post);
                true
            }
            FromPage::Travel { by: 0 } => {
                self.reload(at);
                true
            }
            FromPage::Travel { by } => {
                self.travel(at, by as isize);
                true
            }
            FromPage::Address { url, replace, step } => {
                let tab = &mut self.tabs[at];
                if let (Some(to), Some(now)) = (Url::parse(&url), tab.url()) {
                    let web = Origin::of(&to).is(&Origin::of(now));
                    if web || to.scheme == now.scheme && to.host == now.host && to.path == now.path {
                        tab.step(to, Some(step).filter(|_| !replace || tab.history.get(tab.at).is_some_and(|e| e.step == step)).map(|s| (s, replace)));
                    }
                }
                true
            }
            FromPage::Say { text } => {
                if let Some(path) = &self.options.console {
                    use std::io::Write;
                    let to = std::fs::OpenOptions::new().create(true).append(true).open(path);
                    if let Ok(mut f) = to {
                        let url = self.tabs[at].url().map(|u| u.to_string().chars().take(200).collect::<String>()).unwrap_or_default();
                        let _ = writeln!(f, "{url}\t{}", text.replace('\n', "\n\t"));
                    }
                }
                false
            }
            FromPage::PartTo { id, to } => {
                self.tabs[at].scrollers.insert(id, to);
                shown
            }
            FromPage::Cursor { name } => {
                self.tabs[at].cursor = name;
                false
            }
            FromPage::Taken { key, taken } => {
                if shown {
                    self.said.push_back(if key { Said::Key(taken) } else { Said::Wheel(taken) });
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
                if shown {
                    self.said.push_back(Said::Copy(text));
                }
                shown
            }
            FromPage::Font { number, part: Some((from, len)) } => {
                let bytes = paths(usize::from(number)).iter().find_map(|p| part(p, from, len));
                if let Some(p) = &self.tabs[at].page {
                    p.say(ToPage::Font { number, bytes: bytes.map(Bytes) });
                }
                false
            }
            FromPage::Font { number, part: None } => {
                let bytes = self.fonts.entry(number).or_insert_with(|| {
                    paths(usize::from(number)).iter().find_map(|p| std::fs::read(p).ok()).map(Rc::new)
                }).clone();
                if let Some(p) = &self.tabs[at].page {
                    p.say(ToPage::Font { number, bytes: bytes.map(|b| Bytes(b.to_vec())) });
                }
                false
            }
            FromPage::OwnFont { number, bytes } => {
                self.fresh(at);
                self.tabs[at].brush.own_font(number, bytes.0);
                false
            }
            FromPage::Title { text } => {
                let tab = &mut self.tabs[at];
                if let Some(e) = tab.history.get_mut(tab.at) {
                    e.title.clone_from(&text);
                }
                tab.title = text;
                true
            }
            FromPage::Scene { scene } => {
                self.fresh(at);
                let tab = &mut self.tabs[at];
                let since = tab.times.began.map(|b| b.elapsed());
                if tab.times.first.is_none() && scene.items.iter().any(|i| matches!(i, Item::Text { .. })) {
                    tab.times.first = since;
                }
                if scene.done && tab.times.whole.is_none() {
                    tab.times.whole = since;
                }
                tab.loading = !scene.done;
                tab.scene = Rc::new(scene);
                tab.turn += 1;
                if let Some(y) = tab.wanted {
                    let fits = tab.scene.h >= y + self.size.1 / tab.zoom;
                    if fits || tab.scene.done {
                        tab.wanted = None;
                    }
                    self.scroll_to(at, y);
                } else {
                    let y = tab.scroll.1;
                    self.scroll_to(at, y);
                }
                shown
            }
            FromPage::Picture { id, w, h, pixels, .. } => {
                self.fresh(at);
                self.tabs[at].brush.picture(id, w, h, pixels.0, shown);
                shown
            }
            FromPage::Forget { id } => {
                self.tabs[at].brush.forget(id);
                false
            }
            FromPage::ScrollTo { x, y } => {
                let room = self.room(at);
                let tab = &mut self.tabs[at];
                // The page can be longer already than what was drawn of it.
                if x.is_some() && y > tab.scene.h - room.1 && !tab.scene.done {
                    tab.wanted = Some(y);
                }
                if let Some(x) = x {
                    self.scroll_across(at, x);
                    self.scroll_to(at, y);
                } else if tab.wanted.is_none() {
                    self.scroll_to(at, y);
                }
                shown
            }
            FromPage::Times { parts } => {
                self.tabs[at].times.parts = parts;
                false
            }
        }
    }
    /// The first thing of a new page: what the one before had goes away.
    fn fresh(&mut self, at: usize) {
        let tab = &mut self.tabs[at];
        if std::mem::take(&mut tab.old) {
            tab.brush.clear();
            tab.scrollers.clear();
            tab.scroll = (0.0, 0.0);
        }
    }

    /// A page asks for a file. It gets what any page may have from the network, and files of this computer only if
    /// it is one itself. What one of another origin may be for it is for the network's process to say.
    fn fetch(&mut self, at: usize, id: u32, text: &str, what: &Want, how: Option<How>) {
        let tab = &self.tabs[at];
        let load = tab.load;
        let refuse = |why: &str| {
            if let Some(p) = &tab.page {
                p.say(ToPage::End { id, error: Some(why.to_owned()) });
            }
        };
        let (Some(url), Some(top)) = (Url::parse(text), tab.url()) else { return refuse("This is not an address\nBreener cannot read it.") };
        // The first request is for the page itself, which the window chose.
        if id == 0 && url.bare() != top.bare() {
            return refuse("The page asked for another one\nThat is for you to do.");
        }
        if url.scheme == "file" {
            if matches!(what, Want::Data) {
                return refuse("A script asked for a file of this computer\nIt does not get it.");
            }
            if top.scheme != "file" {
                return refuse("This page asked for a file of this computer\nIt does not get it.");
            }
            let path = PathBuf::from(String::from_utf8_lossy(&breener_url::unescape(&url.path)).into_owned());
            let inbox = self.inbox.clone();
            std::thread::spawn(move || inbox.put(News::File(load, id, std::fs::read(path))));
            return;
        }
        let by = For { page: load, url: top.to_string(), opens: id == 0, runs: matches!(what, Want::Script), reads: matches!(what, Want::Data) };
        let rank = match what {
            Want::Document => 0,
            Want::Style | Want::Script => 1,
            Want::Font | Want::Data => 2,
            Want::Picture => 3,
        };
        let plain = |mode: &str| breener_net::How { method: "GET".into(), headers: vec![], body: None, mode: mode.into(), credentials: "same-origin".into(), redirect: "follow".into() };
        let how = match (how, what) {
            (_, Want::Document) => plain("navigate"),
            (Some(h), Want::Script | Want::Data) => breener_net::How { method: h.method, headers: h.headers, body: h.body, mode: h.mode, credentials: h.credentials, redirect: h.redirect },
            (_, Want::Font) => plain("cors"),
            _ => plain("no-cors"),
        };
        let how = match self.tabs[at].post.take().filter(|_| id == 0) {
            Some((kind, body)) => breener_net::How { method: "POST".into(), headers: vec![("content-type".into(), kind)], body: Some(body), ..how },
            None => how,
        };
        let mode = self.tabs[at].mode.clone();
        self.last_ask += 1;
        let ask = self.last_ask;
        self.asked.insert(ask, load);
        self.tabs[at].asked.insert(ask, id);
        let url = url.to_string();
        if let Some(net) = self.net() {
            net.say(ToNet::Get { id: ask, url, by, how, rank, mode });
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
