//! A page from its first byte to what is drawn. It runs in a process of its own, opens no file and no connection,
//! and has only its two pipes: what it needs it asks the window for.


pub use breener_wire as wire;

/// How many bytes one picture can have on its way to the window.
pub const PICTURE: usize = 96 << 20;
/// How much memory the list of a page can take in the window. What is more is left out at its end.
pub(crate) const LIST: usize = 96 << 20;

pub use breener_text::{font, Letters, Much, COLOR, COUNT as SYSTEM, PICTURES};
mod after;
mod gallery;
mod press;
pub mod paint;
mod places;
pub mod scene;

use breener_css::style::{Container, Family, Overflow};
use breener_css::{Cascade, Env, FontFace, Media, Sheet, Sizes, Style, Styles, Tree as SheetTree};
use breener_dom::{a, Document, Kind, NodeId, Quirks};
use breener_html::encoding::{Decoder, Encoding};
use breener_html::Parser;
use breener_layout::{build, Frag, Layout, Source, Tree};
use breener_text::{unpack, Ask, Fonts, Ready};
use breener_url::Url;
use gallery::Pictures;
pub use gallery::{MANY, TOGETHER};
use paint::Gallery;
use scene::{FromPage, Scene, ToPage, View, Want};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wire::Bytes;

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
    fn font(&mut self, number: u16, ask: Ask) -> Option<Vec<u8>> {
        let much = match ask {
            Ask::Measure => scene::Much::Measure,
            Ask::Letters(text) => scene::Much::Letters { text: text.into() },
            Ask::All => scene::Much::All,
            Ask::Part(from, len) => scene::Much::Part { from, len },
        };
        (self.to)(FromPage::Font { number, much });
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
    Done(Box<Document>),
}
enum Loaded<T> {
    Waiting,
    Failed,
    Here(T),
}
struct Request {
    /// The address as the page has it, and the one that the file came from in the end.
    key: Rc<str>,
    url: Url,
    what: Want,
    kind: String,
    status: u16,
    bytes: Vec<u8>,
}

pub struct Page {
    line: Rc<RefCell<Line>>,
    url: Url,
    base: Url,
    view: View,
    scroll: f32,
    body: Body,
    kind: String,
    charset: Option<String>,
    /// The encoding of the page, which its sheets have too when nothing else is said of them.
    encoding: Option<Encoding>,
    fonts: Fonts,
    requests: HashMap<u32, Request>,
    last: u32,
    sheets: HashMap<Rc<str>, Loaded<Rc<Sheet>>>,
    inline: HashMap<NodeId, (usize, Rc<Sheet>)>,
    own_fonts: HashMap<Rc<str>, Loaded<()>>,
    /// Fonts that are made ready beside the page, each by its address, for the rules that name it.
    unpacking: Vec<(Rc<str>, JoinHandle<Vec<(usize, Option<Ready>)>>)>,
    /// The room in the boxes whose sizes rules ask for, as it was last.
    sizes: Sizes,
    faces: Vec<FontFace>,
    /// The sheets as they were asked last, and for what.
    cascade: Option<(Vec<Rc<SheetTree>>, Env, Quirks, Cascade)>,
    pictures: Pictures,
    title: String,
    anchor: Option<String>,
    laid: Option<(Tree, Frag)>,
    /// The sheets of the page in their order, and the styles that they give it, for as long as both are the same.
    list: Vec<Rc<SheetTree>>,
    styles: Option<Styles>,
    /// What has to be done again: everything, the places of all boxes, the list, or only what the window has of pictures.
    dirty: bool,
    moved: bool,
    repaint: bool,
    turned: bool,
    /// Only the beginning of the page is shown, as the rest takes longer.
    part: bool,
    /// Nobody sees the page, whether the window has another size since then, and whether the boxes are gone.
    hidden: bool,
    late: bool,
    asleep: bool,
    /// What the window has: the sum of the last list, and whether it was the last one.
    sent: (u64, bool),
    first: Option<Instant>,
    shown: Option<Instant>,
    took: Duration,
}

const MAIN: u32 = 0;
/// How often a page is laid out at most until the sizes that its rules ask for stay the same.
const TURNS: u32 = 5;
/// How many elements are enough for the first screen of most pages. One with twice as many shows its beginning first.
const SCREEN: usize = 2500;
/// How long a page that nobody sees has been still before it gives back what can be made again.
const SLEEPS: Duration = Duration::from_millis(500);
/// How many fonts are unpacked at once.
const UNPACKS: usize = 8;
/// How long a page waits for its sheets before it shows itself without them.
const PATIENCE: Duration = Duration::from_secs(4);

