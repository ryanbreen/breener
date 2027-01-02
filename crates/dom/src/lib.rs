//! A document as a table of nodes. A node is named by its number in the table and by how often that place was
//! used, so a name that a script still holds after the node went away finds nothing, and never another node.
//! docs/design.md says what hangs on this.

mod atom;
mod change;
mod print;

use std::collections::HashMap;

pub use atom::{a, Atom};
pub use change::{Change, Shadow};
pub use print::tree;

/// The name of a node.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct NodeId {
    place: u32,
    /// How often the place was used before.
    turn: u32,
}
impl NodeId {
    /// The number of the node's place, for tables beside the document.
    pub fn index(self) -> usize {
        self.place as usize
    }
    /// The name as one number, for whoever keeps names as numbers.
    pub fn number(self) -> u64 {
        u64::from(self.turn) << 32 | u64::from(self.place)
    }
    pub fn from_number(n: u64) -> Self {
        Self { place: n as u32, turn: (n >> 32) as u32 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ns {
    Html,
    Svg,
    MathMl,
    /// One that a script named, or none at all, which is the empty name.
    Other(Atom),
}
impl Ns {
    pub fn of(url: &str) -> Self {
        match url {
            "http://www.w3.org/1999/xhtml" => Ns::Html,
            "http://www.w3.org/2000/svg" => Ns::Svg,
            "http://www.w3.org/1998/Math/MathML" => Ns::MathMl,
            other => Ns::Other(Atom::new(other)),
        }
    }
    /// The address that names it, or None for no namespace.
    pub fn url(self) -> Option<&'static str> {
        match self {
            Ns::Html => Some("http://www.w3.org/1999/xhtml"),
            Ns::Svg => Some("http://www.w3.org/2000/svg"),
            Ns::MathMl => Some("http://www.w3.org/1998/Math/MathML"),
            Ns::Other(name) => Some(name.as_str()).filter(|n| !n.is_empty()),
        }
    }
}

/// The namespace of an attribute, which only some of SVG's and MathML's have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrNs {
    None,
    Xlink,
    Xml,
    Xmlns,
    Other(Atom),
}
impl AttrNs {
    pub fn of(url: &str) -> Self {
        match url {
            "" => AttrNs::None,
            "http://www.w3.org/1999/xlink" => AttrNs::Xlink,
            "http://www.w3.org/XML/1998/namespace" => AttrNs::Xml,
            "http://www.w3.org/2000/xmlns/" => AttrNs::Xmlns,
            other => AttrNs::Other(Atom::new(other)),
        }
    }
    pub fn url(self) -> Option<&'static str> {
        match self {
            AttrNs::None => None,
            AttrNs::Xlink => Some("http://www.w3.org/1999/xlink"),
            AttrNs::Xml => Some("http://www.w3.org/XML/1998/namespace"),
            AttrNs::Xmlns => Some("http://www.w3.org/2000/xmlns/"),
            AttrNs::Other(name) => Some(name.as_str()),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Attr {
    pub ns: AttrNs,
    /// Empty when there is none.
    pub prefix: Atom,
    /// The name without a prefix.
    pub name: Atom,
    pub value: Box<str>,
}
impl Attr {
    pub fn plain(name: Atom, value: &str) -> Self {
        Self { ns: AttrNs::None, prefix: a::EMPTY, name, value: value.into() }
    }
    /// The name with its prefix.
    pub fn full_name(&self) -> String {
        joined(self.prefix, self.name)
    }
    fn is_called(&self, name: &str) -> bool {
        if self.prefix == a::EMPTY { self.name.as_str() == name } else { self.full_name() == name }
    }
}
fn joined(prefix: Atom, name: Atom) -> String {
    if prefix == a::EMPTY { name.as_str().to_owned() } else { format!("{prefix}:{name}") }
}

/// How far a custom element has come (HTML, section 4.13).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Custom {
    /// An element of the standard, or one without a name that a class could have.
    #[default]
    No,
    /// It waits for its class.
    Undefined,
    Failed,
    /// The number of its definition.
    Defined(u32),
}

/// What an element has besides its attributes, once a person or a script gave it that.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct State {
    /// What a field says now.
    pub value: Option<Box<str>>,
    pub checked: Option<bool>,
    pub indeterminate: bool,
    /// Where the text of a field is chosen, in characters.
    pub chosen: Option<(u32, u32)>,
    /// What `is` said when the element was made.
    pub is: Option<Box<str>>,
    /// A dialog that is open above everything, and a popover that is shown.
    pub modal: bool,
    pub popover: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Element {
    pub ns: Ns,
    pub prefix: Atom,
    pub name: Atom,
    pub attrs: Vec<Attr>,
    /// The fragment that holds what a `template` has.
    pub contents: Option<NodeId>,
    /// The root of the tree that is shown in the place of what the element has.
    pub shadow: Option<NodeId>,
    pub custom: Custom,
    pub state: Option<Box<State>>,
}
impl Element {
    pub fn new(ns: Ns, name: Atom, attrs: Vec<Attr>) -> Self {
        Self { ns, prefix: a::EMPTY, name, attrs, contents: None, shadow: None, custom: Custom::No, state: None }
    }
    pub fn full_name(&self) -> String {
        joined(self.prefix, self.name)
    }
    /// An attribute by its whole name, as most functions for scripts take it.
    pub fn named(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|at| at.is_called(name))
    }
    pub fn in_space(&self, ns: AttrNs, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|at| at.ns == ns && at.name.as_str() == name)
    }
    pub fn state(&mut self) -> &mut State {
        self.state.get_or_insert_with(Box::default)
    }
    /// Whether a box or a round button is ticked, by hand or as the page said at first.
    pub fn is_checked(&self) -> bool {
        self.state.as_ref().and_then(|s| s.checked).unwrap_or_else(|| self.attr(a::CHECKED).is_some())
    }
    pub fn attr(&self, name: Atom) -> Option<&str> {
        self.attrs.iter().find(|at| at.name == name && at.ns == AttrNs::None).map(|at| &*at.value)
    }
    /// An attribute of any namespace, such as `xlink:href`.
    pub fn any_attr(&self, name: Atom) -> Option<&str> {
        self.attrs.iter().find(|at| at.name == name).map(|at| &*at.value)
    }
    pub fn is(&self, name: Atom) -> bool {
        self.ns == Ns::Html && self.name == name
    }
    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.attr(a::CLASS).unwrap_or("").split(is_space).filter(|c| !c.is_empty())
    }
}

