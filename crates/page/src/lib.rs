//! A page from its first byte to what is drawn. It runs in a process of its own, opens no file and no connection,
//! and has only its two pipes: what it needs it asks the window for.


pub use breener_wire as wire;

/// How many bytes one picture can have on its way to the window.
pub const PICTURE: usize = 96 << 20;
/// How many fonts a page can bring, and how large they are together.
const FONTS: usize = 64;
const FONT_BYTES: usize = 48 << 20;
/// How much memory the list of a page can take in the window. What is more is left out at its end.
pub(crate) const LIST: usize = 96 << 20;

pub use breener_text::catalog::paths;
mod after;
mod easel;
mod gallery;
mod hit;
mod input;
mod press;
pub mod paint;
pub mod scene;
pub mod sight;
pub mod twin;

use breener_dom::{a, Document, NodeId, Quirks};
use breener_html::encoding::{Decoder, Encoding};
use breener_html::{Parser, Stop};
use breener_script::{Ask, Engine, LoadKind, Pause, World};
use breener_text::{unpack, Fonts};
use breener_url::Url;
use scene::{FromPage, How, Scene, ToPage, Want};
use sight::{Loaded, Sight};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use wire::Bytes;

fn how_of(l: &breener_script::Load) -> How {
    How {
        method: l.method.clone(), headers: l.headers.clone(), body: l.body.clone().map(Bytes), mode: l.mode.clone(), credentials: l.credentials.clone(),
        redirect: l.redirect.clone(), referrer: l.referrer.clone(), policy: l.policy.clone(),
    }
}

/// The two ends of the talk with the window.
pub struct Line {
    from: Receiver<ToPage>,
    to: Box<dyn FnMut(FromPage)>,
    /// What came while something else was waited for.
    held: VecDeque<ToPage>,
    /// How long it took until the window had what was said, which is no work of the page.
    saying: Duration,
}
impl Line {
    fn say(&mut self, m: FromPage) {
        let start = Instant::now();
        (self.to)(m);
        self.saying += start.elapsed();
    }
    /// Ask for something and do nothing else until it is there.
    fn wait_for(&mut self, id: u32, l: &breener_script::Load, patience: Duration) -> breener_script::Loaded {
        let failed = |why: &str| breener_script::Loaded { error: Some(why.into()), ..Default::default() };
        let Some(url) = Url::parse(&l.url) else { return failed("this is no address") };
        self.say(FromPage::Fetch { id, url: url.bare().to_string(), what: Want::Data, how: Some(how_of(l)) });
        let mut r = Request { key: l.url.as_str().into(), url, what: Want::Data, kind: String::new(), status: 0, headers: vec![], bytes: Vec::new(), load: None };
        let end = Instant::now() + patience;
        loop {
            match self.from.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(ToPage::Head { id: n, url, status, kind, headers }) if n == id => {
                    (r.status, r.kind, r.headers) = (status, kind, headers);
                    r.url = Url::parse(&url).unwrap_or(r.url);
                }
                Ok(ToPage::Body { id: n, part }) if n == id => r.bytes.extend_from_slice(&part.0),
                Ok(ToPage::End { id: n, error }) if n == id => return r.loaded(error),
                Ok(other) => self.held.push_back(other),
                Err(_) => {
                    self.say(FromPage::Stop { id });
                    return failed("timeout");
                }
            }
        }
    }
    fn font(&mut self, number: u16, part: Option<(u32, u32)>) -> Option<Vec<u8>> {
        (self.to)(FromPage::Font { number, part });
        loop {
            match self.from.recv().ok()? {
                ToPage::Font { number: n, bytes } if n == number => return bytes.map(|b| b.0),
                other => self.held.push_back(other),
            }
        }
    }
}

enum Body {
    /// The bytes until it is known what they are.
    Unread(Vec<u8>),
    Reading(Box<Parser>, Box<Decoder>),
    Done,
}
struct Request {
    /// The address as the page has it, and the one that the file came from in the end.
    key: Rc<str>,
    url: Url,
    what: Want,
    kind: String,
    status: u16,
    headers: Vec<(String, String)>,
    bytes: Vec<u8>,
    /// The number that the scripts know it by.
    load: Option<u32>,
}
impl Request {
    /// The same for a script.
    fn loaded(self, error: Option<String>) -> breener_script::Loaded {
        let get = |name: &str| self.headers.iter().find(|h| h.0 == name).map(|h| h.1.clone());
        breener_script::Loaded {
            url: self.url.to_string(),
            status: self.status,
            status_text: get(":text").unwrap_or_default(),
            kind: get(":type").unwrap_or_else(|| "basic".into()),
            headers: self.headers.into_iter().filter(|h| !h.0.starts_with(':')).collect(),
            body: self.bytes,
            error,
        }
    }
}

/// What a page is made with.
#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Scripts do not run, as if the page had none.
    pub quiet: bool,
    /// Write down which names scripts ask for in vain.
    pub missing: bool,
}

pub struct Page {
    line: Rc<RefCell<Line>>,
    options: Options,
    w: Rc<World>,
    engine: Option<Engine>,
    sight: Rc<Sight>,
    url: Url,
    body: Body,
    /// The parser waits for a script.
    stopped: bool,
    kind: String,
    charset: Option<String>,
    /// The encoding of the page, which its sheets have too when nothing else is said of them.
    encoding: Option<Encoding>,
    requests: HashMap<u32, Request>,
    last: Rc<Cell<u32>>,
    title: String,
    anchor: Option<String>,
    repaint: bool,
    first: Option<Instant>,
    shown: Option<Instant>,
    framed: Option<Instant>,
    took: Duration,
    /// The `load` of the page happened.
    complete: bool,
    /// Whether the window knows that all of it is there.
    ended: bool,
    /// Whether the log says already what it waits for.
    explained: bool,
    hand: input::Hand,
    told: Option<(bool, bool, bool, bool)>,
    /// When the functions that wait for their time ran last.
    timed: Instant,
    /// How often a script went on for too long.
    overran: u32,
    /// How many fonts the window has from this page, and their bytes.
    sent_fonts: (usize, usize),
    /// The images that wait for the picture of an address that a script gave them.
    images: HashMap<Rc<str>, Vec<(NodeId, breener_script::Handle)>>,
    /// The addresses in the scene that the window has, and what they were made with.
    sent: Option<(Vec<std::sync::Arc<str>>, Url)>,
}

