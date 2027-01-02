//! What the scripts of one page share with the rest of its process: the document, and what hangs on it that is no
//! node. Objects of the engine have only the numbers of what is in here.

use crate::bind::class;
use crate::events::{Event, Listener};
use crate::glue::i;
use crate::observe::{Observer, Record};
use crate::ranges::Range;
use crate::show::Show;
use breener_dom::{a, Atom, Change, Document, Element, Kind, NodeId, Ns, Quirks};
use breener_css::{Matcher, Selector};
use breener_url::Url;
use bu_js::{Name, ObjId, Value, Vm};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// Things by numbers that are never used again.
pub struct Slab<T> {
    all: HashMap<u64, T>,
    next: u64,
}
impl<T> Default for Slab<T> {
    fn default() -> Self {
        Self { all: HashMap::new(), next: 1 }
    }
}
impl<T> Slab<T> {
    pub fn add(&mut self, own: T) -> u64 {
        self.next += 1;
        self.all.insert(self.next, own);
        self.next
    }
    pub fn get(&self, id: u64) -> Option<&T> {
        self.all.get(&id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut T> {
        self.all.get_mut(&id)
    }
    pub fn take(&mut self, id: u64) -> Option<T> {
        self.all.remove(&id)
    }
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (u64, &T)> {
        self.all.iter().map(|(k, v)| (*k, v))
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (u64, &mut T)> {
        self.all.iter_mut().map(|(k, v)| (*k, v))
    }
}

/// A list of nodes. All but the fixed ones follow what happens to the document.
#[derive(Clone, PartialEq, Debug)]
pub enum List {
    Fixed(Vec<NodeId>),
    /// Elements that one name of the window or the document stands for.
    Same(Vec<NodeId>),
    ChildNodes(NodeId),
    Children(NodeId),
    /// The elements below a node that have a name; as it is written, and as elements of HTML in a page have it.
    Tags(NodeId, Atom, Atom),
    TagsNs(NodeId, Option<Ns>, Option<Atom>),
    Classes(NodeId, Rc<[Box<str>]>),
    Named(NodeId, Rc<str>),
    /// Of some kind: images, links, forms, and the like.
    Kinds(NodeId, Kinds),
    /// The fields of a form or of a part of one.
    Fields(NodeId),
    Options(NodeId),
    Radio(NodeId, Rc<str>),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kinds { Images, Embeds, Links, Forms, Scripts, Anchors, Areas, Rows, Cells, Bodies, Selected, Data, Labels }

impl List {
    pub fn face(&self) -> u16 {
        match self {
            List::Fixed(_) | List::ChildNodes(_) | List::Named(..) | List::Kinds(_, Kinds::Labels) => i::NODE_LIST,
            List::Fields(_) => i::HTML_FORM_CONTROLS_COLLECTION,
            List::Options(_) => i::HTML_OPTIONS_COLLECTION,
            List::Radio(..) => i::RADIO_NODE_LIST,
            _ => i::HTML_COLLECTION,
        }
    }
    /// The node that it is a list of.
    pub fn of(&self) -> Option<NodeId> {
        match self {
            List::Fixed(_) | List::Same(_) => None,
            List::ChildNodes(n) | List::Children(n) | List::Tags(n, ..) | List::TagsNs(n, ..) | List::Classes(n, _) | List::Named(n, _)
            | List::Kinds(n, _) | List::Fields(n) | List::Options(n) | List::Radio(n, _) => Some(*n),
        }
    }
}

/// A document besides the page itself, or the page.
#[derive(Clone)]
pub struct Info {
    pub url: Url,
    /// Whether it is one of HTML, and not of XML.
    pub html: bool,
    pub kind: Rc<str>,
    pub quirks: Quirks,
}
/// An attribute that a script has in its hands.
#[derive(Clone, Debug)]
pub struct Loose {
    pub node: Option<NodeId>,
    pub attr: breener_dom::Attr,
}

/// What the page's process does for its scripts.
pub enum Ask {
    /// Go to another page, or to another place in this one.
    Go { url: String, replace: bool, post: Option<(String, Vec<u8>)>, aside: bool },
    Back(i32),
    Reload,
    /// The address changes, and nothing is loaded.
    Address { url: String, replace: bool },
    ScrollTo { x: f32, y: f32 },
    /// A part of the page that scrolls by itself.
    ScrollPart { node: NodeId, x: f32, y: f32 },
    Focus(Option<NodeId>),
    Title,
    Say(String),
}

pub type Waiter = Rc<dyn Fn(&crate::Load, std::time::Duration) -> crate::Loaded>;

/// A word of Referrer Policy, as the standard writes it.
pub fn policy_word(text: &str) -> Option<&'static str> {
    const ALL: [&str; 8] = ["no-referrer", "no-referrer-when-downgrade", "same-origin", "origin", "strict-origin", "origin-when-cross-origin", "strict-origin-when-cross-origin", "unsafe-url"];
    let text = text.trim().to_ascii_lowercase();
    match &*text {
        "never" => Some("no-referrer"),
        "default" => Some("strict-origin-when-cross-origin"),
        "always" => Some("unsafe-url"),
        "origin-when-crossorigin" => Some("origin-when-cross-origin"),
        t => ALL.into_iter().find(|w| *w == t),
    }
}

pub struct World {
    pub doc: RefCell<Document>,
    /// The constructor and the prototype of each interface.
    pub faces: RefCell<Vec<(ObjId, ObjId)>>,
    /// The interface of each element of HTML that has one of its own.
    pub elements: HashMap<Atom, u16>,
    pub drawn: HashMap<Atom, u16>,
    pub events: RefCell<Slab<Event>>,
    pub lists: RefCell<Slab<List>>,
    /// What a list was, for a version of the document.
    cached: RefCell<HashMap<u64, (u64, Rc<[NodeId]>)>>,
    pub tokens: RefCell<Slab<(NodeId, Atom)>>,
    pub attrs: RefCell<Slab<Loose>>,
    pub observers: RefCell<Slab<Observer>>,
    pub records: RefCell<Slab<Record>>,
    pub ranges: RefCell<Slab<Range>>,
    pub listeners: RefCell<HashMap<Name, Vec<Listener>>>,
    /// How many listeners there are of each type, so that what nobody hears costs nothing.
    pub heard: RefCell<HashMap<Atom, usize>>,
    pub handlers: RefCell<HashMap<(Name, Atom), usize>>,
    pub plain: Cell<u64>,
    /// Documents that scripts made, and the page's own.
    pub infos: RefCell<HashMap<NodeId, Info>>,
    pub base: RefCell<Url>,
    pub show: RefCell<Option<Rc<dyn Show>>>,
    pub asks: RefCell<Vec<Ask>>,
    /// What changed and was not laid out yet.
    pub changes: RefCell<Vec<Change>>,
    pub focus: Cell<Option<NodeId>>,
    /// Whether keys were used last and not the pointer, and whether that was so when the focus came where it is.
    pub keys: Cell<bool>,
    pub by_keys: Cell<bool>,
    pub hover: Cell<Option<NodeId>>,
    pub active: Cell<Option<NodeId>>,
    pub start: Instant,
    pub custom: RefCell<crate::custom::Custom>,
    pub scripts: RefCell<crate::scripts::Scripts>,
    /// The nodes that came out of their trees, which are gone when no object has anything of them.
    pub loose: RefCell<HashSet<NodeId>>,
    /// Texts of declarations that were read, by the element and what it said.
    pub styles: RefCell<HashMap<NodeId, (Box<str>, Rc<crate::style::Declared>)>>,
    pub console: RefCell<Vec<String>>,
    pub missing: RefCell<HashMap<String, u32>>,
    pub log_missing: Cell<bool>,
    /// The state of the page as `document.readyState` says it: 0 for loading, 1 for interactive, and 2 for complete.
    pub ready: Cell<u8>,
    /// The name of the page's encoding.
    pub encoding: Cell<&'static str>,
    pub history: RefCell<crate::api::window::Steps>,
    /// The rules of sheets that scripts changed, by the element of the sheet.
    pub sheets: RefCell<HashMap<NodeId, Rc<str>>>,
    /// Sheets that scripts made and gave to a document or a shadow tree.
    pub adopted: RefCell<Vec<(NodeId, Rc<str>)>>,
    selectors: RefCell<HashMap<String, Option<Rc<[Selector]>>>>,
    /// Whether scripts run at all.
    pub quiet: Cell<bool>,
    pub styled: RefCell<Slab<crate::style::Styled>>,
    /// The texts that are sections of CDATA.
    pub cdata: RefCell<HashSet<NodeId>>,
    pub name: RefCell<String>,
    pub referrer: RefCell<String>,
    /// How much of its address servers hear, as the page's own server said.
    policy: RefCell<String>,
    /// How a script gets something while everything else stands still.
    pub waiter: RefCell<Option<Waiter>>,
    /// The number of the last worker, and how many there are now.
    pub workers: Cell<(u32, usize)>,
    /// What is above the page, the uppermost last, and what had the focus before.
    pub tops: RefCell<Vec<NodeId>>,
    pub before_top: RefCell<Vec<(NodeId, Option<NodeId>)>>,
    pub errands: RefCell<Vec<crate::worker::Errand>>,
    /// What this is, if it is a worker.
    pub role: RefCell<Option<crate::worker::Role>>,
    pub modified: RefCell<String>,
    /// Nobody sees the page now, or its window does not have the keyboard.
    pub hidden: Cell<bool>,
    pub away: Cell<bool>,
    /// `document.open` began the page anew, and nobody closed it yet.
    pub reopened: Cell<bool>,
    /// Somebody waits for something to come into sight, or for its size.
    pub looks: Cell<bool>,
    /// Images to which a script just gave an address, whether they stand in the page or not. Each is kept until its picture is there.
    pub images: RefCell<Vec<(NodeId, bu_js::Handle)>>,
    /// How often a name was asked for that stands in an ID or a name somewhere: for the variables that elements are.
    names: RefCell<(u64, HashSet<Box<str>>)>,
    /// Whether a NodeIterator wants to hear of nodes that go.
    pub iterators: Cell<bool>,
}

impl World {
    /// A word from the page's server on how much of its address others may hear.
    pub fn hear_policy(&self, text: &str) {
        if let Some(word) = policy_word(text) {
            *self.policy.borrow_mut() = word.into();
        }
    }
    /// The word that holds now: that of the last `meta` in the head, or the server's.
    pub fn referrer_policy(&self) -> String {
        let doc = self.doc.borrow();
        let said = |n: NodeId| {
            let e = doc.el(n).filter(|e| e.is(a::META) && e.attr(a::NAME).is_some_and(|t| t.eq_ignore_ascii_case("referrer")))?;
            policy_word(e.attr(a::CONTENT)?)
        };
        doc.html().and_then(|h| doc.children(h).find(|n| doc.is(*n, a::HEAD))).and_then(|h| doc.children(h).filter_map(said).last()).map_or_else(|| self.policy.borrow().clone(), str::to_owned)
    }
    pub fn new() -> Self {
        let blank = Url::parse("about:blank").unwrap_or_else(|| unreachable!("this is an address"));
        let doc = Document::new();
        let root = doc.root();
        let info = Info { url: blank.clone(), html: true, kind: "text/html".into(), quirks: Quirks::No };
        Self {
            doc: RefCell::new(doc),
            faces: RefCell::default(),
            elements: crate::faces::html(),
            drawn: crate::faces::svg(),
            events: RefCell::default(),
            lists: RefCell::default(),
            cached: RefCell::default(),
            tokens: RefCell::default(),
            attrs: RefCell::default(),
            observers: RefCell::default(),
            records: RefCell::default(),
            ranges: RefCell::default(),
            listeners: RefCell::default(),
            heard: RefCell::default(),
            handlers: RefCell::default(),
            plain: Cell::new(1),
            infos: RefCell::new([(root, info)].into()),
            base: RefCell::new(blank),
            show: RefCell::default(),
            asks: RefCell::default(),
            changes: RefCell::default(),
            focus: Cell::default(),
            keys: Cell::new(true),
            by_keys: Cell::new(true),
            hover: Cell::default(),
            active: Cell::default(),
            start: Instant::now(),
            custom: RefCell::default(),
            scripts: RefCell::default(),
            loose: RefCell::default(),
            styles: RefCell::default(),
            console: RefCell::default(),
            missing: RefCell::default(),
            log_missing: Cell::new(false),
            ready: Cell::new(0),
            encoding: Cell::new("UTF-8"),
            history: RefCell::default(),
            sheets: RefCell::default(),
            adopted: RefCell::default(),
            selectors: RefCell::default(),
            quiet: Cell::new(false),
            styled: RefCell::default(),
            cdata: RefCell::default(),
            name: RefCell::default(),
            referrer: RefCell::default(),
            policy: RefCell::default(),
            waiter: RefCell::default(),
            workers: Cell::default(),
            tops: RefCell::default(),
            before_top: RefCell::default(),
            errands: RefCell::default(),
            role: RefCell::default(),
            modified: RefCell::default(),
            hidden: Cell::default(),
            away: Cell::default(),
            reopened: Cell::default(),
            looks: Cell::default(),
            images: RefCell::default(),
            names: RefCell::new((u64::MAX, HashSet::new())),
            iterators: Cell::default(),
        }
    }
    pub fn show(&self) -> Option<Rc<dyn Show>> {
        self.show.borrow().clone()
    }
    pub fn is_cdata(&self, n: NodeId) -> bool {
        self.cdata.borrow().contains(&n)
    }
    pub fn origin(&self) -> crate::policy::Origin {
        self.role.borrow().as_ref().map_or_else(|| crate::policy::Origin::of(&self.url()), |r| r.origin.clone())
    }
    /// Whether any element has this as its ID or its name.
    pub fn has_name(&self, doc: &Document, name: &str) -> bool {
        let mut own = self.names.borrow_mut();
        if own.0 != doc.version() {
            own.1 = doc.all(doc.root()).filter_map(|n| doc.el(n)).flat_map(|e| [e.attr(a::ID), e.attr(a::NAME)]).flatten().map(Into::into).collect();
            own.0 = doc.version();
        }
        own.1.contains(name)
    }
    /// Whether anybody hears the wheel who can refuse it.
    pub fn hears_menus(&self) -> bool {
        self.heard.borrow().get(&breener_dom::Atom::new("contextmenu")).is_some_and(|n| *n > 0)
            || { let doc = self.doc.borrow(); doc.body().and_then(|b| doc.el(b)).is_some_and(|e| e.attr(breener_dom::Atom::new("oncontextmenu")).is_some()) }
    }
    pub fn has_active_wheel(&self) -> bool {
        let wheel = Atom::new("wheel");
        if self.heard.borrow().get(&wheel).is_none_or(|n| *n == 0) {
            return false;
        }
        let doc = self.doc.borrow();
        let wide = |n: &Name| *n == crate::events::Target::Window.name() || [Some(doc.root()), doc.html(), doc.body()].into_iter().flatten().any(|d| *n == crate::events::Target::Node(d).name());
        self.listeners.borrow().iter().any(|(n, all)| all.iter().any(|l| l.kind == wheel && !l.passive.unwrap_or_else(|| wide(n))))
    }
    pub fn ask(&self, what: Ask) {
        self.asks.borrow_mut().push(what);
    }
    pub fn say(&self, text: String) {
        let mut all = self.console.borrow_mut();
        if all.len() < 10_000 {
            all.push(text);
        }
    }
    pub fn url(&self) -> Url {
        self.info(self.doc.borrow().root()).url
    }
    /// The same for somebody who has the document in hand.
    pub fn url_of(&self, doc: &Document) -> Url {
        self.infos.borrow().get(&doc.root()).map_or_else(|| self.base.borrow().clone(), |i| i.url.clone())
    }
    pub fn set_url(&self, url: Url) {
        let root = self.doc.borrow().root();
        if let Some(i) = self.infos.borrow_mut().get_mut(&root) {
            i.url = url;
        }
    }
    pub fn info(&self, doc: NodeId) -> Info {
        let all = self.infos.borrow();
        let root = self.doc.borrow().root();
        all.get(&doc).or_else(|| all.get(&root)).cloned().unwrap_or_else(|| unreachable!("the page has its info"))
    }
    pub fn base_of(&self, n: NodeId) -> Url {
        let doc = self.doc.borrow();
        let owner = doc.owner(n);
        if owner == doc.root() {
            return self.base.borrow().clone();
        }
        drop(doc);
        self.info(owner).url
    }
    /// Whether names of tags and attributes are made small here.
    pub fn is_html(&self, n: NodeId) -> bool {
        let owner = self.doc.borrow().owner(n);
        self.infos.borrow().get(&owner).is_none_or(|i| i.html)
    }
    pub fn face(&self, doc: &Document, n: NodeId) -> u16 {
        match doc.kind(n) {
            Kind::Document => if self.infos.borrow().get(&n).is_none_or(|i| i.html) { i::DOCUMENT } else { i::XML_DOCUMENT },
            Kind::Fragment => if doc.shadow(n).is_some() { i::SHADOW_ROOT } else { i::DOCUMENT_FRAGMENT },
            Kind::Doctype { .. } => i::DOCUMENT_TYPE,
            Kind::Text(_) => i::TEXT,
            Kind::Comment(_) => i::COMMENT,
            Kind::Instruction { .. } => i::PROCESSING_INSTRUCTION,
            Kind::Element(e) => self.element_face(e),
        }
    }
    fn element_face(&self, e: &Element) -> u16 {
        match e.ns {
            Ns::Html => self.elements.get(&e.name).copied().unwrap_or_else(|| {
                let known = e.name.as_str().contains('-') || PLAIN.contains(&e.name.as_str());
                if known { i::HTML_ELEMENT } else { i::HTML_UNKNOWN_ELEMENT }
            }),
            Ns::Svg => self.drawn.get(&e.name).copied().unwrap_or(i::SVG_ELEMENT),
            Ns::MathMl => i::MATH_ML_ELEMENT,
            Ns::Other(_) => i::ELEMENT,
        }
    }

    /// A value that the part in JavaScript gave away under a name.
    pub fn stored(&self, vm: &mut Vm, name: &str) -> Value {
        self.scripts.borrow().stored(vm, name)
    }

    /// The first element with an ID in a tree.
    pub fn by_id(&self, top: NodeId, id: &str) -> Option<NodeId> {
        if id.is_empty() {
            return None;
        }
        let doc = self.doc.borrow();
        let found = doc.all(top).find(|&n| doc.el(n).is_some_and(|e| e.attr(a::ID) == Some(id)));
        found
    }
    pub fn selector(&self, text: &str) -> Option<Rc<[Selector]>> {
        if let Some(own) = self.selectors.borrow().get(text) {
            return own.clone();
        }
        let tokens = breener_css::syntax::tokens(text);
        let own = breener_css::Reader::default().list(&tokens).filter(|l| !l.is_empty());
        let mut all = self.selectors.borrow_mut();
        if all.len() > 2000 {
            all.clear();
        }
        all.insert(text.to_owned(), own.clone());
        own
    }

    /// The nodes of a list as the document is now.
    pub fn nodes(&self, id: u64) -> Rc<[NodeId]> {
        let doc = self.doc.borrow();
        let version = doc.version();
        if let Some((v, own)) = self.cached.borrow().get(&id) {
            if *v == version {
                return own.clone();
            }
        }
        let lists = self.lists.borrow();
        let Some(list) = lists.get(id) else { return Rc::from([]) };
        let own: Rc<[NodeId]> = self.evaluate(&doc, list).into();
        self.cached.borrow_mut().insert(id, (version, own.clone()));
        own
    }
    pub fn evaluate(&self, doc: &Document, list: &List) -> Vec<NodeId> {
        let below = |top: NodeId| doc.all(top).skip(1).filter_map(|n| Some((n, doc.el(n)?)));
        match list {
            List::Fixed(own) | List::Same(own) => own.clone(),
            List::ChildNodes(n) => doc.children(*n).collect(),
            List::Children(n) => doc.children(*n).filter(|&c| doc.el(c).is_some()).collect(),
            List::Tags(top, name, low) => {
                let all = name.as_str() == "*";
                below(*top).filter(|(_, e)| all || if e.ns == Ns::Html && self.infos.borrow().get(&doc.owner(*top)).is_none_or(|i| i.html) {
                    e.name == *low && e.prefix == a::EMPTY
                } else if e.prefix == a::EMPTY { e.name == *name } else { e.full_name() == name.as_str() }).map(|p| p.0).collect()
            }
            List::TagsNs(top, ns, name) => below(*top).filter(|(_, e)| ns.is_none_or(|n| n == e.ns) && name.is_none_or(|n| n == e.name)).map(|p| p.0).collect(),
            List::Classes(top, names) => {
                if names.is_empty() {
                    return Vec::new();
                }
                let quirks = doc.quirks == Quirks::Yes && doc.owner(*top) == doc.root();
                let same = |a: &str, b: &str| if quirks { a.eq_ignore_ascii_case(b) } else { a == b };
                below(*top).filter(|(_, e)| e.attr(a::CLASS).is_some_and(|c| names.iter().all(|n| words(c).any(|w| same(w, n))))).map(|p| p.0).collect()
            }
            List::Named(top, name) => below(*top).filter(|(_, e)| e.ns == Ns::Html && e.attr(a::NAME) == Some(name)).map(|p| p.0).collect(),
            List::Kinds(top, kind) => kinds(doc, *top, *kind),
            List::Fields(form) => fields(doc, *form).into_iter().filter(|&n| !doc.el(n).is_some_and(|e| e.name == a::INPUT && e.attr(a::TYPE).is_some_and(|t| t.eq_ignore_ascii_case("image")))).collect(),
            List::Options(select) => options(doc, *select),
            List::Radio(form, name) => fields(doc, *form).into_iter().filter(|&n| doc.el(n).is_some_and(|e| e.attr(a::NAME) == Some(name) || e.attr(a::ID) == Some(name))).collect(),
        }
    }
    pub fn matches(&self, n: NodeId, list: &[Selector]) -> bool {
        let doc = self.doc.borrow();
        let m = self.matcher(&doc);
        list.iter().any(|s| m.matches(s, n))
    }
    pub fn matches_in(&self, n: NodeId, list: &[Selector], scope: NodeId) -> bool {
        let doc = self.doc.borrow();
        let mut m = self.matcher(&doc);
        m.scope = doc.el(scope).map(|_| scope);
        list.iter().any(|s| m.matches(s, n))
    }
    /// What a selector finds below a node.
    pub fn find(&self, top: NodeId, list: &[Selector], first: bool) -> Vec<NodeId> {
        let doc = self.doc.borrow();
        let mut m = self.matcher(&doc);
        m.scope = doc.el(top).map(|_| top);
        let all = doc.all(top).skip(1).filter(|&n| doc.el(n).is_some() && list.iter().any(|s| s.pseudo.is_none() && m.matches(s, n)));
        if first { all.take(1).collect() } else { all.collect() }
    }
    /// The element with the focus, if that has to be seen: keys brought it there, or it takes what somebody types.
    pub fn visible(&self, doc: &Document) -> Option<NodeId> {
        self.focus.get().filter(|n| doc.alive(*n).is_some() && (self.by_keys.get() || crate::forms::is_text(doc, *n)))
    }
    pub fn matcher<'a>(&self, doc: &'a Document) -> Matcher<'a> {
        let mut m = Matcher::new(doc, None);
        (m.hover, m.active, m.focus, m.visible) = (self.hover.get(), self.active.get(), self.focus.get(), self.visible(doc));
        m
    }

    // What happens to things that no object has any more.

    /// An object of the engine went away.
    pub fn dropped(&self, name: Name) {
        let (class, id) = name;
        match class {
            class::EVENT => drop(self.events.borrow_mut().take(id)),
            class::LIST => {
                self.lists.borrow_mut().take(id);
                self.cached.borrow_mut().remove(&id);
            }
            class::TOKENS => drop(self.tokens.borrow_mut().take(id)),
            class::ATTR => drop(self.attrs.borrow_mut().take(id)),
            class::OBSERVER => drop(self.observers.borrow_mut().take(id)),
            class::RECORD => drop(self.records.borrow_mut().take(id)),
            class::RANGE => drop(self.ranges.borrow_mut().take(id)),
            class::STYLE => drop(self.styled.borrow_mut().take(id)),
            _ => {}
        }
        let name = if matches!(class, class::NODE | class::NAMED) { (0, id) } else { name };
        if let Some(own) = self.listeners.borrow_mut().remove(&name) {
            let mut heard = self.heard.borrow_mut();
            for l in own {
                if let Some(n) = heard.get_mut(&l.kind) {
                    *n = n.saturating_sub(1);
                }
            }
        }
    }
}

/// Elements that have a name and no interface of their own.
const PLAIN: &[&str] = &[
    "abbr", "acronym", "address", "article", "aside", "b", "basefont", "bdi", "bdo", "big", "center", "cite", "code", "dd", "dfn", "dt", "em", "figcaption",
    "figure", "footer", "header", "hgroup", "i", "kbd", "main", "mark", "nav", "nobr", "noembed", "noframes", "noscript", "plaintext", "rb", "rp", "rt",
    "rtc", "ruby", "s", "samp", "search", "section", "small", "strike", "strong", "sub", "summary", "sup", "tt", "u", "var", "wbr",
];

pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split([' ', '\t', '\n', '\x0c', '\r']).filter(|w| !w.is_empty())
}

