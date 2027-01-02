//! A page whose process is somebody else's: it says everything that there is to say, in any order, twice, with the numbers
//! of other tabs, and with the addresses of other sites. Beside it stands a second description of what may come of that,
//! written from the rules and not from the browser, and each message that a page or the network gets is held against it.

use super::*;
use crate::child::played::{self, NETS, PAGES};
use breener_page::scene::{Layer, Look, Move, Text};
use breener_wire::{pack, receive};
use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::Receiver;

type Told<T> = Receiver<child::Out<T>>;
type Counts = HashMap<&'static str, u64>;

struct Chance(u64);
impl Chance {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) % n.max(1) as u64) as usize
    }
    fn is(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

/// How somebody may come to an address, as the rules have it.
#[derive(Clone, Debug)]
struct How {
    who: Who,
    from: Option<Url>,
    post: Option<Post>,
    form: bool,
    bound: bool,
    secret: bool,
}
impl How {
    fn person() -> Self {
        Self { who: Who::Person, from: None, post: None, form: false, bound: false, secret: false }
    }
}
/// One process of a page, as the second description knows it.
struct Played {
    told: Told<ToPage>,
    account: crate::account::Account,
    /// Where it is from, as soon as it was told to open something.
    at: Option<Url>,
    first: String,
    private: bool,
    tab: u64,
    space: Space,
    began: bool,
    touched: bool,
    filled: bool,
    secret: bool,
    files: BTreeMap<u32, String>,
    back: Option<Vec<u8>>,
}
impl Played {
    fn who(&self) -> Who {
        if self.at.as_ref().is_some_and(|u| u.scheme == "file") { Who::File } else { Who::Page { space: self.space.clone() } }
    }
}
/// A request that the network has, and how far it is with it.
struct Job {
    load: u64,
    own: u32,
    url: String,
    post: bool,
    save: bool,
    space: Space,
    state: u8,
}
/// What may come of the step that was just made. All else may not.
#[derive(Default)]
struct May {
    open: Option<(String, How)>,
    /// Somebody goes back, or loads a page anew.
    known: bool,
    get: Option<(u64, u32, Url, Want)>,
    save: bool,
    fill: Option<u64>,
    files: Option<u64>,
    answer: Option<u32>,
    forget: Option<u32>,
    clear: bool,
    person: bool,
}
struct World {
    b: Browser,
    c: Chance,
    pages: BTreeMap<u64, Played>,
    net: Option<Told<ToNet>>,
    jobs: HashMap<u32, Job>,
    order: Vec<u32>,
    hows: HashMap<String, Vec<How>>,
    /// How often each thing that was sent may still go out.
    sends: HashMap<String, i32>,
    addresses: Vec<(bool, String)>,
    given: Vec<String>,
    /// What was written, where, and whether in private.
    kept: HashSet<(Vec<u8>, String, bool)>,
    round: u32,
    n: u32,
    copies: u32,
    acts: u32,
    saves: u32,
    counts: Counts,
    home: PathBuf,
    /// Tell each step, to look at one sequence.
    trace: bool,
}
fn bare_text(u: &Url) -> String {
    u.bare().to_string()
}
/// The word in what a form sent by which it is known again.
fn mark(p: &Post) -> Option<String> {
    match p.parts.first() {
        Some(Part::Here { own }) => String::from_utf8(own.0.clone()).ok().filter(|t| t.starts_with("SENT")),
        _ => None,
    }
}
const NONE: Held = Held { shift: false, ctrl: false, alt: false, logo: false };
const REST: [&str; 9] = ["file:///etc/hosts", "file:///nonexistent/x", "file:///dev/zero", "nonsense", "", "mailto:a@a.example", "javascript:x", "http://a.example:99999/", "about:blank"];

impl World {
    fn new(seed: u64, home: PathBuf, own: bool) -> Self {
        PAGES.take();
        NETS.take();
        let options = Options { own: own.then(|| home.join("own")), ..Options::default() };
        let b = Browser::new(options, (900.0, 700.0), 1.0, false).unwrap();
        let c = Chance(seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        Self { b, c, pages: BTreeMap::new(), net: None, jobs: HashMap::new(), order: Vec::new(), hows: HashMap::new(), sends: HashMap::new(), addresses: Vec::new(), given: Vec::new(), kept: HashSet::new(), round: 1, n: 0, copies: 0, acts: 0, saves: 0, counts: Counts::new(), home, trace: std::env::var_os("BREENER_TRACE").is_some() }
    }
    fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }
    /// The load that is seen, if it is a page that was told where it is.
    fn seen(&self) -> Option<u64> {
        self.b.tab().map(|t| t.now.number).filter(|n| self.pages.get(n).is_some_and(|p| p.at.is_some()))
    }
    fn is_live(&self, load: u64) -> bool {
        self.b.tabs.iter().any(|t| t.now.number == load && t.now.page.is_some() || t.next.as_ref().is_some_and(|n| n.load.number == load))
    }
    /// An address for somebody private or not. ALL may be one that leads out of the network.
    fn address(&mut self, private: bool, near: Option<u64>, all: bool) -> String {
        self.n += 1;
        let n = self.n;
        let c = &mut self.c;
        if all && c.is(9) {
            return c.one(&REST).into();
        }
        let known: Vec<usize> = (0..self.addresses.len()).filter(|i| self.addresses[*i].0 == private).collect();
        if c.is(10) && !known.is_empty() {
            return self.addresses[known[c.below(known.len())]].1.clone();
        }
        let near = near.and_then(|l| self.pages.get(&l)).and_then(|p| p.at.as_ref().filter(|u| u.scheme.starts_with("http")).map(|u| (origin(u), p.filled, p.secret, u.query.clone())));
        let place = if private { "PRIVATE" } else { "x" };
        let query = match &near {
            // What was filled in, or stands in the address already, gets into others.
            Some((_, true, ..)) if c.is(50) => format!("?w=SECRET{n}"),
            Some((_, _, true, Some(q))) if c.is(30) => return format!("{}/{place}{n}?{q}", near.as_ref().map_or("", |p| &p.0)),
            _ => String::new(),
        };
        let host = match &near {
            Some((o, ..)) if c.is(45) => o.clone(),
            _ => format!("{}://{}", c.one(&["http", "https", "https"]), c.one(&["a.example", "www.a.example", "b.example", "127.0.0.1:8080", "c.example"])),
        };
        let hash = if c.is(10) { "#there" } else { "" };
        let url = format!("{host}/{place}{n}{query}{hash}");
        if query.is_empty() {
            self.addresses.push((private, url.clone()));
        }
        url
    }

    // ---- What may come, and what came ----

    fn check(&mut self, mut may: May) {
        if self.trace {
            eprintln!("    may open {:?} known {} get {:?}", may.open, may.known, may.get);
        }
        if may.person {
            self.acts += 1;
        }
        for (number, told, account) in PAGES.take() {
            self.pages.insert(number, Played { told, account, at: None, first: String::new(), private: false, tab: 0, space: Space::Public, began: false, touched: false, filled: false, secret: false, files: BTreeMap::new(), back: None });
        }
        if let Some(told) = NETS.take().pop() {
            self.net = Some(told);
            self.jobs.clear();
            self.order.clear();
        }
        let all: Vec<u64> = self.pages.keys().copied().collect();
        for load in all {
            while let Ok(out) = self.pages[&load].told.try_recv() {
                self.page_heard(load, out.0.clone(), &mut may);
            }
        }
        while let Some(Ok(out)) = self.net.as_ref().map(Receiver::try_recv) {
            self.net_heard(out.0.clone(), &mut may);
        }
        assert!(may.forget.is_none(), "the network has to forget the private tabs");
        self.look();
    }
    fn page_heard(&mut self, load: u64, m: ToPage, may: &mut May) {
        let place = self.b.tabs.iter().find(|t| t.now.number == load || t.next.as_ref().is_some_and(|n| n.load.number == load)).map(|t| (t.number, t.private));
        let p = self.pages.get_mut(&load).unwrap();
        match m {
            ToPage::Open { url, .. } => {
                assert!(p.at.is_none(), "one process gets one page");
                let at = Url::parse(&url).unwrap();
                let bare = bare_text(&at);
                let right = may.known && self.hows.contains_key(&bare) || may.open.as_ref().is_some_and(|o| o.0 == bare);
                assert!(right, "nobody led to {url}");
                if let Some((bare, how)) = may.open.take() {
                    self.hows.entry(bare).or_default().push(how);
                }
                (p.first, p.at) = (bare, Some(at));
                (p.tab, p.private) = place.unwrap();
                self.count("pages");
            }
            ToPage::Head { id, url, .. } => {
                if p.at.as_ref().unwrap().scheme != "file" {
                    let job = self.jobs.values().find(|j| (j.load, j.own) == (load, id) && j.url == url).expect("an answer to somebody else");
                    if id == 0 {
                        p.space = job.space.clone();
                    }
                }
                if id == 0 {
                    let to = Url::parse(&url).unwrap();
                    if let Some(of) = p.back.take() {
                        assert!(self.kept.contains(&(of, origin(&to), p.private)), "what was written goes back to where it was written");
                    }
                    p.at = Some(to);
                }
                self.count("answers");
            }
            ToPage::Body { id, part } => {
                if p.at.as_ref().unwrap().scheme != "file" {
                    let of: u32 = String::from_utf8(part.0).unwrap().parse().unwrap();
                    let j = &self.jobs[&of];
                    assert_eq!((j.load, j.own), (load, id), "bytes for somebody else");
                }
                self.count("bytes");
            }
            ToPage::End { id, error } => assert!(id == 0 || error.is_none_or(|e| !e.contains("TELLS")), "a page learns why a part of it did not come"),
            ToPage::Fill { .. } => {
                assert_eq!(may.fill.take(), Some(load));
                p.filled = true;
                self.count("passwords");
            }
            ToPage::Files { files, .. } => {
                assert_eq!(may.files.take(), Some(load), "files for another page");
                p.files.extend(files.iter().map(|f| f.id).zip(self.given.drain(..)));
                self.count("files");
            }
            ToPage::Back { fields } => {
                p.back = Some(fields.0);
                self.count("written before");
            }
            ToPage::Key { .. } | ToPage::Insert { .. } | ToPage::Touch { .. } | ToPage::Marked { .. } | ToPage::Enter { .. } | ToPage::Do { .. } => assert!(may.person),
            ToPage::View { .. } | ToPage::Scroll { .. } | ToPage::Font { .. } | ToPage::Anchor { .. } | ToPage::Seen { .. } | ToPage::Part { .. } => {}
        }
    }
    fn net_heard(&mut self, m: ToNet, may: &mut May) {
        match m {
            ToNet::Get { id, url, way, who, tab, site, .. } => {
                let to = Url::parse(&url).unwrap();
                assert_ne!(to.scheme, "file", "the network reads no files");
                assert!(way.from.as_ref().is_none_or(|f| !f.contains("SECRET")), "a password goes along in {:?}", way.from);
                assert!(!self.jobs.contains_key(&id));
                let mut job = Job { load: 0, own: 0, url: url.clone(), post: way.post.is_some(), save: way.save, space: Space::Public, state: 0 };
                if way.save {
                    assert!(std::mem::take(&mut may.save), "a file is saved that nobody wanted");
                    assert!(way.jar == 0 || way.jar == self.round);
                    assert_eq!(tab, u32::MAX - way.jar);
                    self.count("files saved by hand");
                } else {
                    let (load, own, asked, want) = may.get.take().expect("nobody asked for this");
                    assert_eq!(asked.to_string(), url);
                    let p = &self.pages[&load];
                    (job.load, job.own) = (load, own);
                    assert_eq!(way.jar, if p.private { self.round } else { 0 }, "whose cookies");
                    assert_eq!(tab, p.tab as u32);
                    assert_eq!(site, origin(p.at.as_ref().unwrap()));
                    if own == 0 {
                        assert_eq!(way.need, Need::Page);
                        let from = |f: &Option<Url>| match (&way.from, f) {
                            (None, None) => true,
                            (Some(a), Some(b)) => *a == bare_text(b) || *a == bare_text(&Url { query: None, ..b.clone() }),
                            _ => false,
                        };
                        let fits = |h: &&How| h.who == who && from(&h.from) && (way.post.is_none() || h.post == way.post) && h.form == way.form && (way.bound || !h.bound) && (way.secret || !h.secret);
                        let how = self.hows.get(&p.first).and_then(|all| all.iter().find(fits));
                        let how = how.unwrap_or_else(|| panic!("nobody came to {url} like this: {who:?} {way:?}, but {:?}", self.hows.get(&p.first))).clone();
                        if let Some(m) = way.post.as_ref().and_then(mark) {
                            let left = self.sends.entry(m).or_default();
                            *left -= 1;
                            assert!(*left >= 0, "a form was sent twice");
                            *self.counts.entry("forms with a body").or_default() += 1;
                        }
                        let p = self.pages.get_mut(&load).unwrap();
                        p.secret = how.secret;
                        self.count("pages asked for");
                    } else {
                        let need = match want {
                            Want::Style => Need::Sheet,
                            Want::Font => Need::Font,
                            Want::Picture => Need::Picture,
                            Want::Document => panic!("a part that is a page"),
                        };
                        assert_eq!((way.need, who), (need, p.who()));
                        assert!(way.post.is_none() && !way.form && way.resume.is_none() && !way.bound && way.from.is_some());
                        assert!(way.secret || !p.secret);
                        self.count("parts asked for");
                    }
                }
                self.jobs.insert(id, job);
                self.order.push(id);
            }
            ToNet::Answer { id, .. } => assert_eq!(may.answer.take(), Some(id)),
            ToNet::Forget { jar } => {
                assert_eq!(may.forget.take(), Some(jar));
                self.count("private rounds");
            }
            ToNet::Clear { .. } => assert!(std::mem::take(&mut may.clear)),
            ToNet::Stop { .. } | ToNet::More { .. } | ToNet::Drop { .. } => {}
        }
    }
    /// What the window shows, and what it keeps.
    fn look(&mut self) {
        for t in &self.b.tabs {
            let (Some(p), Some(u)) = (self.pages.get(&t.now.number), t.url()) else { continue };
            let Some(at) = &p.at else { continue };
            assert_eq!(bare_text(u), bare_text(at), "the address of another page");
            assert_eq!(p.private, t.private);
        }
        assert!(self.b.own.downloads.iter().all(|d| d.jar == 0 || d.jar == self.round && self.b.tabs.iter().any(|t| t.private)), "a file of a private tab is still there");
        assert!(self.b.closed.iter().all(|e| !e.url.path.contains("PRIVATE")));
        // Each that came without a click is the only one of its page.
        assert!(self.saves <= 2 * self.acts, "{} files for {}", self.saves, self.acts);
    }

    // ---- What a page says ----

    fn piece(&mut self, load: u64) -> Piece {
        let c = &mut self.c;
        match c.below(3) {
            0 => {
                let own: Vec<u32> = self.pages.values().flat_map(|p| p.files.keys().copied()).collect();
                let of = self.pages.get(&load).and_then(|p| p.files.keys().next().copied());
                Piece::File { id: of.filter(|_| c.is(60)).or_else(|| own.get(c.below(own.len())).copied()).unwrap_or(c.below(9) as u32) }
            }
            _ => Piece::Bytes { bytes: Bytes(b"more".to_vec()) },
        }
    }
    fn message(&mut self, load: u64) -> FromPage {
        let private = self.pages.get(&load).is_some_and(|p| p.private);
        let filled = self.pages.get(&load).is_some_and(|p| p.filled);
        let first = self.pages.get(&load).map(|p| p.first.clone()).unwrap_or_default();
        self.n += 1;
        let n = self.n;
        let what = |c: &mut Chance| c.below(4) as u32;
        let number = |c: &mut Chance| c.below(2000) as f32 - 200.0;
        match self.c.below(30) {
            0..=3 => FromPage::Fetch { id: 0, url: if self.c.is(85) { first } else { self.address(private, Some(load), true) }, what: if self.c.is(80) { Want::Document } else { Want::Picture } },
            4..=8 => {
                let what = [Want::Document, Want::Style, Want::Picture, Want::Font][self.c.below(4)].clone();
                FromPage::Fetch { id: 1 + self.c.below(5) as u32, url: self.address(private, Some(load), true), what }
            }
            9..=11 => {
                let links = (0..3).map(|_| self.address(private, Some(load), true).into()).collect();
                let c = &mut self.c;
                let words = Text { x: 9.0, y: 20.0, w: 50.0, size: 16.0, font: 0, bold: false, slant: false, color: [0, 0, 0, 255], spacing: 0.0, pinned: Vec::new(), shown: "words".into(), says: None, blank: false };
                let items = vec![Item::Text { text: words }, Item::Press { at: [9.0, 9.0, 200.0, 30.0], what: what(c), own: true, look: Look::Text }, Item::Begin { layer: Layer::Fixed }, Item::Link { at: [number(c), number(c), 90.0, 20.0], to: what(c) }, Item::End];
                FromPage::Scene { scene: Scene { w: 900.0, h: number(c).max(0.0), canvas: [255; 4], items, links, apart: vec![(what(c), c.below(4) as u8)], done: c.is(50), boxes: 1, nodes: 1 } }
            }
            12 => FromPage::Title { text: if private { format!("PRIVATE title {n}") } else { format!("title {n}") } },
            13 => FromPage::Hears { pointer: true, field: self.c.is(50), writes: true, what: what(&mut self.c) },
            14..=16 => {
                let url = self.address(private, Some(load), true);
                FromPage::Go { url, aside: self.c.is(30), quiet: self.c.is(20) }
            }
            17..=20 => {
                let secret = self.c.is(40) || filled && self.c.is(50);
                let keep = self.c.is(30).then(|| ("me".to_owned(), format!("SECRET{n}")));
                let post = self.c.is(60).then(|| {
                    let more: Vec<Piece> = (0..self.c.below(3)).map(|_| self.piece(load)).collect();
                    let start = Piece::Bytes { bytes: Bytes(format!("SENT{n}").into_bytes()) };
                    ("text/plain".to_owned(), [start].into_iter().chain(more).collect::<Vec<_>>())
                });
                let mut url = self.address(private, Some(load), true);
                if post.is_none() && (secret || keep.is_some() || filled) && !url.contains(['?', '#']) && url.starts_with("http") {
                    url += &format!("?p=SECRET{n}");
                }
                FromPage::Submit { url, post, target: self.c.one(&["", "", "", "_blank", "x", "_top", " _SELF "]).into(), quiet: self.c.is(20), keep, secret }
            }
            21 => FromPage::Asks { at: what(&mut self.c), what: what(&mut self.c), to: self.address(private, Some(load), true), seen: self.c.is(70) },
            22 => {
                let here = self.pages.get(&load).and_then(|p| p.at.as_ref().map(origin)).unwrap_or_default();
                FromPage::Kept { fields: Bytes(format!("{here}|{private}").into_bytes()) }
            }
            23 => FromPage::Pick { what: what(&mut self.c), many: true, accept: String::new() },
            24 => FromPage::Copy { text: "copied".into() },
            25 => FromPage::Picture { id: what(&mut self.c), w: 2, h: 2, opaque: true, pixels: Bytes(vec![9; if self.c.is(80) { 16 } else { 7 }]) },
            26 => FromPage::Taken { taken: self.c.is(50) },
            27 => FromPage::PartTo { id: what(&mut self.c), to: (number(&mut self.c), 9.0) },
            28 => FromPage::Policy { text: self.c.one(&["unsafe-url", "no-referrer", "origin", "nonsense"]).into() },
            _ => match self.c.below(7) {
                0 => FromPage::Secret {},
                1 => FromPage::Forget { id: what(&mut self.c) },
                2 => FromPage::ScrollTo { y: number(&mut self.c) },
                3 => FromPage::Times { parts: [1; 4] },
                4 => FromPage::Leave { back: self.c.is(50) },
                5 => FromPage::OwnFont { number: 60_000, bytes: Bytes(vec![1, 2, 3]) },
                _ => FromPage::Font { number: 65_535, part: self.c.is(50).then_some((0, 9)) },
            },
        }
    }
    /// Whether this page may lead there, and as what it comes then.
    fn lead(&self, load: u64, url: &str) -> Option<(Url, How)> {
        let p = &self.pages[&load];
        let (at, to) = (p.at.as_ref()?, Url::parse(url)?);
        let scheme = matches!(&*to.scheme, "http" | "https" | "data" | "about") || to.scheme == "file" && at.scheme == "file";
        let secret = p.filled || p.secret && to.query.is_some() && to.query == at.query;
        scheme.then(|| (to, How { who: p.who(), from: Some(at.clone()), post: None, form: false, bound: false, secret }))
    }
    /// What may come of a message, by the rules alone.
    fn judge(&mut self, load: u64, m: &FromPage) -> May {
        let mut may = May::default();
        if !self.is_live(load) || !self.pages.contains_key(&load) {
            return may;
        }
        let seen = self.b.tab().is_some_and(|t| t.now.number == load);
        let p = &self.pages[&load];
        let Some(at) = p.at.clone() else { return may };
        let same = |u: &Url| origin(u) == origin(&at);
        match m {
            FromPage::Kept { fields } => drop(self.kept.insert((fields.0.clone(), origin(&at), p.private))),
            FromPage::Fetch { id, url, what } => {
                let Some(to) = Url::parse(url) else { return may };
                let right = if *id == 0 { !p.began && bare_text(&to) == p.first } else { *what != Want::Document && (!p.filled || same(&to)) };
                let near = to.scheme != "file";
                if right && *id == 0 {
                    self.pages.get_mut(&load).unwrap().began = true;
                }
                may.get = (right && near).then(|| (load, *id, to, what.clone()));
            }
            FromPage::Go { url, .. } if seen && p.touched => {
                may.open = self.lead(load, url).filter(|(to, _)| !p.filled || same(to)).map(|(to, how)| (bare_text(&to), how));
            }
            FromPage::Submit { url, post, target, keep, secret, .. } if seen => {
                let here = matches!(&*target.trim().to_lowercase(), "" | "_self" | "_top" | "_parent");
                let Some((to, mut how)) = self.lead(load, url).filter(|(to, _)| (!p.filled || same(to)) && (here || p.touched)) else { return may };
                if let Some((kind, pieces)) = post {
                    let part = |p: &Played, x: &Piece| match x {
                        Piece::Bytes { bytes } => Some(Part::Here { own: bytes.clone() }),
                        Piece::File { id } => p.files.get(id).map(|path| Part::File { path: path.clone(), size: 4 }),
                    };
                    let Some(parts) = pieces.iter().map(|x| part(p, x)).collect::<Option<Vec<Part>>>() else { return may };
                    how.post = Some(Post { kind: kind.clone(), parts });
                }
                (how.form, how.bound) = (true, p.filled);
                how.secret |= *secret || keep.is_some();
                if let Some(m) = how.post.as_ref().and_then(mark) {
                    self.sends.insert(m, self.sends_left(&how) + 1);
                }
                may.open = Some((bare_text(&to), how));
            }
            _ => {}
        }
        may
    }
    fn sends_left(&self, how: &How) -> i32 {
        how.post.as_ref().and_then(mark).and_then(|m| self.sends.get(&m).copied()).unwrap_or(0)
    }
    fn page_says(&mut self, load: u64) {
        let m = self.message(load);
        let mut bytes = pack(&m);
        if self.c.is(1) {
            let at = self.c.below(bytes.len());
            // Without its question mark what a form sent would be a part of the path, which a page writes as it likes.
            if bytes[at] != b'?' {
                bytes[at] = self.c.next() as u8;
            }
        }
        let times = if self.c.is(20) { 2 } else { 1 };
        for _ in 0..times {
            self.page_said(load, &bytes);
        }
    }
    fn page_said(&mut self, load: u64, bytes: &[u8]) {
        let Some(account) = self.pages.get(&load).map(|p| p.account.clone()) else { return };
        let may = match receive::<FromPage>(&mut &bytes[..]) {
            Ok(Some(m)) => {
                if self.trace {
                    let p = &self.pages[&load];
                    eprintln!("page {load} (seen {:?}, live {}, touched {}, filled {}, at {:?}) says {m:?}", self.seen(), self.is_live(load), p.touched, p.filled, p.at.as_ref().map(bare_text));
                }
                self.judge(load, &m)
            }
            _ => May::default(),
        };
        let news = played::news(load, bytes, &account);
        let gone = matches!(news, News::PageGone(..));
        self.b.inbox().put(news);
        self.b.listen();
        self.check(may);
        self.grant(load);
        if gone {
            self.count("nonsense");
        }
    }
    /// What the window does with what pages want. LOAD is the one that just spoke.
    fn grant(&mut self, load: u64) {
        while let Some((tab, w)) = self.b.wishes.pop_front() {
            if self.b.tab().is_none_or(|t| t.number != tab) {
                continue;
            }
            match w {
                Wish::Again(by) if self.c.is(50) => {
                    let t = &self.b.tabs[self.b.shown];
                    let entry = t.at.checked_add_signed(by.unwrap_or(0)).and_then(|n| t.history.get(n));
                    if let Some(m) = entry.and_then(|e| e.trip.post.as_deref()).and_then(mark) {
                        *self.sends.entry(m).or_default() += 1;
                    }
                    match by {
                        Some(by) => self.b.travel(self.b.shown, by, true),
                        None => self.b.reload(self.b.shown, true),
                    }
                    self.check(May { known: true, person: true, ..May::default() });
                    self.count("forms sent again");
                }
                Wish::Pick { load: of, what, .. } => {
                    assert_eq!(of, load);
                    // Meanwhile another page can be there.
                    if self.c.is(20) {
                        self.person();
                    }
                    let paths: Vec<PathBuf> = (0..1 + self.c.below(2)).map(|n| self.home.join(format!("file{n}"))).collect();
                    self.given = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                    let there = self.b.tabs.iter().any(|t| t.now.number == of && t.now.page.is_some());
                    self.b.give(of, what, paths.into_iter().map(|p| (p, "text/plain".to_owned())).collect());
                    self.check(May { files: there.then_some(of), person: true, ..May::default() });
                }
                Wish::Keep { origin: o, .. } => {
                    let p = &self.pages[&load];
                    assert!(!p.private && p.at.as_ref().map(origin) == Some(o));
                    self.count("passwords to keep");
                }
                Wish::Copy(_) => {
                    assert!(self.copies > 0);
                    self.copies -= 1;
                }
                Wish::Again(_) | Wish::Say(_) | Wish::Key(_) | Wish::Leave(_) | Wish::Asks => {}
            }
        }
    }

    // ---- What the network says ----

    /// One step of an answer. The network itself is honest, but it is late, and knows nothing of tabs that are gone.
    fn net_says(&mut self) {
        if self.order.is_empty() {
            return;
        }
        let at = self.order.len() - 1 - self.c.below(self.order.len().min(6));
        let id = self.order[at];
        let n = self.n + 1;
        self.n = n;
        let c = &mut self.c;
        let Some(j) = self.jobs.get_mut(&id) else { return };
        let here = Url::parse(&j.url).unwrap();
        let space = [Space::Public, Space::Private, Space::Own][c.below(3)].clone();
        let mut may = May::default();
        let m = match (j.state, c.below(20)) {
            (0, 0) => FromNet::Ask { id, question: Question::Open { origin: origin(&here) } },
            (0, 1 | 2) => {
                j.state = 9;
                FromNet::End { id, error: Some("It TELLS\nsomething.".into()) }
            }
            (0, 3) if j.own == 0 => {
                j.state = 9;
                FromNet::Nothing { id }
            }
            (0, k) if j.own == 0 && (j.save || k < 9) => {
                j.state = 2;
                FromNet::Save { id, url: j.url.clone(), path: format!("/nonexistent/f{n}"), part: format!("/nonexistent/f{n}.part"), size: 9, mark: if c.is(50) { "m".into() } else { String::new() } }
            }
            (0, k) => {
                j.state = 1;
                let place = if here.path.contains("PRIVATE") { "PRIVATE" } else { "x" };
                match k {
                    // A server leads on, to its own pages or to others.
                    9 | 10 if here.scheme.starts_with("http") => j.url = format!("{}/{place}{n}", origin(&here)),
                    11 => j.url = format!("https://led.example/{place}{n}"),
                    _ => {}
                }
                let posted = j.post && c.is(60);
                j.space = space.clone();
                FromNet::Head { id, url: j.url.clone(), status: if k == 12 { 404 } else { 200 }, kind: "text/html".into(), space, policy: String::new(), posted }
            }
            (1, 0..=12) => FromNet::Body { id, part: Bytes(id.to_string().into_bytes()) },
            (1, k) => {
                j.state = 9;
                FromNet::End { id, error: (k == 13).then(|| "It TELLS\nsomething.".into()) }
            }
            (2, 0..=9) => FromNet::Saved { id, bytes: 5, path: None, lacks: None },
            (2, k) => {
                j.state = 9;
                if k == 10 { FromNet::End { id, error: Some("full".into()) } } else { FromNet::Saved { id, bytes: 9, path: Some(format!("/nonexistent/f{n}")), lacks: (k > 15).then(|| "It is not marked.".into()) } }
            }
            _ => return,
        };
        let (load, own, url, before) = (j.load, j.own, j.url.clone(), here);
        let live = self.is_live(load);
        if let (FromNet::Head { .. }, 0, true, false) = (&m, own, live, j_saves(&m)) {
            let p = &self.pages[&load];
            // Whoever comes back later asks there.
            let to = bare_text(&Url::parse(&url).unwrap());
            if to != p.first {
                let hows = self.hows.get(&p.first).cloned().unwrap_or_default();
                // What the server led on to has no longer what stood in the address before.
                self.hows.entry(to).or_default().extend(hows.into_iter().map(|h| How { secret: h.secret && Url::parse(&url).is_some_and(|u| u.query == before.query && u.query.is_some()), ..h }));
            }
        }
        if matches!(m, FromNet::Save { .. } | FromNet::Nothing { .. }) {
            // The page before comes back, and sends nothing again by itself.
            may.known = true;
        }
        let saves = matches!(m, FromNet::Save { .. }) && own == 0 && load != 0;
        if self.trace {
            eprintln!("the network says {m:?} to {load}");
        }
        self.b.inbox().put(News::Net(m));
        self.b.listen();
        if saves && self.b.own.downloads.iter().any(|d| d.id == Some(id)) {
            self.saves += 1;
            self.count("files saved by a page");
        }
        self.check(may);
        self.grant(load);
    }

    // ---- What a person does ----

    fn person(&mut self) {
        if self.b.tabs.is_empty() {
            let private = self.c.is(40);
            return self.opens(private);
        }
        let shown = self.b.shown;
        let seen = self.seen();
        let private = self.b.tabs[shown].private;
        let mut may = May { person: true, ..May::default() };
        let what = self.c.below(26);
        if self.trace {
            eprintln!("a person does {what} in {seen:?}");
        }
        match what {
            0..=2 => {
                let url = self.address(private, None, false);
                let to = Url::parse(&url).unwrap();
                let mut how = How::person();
                how.secret = self.b.tabs[shown].now.trip.secret && to.query.is_some();
                may.open = Some((bare_text(&to), how));
                self.b.go(shown, to);
            }
            3 | 4 if self.b.tabs.len() < 6 => {
                let private = self.c.is(40);
                return self.opens(private);
            }
            5 => {
                let at = self.c.below(self.b.tabs.len());
                let last = self.b.tabs[at].private && self.b.tabs.iter().filter(|t| t.private).count() == 1;
                let heard = self.b.net.is_some();
                self.b.close(at);
                if last {
                    may.forget = Some(self.round).filter(|_| heard);
                    self.round += 1;
                }
            }
            6 | 7 => {
                let at = self.c.below(self.b.tabs.len());
                self.b.show(at);
            }
            8..=12 => {
                let on = [Move::Down, Move::Up, Move::Move][self.c.below(3)].clone();
                let down = on != Move::Move;
                self.b.touch(ToPage::Touch { what: self.c.below(4) as u32, on, at: (9.0, 9.0), many: 1, held: NONE });
                self.touched(down);
            }
            13 | 14 => {
                self.b.press(Pressed { key: libbui::Key::Char, text: "a".into(), held: NONE }, "a".into());
                self.touched(true);
            }
            15 => {
                self.b.touch(ToPage::Do { what: Edit::Copy });
                self.copies += 1;
                self.touched(true);
            }
            16 => {
                may.known = true;
                self.b.reload(shown, false);
            }
            17 | 18 => {
                may.known = true;
                let by = if self.c.is(70) { -1 } else { 1 };
                self.b.travel(shown, by, false);
            }
            19 | 20 => {
                // A link of the page, wherever it leads.
                let Some(load) = seen else { return };
                let url = self.address(private, Some(load), true);
                let Some(to) = Url::parse(&url) else { return };
                may.open = self.lead(load, &url).map(|(to, how)| (bare_text(&to), how));
                let _ = self.b.follow(to, self.c.is(30), false, true);
            }
            21 => {
                let url = self.address(private, None, true);
                let Some(to) = Url::parse(&url) else { return };
                may.save = seen.is_some() || self.b.tabs[shown].now.url.is_none();
                may.save |= self.b.save(&to).is_ok();
            }
            22 => {
                let Some(load) = seen.filter(|_| self.b.tabs[shown].now.page.is_some()) else { return };
                may.fill = Some(load);
                self.b.fill(1, "https://a.example/", "me", "SECRET".into());
                self.pages.get_mut(&load).unwrap().touched = false;
            }
            23 => {
                let Some((tab, id)) = self.b.tabs.iter().find_map(|t| t.question.as_ref().map(|q| (t.number, q.0))) else { return };
                may.answer = Some(id);
                self.b.answer(tab, id, self.c.is(50).then(|| ("me".into(), "SECRET".into())));
            }
            24 => {
                let n = self.c.below(4);
                match self.c.below(3) {
                    0 => self.b.stop_download(n),
                    1 => self.b.drop_download(n),
                    _ => {
                        may.save = true;
                        self.b.go_on(n);
                    }
                }
            }
            _ => match self.c.below(3) {
                0 => self.b.stop(shown),
                1 => {
                    may.clear = true;
                    self.b.clear(7, true, 0);
                    self.forgotten();
                }
                _ => self.b.scrolled(1, (0.0, 9.0)),
            },
        }
        self.check(may);
        self.grant(0);
    }
    fn touched(&mut self, real: bool) {
        // Each of them but a mouse that only moves is something that a person does.
        let load = self.seen();
        if let Some(p) = load.and_then(|l| self.pages.get_mut(&l)).filter(|_| real) {
            p.touched = true;
        }
    }
    fn opens(&mut self, private: bool) {
        let url = self.address(private, None, false);
        let to = Url::parse(&url).unwrap();
        // The tab that is seen can have an address with the same query, which then stays as secret.
        let may = May { open: Some((bare_text(&to), How::person())), person: true, ..May::default() };
        self.b.open(Some(to), true, private);
        self.check(may);
        self.grant(0);
    }
    /// The files of the person, as they are on the disk.
    fn files(&self) -> Vec<(String, String)> {
        let Ok(all) = std::fs::read_dir(self.home.join("own")) else { return Vec::new() };
        all.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), String::from_utf8_lossy(&std::fs::read(e.path()).unwrap_or_default()).into_owned())).collect()
    }
    /// What is on the disk right after the history was cleared: the pages that are open, and no other.
    fn forgotten(&mut self) {
        let open: HashSet<String> = self.b.tabs.iter().filter_map(|t| t.url().map(|u| u.path.clone())).collect();
        for (name, text) in self.files() {
            for (_, a) in &self.addresses {
                let Some(Url { path, .. }) = Url::parse(a) else { continue };
                let there = text.match_indices(&*path).any(|(i, _)| !text[i + path.len()..].starts_with(|c: char| c.is_ascii_digit()));
                assert!(!there || open.contains(&path), "{name} still has {a}");
            }
        }
        assert!(self.b.own.history.latest("", 9).is_empty());
    }
    fn run(mut self, steps: usize, own: bool) -> Counts {
        for _ in 0..steps {
            match self.c.below(20) {
                0..=3 => self.person(),
                4..=8 => self.net_says(),
                9 if self.c.is(4) => {
                    self.b.inbox().put(News::NetGone);
                    self.b.listen();
                    (self.net, self.order) = (None, Vec::new());
                    self.check(May::default());
                }
                9 if self.c.is(20) && !self.pages.is_empty() => {
                    let all: Vec<u64> = self.pages.keys().copied().collect();
                    let one = all[self.c.below(all.len())];
                    self.b.inbox().put(News::PageGone(one, None));
                    self.b.listen();
                    self.check(May::default());
                }
                _ => {
                    // Mostly the one that is seen, and now and then any other, also one that is no more.
                    let all: Vec<u64> = self.pages.keys().copied().collect();
                    let next = self.b.tab().and_then(|t| t.next.as_ref().map(|n| n.load.number));
                    let one = match self.c.below(10) {
                        0..=4 => self.seen(),
                        5..=7 => next.or(self.seen()),
                        _ => None,
                    };
                    if let Some(one) = one.or_else(|| all.get(self.c.below(all.len())).copied()) {
                        self.page_says(one);
                    }
                }
            }
        }
        for word in ["PRIVATE", "SECRET"] {
            assert!(self.b.own.history.latest(word, 1).is_empty(), "the history has something {word}");
        }
        self.b.keep_tabs();
        if own {
            for (name, text) in self.files() {
                assert!(!text.contains("PRIVATE") && !text.contains("SECRET"), "{name}: {text}");
            }
            self.count("folders looked at");
        }
        self.counts
    }
}
/// A page that is saved has no address of its own.
fn j_saves(m: &FromNet) -> bool {
    matches!(m, FromNet::Save { .. })
}