const MAIN: u32 = 0;
/// How many nodes the text of a page can make. What comes after them is left out.
const NODES: usize = 1_000_000;
/// How long a page waits for its sheets before it shows itself without them.
const PATIENCE: Duration = Duration::from_secs(4);
/// The time of one picture.
const FRAME: Duration = Duration::from_millis(16);
/// How often functions that wait for their time run in a page that nobody sees.
const AWAY: Duration = Duration::from_secs(1);

/// Run a page until the window hangs up.
pub fn run(from: Receiver<ToPage>, to: Box<dyn FnMut(FromPage)>, options: Options) {
    let line = Rc::new(RefCell::new(Line { from, to, held: VecDeque::new(), saying: Duration::ZERO }));
    let other = line.clone();
    let fonts = Fonts::new(1.0, Box::new(move |n, part| other.borrow_mut().font(u16::try_from(n).ok()?, part)));
    let w = Rc::new(World::new());
    let sight = Rc::new(Sight::new(w.clone(), fonts));
    *w.show.borrow_mut() = Some(sight.clone());
    let last = Rc::new(Cell::new(0));
    let (ends, count) = (line.clone(), last.clone());
    *w.waiter.borrow_mut() = Some(Rc::new(move |l: &breener_script::Load, patience: Duration| {
        count.set(count.get() + 1);
        ends.borrow_mut().wait_for(count.get(), l, patience)
    }));
    let mut p = Page {
        line,
        options,
        url: w.url(),
        w,
        engine: None,
        sight,
        body: Body::Unread(Vec::new()),
        stopped: false,
        kind: String::new(),
        charset: None,
        encoding: None,
        requests: HashMap::new(),
        last,
        title: String::new(),
        anchor: None,
        repaint: false,
        first: None,
        shown: None,
        framed: None,
        took: Duration::ZERO,
        complete: false,
        ended: false,
        explained: false,
        hand: input::Hand::default(),
        told: None,
        timed: Instant::now(),
        overran: 0,
        sent_fonts: (0, 0),
        images: HashMap::new(),
        sent: None,
    };
    // While nobody has a page for this process yet, the engine is made for it.
    let early = p.line.borrow().from.recv_timeout(Duration::from_millis(30));
    match early {
        Ok(m) => p.hear(m),
        Err(RecvTimeoutError::Timeout) => drop(p.engine()),
        Err(RecvTimeoutError::Disconnected) => return,
    }
    loop {
        let held = p.line.borrow_mut().held.pop_front();
        let message = match held {
            Some(m) => Some(m),
            None => {
                let wait = p.wait();
                let line = p.line.borrow();
                match wait {
                    None => match line.from.recv() {
                        Ok(m) => Some(m),
                        Err(_) => return,
                    },
                    Some(time) => match line.from.recv_timeout(time) {
                        Ok(m) => Some(m),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    },
                }
            }
        };
        match message {
            Some(m) => {
                let m = p.last_of(m);
                p.hear(m);
                // Nobody who keeps talking keeps the page from its work.
                if p.wait() == Some(Duration::ZERO) {
                    p.work();
                }
            }
            None => p.work(),
        }
        p.drain();
    }
}

fn charset_of(kind: &str) -> Option<String> {
    let at = kind.to_ascii_lowercase().find("charset=")?;
    Some(kind[at + 8..].split(';').next()?.trim().trim_matches(['"', '\'']).to_owned())
}
fn is_xml(kind: &str) -> bool {
    matches!(kind, "application/xhtml+xml" | "application/xml" | "text/xml")
}
/// The encoding that the first line of an XML file names, or UTF-8.
fn xml_encoding(bytes: &[u8]) -> Encoding {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).into_owned();
    let own = head.strip_prefix("<?xml").and_then(|h| h.split("?>").next()?.split_once("encoding")).map(|p| p.1.trim_start_matches([' ', '=']));
    let name = own.and_then(|o| o.split(['"', '\'']).nth(1)).unwrap_or("utf-8");
    Encoding::of(name).unwrap_or(Encoding::Utf8)
}
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

impl Page {
    fn say(&self, m: FromPage) {
        self.line.borrow_mut().say(m);
    }
    /// The engine, if scripts may run.
    fn engine(&mut self) -> Option<&mut Engine> {
        if self.options.quiet {
            return None;
        }
        if self.engine.is_none() {
            let mut e = Engine::new(self.w.clone());
            if self.options.missing {
                e.log_missing();
            }
            self.w.scripts.borrow_mut().parsing = !matches!(self.body, Body::Done);
            self.engine = Some(e);
        }
        self.engine.as_mut()
    }
    /// The engine, if the page has anything for it.
    fn running(&mut self) -> Option<&mut Engine> {
        self.engine.as_mut().filter(|_| self.hand.scripts)
    }
    /// Of many moves of the pointer, or of the page, that wait already, only the last one counts.
    fn last_of(&self, m: ToPage) -> ToPage {
        let moves = |m: &ToPage| match m {
            ToPage::Pointer { what: scene::Move::Move, buttons, .. } => Some(u32::from(*buttons)),
            ToPage::Scroll { .. } => Some(1000),
            _ => None,
        };
        let mut m = m;
        let mut line = self.line.borrow_mut();
        while let Some(kind) = moves(&m).filter(|_| line.held.is_empty()) {
            match line.from.try_recv() {
                Ok(next) if moves(&next) == Some(kind) => m = next,
                Ok(next) => line.held.push_back(next),
                Err(_) => break,
            }
        }
        m
    }
    fn is_done(&self) -> bool {
        matches!(self.body, Body::Done)
    }