fn kinds(doc: &Document, top: NodeId, kind: Kinds) -> Vec<NodeId> {
    let is = |n: NodeId, names: &[Atom]| doc.el(n).is_some_and(|e| e.ns == Ns::Html && names.contains(&e.name));
    let has = |n: NodeId, name: Atom| doc.el(n).is_some_and(|e| e.attr(name).is_some());
    let below = |f: &dyn Fn(NodeId) -> bool| doc.all(top).skip(1).filter(|&n| f(n)).collect::<Vec<_>>();
    match kind {
        Kinds::Images => below(&|n| is(n, &[a::IMG])),
        Kinds::Embeds => below(&|n| is(n, &[a::EMBED])),
        Kinds::Links => below(&|n| is(n, &[a::A, a::AREA]) && has(n, a::HREF)),
        Kinds::Forms => below(&|n| is(n, &[a::FORM])),
        Kinds::Scripts => below(&|n| is(n, &[a::SCRIPT])),
        Kinds::Anchors => below(&|n| is(n, &[a::A]) && has(n, a::NAME)),
        Kinds::Areas => below(&|n| is(n, &[a::AREA])),
        Kinds::Data => below(&|n| is(n, &[a::OPTION])),
        Kinds::Cells => doc.children(top).filter(|&n| is(n, &[a::TD, a::TH])).collect(),
        Kinds::Bodies => doc.children(top).filter(|&n| is(n, &[a::TBODY])).collect(),
        Kinds::Rows => {
            if !is(top, &[a::TABLE]) {
                return doc.children(top).filter(|&n| is(n, &[a::TR])).collect();
            }
            // The head first and the foot last, wherever they stand.
            let rows = |n: NodeId| doc.children(n).filter(|&n| is(n, &[a::TR])).collect::<Vec<_>>();
            let parts = |name: Atom| doc.children(top).filter(|&n| is(n, &[name])).flat_map(rows).collect::<Vec<_>>();
            let mut out = parts(a::THEAD);
            for n in doc.children(top) {
                if is(n, &[a::TR]) {
                    out.push(n);
                } else if is(n, &[a::TBODY]) {
                    out.extend(rows(n));
                }
            }
            out.extend(parts(a::TFOOT));
            out
        }
        Kinds::Selected => options(doc, top).into_iter().filter(|&n| is_selected(doc, top, n)).collect(),
        Kinds::Labels => {
            let id = doc.el(top).and_then(|e| e.attr(a::ID)).filter(|i| !i.is_empty());
            let root = doc.top(top);
            doc.all(root).filter(|&n| is(n, &[a::LABEL]) && match doc.el(n).and_then(|e| e.attr(Atom::new("for"))) {
                Some(f) => Some(f) == id,
                None => labeled(doc, n) == Some(top),
            }).collect()
        }
    }
}
/// The first field in a label that says nothing itself.
pub fn labeled(doc: &Document, label: NodeId) -> Option<NodeId> {
    doc.all(label).find(|&n| doc.el(n).is_some_and(|e| {
        matches!(e.name, a::INPUT | a::SELECT | a::TEXTAREA | a::BUTTON | a::METER | a::OUTPUT | a::PROGRESS) && e.ns == Ns::Html
            && !(e.name == a::INPUT && e.attr(a::TYPE).is_some_and(|t| t.eq_ignore_ascii_case("hidden")))
    }))
}
pub fn options(doc: &Document, select: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    for c in doc.children(select) {
        if doc.is(c, a::OPTION) {
            out.push(c);
        } else if doc.is(c, a::OPTGROUP) {
            out.extend(doc.children(c).filter(|&n| doc.is(n, a::OPTION)));
        }
    }
    out
}
/// Whether an option is the one that its list shows.
pub fn is_selected(doc: &Document, select: NodeId, option: NodeId) -> bool {
    let chosen = |n: NodeId| doc.el(n).is_some_and(|e| e.state.as_ref().and_then(|s| s.checked).unwrap_or_else(|| e.attr(a::SELECTED).is_some()));
    if doc.el(select).is_some_and(|e| e.attr(Atom::new("multiple")).is_some()) {
        return chosen(option);
    }
    let all = options(doc, select);
    // The last one that is chosen, or else the first that can be.
    let size = doc.el(select).and_then(|e| e.attr(a::SIZE)).and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(1);
    match all.iter().rev().find(|&&n| chosen(n)) {
        Some(n) => *n == option,
        None => size <= 1 && all.iter().find(|&&n| !is_disabled(doc, n)).or(all.first()) == Some(&option)
            && !all.iter().any(|&n| doc.el(n).is_some_and(|e| e.state.as_ref().is_some_and(|s| s.checked == Some(false) && s.indeterminate))),
    }
}
pub fn is_disabled(doc: &Document, n: NodeId) -> bool {
    let has = |n: NodeId| doc.el(n).is_some_and(|e| e.attr(a::DISABLED).is_some());
    if has(n) {
        return true;
    }
    let mut below = n;
    for up in doc.ancestors(n) {
        if doc.is(up, a::OPTGROUP) && has(up) && doc.is(n, a::OPTION) {
            return true;
        }
        if doc.is(up, a::FIELDSET) && has(up) && !(doc.is(below, a::LEGEND) && doc.children(up).find(|&c| doc.is(c, a::LEGEND)) == Some(below)) {
            return true;
        }
        below = up;
    }
    false
}
/// The form that a field belongs to.
pub fn form_of(doc: &Document, n: NodeId) -> Option<NodeId> {
    let named = doc.el(n).and_then(|e| e.attr(a::FORM));
    if let Some(id) = named {
        let top = doc.top(n);
        return doc.all(top).find(|&f| doc.el(f).is_some_and(|e| e.attr(a::ID) == Some(id))).filter(|&f| doc.is(f, a::FORM));
    }
    doc.ancestors(n).find(|&f| doc.is(f, a::FORM))
}
/// The fields of a form, in the order of the document.
pub fn fields(doc: &Document, form: NodeId) -> Vec<NodeId> {
    let is_field = |n: NodeId| doc.el(n).is_some_and(|e| {
        e.ns == Ns::Html && matches!(e.name, a::BUTTON | a::FIELDSET | a::INPUT | a::OBJECT | a::OUTPUT | a::SELECT | a::TEXTAREA)
    });
    if doc.is(form, a::FIELDSET) {
        return doc.all(form).skip(1).filter(|&n| is_field(n)).collect();
    }
    let top = doc.top(form);
    doc.all(top).filter(|&n| is_field(n) && form_of(doc, n) == Some(form)).collect()
}