/// Run a page until the window hangs up.
pub fn run(from: Receiver<ToPage>, to: Box<dyn FnMut(FromPage)>) {
    let line = Rc::new(RefCell::new(Line { from, to, held: VecDeque::new(), saying: Duration::ZERO }));
    let other = line.clone();
    let fonts = Fonts::new(1.0, Box::new(move |n, ask| other.borrow_mut().font(u16::try_from(n).ok()?, ask)));
    let blank = Url::parse("about:blank").unwrap_or_else(|| unreachable!("this is an address"));
    let mut p = Page {
        line,
        base: blank.clone(),
        url: blank,
        view: View { w: 800.0, h: 600.0, scale: 1.0, dark: false },
        scroll: 0.0,
        body: Body::Unread(Vec::new()),
        kind: String::new(),
        charset: None,
        encoding: None,
        fonts,
        requests: HashMap::new(),
        last: 0,
        sheets: HashMap::new(),
        inline: HashMap::new(),
        own_fonts: HashMap::new(),
        unpacking: Vec::new(),
        sizes: Sizes::default(),
        faces: Vec::new(),
        cascade: None,
        pictures: Pictures::default(),
        title: String::new(),
        anchor: None,
        laid: None,
        list: Vec::new(),
        styles: None,
        dirty: false,
        moved: false,
        repaint: false,
        turned: false,
        part: false,
        hidden: false,
        late: false,
        asleep: false,
        sent: (0, false),
        first: None,
        shown: None,
        took: Duration::ZERO,
    };
    loop {
        let held = p.line.borrow_mut().held.pop_front();
        let message = match held {
            Some(m) => Some(m),
            None if p.is_eager() => None,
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
            Some(m) => p.hear(m),
            None => p.work(),
        }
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
    fn doc(&self) -> Option<&Document> {
        match &self.body {
            Body::Unread(_) => None,
            Body::Reading(p, _) => Some(p.document()),
            Body::Done(d) => Some(d),
        }
    }
    /// Whether there is enough for the first screen, which goes before all else that comes.
    fn is_eager(&self) -> bool {
        let enough = match &self.body {
            Body::Unread(_) => false,
            Body::Reading(p, _) => p.document().count() > 4 * SCREEN,
            Body::Done(_) => true,
        };
        enough && self.dirty && self.shown.is_none() && !self.blocked()
    }
    /// How long there is nothing to do. None for as long as nobody says anything.
    fn wait(&self) -> Option<Duration> {
        if self.repaint || self.turned {
            return Some(Duration::ZERO);
        }
        if !self.dirty && !self.moved {
            return (self.hidden && !self.asleep && self.is_whole()).then_some(SLEEPS);
        }
        let first = self.first?;
        if self.blocked() {
            return Some(PATIENCE.saturating_sub(first.elapsed()));
        }
        if self.is_whole() || self.part && matches!(self.body, Body::Done(_)) {
            return Some(Duration::ZERO);
        }
        // While more is on its way, most of the time goes to reading it.
        let rest = self.shown.map_or(Duration::ZERO, |s| (self.took * 2).min(Duration::from_secs(1)).saturating_sub(s.elapsed()));
        Some(rest)
    }
    fn is_whole(&self) -> bool {
        matches!(self.body, Body::Done(_)) && self.requests.is_empty()
    }
    /// A page that nobody sees has nothing but its document and its files. The window has its list, which is enough
    /// until something changes, and then everything else is made again.
    fn sleep(&mut self) {
        (self.laid, self.styles, self.cascade) = (None, None, None);
        self.asleep = true;
    }
    /// What needs the places of the boxes has them made again if they are gone.
    fn wake(&mut self) -> bool {
        self.dirty |= self.asleep;
        std::mem::take(&mut self.asleep)
    }
    fn blocked(&self) -> bool {
        self.shown.is_none() && self.first.is_some_and(|f| f.elapsed() < PATIENCE) && self.sheets.values().any(|s| matches!(s, Loaded::Waiting))
    }

    fn fetch(&mut self, url: Url, what: Want) {
        let key: Rc<str> = url.to_string().into();
        if let Some((kind, bytes)) = url.data() {
            let r = Request { key, url, what, kind, status: 200, bytes };
            return self.arrived(r, None);
        }
        self.last += 1;
        self.say(FromPage::Fetch { id: self.last, url: url.bare().to_string(), what: what.clone() });
        self.requests.insert(self.last, Request { key, url, what, kind: String::new(), status: 0, bytes: Vec::new() });
    }

    fn hear(&mut self, m: ToPage) {
        match m {
            ToPage::Open { url, view } => {
                let Some(url) = Url::parse(&url) else { return };
                self.anchor = url.fragment.clone();
                (self.url, self.base) = (url.clone(), url.clone());
                self.fonts.set_scale(view.scale);
                self.view = view;
                self.near();
                self.first = None;
                if let Some((kind, bytes)) = url.data() {
                    self.head(&url.to_string(), 200, kind);
                    self.feed(&bytes);
                    return self.end(None);
                }
                self.say(FromPage::Fetch { id: MAIN, url: url.bare().to_string(), what: Want::Document });
            }
            ToPage::View { view } => {
                let other = self.view != view;
                // Nobody sees the other size yet.
                if self.hidden && self.shown.is_some() && self.is_whole() {
                    self.late |= other;
                } else {
                    self.dirty |= other;
                }
                self.fonts.set_scale(view.scale);
                self.view = view;
                self.near();
            }
            ToPage::Scroll { y } => {
                self.scroll = y;
                let (top, bottom) = self.pictures.near;
                let moved = self.pictures.tight && (y - self.pictures.seen.0).abs() > self.view.h * 0.5;
                if moved || y - self.view.h * 0.75 < top.max(0.0) && top > 0.0 || y + self.view.h * 1.75 > bottom {
                    self.near();
                    self.turned = true;
                }
            }
            ToPage::Head { id: MAIN, url, status, kind } => self.head(&url, status, kind),
            ToPage::Body { id: MAIN, part } => self.feed(&part.0),
            ToPage::End { id: MAIN, error } => self.end(error),
            ToPage::Head { id, url, status, kind } => {
                if let Some(r) = self.requests.get_mut(&id) {
                    (r.status, r.kind) = (status, kind);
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
                if let Body::Done(doc) = &mut self.body {
                    self.dirty |= doc.with_index(what).is_some_and(|n| press::press(doc, n));
                }
            }
            ToPage::Places => {
                if self.wake() {
                    self.work();
                }
                let text = self.laid.as_ref().zip(self.doc()).map_or_else(String::new, |((tree, root), doc)| places::list(doc, tree, root, self.view.h));
                self.say(FromPage::Places { text });
            }
            ToPage::Anchor { name } => {
                self.anchor = Some(name);
                self.go_to_anchor();
            }
            ToPage::Shown { now } => {
                self.pictures.show(now);
                self.turned |= now;
                self.hidden = !now;
                self.dirty |= now && std::mem::take(&mut self.late);
            }
        }
    }
    fn near(&mut self) {
        self.pictures.look((self.scroll, self.scroll + self.view.h), (self.scroll - self.view.h * 1.5, self.scroll + self.view.h * 3.0));
    }

    fn head(&mut self, url: &str, _status: u16, kind: String) {
        if let Some(u) = Url::parse(url) {
            let fragment = self.url.fragment.clone();
            self.url = Url { fragment: u.fragment.clone().or(fragment), ..u };
            self.base = self.url.clone();
        }
        self.charset = charset_of(&kind);
        self.kind = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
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
                p.feed(&text);
                self.dirty = true;
            }
            Body::Done(_) => {}
        }
    }
    fn start(&mut self) {
        let Body::Unread(bytes) = &mut self.body else { return };
        let bytes = std::mem::take(bytes);
        let is_page = matches!(&*self.kind, "text/html" | "");
        let encoding = Encoding::sniff(&bytes, self.charset.as_deref());
        let mut parser = Parser::new(false);
        if self.kind.starts_with("image/") {
            let text = format!("<!doctype html><title>{0}</title><style>body{{margin:0;text-align:center}}img{{max-width:100%}}</style><img src=\"{0}\">", escaped(&self.url.to_string()).replace('"', "&quot;"));
            let bytes_url: Rc<str> = self.url.bare().to_string().into();
            self.pictures.wanted.borrow_mut().retain(|u| *u != bytes_url);
            parser.feed(&text);
            self.body = Body::Done(Box::new(parser.end()));
            self.dirty = true;
            return;
        }
        if is_xml(&self.kind) {
            let encoding = if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) || self.charset.is_some() { encoding } else { xml_encoding(&bytes) };
            self.encoding = Some(encoding);
            let text = Decoder::new(encoding).decode(&bytes, true);
            let (doc, bad) = breener_html::xml::parse(&text);
            let is_known = doc.html().and_then(|h| doc.el(h)).is_some_and(|e| matches!(e.name, a::HTML | a::SVG));
            if is_known && (bad.is_none() || doc.body().is_some()) {
                self.body = Body::Done(Box::new(doc));
                self.dirty = true;
                return;
            }
        }
        if !is_page {
            parser.feed("<!doctype html><meta name=color-scheme content='light dark'><style>pre{white-space:pre-wrap;overflow-wrap:anywhere}</style><plaintext>");
        }
        self.encoding = Some(encoding);
        let mut decoder = Decoder::new(encoding);
        parser.feed(&decoder.decode(&bytes, false));
        self.body = Body::Reading(Box::new(parser), Box::new(decoder));
        self.dirty = true;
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
        self.body = match std::mem::replace(&mut self.body, Body::Unread(Vec::new())) {
            Body::Reading(mut p, mut d) => {
                p.feed(&d.decode(&[], true));
                Body::Done(Box::new(p.end()))
            }
            other => other,
        };
        self.dirty = true;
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
        self.body = Body::Done(Box::new(breener_html::parse(&text)));
        self.first = Some(Instant::now());
        self.dirty = true;
    }

    fn arrived(&mut self, r: Request, error: Option<String>) {
        let good = error.is_none() && (200..300).contains(&r.status);
        let key = r.key;
        match r.what {
            Want::Style => {
                // A page by the standards takes only what says that it is a sheet.
                let strict = !matches!(&self.body, Body::Done(d) if d.quirks == Quirks::Yes) && !matches!(&self.body, Body::Reading(p, _) if p.document().quirks == Quirks::Yes);
                let kind = r.kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
                let loaded = if good && (kind == "text/css" || kind.is_empty() || !strict && kind != "text/html") {
                    let encoding = Encoding::of_sheet(&r.bytes, charset_of(&r.kind).as_deref(), self.encoding);
                    let text = Decoder::new(encoding).decode(&r.bytes, true);
                    let base = r.url.clone();
                    Loaded::Here(Rc::new(breener_css::parse(&text, &|u| base.join(u).map_or_else(String::new, |u| u.to_string()))))
                } else {
                    Loaded::Failed
                };
                self.sheets.insert(key, loaded);
                self.dirty = true;
            }
            Want::Picture => {
                if good || error.is_none() && !r.bytes.is_empty() {
                    self.pictures.arrived(&key, r.bytes);
                } else {
                    self.pictures.failed(&key);
                }
                // The boxes around it have other places now, or it is only drawn.
                if self.pictures.is_boxed(&key) { self.moved = true } else { self.repaint = true }
            }
            Want::Font => {
                if good {
                    if self.unpacking.len() >= UNPACKS {
                        self.unpacked();
                    }
                    let faces: Vec<_> = self.named_by(&key).map(|(n, f)| (n, f.adjust, f.lines)).collect();
                    let ready = move || {
                        let bytes = unpack(&r.bytes);
                        faces.into_iter().map(|(n, adjust, lines)| (n, bytes.as_ref().and_then(|b| Ready::of(b, adjust, lines)))).collect()
                    };
                    self.unpacking.push((key, std::thread::spawn(ready)));
                    self.dirty = true;
                } else {
                    self.own_font(&key, Vec::new());
                }
            }
            Want::Document => {}
        }
    }

    fn unpacked(&mut self) {
        for (key, bytes) in std::mem::take(&mut self.unpacking) {
            self.own_font(&key, bytes.join().unwrap_or_default());
        }
    }
    /// The rules that name a file, each with its number.
    fn named_by<'a>(&'a self, key: &'a Rc<str>) -> impl Iterator<Item = (usize, &'a FontFace)> {
        self.faces.iter().enumerate().filter(move |f| f.1.urls.contains(key))
    }
    /// A font that the page brought, for each rule that names it.
    fn own_font(&mut self, key: &Rc<str>, fonts: Vec<(usize, Option<Ready>)>) {
        let mut state = Loaded::Failed;
        for (n, font) in fonts {
            if font.zip(self.faces.get(n)).and_then(|(font, f)| self.fonts.take(f, n, font)).is_some() {
                state = Loaded::Here(());
            }
        }
        self.own_fonts.insert(key.clone(), state);
        self.dirty = true;
    }

    fn work(&mut self) {
        self.unpacked();
        if self.repaint {
            self.wake();
        } else if !self.dirty && !self.moved && !self.turned && self.hidden && self.is_whole() {
            return self.sleep();
        }
        // While the document is looked at, it is taken out, and it is put back at the end.
        let body = std::mem::replace(&mut self.body, Body::Unread(Vec::new()));
        let doc = match &body {
            Body::Unread(_) => None,
            Body::Reading(p, _) => Some(p.document()),
            Body::Done(d) => Some(&**d),
        };
        if let Some(doc) = doc {
            let complete = matches!(body, Body::Done(_));
            if self.dirty {
                self.list = self.scan(doc);
                self.styles = None;
            }
            if self.dirty || self.moved {
                if !self.blocked() {
                    (self.dirty, self.moved, self.repaint, self.turned) = (false, false, false, false);
                    let start = Instant::now();
                    self.line.borrow_mut().saying = Duration::ZERO;
                    let first = self.shown.is_none() && doc.count() > 4 * SCREEN;
                    self.part = self.lay_out(doc, if first { SCREEN } else { usize::MAX }, complete);
                    self.dirty |= self.part;
                    self.took = start.elapsed().saturating_sub(self.line.borrow().saying);
                    self.shown = Some(Instant::now());
                }
            } else if self.repaint {
                (self.repaint, self.turned) = (false, false);
                self.draw(doc, complete, [0; 3]);
            } else if self.turned {
                self.turned = false;
                self.settle(doc);
            }
        } else {
            (self.dirty, self.moved, self.repaint, self.turned) = (false, false, false, false);
        }
        if matches!(self.body, Body::Unread(_)) {
            self.body = body;
        }
        let all: Vec<Rc<str>> = self.pictures.wanted.borrow_mut().drain(..).collect();
        for u in all {
            match Url::parse(&u) {
                Some(url) => self.fetch(url, Want::Picture),
                None => self.pictures.failed(&u),
            }
        }
        if self.anchor.is_some() {
            self.go_to_anchor();
        }
    }

    /// Look for what the page needs: its title, its base, and its sheets, which come back in their order.
    fn scan(&mut self, doc: &Document) -> Vec<Rc<SheetTree>> {
        let env = self.env();
        let mut list: Vec<Result<Rc<str>, NodeId>> = Vec::new();
        let mut title = None;
        let mut has_base = false;
        for n in doc.all(doc.root()) {
            let Kind::Element(e) = doc.kind(n) else { continue };
            match e.name {
                a::BASE if !has_base && e.is(a::BASE) => {
                    if let Some(u) = e.attr(a::HREF).and_then(|h| self.url.join(h)) {
                        self.base = u;
                        has_base = true;
                    }
                }
                a::TITLE if title.is_none() && e.is(a::TITLE) => title = Some(doc.text(n).split_whitespace().collect::<Vec<_>>().join(" ")),
                a::STYLE if e.is(a::STYLE) || e.ns == breener_dom::Ns::Svg => list.push(Err(n)),
                a::LINK if e.is(a::LINK) => {
                    let rel = e.attr(a::REL).unwrap_or("").to_ascii_lowercase();
                    let is = |w: &str| rel.split_ascii_whitespace().any(|r| r == w);
                    if !is("stylesheet") || is("alternate") || e.attr(breener_dom::Atom::new("disabled")).is_some() {
                        continue;
                    }
                    if e.attr(a::MEDIA).is_some_and(|m| !Media::read(&breener_css::syntax::tokens(m)).holds(&env)) {
                        continue;
                    }
                    if let Some(u) = e.attr(a::HREF).filter(|h| !h.trim().is_empty()).and_then(|h| self.base.join(h)) {
                        list.push(Ok(u.bare().to_string().into()));
                    }
                }
                a::IMG if e.attr(breener_dom::Atom::new("loading")).is_some_and(|l| l.eq_ignore_ascii_case("lazy")) => {
                    let chosen = breener_layout::choose(doc, n, (self.view.w, self.view.scale));
                    if let Some(u) = chosen.and_then(|u| self.base.join(&u)) {
                        self.pictures.lazy.insert(u.to_string().into());
                    }
                }
                _ => {}
            }
        }
        if let Some(t) = title.filter(|t| *t != self.title) {
            self.title = t.clone();
            self.say(FromPage::Title { text: t });
        }
        let mut out = Vec::new();
        for l in list {
            match l {
                Ok(url) => out.extend(self.sheet(&url, 0)),
                Err(n) => {
                    let text = doc.text(n);
                    let known = self.inline.get(&n).filter(|s| s.0 == text.len()).map(|s| s.1.clone());
                    let sheet = known.unwrap_or_else(|| {
                        let base = self.base.clone();
                        let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
                        let media = doc.el(n).and_then(|e| e.attr(a::MEDIA));
                        let sheet = Rc::new(match media {
                            Some(m) => breener_css::parse_with(&text, &resolve, Media::read(&breener_css::syntax::tokens(m))),
                            None => breener_css::parse(&text, &resolve),
                        });
                        self.inline.insert(n, (text.len(), sheet.clone()));
                        sheet
                    });
                    out.push(self.with_imports(sheet, 0));
                }
            }
        }
        out
    }
    /// A sheet by its address, asked for if nobody did so yet.
    fn sheet(&mut self, url: &Rc<str>, depth: u32) -> Option<Rc<SheetTree>> {
        match self.sheets.get(url) {
            Some(Loaded::Here(s)) => {
                let s = s.clone();
                Some(self.with_imports(s, depth))
            }
            Some(_) => None,
            None => {
                self.sheets.insert(url.clone(), Loaded::Waiting);
                match Url::parse(url) {
                    Some(u) => self.fetch(u, Want::Style),
                    None => drop(self.sheets.insert(url.clone(), Loaded::Failed)),
                }
                None
            }
        }
    }
    fn with_imports(&mut self, sheet: Rc<Sheet>, depth: u32) -> Rc<SheetTree> {
        let env = self.env();
        let imports = sheet.imports.iter().map(|i| {
            let holds = i.media.is_none_or(|m| {
                let mut at = Some(m);
                while let Some((media, around)) = at.and_then(|n| sheet.media.get(n)) {
                    if !media.holds(&env) {
                        return false;
                    }
                    at = *around;
                }
                true
            });
            if holds && depth < 5 { self.sheet(&i.url, depth + 1) } else { None }
        }).collect();
        Rc::new(SheetTree { sheet, imports })
    }
    fn env(&self) -> Env {
        Env { viewport: (self.view.w, self.view.h), dark: self.view.dark, scale: self.view.scale }
    }

    /// Give everything its place, or the first MOST elements, if they fill the window. Whether some are missing.
    fn lay_out(&mut self, doc: &Document, mut most: usize, complete: bool) -> bool {
        let sheets = &self.list;
        let base = self.base.clone();
        let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
        let start = Instant::now();
        let env = self.env();
        let quirks = doc.quirks;
        let same = self.cascade.as_ref().is_some_and(|(key, e, q, _)| *e == env && *q == quirks && key.len() == sheets.len() && key.iter().zip(sheets).all(|(a, b)| same_tree(a, b)));
        if !same {
            self.cascade = Some((sheets.to_vec(), self.env(), quirks, Cascade::new(sheets, env, quirks)));
        }
        let Some((_, _, _, cascade)) = &self.cascade else { return false };
        // Two of them at once would take twice the memory.
        self.laid = None;
        self.asleep = false;
        self.faces = cascade.fonts.clone();
        self.fonts.set_named(cascade.forms.clone());
        // What rules say by the size of a box is known only when that box has its place, so a page with such rules may
        // be laid out more than once. Most often the sizes of the last time are still right.
        let asks = cascade.asks_sizes();
        let mut left = if asks { TURNS } else { 1 };
        let (tree, root, styled, part) = loop {
            let styles = self.styles.take().unwrap_or_else(|| cascade.styles(doc, None, &|s: &Style| self.fonts.units(s), &resolve, &self.sizes, most));
            let styled = start.elapsed();
            let seen: RefCell<Vec<Rc<str>>> = RefCell::default();
            let natural = |u: &str| {
                let own = self.pictures.natural(u);
                if own.is_none() && !u.is_empty() {
                    seen.borrow_mut().push(u.into());
                }
                own
            };
            let urgent: RefCell<Vec<Rc<str>>> = RefCell::default();
            let instead = |u: &str, of: &str| {
                let own = self.pictures.natural(u)?;
                urgent.borrow_mut().push(of.into());
                Some(own)
            };
            let source = Source { doc, styles: &styles, resolve: &resolve, natural: &natural, instead: &instead, window: (self.view.w, self.view.scale) };
            let tree = build(&source);
            let (seen, urgent) = (seen.take(), urgent.take());
            for u in &urgent {
                self.pictures.lazy.remove(u);
            }
            self.pictures.note(seen);
            self.pictures.note(urgent);
            let drawn = |n: &NodeId| doc.el(*n).is_some_and(|e| e.ns == breener_dom::Ns::Svg);
            self.pictures.styles = doc.all(doc.root()).filter(drawn).filter_map(|n| Some((n, styles.of(n)?.style.clone()))).collect();
            let Some(tree) = tree else { return false };
            let root = Layout::new(&tree, &self.fonts, (self.view.w, self.view.h), quirks).page();
            let part = styles.part;
            if part && paint::size(&tree, &root, 0.0, 0.0).1 < self.scroll + self.view.h {
                most = usize::MAX;
                continue;
            }
            left -= 1;
            let mut same = true;
            if asks {
                let mut sizes = Sizes::default();
                rooms(&tree, &root, &mut sizes);
                same = sizes == self.sizes;
                self.sizes = sizes;
                if !same && left > 0 {
                    continue;
                }
            }
            self.styles = (same && !part).then_some(styles);
            break (tree, root, styled, part);
        };
        self.want_fonts(&tree, doc);
        let placed = start.elapsed();
        self.laid = Some((tree, root));
        let us = |d: Duration| d.as_micros().min(u128::from(u32::MAX)) as u32;
        self.draw(doc, complete && !part, [us(styled), us(placed - styled), 0]);
        part
    }

    /// Ask for the fonts of the page that some text on it uses.
    fn want_fonts(&mut self, tree: &Tree, doc: &Document) {
        if self.faces.is_empty() {
            return;
        }
        let mut names: HashSet<String> = HashSet::new();
        let mut seen: HashSet<*const Family> = HashSet::new();
        for b in &tree.boxes {
            if seen.insert(b.style.font_family.as_ptr()) {
                names.extend(b.style.font_family.iter().filter_map(|f| if let Family::Name(n) = f { Some(n.to_lowercase()) } else { None }));
            }
        }
        let mut blocks: HashSet<u32> = HashSet::new();
        for n in doc.all(doc.root()) {
            if let Kind::Text(t) = doc.kind(n) {
                blocks.extend(t.chars().map(|c| c as u32));
            }
        }
        for f in self.faces.clone() {
            let fits = names.contains(&f.family.to_lowercase()) && (f.ranges.is_empty() || blocks.iter().any(|c| f.ranges.iter().any(|r| r.0 <= *c && *c <= r.1)));
            if !fits {
                continue;
            }
            for u in &f.urls {
                if let Some(name) = u.strip_prefix("local:") {
                    if !self.own_fonts.contains_key(u) {
                        let bytes = self.fonts.local(name).and_then(|n| self.fonts.bytes(n as u16));
                        let all = self.named_by(u).map(|(n, f)| (n, bytes.as_ref().and_then(|b| Ready::of(b, f.adjust, f.lines)))).collect();
                        self.own_font(u, all);
                    }
                    match self.own_fonts.get(u) {
                        Some(Loaded::Here(())) => break,
                        _ => continue,
                    }
                }
                match self.own_fonts.get(u) {
                    Some(Loaded::Failed) => continue,
                    Some(_) => break,
                    None => {
                        let Some(url) = Url::parse(u) else { continue };
                        self.own_fonts.insert(u.clone(), Loaded::Waiting);
                        self.fetch(url, Want::Font);
                        break;
                    }
                }
            }
        }
    }

    fn draw(&mut self, doc: &Document, complete: bool, times: [u32; 3]) {
        let Some((tree, root)) = &self.laid else { return };
        let start = Instant::now();
        let base = self.base.clone();
        let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
        self.pictures.start();
        let (mut items, mut links, canvas) = paint::paint(tree, doc, &self.fonts, &mut self.pictures, self.view.scale, self.view.dark, root, &resolve);
        let (mut w, h) = paint::size(tree, root, 0.0, 0.0);
        // A page that hides what goes over its right edge is not scrolled there.
        let hides = |n: usize| tree.boxes.get(n).map(|b| b.style.overflow[0]).filter(|o| *o != Overflow::Visible);
        if hides(1).or_else(|| hides(2)).is_some_and(|o| matches!(o, Overflow::Hidden | Overflow::Clip)) {
            w = w.min(self.view.w);
        }
        let boxes = tree.boxes.len() as u32;
        let took = start.elapsed().as_micros().min(u128::from(u32::MAX)) as u32;
        scene::shorten(&mut items, &mut links, LIST);
        self.settle(doc);
        for (number, bytes) in self.fonts.fresh() {
            self.say(FromPage::OwnFont { number, bytes: Bytes(bytes) });
        }
        let done = complete && self.requests.is_empty() && self.pictures.wanted.borrow().is_empty();
        let mut scene = Scene { w: w.max(self.view.w), h: h.max(self.view.h), canvas, items, links, done: false, boxes, nodes: doc.count() as u32 };
        let now = (sum(&scene), done);
        scene.done = done;
        // The same list again would cost the window as much as another one.
        let last = std::mem::replace(&mut self.sent, now);
        if last.0 != now.0 {
            self.say(FromPage::Scene { scene });
        } else if last != now {
            self.say(FromPage::Still { done });
        }
        self.say(FromPage::Times { parts: [0, times[0], times[1], took] });
    }
    /// Give the window the pictures that are near to what it shows.
    fn settle(&mut self, doc: &Document) {
        let line = &self.line;
        self.pictures.settle(doc, &self.fonts, |id, image| line.borrow_mut().say(match image {
            Some(i) => FromPage::Picture { id, w: i.w, h: i.h, opaque: i.opaque, pixels: Bytes(i.pixels.into_flattened()) },
            None => FromPage::Forget { id },
        }));
    }

    fn go_to_anchor(&mut self) {
        // It may be in the part that is still missing.
        if self.part || self.wake() {
            return;
        }
        let Some(name) = self.anchor.clone() else { return };
        let (Some((tree, root)), Some(doc)) = (&self.laid, self.doc()) else { return };
        let plain = String::from_utf8_lossy(&breener_url::unescape(&name)).into_owned();
        let has = |want: &str| doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.attr(a::ID) == Some(want) || e.is(a::A) && e.attr(a::NAME) == Some(want)));
        let y = match has(&name).or_else(|| has(&plain)) {
            Some(n) => {
                // The element, or the first thing behind it that has a place.
                let all: HashSet<NodeId> = doc.all(n).collect();
                find(tree, root, &all, 0.0)
            }
            None if plain.is_empty() || plain.eq_ignore_ascii_case("top") => Some(0.0),
            None => None,
        };
        let complete = matches!(self.body, Body::Done(_));
        if let Some(y) = y {
            self.anchor = None;
            self.say(FromPage::ScrollTo { y });
        } else if complete {
            self.anchor = None;
        }
    }
}