    /// How long there is nothing to do. None for as long as nobody says anything.
    fn wait(&self) -> Option<Duration> {
        if self.repaint {
            return Some(Duration::ZERO);
        }
        let away = self.is_away();
        let mut out = self.engine.as_ref().filter(|_| self.hand.scripts).and_then(|e| {
            let due = e.due()?;
            Some(if away && !e.has_tasks() { due.max(AWAY.saturating_sub(self.timed.elapsed())) } else { due })
        });
        let mut soon = |d: Duration| out = Some(out.map_or(d, |o| o.min(d)));
        let frame = self.framed.map_or(Duration::ZERO, |f| FRAME.saturating_sub(f.elapsed()));
        let first = self.first?;
        if self.sight.is_stale() && self.shown.is_none() && self.blocked() {
            soon(PATIENCE.saturating_sub(first.elapsed()));
        } else if self.sight.is_stale() && !away {
            let rest = self.rest();
            soon(self.shown.map_or(Duration::ZERO, |s| rest.saturating_sub(s.elapsed())).max(frame));
        }
        if self.engine.as_ref().is_some_and(|e| self.hand.scripts && (e.wants_frame() || e.has_before())) && self.shown.is_some() && !away {
            soon(frame);
        }
        if self.can_complete() {
            soon(Duration::ZERO);
        }
        out
    }
    /// How long the page is not laid out again. While more of it is on its way, most of the time goes to reading it,
    /// and when the last of it is there nothing is left to wait for.
    fn rest(&self) -> Duration {
        if self.complete {
            self.took / 4
        } else if !self.is_done() {
            (self.took * 2).min(Duration::from_secs(1))
        } else if self.requests.values().all(|r| matches!(r.what, Want::Data)) {
            Duration::ZERO
        } else {
            (self.took / 2).min(Duration::from_secs(1))
        }
    }
    /// Whether the page is there and nobody sees it. Its time passes in steps then, and it is not drawn.
    fn is_away(&self) -> bool {
        self.complete && self.w.hidden.get()
    }
    /// Whether it is too early for the first picture. An empty one would make the next one wait.
    fn blocked(&self) -> bool {
        self.shown.is_none() && (matches!(self.body, Body::Unread(_)) || self.first.is_some_and(|f| f.elapsed() < PATIENCE) && self.sight.look.borrow().waits_for_sheets())
    }

    fn fetch(&mut self, url: Url, what: Want) {
        let key: Rc<str> = url.to_string().into();
        if let Some((kind, bytes)) = url.data() {
            let r = Request { key, url, what, kind, status: 200, headers: vec![], bytes, load: None };
            return self.arrived(r, None);
        }
        self.last.set(self.last.get() + 1);
        let how = scene::How {
            method: "GET".into(), headers: vec![], body: None, mode: String::new(), credentials: String::new(), redirect: String::new(), referrer: String::new(),
            policy: self.w.referrer_policy(),
        };
        self.say(FromPage::Fetch { id: self.last.get(), url: url.bare().to_string(), what: what.clone(), how: Some(how) });
        self.requests.insert(self.last.get(), Request { key, url, what, kind: String::new(), status: 0, headers: vec![], bytes: Vec::new(), load: None });
    }
    /// Get what the scripts ask for.
    fn load(&mut self, l: breener_script::Load) {
        let what = if l.what == LoadKind::Fetch { Want::Data } else { Want::Script };
        let Some(url) = Url::parse(&l.url) else { return };
        let key: Rc<str> = l.url.as_str().into();
        if let Some((kind, bytes)) = url.data() {
            let headers = vec![("content-type".to_owned(), kind.clone()), (":type".to_owned(), "basic".to_owned())];
            let r = Request { key, url, what, kind, status: 200, headers, bytes, load: Some(l.id) };
            return self.arrived(r, None);
        }
        self.last.set(self.last.get() + 1);
        self.say(FromPage::Fetch { id: self.last.get(), url: url.bare().to_string(), what: what.clone(), how: Some(how_of(&l)) });
        self.requests.insert(self.last.get(), Request { key, url, what, kind: String::new(), status: 0, headers: vec![], bytes: Vec::new(), load: Some(l.id) });
    }