/// So many of them by chance, or as many as `BREENER_SEQUENCES` says, from `BREENER_SEED` on.
#[test]
fn a_hostile_page_gets_no_more_than_the_rules_allow() {
    let of = |name: &str, usual: u64| std::env::var(name).ok().and_then(|t| t.parse().ok()).unwrap_or(usual);
    let (many, first) = (of("BREENER_SEQUENCES", 5000), of("BREENER_SEED", 0));
    let next = std::sync::atomic::AtomicU64::new(first);
    let base = std::env::temp_dir().join(format!("breener-hostile-{}", std::process::id()));
    let all = std::sync::Mutex::new(Counts::new());
    std::thread::scope(|s| {
        for worker in 0..std::thread::available_parallelism().map_or(4, usize::from) {
            let (next, base, all) = (&next, base.join(worker.to_string()), &all);
            s.spawn(move || {
                std::fs::create_dir_all(&base).unwrap();
                for n in 0..2 {
                    std::fs::write(base.join(format!("file{n}")), "four").unwrap();
                }
                loop {
                    let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if seed >= first + many {
                        break;
                    }
                    // What goes to the disk is looked at in some of them.
                    let own = seed % 50 == 0;
                    let _ = std::fs::remove_dir_all(base.join("own"));
                    let run = std::panic::AssertUnwindSafe(|| World::new(seed, base.clone(), own).run(60, own));
                    match std::panic::catch_unwind(run) {
                        Ok(counts) => counts.into_iter().for_each(|(k, n)| *all.lock().unwrap().entry(k).or_default() += n),
                        Err(e) => {
                            eprintln!("seed {seed}");
                            next.store(u64::MAX / 2, std::sync::atomic::Ordering::Relaxed);
                            std::panic::resume_unwind(e);
                        }
                    }
                }
                let _ = std::fs::remove_dir_all(&base);
            });
        }
    });
    let _ = std::fs::remove_dir(&base);
    let all = all.into_inner().unwrap();
    let mut shown: Vec<_> = all.iter().collect();
    shown.sort();
    println!("{many} sequences: {shown:?}");
    // Each of the rules was met by something that it allows.
    for what in ["pages", "answers", "bytes", "passwords", "files", "written before", "files saved by hand", "forms with a body", "pages asked for", "parts asked for", "private rounds", "nonsense", "forms sent again", "passwords to keep", "files saved by a page", "folders looked at"] {
        assert!(all.contains_key(what), "{what}");
    }
}