/// A number that stands for everything in a list.
fn sum(scene: &Scene) -> u64 {
    let mut bytes = Vec::new();
    wire::Wire::put(scene, &mut bytes);
    let mut sum = bytes.len() as u64;
    for part in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..part.len()].copy_from_slice(part);
        sum = (sum ^ u64::from_le_bytes(word)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        sum ^= sum >> 32;
    }
    sum
}
fn same_tree(a: &Rc<SheetTree>, b: &Rc<SheetTree>) -> bool {
    Rc::ptr_eq(&a.sheet, &b.sheet) && a.imports.len() == b.imports.len() && a.imports.iter().zip(&b.imports).all(|(a, b)| match (a, b) {
        (Some(a), Some(b)) => same_tree(a, b),
        (None, None) => true,
        _ => false,
    })
}
/// The room in each box whose size rules may ask for.
fn rooms(tree: &Tree, f: &Frag, out: &mut Sizes) {
    let b = &tree[f.id];
    if let (true, Some(n)) = (b.style.container != Container::No && matches!(f.piece, breener_layout::Piece::Box), b.node) {
        let (e, p) = (f.border, f.padding);
        out.0.entry(n).or_insert(((f.w - e[1] - e[3] - p[1] - p[3]).max(0.0), (f.h - e[0] - e[2] - p[0] - p[2]).max(0.0)));
    }
    f.children.iter().for_each(|c| rooms(tree, c, out));
}
/// How far down the first box of one of these elements is.
fn find(tree: &Tree, f: &Frag, nodes: &HashSet<NodeId>, y: f32) -> Option<f32> {
    let y = y + f.y + f.shift.1;
    if !matches!(f.piece, breener_layout::Piece::Line) && tree[f.id].node.is_some_and(|n| nodes.contains(&n)) {
        return Some(y);
    }
    f.children.iter().find_map(|c| find(tree, c, nodes, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_page_that_nobody_sees_is_the_same_when_it_is_seen() {
        let (tell, from) = channel();
        let (out, heard) = channel();
        std::thread::spawn(move || run(from, Box::new(move |m| drop(out.send(m)))));
        // Until the wanted one comes. There are no fonts here.
        let next = |want: &dyn Fn(&FromPage) -> bool| loop {
            match heard.recv_timeout(Duration::from_secs(20)).unwrap() {
                FromPage::Font { number, .. } => tell.send(ToPage::Font { number, bytes: None }).unwrap(),
                m if want(&m) => return m,
                _ => {}
            }
        };
        let places = || {
            tell.send(ToPage::Places).unwrap();
            let FromPage::Places { text } = next(&|m| matches!(m, FromPage::Places { .. })) else { unreachable!() };
            text
        };
        let view = |w: f32| View { w, h: 600.0, scale: 1.0, dark: false };
        let text = "data:text/html,<!doctype html><body style='margin:0'><div style='width:50%25;height:30px'></div><div style='height:9px'></div>";
        tell.send(ToPage::Open { url: text.into(), view: view(800.0) }).unwrap();
        next(&|m| matches!(m, FromPage::Scene { .. }));
        let first = places();
        assert!(first.contains("400"), "{first}");
        tell.send(ToPage::Shown { now: false }).unwrap();
        std::thread::sleep(SLEEPS + Duration::from_millis(200));
        assert_eq!(places(), first);
        // Another size counts from when it is seen again.
        tell.send(ToPage::View { view: view(600.0) }).unwrap();
        tell.send(ToPage::Shown { now: true }).unwrap();
        next(&|m| matches!(m, FromPage::Scene { scene } if scene.w == 600.0));
        assert!(places().contains("300"));
    }
}