    fn hear(&mut self, m: ToPage) {
        match m {
            ToPage::Open { url, view } => {
                let Some(url) = Url::parse(&url) else { return };
                self.anchor = url.fragment.clone();
                self.set_url(&url);
                {
                    let mut look = self.sight.look.borrow_mut();
                    look.fonts.set_scale(view.scale);
                    look.view = view;
                }
                self.near();
                self.first = None;
                if let Some((kind, bytes)) = url.data() {
                    self.head(&url.to_string(), 200, kind, &[]);
                    self.feed(&bytes);
                    return self.end(None);
                }
                self.say(FromPage::Fetch { id: MAIN, url: url.bare().to_string(), what: Want::Document, how: None });
            }
            ToPage::View { view } => {
                let changed = {
                    let mut look = self.sight.look.borrow_mut();
                    let changed = look.view != view;
                    look.fonts.set_scale(view.scale);
                    (look.stale, look.scans) = (look.stale | changed, look.scans | changed);
                    look.view = view;
                    changed
                };
                self.near();
                if changed {
                    self.resized();
                }
            }
            ToPage::Scroll { x, y } => {
                let (was, view) = {
                    let mut look = self.sight.look.borrow_mut();
                    (std::mem::replace(&mut look.scroll, (x, y)), (look.view.w, look.view.h))
                };
                let (near, tight, seen) = {
                    let look = self.sight.look.borrow();
                    (look.pictures.near, look.pictures.tight, look.pictures.seen)
                };
                let (top, bottom) = near;
                let moved = tight && (y - seen.0).abs() > view.1 * 0.5;
                if moved || y - view.1 * 0.75 < top.max(0.0) && top > 0.0 || y + view.1 * 1.75 > bottom {
                    self.near();
                    self.repaint = true;
                }
                if was != (x, y) {
                    if let Some(e) = self.running() {
                        e.task(|cx| cx.soon_scrolled(None));
                    }
                }
            }
            ToPage::Head { id: MAIN, url, status, kind, headers } => self.head(&url, status, kind, &headers),
            ToPage::Body { id: MAIN, part } => self.feed(&part.0),
            ToPage::End { id: MAIN, error } => self.end(error),
            ToPage::Head { id, url, status, kind, headers } => {
                if let Some(r) = self.requests.get_mut(&id) {
                    (r.status, r.kind, r.headers) = (status, kind, headers);
                    r.url = Url::parse(&url).unwrap_or(r.url.clone());
                }
            }
            ToPage::Body { id, part } => {
                if let Some(r) = self.requests.get_mut(&id) {
                    r.bytes.extend_from_slice(&part.0);
                }
            }
            ToPage::End { id, error } => {
                if let Some(r) = self.requests.remove(&id) {
                    // Files go by the address that was asked for, wherever they came from.
                    self.arrived(r, error);
                }
            }
            ToPage::Font { .. } => {}
            ToPage::Press { what } => {
                let mut doc = self.w.doc.borrow_mut();
                let changed = doc.with_index(what).is_some_and(|n| press::press(&mut doc, n));
                drop(doc);
                self.sight.look.borrow_mut().stale |= changed;
            }
            ToPage::Anchor { name } => {
                let to = Url { fragment: Some(name.clone()), ..self.w.url() };
                match self.running() {
                    Some(e) => e.task(|cx| cx.to_fragment(to, false)),
                    None => self.set_url(&to),
                }
                // The window knows that already.
                self.w.asks.borrow_mut().retain(|a| !matches!(a, Ask::Address { .. }));
                self.anchor = Some(name);
                self.go_to_anchor();
            }
            other => self.input(other),
        }
    }
    fn set_url(&mut self, url: &Url) {
        self.url = url.clone();
        self.w.set_url(url.clone());
        *self.w.base.borrow_mut() = url.clone();
    }
    fn near(&mut self) {
        let mut look = self.sight.look.borrow_mut();
        let (y, h) = (look.scroll.1, look.view.h);
        look.pictures.seen = (y, y + h);
        look.pictures.near = (y - h * 1.5, y + h * 3.0);
    }