/// The blanks of HTML.
pub fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    Document,
    /// What a `template` holds, and what a fragment is parsed into.
    Fragment,
    Doctype { name: Box<str>, public: Box<str>, system: Box<str> },
    Element(Box<Element>),
    Text(String),
    Comment(Box<str>),
    Instruction { target: Box<str>, data: Box<str> },
}

#[derive(Debug)]
struct Node {
    turn: u32,
    parent: u32,
    prev: u32,
    next: u32,
    first: u32,
    last: u32,
    /// The place of the document that it belongs to.
    doc: u32,
    kind: Kind,
}
const NONE: u32 = u32::MAX;

/// How a page asks to be laid out: as old browsers did, nearly so, or by the standards.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quirks {
    #[default]
    No,
    Limited,
    Yes,
}

#[derive(Debug)]
pub struct Document {
    nodes: Vec<Node>,
    /// Places whose nodes went away.
    free: Vec<u32>,
    pub quirks: Quirks,
    /// It counts up with everything that changes.
    version: u64,
    /// What changed since somebody took the list, or None when nobody wants it.
    log: Option<Vec<Change>>,
    shadows: HashMap<NodeId, Shadow>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        let mut own = Self { nodes: Vec::new(), free: Vec::new(), quirks: Quirks::No, version: 1, log: None, shadows: HashMap::new() };
        own.create(Kind::Document);
        own
    }
    pub fn root(&self) -> NodeId {
        NodeId { place: 0, turn: self.nodes[0].turn }
    }
    /// How many places there are. Each `NodeId::index` is below this.
    pub fn places(&self) -> usize {
        self.nodes.len()
    }
    /// How many nodes there are.
    pub fn count(&self) -> usize {
        self.nodes.len() - self.free.len()
    }

    /// A node that is in no tree yet.
    pub fn create(&mut self, kind: Kind) -> NodeId {
        let is_document = matches!(kind, Kind::Document);
        let empty = |turn| Node { turn, parent: NONE, prev: NONE, next: NONE, first: NONE, last: NONE, doc: 0, kind: Kind::Fragment };
        let place = self.free.pop().unwrap_or_else(|| {
            self.nodes.push(empty(0));
            (self.nodes.len() - 1) as u32
        });
        let node = &mut self.nodes[place as usize];
        *node = Node { kind, ..empty(node.turn) };
        if is_document {
            node.doc = place;
        }
        NodeId { place, turn: node.turn }
    }
    pub fn element(&mut self, ns: Ns, name: Atom, attrs: Vec<Attr>) -> NodeId {
        let contents = (ns == Ns::Html && name == a::TEMPLATE).then(|| self.create(Kind::Fragment));
        self.create(Kind::Element(Box::new(Element { contents, ..Element::new(ns, name, attrs) })))
    }

    fn at(&self, id: NodeId) -> &Node {
        let node = &self.nodes[id.index()];
        debug_assert_eq!(node.turn, id.turn, "a node that went away");
        node
    }
    fn name(&self, place: u32) -> Option<NodeId> {
        (place != NONE).then(|| NodeId { place, turn: self.nodes[place as usize].turn })
    }
    /// The node that has this place now.
    pub fn with_index(&self, place: u32) -> Option<NodeId> {
        self.name(place).filter(|_| (place as usize) < self.nodes.len())
    }
    /// The same node, if it is still there.
    pub fn alive(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id.index()).filter(|n| n.turn == id.turn).map(|_| id)
    }
    pub fn kind(&self, id: NodeId) -> &Kind {
        &self.at(id).kind
    }
    pub fn kind_mut(&mut self, id: NodeId) -> &mut Kind {
        &mut self.nodes[id.index()].kind
    }
    pub fn el(&self, id: NodeId) -> Option<&Element> {
        match &self.at(id).kind {
            Kind::Element(e) => Some(e),
            _ => None,
        }
    }
    pub fn el_mut(&mut self, id: NodeId) -> Option<&mut Element> {
        match &mut self.nodes[id.index()].kind {
            Kind::Element(e) => Some(e),
            _ => None,
        }
    }
    /// Whether the node is this element of HTML.
    pub fn is(&self, id: NodeId, name: Atom) -> bool {
        self.el(id).is_some_and(|e| e.is(name))
    }
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.name(self.at(id).parent)
    }
    pub fn first(&self, id: NodeId) -> Option<NodeId> {
        self.name(self.at(id).first)
    }
    pub fn last(&self, id: NodeId) -> Option<NodeId> {
        self.name(self.at(id).last)
    }
    pub fn next(&self, id: NodeId) -> Option<NodeId> {
        self.name(self.at(id).next)
    }
    pub fn prev(&self, id: NodeId) -> Option<NodeId> {
        self.name(self.at(id).prev)
    }
    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.first(id), |&n| self.next(n))
    }
    /// The elements right above a node, from the nearest.
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.parent(id), |&n| self.parent(n))
    }
    /// The next node in the order of the text, inside TOP.
    pub fn following(&self, id: NodeId, top: NodeId) -> Option<NodeId> {
        self.first(id).or_else(|| self.beyond(id, top))
    }
    /// The next node that is not inside ID.
    pub fn beyond(&self, mut id: NodeId, top: NodeId) -> Option<NodeId> {
        loop {
            if id == top {
                return None;
            }
            if let Some(next) = self.next(id) {
                return Some(next);
            }
            id = self.parent(id)?;
        }
    }
    /// A node and all that is in it, in the order of the text.
    pub fn all(&self, top: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(top), move |&n| self.following(n, top))
    }

    /// Put CHILD, which is taken from where it is, into PARENT before another child of it, or at its end.
    pub fn insert(&mut self, parent: NodeId, child: NodeId, before: Option<NodeId>) {
        debug_assert!(parent != child && self.ancestors(parent).all(|n| n != child));
        self.detach(child);
        self.note_insert(parent, child);
        let next = before.map_or(NONE, |b| b.place);
        let prev = if next == NONE { self.nodes[parent.index()].last } else { self.nodes[next as usize].prev };
        let node = &mut self.nodes[child.index()];
        (node.parent, node.prev, node.next) = (parent.place, prev, next);
        match prev {
            NONE => self.nodes[parent.index()].first = child.place,
            p => self.nodes[p as usize].next = child.place,
        }
        match next {
            NONE => self.nodes[parent.index()].last = child.place,
            n => self.nodes[n as usize].prev = child.place,
        }
    }
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.insert(parent, child, None);
    }
    /// Take a node out of its tree, with all that is in it.
    pub fn detach(&mut self, id: NodeId) {
        let Node { parent, prev, next, .. } = self.nodes[id.index()];
        if parent == NONE {
            return;
        }
        self.note_remove(id);
        match prev {
            NONE => self.nodes[parent as usize].first = next,
            p => self.nodes[p as usize].next = next,
        }
        match next {
            NONE => self.nodes[parent as usize].last = prev,
            n => self.nodes[n as usize].prev = prev,
        }
        let node = &mut self.nodes[id.index()];
        (node.parent, node.prev, node.next) = (NONE, NONE, NONE);
    }
    /// Let go of a node and all that is in it. Their names find nothing from now on.
    pub fn remove(&mut self, id: NodeId) {
        self.detach(id);
        let mut gone: Vec<NodeId> = vec![id];
        let mut n = 0;
        while n < gone.len() {
            let here = gone[n];
            let children: Vec<NodeId> = self.children(here).collect();
            gone.extend(children);
            gone.extend(self.el(here).and_then(|e| e.contents));
            gone.extend(self.el(here).and_then(|e| e.shadow));
            n += 1;
        }
        for id in gone {
            self.shadows.remove(&id);
            let node = &mut self.nodes[id.index()];
            node.turn = node.turn.wrapping_add(1);
            node.kind = Kind::Fragment;
            self.free.push(id.place);
        }
    }
    /// Put text into PARENT, joined to the text that is there already.
    pub fn insert_text(&mut self, parent: NodeId, text: &str, before: Option<NodeId>) {
        let prev = match before {
            Some(b) => self.prev(b),
            None => self.last(parent),
        };
        if let Some(p) = prev {
            if let Kind::Text(own) = &mut self.nodes[p.index()].kind {
                own.push_str(text);
                self.note(Change::Text(p));
                return;
            }
        }
        let node = self.create(Kind::Text(text.into()));
        self.insert(parent, node, before);
    }
    /// The text of a node and of all that is in it.
    pub fn text(&self, id: NodeId) -> String {
        let mut out = String::new();
        for n in self.all(id) {
            if let Kind::Text(t) = self.kind(n) {
                out.push_str(t);
            }
        }
        out
    }
    /// The text of an element itself, without that of the elements in it.
    pub fn own_text(&self, id: NodeId) -> String {
        self.children(id).filter_map(|n| if let Kind::Text(t) = self.kind(n) { Some(t.as_str()) } else { None }).collect()
    }
    /// The element at the top.
    pub fn html(&self) -> Option<NodeId> {
        self.children(self.root()).find(|&n| self.el(n).is_some())
    }
    pub fn body(&self) -> Option<NodeId> {
        self.children(self.html()?).find(|&n| self.is(n, a::BODY) || self.is(n, a::FRAMESET))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_outlives_its_node_and_finds_nothing() {
        let mut d = Document::new();
        let (root, old) = (d.root(), d.element(Ns::Html, a::P, vec![]));
        d.append(root, old);
        d.insert_text(old, "x", None);
        d.remove(old);
        assert_eq!((d.alive(old), d.count(), d.first(root)), (None, 1, None));
        let new = d.element(Ns::Html, a::DIV, vec![]);
        assert!(d.alive(old).is_none() && d.alive(new).is_some());
    }

    #[test]
    fn children_keep_their_order() {
        let mut d = Document::new();
        let root = d.root();
        let ids: Vec<_> = (0..3).map(|_| d.element(Ns::Html, a::P, vec![])).collect();
        d.append(root, ids[0]);
        d.append(root, ids[2]);
        d.insert(root, ids[1], Some(ids[2]));
        assert_eq!(d.children(root).collect::<Vec<_>>(), ids);
        d.append(root, ids[0]);
        assert_eq!(d.children(root).collect::<Vec<_>>(), [ids[1], ids[2], ids[0]]);
    }
}