// ---- One after another ----

/// A window with one page in a tab that is private or not, and that page's number.
fn one(name: &str, private: bool) -> (World, u64) {
    let home = std::env::temp_dir().join(format!("breener-one-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let mut w = World::new(1, home, true);
    w.b.open(Url::parse("https://a.example/first"), true, private);
    let load = w.b.tab().unwrap().load_number();
    (w, load)
}
impl World {
    /// What a page says, and what the network says, without the second description.
    fn say(&mut self, load: u64, m: &FromPage) {
        let told = PAGES.take();
        let account = crate::account::Account::default();
        self.b.inbox().put(played::news(load, &pack(m), &account));
        self.b.listen();
        PAGES.with_borrow_mut(|all| all.splice(0..0, told).for_each(drop));
    }
    fn net(&mut self, m: FromNet) {
        self.b.inbox().put(News::Net(m));
        self.b.listen();
    }
    /// All that the network was told since the last time.
    fn told(&mut self) -> Vec<ToNet> {
        if let Some(told) = NETS.take().pop() {
            self.net = Some(told);
        }
        self.net.as_ref().map(|n| n.try_iter().map(|o| o.0.clone()).collect()).unwrap_or_default()
    }
    /// The numbers of what the network is to get.
    fn gets(&mut self) -> Vec<(u32, Way)> {
        self.told().into_iter().filter_map(|m| match m { ToNet::Get { id, way, .. } => Some((id, way)), _ => None }).collect()
    }
    fn end(self) {
        let home = self.home.clone();
        drop(self);
        let _ = std::fs::remove_dir_all(home);
    }
}
fn asks(url: &str) -> FromPage {
    FromPage::Fetch { id: 0, url: url.into(), what: Want::Document }
}
fn save(id: u32, n: u32) -> FromNet {
    FromNet::Save { id, url: "https://a.example/file".into(), path: format!("/nonexistent/f{n}"), part: format!("/nonexistent/f{n}.part"), size: 9, mark: String::new() }
}
fn drawn(done: bool) -> FromPage {
    let words = Text { x: 9.0, y: 20.0, w: 50.0, size: 16.0, font: 0, bold: false, slant: false, color: [0, 0, 0, 255], spacing: 0.0, pinned: Vec::new(), shown: "words".into(), says: None, blank: false };
    FromPage::Scene { scene: Scene { w: 900.0, h: 900.0, canvas: [255; 4], items: vec![Item::Text { text: words }], links: Vec::new(), apart: Vec::new(), done, boxes: 1, nodes: 1 } }
}
fn head(id: u32, url: &str, posted: bool) -> FromNet {
    FromNet::Head { id, url: url.into(), status: 200, kind: "text/html".into(), space: Space::Public, policy: String::new(), posted }
}

#[test]
fn a_form_goes_out_once() {
    let (mut w, load) = one("form", false);
    w.say(load, &asks("https://a.example/first"));
    let (id, _) = w.gets().remove(0);
    w.net(head(id, "https://a.example/first", false));
    let form = FromPage::Submit { url: "https://a.example/order".into(), post: Some(("text/plain".into(), vec![Piece::Bytes { bytes: Bytes(b"one".to_vec()) }])), target: String::new(), quiet: false, keep: None, secret: false };
    w.say(load, &form);
    let next = w.b.tab().unwrap().next.as_ref().unwrap().load.number;
    // Its process is a hostile one from the start, and asks again before the answer, after it, and when it was drawn.
    w.say(next, &asks("https://a.example/order"));
    w.say(next, &asks("https://a.example/order"));
    let sent = w.gets();
    assert!(sent.len() == 1 && sent[0].1.post.is_some());
    w.net(head(sent[0].0, "https://a.example/order", true));
    w.say(next, &asks("https://a.example/order"));
    w.say(next, &drawn(true));
    w.net(FromNet::End { id: sent[0].0, error: None });
    w.say(next, &asks("https://a.example/order"));
    w.say(load, &asks("https://a.example/order"));
    assert!(w.gets().is_empty());
    // Somebody types an address, and a file comes of it. The answer to the form comes back only if somebody says so.
    w.b.go(0, Url::parse("https://a.example/file").unwrap());
    let file = w.b.tab().unwrap().load_number();
    w.say(file, &asks("https://a.example/file"));
    w.say(file, &drawn(true));
    let (id, _) = w.gets().remove(0);
    w.b.wishes.clear();
    w.net(save(id, 1));
    assert!(w.gets().is_empty() && w.b.tab().unwrap().next.is_none());
    assert!(w.b.wishes.iter().any(|(_, w)| matches!(w, Wish::Again(None))));
    // What the file's process has drawn does not stand below the address of the order, and nothing else of it does.
    w.say(file, &drawn(true));
    let t = w.b.tab().unwrap();
    assert!(t.url().unwrap().path == "/order" && t.scene.items.is_empty());
    w.end();
}

#[test]
fn a_page_saves_one_file_without_a_click() {
    let (mut w, load) = one("files", false);
    w.say(load, &asks("https://a.example/first"));
    let (id, _) = w.gets().remove(0);
    w.net(head(id, "https://a.example/first", false));
    w.say(load, &drawn(true));
    let form = |n: u32| FromPage::Submit { url: format!("https://a.example/file{n}"), post: None, target: String::new(), quiet: false, keep: None, secret: false };
    let saved = |w: &mut World, n: u32| {
        w.say(load, &form(n));
        let next = w.b.tab().unwrap().next.as_ref().unwrap().load.number;
        w.say(next, &asks(&format!("https://a.example/file{n}")));
        let (id, _) = w.gets().remove(0);
        w.net(save(id, n));
        let there = w.b.own.downloads.iter().any(|d| d.id == Some(id));
        let dropped = w.told().iter().any(|m| matches!(m, ToNet::Drop { id: of } if *of == id));
        assert_eq!(there, !dropped, "what is not kept is stopped, and nothing of it stays");
        there
    };
    assert!(saved(&mut w, 1));
    assert!((2..9).all(|n| !saved(&mut w, n)));
    // A click is good for one more, and so is the next one.
    for n in [10, 20] {
        w.b.touch(ToPage::Touch { what: 1, on: Move::Down, at: (9.0, 9.0), many: 1, held: NONE });
        assert!(saved(&mut w, n) && !saved(&mut w, n + 1));
    }
    w.end();
}

#[test]
fn nothing_of_a_private_round_stays() {
    let (mut w, load) = one("private", true);
    w.say(load, &asks("https://a.example/first"));
    let (id, way) = w.gets().remove(0);
    assert_eq!(way.jar, 1);
    w.net(head(id, "https://a.example/first", false));
    w.say(load, &drawn(true));
    w.b.save(&Url::parse("https://a.example/one").unwrap()).unwrap();
    w.b.save(&Url::parse("https://a.example/two").unwrap()).unwrap();
    w.b.save(&Url::parse("https://a.example/three").unwrap()).unwrap();
    let ids: Vec<u32> = w.gets().iter().map(|g| g.0).collect();
    // One is whole, one is on its way, and of one the server said nothing yet.
    w.net(save(ids[0], 1));
    w.net(FromNet::Saved { id: ids[0], bytes: 9, path: Some("/nonexistent/f1".into()), lacks: None });
    w.net(save(ids[1], 2));
    w.b.open(Url::parse("https://b.example/"), true, false);
    w.b.close(w.b.tabs.iter().position(|t| t.private).unwrap());
    let told = w.told();
    assert!(told.iter().any(|m| matches!(m, ToNet::Drop { id } if *id == ids[1])) && told.iter().any(|m| *m == ToNet::Forget { jar: 1 }));
    // What was on its way to the window by then changes nothing.
    w.net(save(ids[2], 3));
    w.net(FromNet::Saved { id: ids[1], bytes: 9, path: Some("/nonexistent/f2".into()), lacks: None });
    assert!(w.b.own.downloads.is_empty() && w.b.starting.is_empty() && w.b.closed.is_empty() && w.b.own.history.latest("", 9).is_empty());
    w.b.keep_tabs();
    assert!(w.files().iter().all(|(_, text)| !text.contains("a.example")));
    // The next round has nothing of the one before.
    w.b.open(Url::parse("https://a.example/first"), true, true);
    let load = w.b.tab().unwrap().load_number();
    w.say(load, &asks("https://a.example/first"));
    assert_eq!(w.gets().remove(0).1.jar, 2);
    w.end();
}

#[test]
fn cleared_is_said_when_it_is_so() {
    let (mut w, load) = one("clear", false);
    w.say(load, &asks("https://a.example/first"));
    let (id, _) = w.gets().remove(0);
    w.net(head(id, "https://a.example/first", false));
    w.say(load, &drawn(true));
    w.b.keep_tabs();
    assert!(w.files().iter().any(|(name, text)| name == "history" && text.contains("a.example/first")));
    w.b.clear(7, true, 0);
    assert!(w.b.cleared.is_none(), "the network has said nothing yet");
    assert!(w.files().iter().all(|(name, text)| name != "history" || !text.contains("a.example")));
    w.net(FromNet::Cleared { failed: Vec::new() });
    assert_eq!(w.b.cleared.take(), Some(Vec::new()));
    // What the network could not clear is named, and what it was asked for after that waits for its own answer.
    w.b.clear(1, false, 0);
    w.b.clear(2, false, 0);
    w.net(FromNet::Cleared { failed: vec!["Cookies: the disk is full".into()] });
    assert!(w.b.cleared.is_none());
    w.net(FromNet::Cleared { failed: Vec::new() });
    assert_eq!(w.b.cleared.take(), Some(vec!["Cookies: the disk is full".to_owned()]));
    // The network's process ends in the middle of it.
    w.b.clear(7, false, 0);
    w.b.inbox().put(News::NetGone);
    w.b.listen();
    assert_eq!(w.b.cleared.take(), Some(vec![NO_NET.to_owned()]));
    // A second Breener has the files: this one did not write them, and says so.
    let second = Browser::new(w.b.options.clone(), (900.0, 700.0), 1.0, false).unwrap();
    let mut second = World { b: second, ..World::new(2, w.home.clone(), false) };
    second.b.clear(0, true, 0);
    let failed = second.b.cleared.take().unwrap();
    assert!(failed.iter().any(|f| f.starts_with("The history")) && failed.iter().any(|f| f.starts_with("The list of tabs")), "{failed:?}");
    drop(second);
    w.end();
}

#[test]
fn a_file_that_lacks_something_is_not_offered() {
    let (mut w, _) = one("lacks", false);
    w.b.save(&Url::parse("https://a.example/one").unwrap()).unwrap();
    let id = w.gets()[0].0;
    w.net(save(id, 1));
    w.net(FromNet::Saved { id, bytes: 9, path: Some("/nonexistent/f1".into()), lacks: Some("It could not be marked as coming from the internet.".into()) });
    let d = &w.b.own.downloads[0];
    assert!(!d.can_open() && d.says().contains("could not be marked"));
    assert!(w.b.wishes.iter().any(|(_, w)| matches!(w, Wish::Say(t) if t.contains("could not be marked"))));
    w.end();
}