    fn head(&mut self, url: &str, _status: u16, kind: String, headers: &[(String, String)]) {
        if let Some(u) = Url::parse(url) {
            let fragment = self.url.fragment.clone();
            self.set_url(&Url { fragment: u.fragment.clone().or(fragment), ..u });
        }
        self.charset = charset_of(&kind);
        self.kind = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        for (name, value) in headers {
            match &*name.to_ascii_lowercase() {
                "content-security-policy" => self.w.scripts.borrow_mut().policy.add(value, &self.url),
                "referrer-policy" => value.split(',').for_each(|t| self.w.hear_policy(t)),
                "last-modified" => drop(self.w.modified.replace(value.clone())),
                _ => continue,
            };
        }
        self.first = Some(Instant::now());
    }
    fn feed(&mut self, bytes: &[u8]) {
        self.first.get_or_insert_with(Instant::now);
        match &mut self.body {
            Body::Unread(own) => {
                own.extend_from_slice(bytes);
                // As many as the standard looks at for what a page says of its own encoding. XML is read at its end.
                if own.len() >= 1024 && !is_xml(&self.kind) {
                    self.start();
                }
            }
            Body::Reading(p, d) => {
                let text = d.decode(bytes, false);
                if self.w.doc.borrow().count() < NODES {
                    p.add(&text);
                    self.pump();
                }
            }
            Body::Done => {}
        }
    }
    /// Take a whole document that no parser of HTML made.
    fn take(&mut self, doc: Document) {
        *self.w.doc.borrow_mut() = doc;
        self.body = Body::Done;
        self.read();
    }
    fn start(&mut self) {
        let Body::Unread(bytes) = &mut self.body else { return };
        let bytes = std::mem::take(bytes);
        let is_page = matches!(&*self.kind, "text/html" | "");
        let encoding = Encoding::sniff(&bytes, self.charset.as_deref());
        if self.kind.starts_with("image/") {
            let text = format!("<!doctype html><title>{0}</title><style>body{{margin:0;text-align:center}}img{{max-width:100%}}</style><img src=\"{0}\">", escaped(&self.url.to_string()).replace('"', "&quot;"));
            let bytes_url: Rc<str> = self.url.bare().to_string().into();
            self.sight.look.borrow().pictures.wanted.borrow_mut().retain(|u| *u != bytes_url);
            return self.take(breener_html::parse(&text));
        }
        if is_xml(&self.kind) {
            let encoding = if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) || self.charset.is_some() { encoding } else { xml_encoding(&bytes) };
            self.encoding = Some(encoding);
            self.w.encoding.set(encoding.title());
            let text = Decoder::new(encoding).decode(&bytes, true);
            let (doc, bad) = breener_html::xml::parse(&text);
            let is_known = doc.html().and_then(|h| doc.el(h)).is_some_and(|e| matches!(e.name, a::HTML | a::SVG));
            if is_known && (bad.is_none() || doc.body().is_some()) {
                return self.take(doc);
            }
        }
        self.sight.look.borrow_mut().scripts = !self.options.quiet;
        let mut parser = Parser::new(!self.options.quiet);
        if !is_page {
            parser.add("<!doctype html><meta name=color-scheme content='light dark'><style>pre{white-space:pre-wrap;overflow-wrap:anywhere}</style><plaintext>");
        }
        self.encoding = Some(encoding);
        self.w.encoding.set(encoding.title());
        let mut decoder = Decoder::new(encoding);
        parser.add(&decoder.decode(&bytes, false));
        self.body = Body::Reading(Box::new(parser), Box::new(decoder));
        self.pump();
    }
    fn end(&mut self, error: Option<String>) {
        if let Some(e) = error {
            let nothing = match &self.body {
                Body::Unread(b) => b.is_empty(),
                _ => false,
            };
            if nothing {
                self.broken(&e);
                return;
            }
        }
        if matches!(self.body, Body::Unread(_)) {
            self.start();
        }
        if let Body::Reading(p, d) = &mut self.body {
            p.add(&d.decode(&[], true));
            p.add_end();
            self.pump();
        }
    }
    /// Let the parser go on as far as it can, with the scripts that it meets.
    fn pump(&mut self) {
        loop {
            if self.stopped {
                return;
            }
            let Body::Reading(p, _) = &mut self.body else { return };
            let stop = {
                let mut doc = self.w.doc.borrow_mut();
                std::mem::swap(p.document_mut(), &mut *doc);
                let stop = p.go();
                std::mem::swap(p.document_mut(), &mut *doc);
                stop
            };
            if let Some(e) = self.running() {
                e.cx().after_parser();
            }
            match stop {
                Stop::More => {
                    let Body::Reading(p, _) = &mut self.body else { return };
                    if !p.is_held() {
                        return;
                    }
                    p.release();
                }
                Stop::Script(n) => {
                    if self.engine().is_none() {
                        continue;
                    }
                    if !self.hand.scripts && !is_script(&self.w.doc.borrow(), n) {
                        continue;
                    }
                    self.hand.scripts = true;
                    self.sight.scan();
                    let waits = self.sight.look.borrow().waits_for_sheets();
                    self.w.scripts.borrow_mut().sheets_wait = waits;
                    self.wanted();
                    let pause = self.engine().map(|e| e.parser_script(n));
                    self.stopped = pause == Some(Pause::Wait);
                    self.written();
                    self.drain();
                }
                Stop::End => {
                    self.body = Body::Done;
                    return self.read();
                }
            }
        }
    }
    /// What `document.write` gave comes before the rest of the text.
    fn written(&mut self) {
        let text = std::mem::take(&mut self.w.scripts.borrow_mut().written);
        if let (false, Body::Reading(p, _)) = (text.is_empty(), &mut self.body) {
            p.hold();
            p.write(&text);
        }
    }
    /// What the parser waited for may be there.
    fn resume(&mut self) {
        if !self.stopped {
            return;
        }
        let waits = self.sight.look.borrow().waits_for_sheets();
        self.w.scripts.borrow_mut().sheets_wait = waits;
        if self.engine.as_mut().is_some_and(|e| e.resume() == Pause::Go) {
            self.stopped = false;
            self.written();
            self.pump();
        }
    }
    /// The whole document was read.
    fn read(&mut self) {
        {
            let doc = self.w.doc.borrow();
            let root = doc.root();
            let html = !is_xml(&self.kind);
            let mut infos = self.w.infos.borrow_mut();
            if let Some(i) = infos.get_mut(&root) {
                (i.html, i.quirks) = (html, doc.quirks);
                if !self.kind.is_empty() {
                    i.kind = self.kind.as_str().into();
                }
            }
            let handlers = |n: NodeId| doc.el(n).is_some_and(|e| e.attrs.iter().any(|at| at.name.as_str().starts_with("on")) || e.name == a::SCRIPT && !html);
            self.hand.scripts |= !self.options.quiet && !self.hand.scripts && doc.all(root).any(handlers);
        }
        if !self.hand.scripts {
            self.w.ready.set(1);
            return;
        }
        let xml = is_xml(&self.kind);
        let waits = self.sight.look.borrow().waits_for_sheets();
        let Some(e) = self.engine() else { return };
        e.w.scripts.borrow_mut().sheets_wait = waits;
        if xml {
            let root = e.w.doc.borrow().root();
            e.task(|cx| cx.start_scripts(&[root]));
        }
        e.parsed();
    }
    /// The page that says what went wrong. Its first line is a title, and the rest is the reason.
    fn broken(&mut self, error: &str) {
        let (head, rest) = error.split_once('\n').unwrap_or(("This page did not come", error));
        let text = format!(
            "<!doctype html><meta name=color-scheme content='light dark'><title>{0}</title>\
             <style>body{{font:16px/1.5 sans-serif;max-width:34em;margin:15vh auto;padding:0 2em}}h1{{font-size:1.4em}}code{{overflow-wrap:anywhere;opacity:.7}}p{{margin:.8em 0}}</style>\
             <h1>{0}</h1><p>{1}</p><p><code>{2}</code></p>",
            escaped(head),
            escaped(rest).replace('\n', "</p><p>"),
            escaped(&self.url.to_string())
        );
        self.first = Some(Instant::now());
        self.take(breener_html::parse(&text));
    }

    fn arrived(&mut self, r: Request, error: Option<String>) {
        if let Some(load) = r.load {
            if let Some(e) = &mut self.engine {
                e.loaded(load, r.loaded(error));
            }
            return self.resume();
        }
        let good = error.is_none() && (200..300).contains(&r.status);
        let key = r.key;
        let mut look = self.sight.look.borrow_mut();
        match r.what {
            Want::Style => {
                // A page by the standards takes only what says that it is a sheet.
                let strict = self.w.doc.borrow().quirks != Quirks::Yes;
                let kind = r.kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
                let loaded = if good && (kind == "text/css" || kind.is_empty() || !strict && kind != "text/html") {
                    let encoding = Encoding::of_sheet(&r.bytes, charset_of(&r.kind).as_deref(), self.encoding);
                    let text = Decoder::new(encoding).decode(&r.bytes, true);
                    let base = r.url.clone();
                    let sheet = breener_css::parse(&text, &|u| base.join(u).map_or_else(String::new, |u| u.to_string()));
                    look.texts.insert(key.clone(), text.into());
                    Loaded::Here(Rc::new(sheet))
                } else {
                    Loaded::Failed
                };
                let good = matches!(loaded, Loaded::Here(_));
                look.sheets.insert(key.clone(), loaded);
                look.scans = true;
                drop(look);
                self.tell_link(&key, good);
                self.resume();
                let waits = self.sight.look.borrow().waits_for_sheets();
                self.w.scripts.borrow_mut().sheets_wait = waits;
                if let Some(e) = self.running().filter(|_| !waits) {
                    e.go();
                }
            }
            Want::Picture => {
                if good || error.is_none() && !r.bytes.is_empty() {
                    look.pictures.arrived(&key, r.bytes);
                } else {
                    look.pictures.failed(&key);
                }
                (look.stale, look.resized) = (true, true);
                drop(look);
                self.tell_picture(&key);
            }
            Want::Font => {
                drop(look);
                let bytes = if good { unpack(&r.bytes) } else { None };
                self.own_font(&key, bytes);
            }
            _ => {}
        }
    }
    /// Tell the elements of a sheet that it is there, or that it will not be.
    fn tell_link(&mut self, key: &str, good: bool) {
        self.tell(good, |w, doc, n| {
            let e = doc.el(n)?;
            (e.is(a::LINK) && w.base.borrow().join(e.attr(a::HREF)?)?.bare().to_string() == key).then_some(())
        });
    }
    fn tell_picture(&mut self, key: &str) {
        let good = self.sight.look.borrow().pictures.is_here(key);
        let window = { let look = self.sight.look.borrow(); (look.view.w, look.view.scale) };
        // Those to which a script gave it come first. One can have got another address since.
        let own = self.images.remove(key).unwrap_or_default();
        let others: HashSet<NodeId> = own.iter().map(|i| i.0).collect();
        let what = if good { "load" } else { "error" };
        let mut left = others.clone();
        let own = { let doc = self.w.doc.borrow(); own.into_iter().map(|(n, h)| (n, h, Some(what).filter(|_| left.remove(&n) && address_of(&self.w, &doc, n, window).is_some_and(|u| *u == *key)))).collect() };
        self.tell_images(own);
        self.tell(good, |w, doc, n| (doc.is(n, a::IMG) && !others.contains(&n) && *address_of(w, doc, n, window)? == *key).then_some(()));
    }
    /// Images to which a script gave an address: ask for what they want, wherever they are, and tell those whose picture is there already.
    fn see_images(&mut self) {
        if self.w.images.borrow().is_empty() || self.running().is_none() {
            return;
        }
        let mut told = vec![];
        {
            let mut look = self.sight.look.borrow_mut();
            let doc = self.w.doc.borrow();
            for (n, h) in self.w.images.take() {
                let lazy = doc.is_connected(n) && doc.el(n).is_some_and(|e| e.attr(breener_dom::Atom::new("loading")).is_some_and(|l| l.eq_ignore_ascii_case("lazy")));
                match address_of(&self.w, &doc, n, (look.view.w, look.view.scale)) {
                    Some(u) if look.pictures.is_here(&u) => told.push((n, h, Some("load"))),
                    Some(u) if look.pictures.has_failed(&u) => told.push((n, h, Some("error"))),
                    Some(u) if !lazy => {
                        look.pictures.want(&u);
                        self.images.entry(u).or_default().push((n, h));
                    }
                    // The box of one that can wait asks for it when somebody comes near.
                    _ => told.push((n, h, None)),
                }
            }
        }
        self.tell_images(told);
    }
    fn tell_images(&mut self, all: Vec<(NodeId, breener_script::Handle, Option<&'static str>)>) {
        let Some(e) = self.running() else { return };
        for (n, h, what) in all {
            e.task(|cx| {
                if let Some(what) = what {
                    cx.fire_plain(breener_script::events::Target::Node(n), what);
                }
                cx.vm.release(h);
            });
        }
    }
    fn tell(&mut self, good: bool, fits: impl Fn(&World, &Document, NodeId) -> Option<()>) {
        let w = self.w.clone();
        let Some(e) = self.running() else { return };
        let all: Vec<NodeId> = { let doc = w.doc.borrow(); doc.all(doc.root()).filter(|n| fits(&w, &doc, *n).is_some()).collect() };
        for n in all {
            e.task(|cx| cx.fire_plain(breener_script::events::Target::Node(n), if good { "load" } else { "error" }));
        }
    }

    /// A font that the page brought, for each face that names it.
    fn own_font(&mut self, key: &Rc<str>, bytes: Option<Vec<u8>>) {
        let mut look = self.sight.look.borrow_mut();
        let faces: Vec<_> = look.faces.iter().filter(|f| f.urls.contains(key)).cloned().collect();
        let mut state = Loaded::Failed;
        // The window gets it with its kerning looked up, so that it only has to read it.
        let bytes = bytes.map(|b| breener_text::kerned(&b).into_owned());
        if let Some(bytes) = bytes {
            for f in faces {
                let (count, size) = (self.sent_fonts.0 + 1, self.sent_fonts.1 + bytes.len());
                if count > FONTS || size > FONT_BYTES {
                    break;
                }
                if let Some(number) = look.fonts.add(&f, &bytes) {
                    self.say(FromPage::OwnFont { number, bytes: Bytes(bytes.clone()) });
                    self.sent_fonts = (count, size);
                    state = Loaded::Here(());
                }
            }
        }
        look.own_fonts.insert(key.clone(), state);
        (look.stale, look.refont) = (true, true);
    }

    /// Ask for what the look of the page needs.
    fn wanted(&mut self) {
        self.see_images();
        let all = std::mem::take(&mut self.sight.look.borrow_mut().wants);
        for (url, what) in all {
            self.fetch(url, what);
        }
        let all: Vec<Rc<str>> = self.sight.look.borrow().pictures.wanted.borrow_mut().drain(..).collect();
        for u in all {
            match Url::parse(&u) {
                Some(url) => self.fetch(url, Want::Picture),
                None => self.sight.look.borrow_mut().pictures.failed(&u),
            }
        }
    }

    /// Whether everything that the `load` of the page waits for is over.
    /// For the log: why the page is not complete yet.
    fn waits_for(&self) -> String {
        let all: Vec<String> = self.requests.values().filter(|r| !matches!(r.what, Want::Data)).map(|r| r.url.to_string()).collect();
        format!("waits: done {}, shown {}, stale {}, requests {all:?}, {}", self.is_done(), self.shown.is_some(), self.sight.is_stale(), self.engine.as_ref().map(Engine::waits_for).unwrap_or_default())
    }
    fn can_complete(&self) -> bool {
        !self.complete && self.is_done() && self.shown.is_some() && !self.sight.is_stale() && self.requests.values().all(|r| matches!(r.what, Want::Data))
            && self.engine.as_ref().is_none_or(|e| !self.hand.scripts || !e.is_busy())
    }

    fn work(&mut self) {
        let scripts = self.hand.scripts;
        let away = self.is_away();
        if let Some(e) = self.engine.as_mut().filter(|_| scripts) {
            let start = Instant::now();
            e.go();
            if !away || self.timed.elapsed() >= AWAY {
                self.timed = Instant::now();
                e.run_timers();
            }
            if start.elapsed() > breener_script::scripts::TIME {
                self.overran += 1;
                // A page that does nothing but hold its process up gets no more turns.
                self.w.quiet.set(self.overran >= 3);
            }
        }
        if self.first.is_none() {
            return;
        }
        // Whoever waits for something to come into sight hears of it in a frame without a change too.
        let mut looks = false;
        let due = self.framed.is_none_or(|f| f.elapsed() >= FRAME);
        if due && self.shown.is_some() && !away {
            if let Some(e) = self.engine.as_mut().filter(|e| scripts && (e.wants_frame() || e.has_before())) {
                self.framed = Some(Instant::now());
                looks = e.has_before();
                e.frame();
                looks |= self.w.looks.take();
            }
        }
        if self.sight.is_stale() && !away {
            self.sight.scan();
            self.wanted();
            let rest = self.rest();
            if !self.blocked() && self.shown.is_none_or(|s| s.elapsed() >= rest && s.elapsed() >= FRAME) {
                let start = Instant::now();
                self.line.borrow_mut().saying = Duration::ZERO;
                self.sight.settle();
                self.observe();
                self.draw();
                self.repaint = false;
                self.took = start.elapsed().saturating_sub(self.line.borrow().saying);
                self.shown = Some(Instant::now());
                self.framed = self.shown;
            }
        } else if looks {
            self.observe();
        } else if self.repaint {
            self.repaint = false;
            self.draw();
        }
        self.wanted();
        if self.options.missing && !self.complete && !self.explained && self.first.is_some_and(|f| f.elapsed() > Duration::from_secs(3)) {
            self.explained = true;
            self.say(FromPage::Say { text: self.waits_for() });
        }
        if self.can_complete() {
            self.complete = true;
            self.w.ready.set(2);
            if let Some(e) = self.running() {
                e.complete();
                e.go();
            }
            self.repaint |= !self.ended && self.is_quiet();
        }
        if self.anchor.is_some() {
            self.go_to_anchor();
        }
    }
    /// What looks at sizes looks now, before the picture is drawn.
    fn observe(&mut self) {
        if let Some(e) = self.running() {
            for round in 0..16 {
                if !e.task(|cx| cx.look_at_sizes(round)) {
                    break;
                }
            }
        }
        self.sight.settle();
    }
    /// Whether nothing more is on its way.
    fn is_quiet(&self) -> bool {
        self.is_done() && self.requests.values().all(|r| matches!(r.what, Want::Data)) && self.sight.look.borrow().pictures.wanted.borrow().is_empty()
            && self.engine.as_ref().is_none_or(|e| !self.hand.scripts || !e.is_busy())
    }

    /// What the scripts said goes to the window.
    fn drain(&mut self) {
        let Some(e) = &self.engine else { return };
        for l in e.loads() {
            self.load(l);
        }
        let stops = std::mem::take(&mut self.w.scripts.borrow_mut().stops);
        for s in stops {
            let found = self.requests.iter().find(|r| r.1.load == Some(s)).map(|r| *r.0);
            if let Some(id) = found {
                self.requests.remove(&id);
                self.say(FromPage::Stop { id });
            }
        }
        let lines = std::mem::take(&mut *self.w.console.borrow_mut());
        for text in lines {
            self.say(FromPage::Say { text });
        }
        let asks = std::mem::take(&mut *self.w.asks.borrow_mut());
        for ask in asks {
            self.ask(ask);
        }
        self.tell_hears();
    }
    fn ask(&mut self, ask: Ask) {
        match ask {
            Ask::Go { url, replace, post, aside } => {
                let here = self.w.url();
                let to = Url::parse(&url);
                if let Some(to) = to.filter(|t| !aside && post.is_none() && t.fragment.is_some() && t.bare() == here.bare()) {
                    self.anchor = to.fragment.clone();
                    if let Some(e) = &mut self.engine {
                        e.task(|cx| cx.to_fragment(to, replace));
                    }
                    return self.go_to_anchor();
                }
                self.say(FromPage::Go { url, replace, aside, post: post.map(|(kind, b)| (kind, Bytes(b))) });
            }
            Ask::Back(by) => self.say(FromPage::Travel { by: -by }),
            Ask::Reload => self.say(FromPage::Travel { by: 0 }),
            Ask::Address { url, replace } => {
                let step = self.w.history.borrow().at as u32;
                if let Some(u) = Url::parse(&url) {
                    self.url = u;
                }
                self.say(FromPage::Address { url, replace, step });
            }
            Ask::ScrollTo { x, y } => {
                self.near();
                self.repaint = true;
                self.say(FromPage::ScrollTo { x: Some(x), y });
            }
            Ask::ScrollPart { node, x, y } => self.say(FromPage::PartTo { id: node.index() as u32, to: (x, y) }),
            Ask::Focus(_) => self.sight.look.borrow_mut().stale = true,
            Ask::Title => self.sight.look.borrow_mut().scans = true,
            Ask::Say(text) => self.say(FromPage::Say { text }),
        }
    }
    /// The missing names, each with how often it was met, for the log.
    pub fn say_missing(&self) {
        let mut all: Vec<(u32, String)> = self.w.missing.borrow_mut().drain().map(|(n, c)| (c, n)).collect();
        all.sort_by(|a, b| b.cmp(a));
        for (count, name) in all {
            self.say(FromPage::Say { text: format!("missing: {count} {name}") });
        }
    }

    fn draw(&mut self) {
        if self.options.missing {
            self.say_missing();
        }
        let done = self.is_quiet();
        let complete = self.complete || !self.hand.scripts;
        let mut look = self.sight.look.borrow_mut();
        let look = &mut *look;
        look.unseen = false;
        if let Some(t) = look.has_title.then(|| look.title.clone()).filter(|t| *t != self.title) {
            self.title = t.clone();
            self.say(FromPage::Title { text: t });
        }
        let doc = self.w.doc.borrow();
        let (w, h) = look.whole();
        let Some((tree, root)) = &look.laid else {
            return self.say(FromPage::Scene { scene: Scene { w, h, canvas: [255; 4], items: vec![], links: vec![], done, boxes: 0, nodes: doc.count() as u32, still: [false; 2] } });
        };
        let start = Instant::now();
        let base = self.w.base.borrow().clone();
        let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
        look.pictures.start();
        look.easel.keeps = self.hand.scripts;
        if self.sent.as_ref().is_some_and(|s| s.1 != base) {
            look.easel.clear();
        }
        paint::paint(tree, &doc, &look.fonts, &mut look.pictures, look.view.scale, look.view.dark, root, (w, h), &resolve, &mut look.easel);
        let boxes = tree.boxes.len() as u32;
        let still = look.styles.window().map(|o| matches!(o, breener_css::style::Overflow::Hidden | breener_css::style::Overflow::Clip));
        if let Some(at) = self.hand.caret(&self.w, look, &doc) {
            look.easel.items.push(at);
        }
        let us = |d: Duration| d.as_micros().min(u128::from(u32::MAX)) as u32;
        let took = us(start.elapsed());
        if scene::shorten(&mut look.easel.items, &mut look.easel.links, LIST) {
            look.easel.short = true;
        }
        let mut made: Vec<FromPage> = Vec::new();
        look.pictures.settle(&doc, &look.fonts, |id, image| made.push(match image {
            Some(i) => FromPage::Picture { id, w: i.w, h: i.h, opaque: i.opaque, pixels: Bytes(i.pixels.into_flattened()) },
            None => FromPage::Forget { id },
        }));
        made.into_iter().for_each(|m| self.say(m));
        let scene = Scene { w, h, canvas: look.easel.canvas, items: vec![], links: vec![], done: done && complete, boxes, nodes: doc.count() as u32, still };
        self.ended = scene.done;
        // Only what changed goes over to the window.
        match self.sent.as_ref().and_then(|s| Some((scene::since(&look.easel.items, &look.easel.before)?, s.0 != look.easel.links))) {
            Some(((from, gone, come), links)) => {
                let items = look.easel.items[from..from + come].to_vec();
                let new = if links { look.easel.links.clone() } else { vec![] };
                self.say(FromPage::Change { scene: Scene { items, links: new, ..scene }, from: from as u32, gone: gone as u32, links });
            }
            None => self.say(FromPage::Scene { scene: Scene { items: look.easel.items.clone(), links: look.easel.links.clone(), ..scene } }),
        }
        self.sent = Some((look.easel.links.clone(), base));
        let [styles, places] = std::mem::take(&mut look.took);
        self.say(FromPage::Times { parts: [0, us(styles), us(places), took] });
    }

    fn go_to_anchor(&mut self) {
        let Some(name) = self.anchor.clone() else { return };
        let complete = self.is_done();
        let (y, target) = {
            let look = self.sight.look.borrow();
            let doc = self.w.doc.borrow();
            let Some((tree, root)) = &look.laid else { return };
            let plain = String::from_utf8_lossy(&breener_url::unescape(&name)).into_owned();
            let has = |want: &str| doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.attr(a::ID) == Some(want) || e.is(a::A) && e.attr(a::NAME) == Some(want)));
            match has(&name).or_else(|| has(&plain)) {
                Some(n) => {
                    // The element, or the first thing behind it that has a place.
                    let all: HashSet<NodeId> = doc.all(n).collect();
                    let below = 0.0;
                    (find(tree, root, &all, 0.0).map(|y| (y - below).max(0.0)), Some(n))
                }
                None if plain.is_empty() || plain.eq_ignore_ascii_case("top") => (Some(0.0), None),
                None => (None, None),
            }
        };
        let mut look = self.sight.look.borrow_mut();
        if look.target != target {
            look.target = target;
            look.stale = true;
        }
        drop(look);
        if let Some(y) = y {
            self.anchor = None;
            self.say(FromPage::ScrollTo { x: None, y });
        } else if complete {
            self.anchor = None;
        }
    }
}

/// Whether an element holds a script of a kind that runs here.
fn is_script(doc: &Document, n: NodeId) -> bool {
    let Some(e) = doc.el(n) else { return false };
    let kind = e.attr(a::TYPE).unwrap_or("").trim().to_ascii_lowercase();
    kind.is_empty() || kind == "module" || kind == "importmap" || kind.contains("javascript") || kind.contains("ecmascript")
}

/// How far down the first box of one of these elements is.
fn find(tree: &breener_layout::Tree, f: &breener_layout::Frag, nodes: &HashSet<NodeId>, y: f32) -> Option<f32> {
    let y = y + f.y + f.shift.1;
    if !matches!(f.piece, breener_layout::Piece::Line) && tree[f.id].node.is_some_and(|n| nodes.contains(&n)) {
        return Some(y);
    }
    f.children.iter().find_map(|c| find(tree, c, nodes, y))
}

/// The address of the picture that an image wants now.
fn address_of(w: &World, doc: &Document, n: NodeId, window: (f32, f32)) -> Option<Rc<str>> {
    Some(w.base.borrow().join(&breener_layout::choose(doc, n, window)?)?.to_string().into())
}
