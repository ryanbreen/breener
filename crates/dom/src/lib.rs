//! A document as a table of nodes. A node is named by its number in the table and by how often that place was
//! used, so a name that a script still holds after the node went away finds nothing, and never another node.
//! docs/design.md says what hangs on this.

mod atom;
mod print;

pub use atom::{a, Atom};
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
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ns {
    Html,
    Svg,
    MathMl,
}

/// The namespace of an attribute, which only some of SVG's and MathML's have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrNs {
    None,
    Xlink,
    Xml,
    Xmlns,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Attr {
    pub ns: AttrNs,
    /// The name without a prefix.
    pub name: Atom,
    pub value: Box<str>,
}

/// What an element has besides its attributes, once a person or a script gave it that. breener-form reads and writes it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct State {
    /// What a field says now.
    pub value: Option<Box<str>>,
    /// A person wrote that, and no script.
    pub written: bool,
    pub checked: Option<bool>,
    pub indeterminate: bool,
    /// Where the text of a field is chosen, in characters.
    pub chosen: Option<(u32, u32)>,
    /// The form that was open where the page wrote the field, which need not be around it.
    pub form: Option<NodeId>,
    /// Somebody wrote here, and went on or tried to send it. Only then is a field called wrong.
    pub tried: bool,
    pub files: Vec<Picked>,
}
/// A file that a person chose for a field. Its bytes stay with the window, under this number.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Picked {
    pub id: u32,
    pub name: Box<str>,
    pub kind: Box<str>,
    pub size: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Element {
    pub ns: Ns,
    pub name: Atom,
    pub attrs: Vec<Attr>,
    /// The fragment that holds what a `template` has.
    pub contents: Option<NodeId>,
    pub state: Option<Box<State>>,
}
impl Element {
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
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        let mut own = Self { nodes: Vec::new(), free: Vec::new(), quirks: Quirks::No };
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
        let empty = |turn| Node { turn, parent: NONE, prev: NONE, next: NONE, first: NONE, last: NONE, kind: Kind::Fragment };
        let place = self.free.pop().unwrap_or_else(|| {
            self.nodes.push(empty(0));
            (self.nodes.len() - 1) as u32
        });
        let node = &mut self.nodes[place as usize];
        *node = Node { kind, ..empty(node.turn) };
        NodeId { place, turn: node.turn }
    }
    pub fn element(&mut self, ns: Ns, name: Atom, attrs: Vec<Attr>) -> NodeId {
        let contents = (ns == Ns::Html && name == a::TEMPLATE).then(|| self.create(Kind::Fragment));
        self.create(Kind::Element(Box::new(Element { ns, name, attrs, contents, state: None })))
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
            n += 1;
        }
        for id in gone {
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
        if let Some(Kind::Text(own)) = prev.map(|p| &mut self.nodes[p.index()].kind) {
            own.push_str(text);
            return;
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
