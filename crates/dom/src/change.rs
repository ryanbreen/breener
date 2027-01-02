//! What scripts change in a document, and the list of it that the page reads before it lays out again.

use crate::{a, Atom, Attr, AttrNs, Document, Kind, NodeId, NONE};

/// One change. The nodes may be gone, or somewhere else, by the time that somebody reads this.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Change {
    /// An attribute, and what it was before.
    Attr { node: NodeId, name: Atom, old: Option<Box<str>> },
    /// The characters of a text.
    Text(NodeId),
    Inserted { parent: NodeId, node: NodeId },
    /// The node is not below this parent any more. What came after it is where it was.
    Removed { parent: NodeId, node: NodeId, next: Option<NodeId> },
    /// A tick, what a field says, or another thing that selectors ask for and that is no attribute.
    State(NodeId),
    /// The rules of a sheet, or which sheets a document or a shadow tree has.
    Sheets(NodeId),
    /// The list became longer than the page, so anything can be different.
    All,
}

/// What is known of the root of a shadow tree.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shadow {
    pub host: NodeId,
    pub open: bool,
    pub manual: bool,
    pub delegates: bool,
    pub clonable: bool,
    pub serializable: bool,
    /// The markup made it, and no script has taken it over yet.
    pub declared: bool,
    /// Nodes that a script gave to a slot, where the script does that.
    pub given: Vec<(NodeId, Vec<NodeId>)>,
}
impl Shadow {
    pub fn of(host: NodeId) -> Self {
        Self { host, open: true, manual: false, delegates: false, clonable: false, serializable: false, declared: false, given: Vec::new() }
    }
}

impl Document {
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Write down from now on what changes.
    pub fn watch(&mut self) {
        self.log.get_or_insert_with(Vec::new);
    }
    /// What changed since this was asked last.
    pub fn changes(&mut self) -> Vec<Change> {
        self.log.as_mut().map(std::mem::take).unwrap_or_default()
    }
    pub fn has_changes(&self) -> bool {
        self.log.as_ref().is_none_or(|l| !l.is_empty())
    }
    pub fn note(&mut self, change: Change) {
        self.version += 1;
        let most = self.nodes.len().max(1000);
        if let Some(log) = &mut self.log {
            if log.len() > most {
                log.clear();
                log.push(Change::All);
            }
            if log.first() != Some(&Change::All) && log.last() != Some(&change) {
                log.push(change);
            }
        }
    }
    pub(crate) fn note_insert(&mut self, parent: NodeId, node: NodeId) {
        let doc = self.nodes[parent.index()].doc;
        if self.nodes[node.index()].doc != doc {
            self.adopt_by(node, doc);
        }
        self.note(Change::Inserted { parent, node });
    }
    pub(crate) fn note_remove(&mut self, node: NodeId) {
        if let Some(parent) = self.parent(node) {
            let next = self.next(node);
            self.note(Change::Removed { parent, node, next });
        }
    }

    /// The document that a node belongs to, wherever it is now.
    pub fn owner(&self, id: NodeId) -> NodeId {
        self.name(self.nodes[id.index()].doc).unwrap_or_else(|| self.root())
    }
    /// Give a node and all that is in it to a document.
    pub fn adopt(&mut self, id: NodeId, doc: NodeId) {
        self.adopt_by(id, doc.place);
    }
    fn adopt_by(&mut self, id: NodeId, doc: u32) {
        let mut all = vec![id];
        while let Some(n) = all.pop() {
            self.nodes[n.index()].doc = doc;
            let children: Vec<NodeId> = self.children(n).collect();
            all.extend(children);
            if let Some(e) = self.el(n) {
                all.extend([e.shadow, e.contents].into_iter().flatten());
            }
        }
    }

    /// The node at the top of the tree that this one is in.
    pub fn top(&self, id: NodeId) -> NodeId {
        let mut at = id.place;
        while self.nodes[at as usize].parent != NONE {
            at = self.nodes[at as usize].parent;
        }
        self.name(at).unwrap_or(id)
    }
    /// The same, and out of shadow trees.
    pub fn outer_top(&self, id: NodeId) -> NodeId {
        let mut top = self.top(id);
        while let Some(s) = self.shadows.get(&top) {
            top = self.top(s.host);
        }
        top
    }
    pub fn is_connected(&self, id: NodeId) -> bool {
        matches!(self.kind(self.outer_top(id)), Kind::Document)
    }
    /// Whether it is in the page itself, and not in a document that a script made.
    pub fn is_shown(&self, id: NodeId) -> bool {
        self.outer_top(id) == self.root()
    }
    /// Whether A is B or is above it.
    pub fn holds(&self, top: NodeId, id: NodeId) -> bool {
        top == id || self.ancestors(id).any(|n| n == top)
    }

    // Attributes, which scripts change.

    /// Give an attribute a value. The one before comes back.
    pub fn set_attr(&mut self, id: NodeId, attr: Attr) -> Option<Box<str>> {
        let name = attr.name;
        let e = self.el_mut(id)?;
        let old = match e.attrs.iter_mut().find(|at| at.ns == attr.ns && at.name == attr.name) {
            Some(own) => Some(std::mem::replace(&mut own.value, attr.value)),
            None => {
                e.attrs.push(attr);
                None
            }
        };
        self.note(Change::Attr { node: id, name, old: old.clone() });
        old
    }
    pub fn set_plain(&mut self, id: NodeId, name: Atom, value: &str) -> Option<Box<str>> {
        self.set_attr(id, Attr::plain(name, value))
    }
    pub fn remove_attr(&mut self, id: NodeId, ns: AttrNs, name: Atom) -> Option<Attr> {
        let e = self.el_mut(id)?;
        let at = e.attrs.iter().position(|at| at.ns == ns && at.name == name)?;
        let attr = e.attrs.remove(at);
        self.note(Change::Attr { node: id, name, old: Some(attr.value.clone()) });
        Some(attr)
    }
    /// The characters of a text, a comment, or an instruction.
    pub fn data(&self, id: NodeId) -> Option<&str> {
        match self.kind(id) {
            Kind::Text(t) => Some(t),
            Kind::Comment(t) | Kind::Instruction { data: t, .. } => Some(t),
            _ => None,
        }
    }
    pub fn set_data(&mut self, id: NodeId, text: String) {
        match &mut self.nodes[id.index()].kind {
            Kind::Text(t) => *t = text,
            Kind::Comment(t) | Kind::Instruction { data: t, .. } => *t = text.into(),
            _ => return,
        }
        self.note(Change::Text(id));
    }
    /// A node like this one, with all that is in it if DEEP, for a document.
    pub fn copy(&mut self, id: NodeId, deep: bool, doc: NodeId) -> NodeId {
        let new = self.copy_one(id, doc);
        // A document can be deep, so this keeps its own list of what is to do.
        let mut left = if deep { vec![(id, new)] } else { vec![] };
        if !deep {
            self.copy_shadow(id, new, &mut left);
        }
        while let Some((from, to)) = left.pop() {
            let children: Vec<NodeId> = self.children(from).collect();
            for c in children {
                let copy = self.copy_one(c, doc);
                self.link_last(to, copy);
                left.push((c, copy));
            }
            self.copy_shadow(from, to, &mut left);
            let contents = |d: &Self, n: NodeId| d.el(n).and_then(|e| e.contents);
            if let (Some(a), Some(b)) = (contents(self, from), contents(self, to)) {
                left.push((a, b));
            }
        }
        new
    }
    /// A shadow tree that says so goes with its host.
    fn copy_shadow(&mut self, from: NodeId, to: NodeId, left: &mut Vec<(NodeId, NodeId)>) {
        let Some(root) = self.shadow_of(from) else { return };
        if let Some(s) = self.shadow(root).filter(|s| s.clonable).cloned() {
            let new = self.attach_shadow(to, Shadow { host: to, given: vec![], ..s });
            left.push((root, new));
        }
    }
    fn copy_one(&mut self, id: NodeId, doc: NodeId) -> NodeId {
        let mut kind = self.kind(id).clone();
        let mut template = false;
        if let Kind::Element(e) = &mut kind {
            template = e.contents.take().is_some();
            e.shadow = None;
            if e.custom != crate::Custom::No {
                e.custom = crate::Custom::Undefined;
            }
        }
        let contents = template.then(|| self.create(Kind::Fragment));
        if let Kind::Element(e) = &mut kind {
            e.contents = contents;
        }
        let new = self.create(kind);
        self.nodes[new.index()].doc = doc.place;
        new
    }
    /// What is in a node of another document goes to the end of one of this document that nobody watches yet.
    pub fn import(&mut self, from: &Document, top: NodeId, to: NodeId) {
        let mut left = vec![(top, to)];
        while let Some((top, to)) = left.pop() {
            for c in from.children(top) {
                let mut kind = from.kind(c).clone();
                let contents = if let Kind::Element(e) = &mut kind { e.contents.take() } else { None };
                let own = contents.map(|_| self.create(Kind::Fragment));
                let mut shadow = None;
                if let Kind::Element(e) = &mut kind {
                    e.contents = own;
                    shadow = e.shadow.take();
                }
                let new = self.create(kind);
                self.nodes[new.index()].doc = self.nodes[to.index()].doc;
                self.link_last(to, new);
                left.push((c, new));
                if let Some((root, s)) = shadow.and_then(|r| Some((r, from.shadow(r)?.clone()))) {
                    let own = self.attach_shadow(new, Shadow { host: new, given: vec![], ..s });
                    left.push((root, own));
                }
                if let (Some(a), Some(b)) = (contents, own) {
                    self.nodes[b.index()].doc = self.nodes[to.index()].doc;
                    left.push((a, b));
                }
            }
        }
    }
    /// Put a new node at the end of one that nobody watches yet.
    fn link_last(&mut self, parent: NodeId, child: NodeId) {
        let last = self.nodes[parent.index()].last;
        match last {
            NONE => self.nodes[parent.index()].first = child.place,
            p => self.nodes[p as usize].next = child.place,
        }
        self.nodes[parent.index()].last = child.place;
        let node = &mut self.nodes[child.index()];
        (node.parent, node.prev) = (parent.place, last);
    }

    // Shadow trees.

    /// Whether an element can have a shadow tree.
    pub fn can_host(&self, id: NodeId) -> bool {
        const HOSTS: &[&str] = &[
            "article", "aside", "blockquote", "body", "div", "footer", "h1", "h2", "h3", "h4", "h5", "h6", "header", "main", "nav", "p", "section", "span",
        ];
        self.el(id).is_some_and(|e| e.ns == crate::Ns::Html && (HOSTS.contains(&e.name.as_str()) || e.name.as_str().contains('-')))
    }
    pub fn attach_shadow(&mut self, host: NodeId, shadow: Shadow) -> NodeId {
        let root = self.create(Kind::Fragment);
        self.nodes[root.index()].doc = self.nodes[host.index()].doc;
        if let Some(e) = self.el_mut(host) {
            e.shadow = Some(root);
        }
        self.shadows.insert(root, shadow);
        self.note(Change::Inserted { parent: host, node: root });
        root
    }
    pub fn shadow(&self, root: NodeId) -> Option<&Shadow> {
        self.shadows.get(&root)
    }
    pub fn shadow_mut(&mut self, root: NodeId) -> Option<&mut Shadow> {
        self.shadows.get_mut(&root)
    }
    pub fn has_shadows(&self) -> bool {
        !self.shadows.is_empty()
    }
    /// The roots of all shadow trees that are in the page.
    pub fn shadow_roots(&self) -> Vec<NodeId> {
        let mut all: Vec<NodeId> = self.shadows.keys().copied().filter(|n| self.is_shown(*n)).collect();
        all.sort_by_key(|n| n.number());
        all
    }
    /// Every node of the page, those in shadow trees too.
    pub fn every_shown(&self) -> Vec<NodeId> {
        let mut out: Vec<NodeId> = self.all(self.root()).collect();
        for root in self.shadow_roots() {
            out.extend(self.all(root));
        }
        out
    }
    /// Whether A is B or is above it, out of shadow trees too.
    pub fn holds_shown(&self, top: NodeId, id: NodeId) -> bool {
        let mut at = id;
        loop {
            if self.holds(top, at) {
                return true;
            }
            let Some(s) = self.shadow(self.top(at)) else { return false };
            at = s.host;
        }
    }
    pub fn shadow_of(&self, host: NodeId) -> Option<NodeId> {
        self.el(host)?.shadow
    }
    /// The slot of a shadow tree that shows a child of its host.
    pub fn slot_of(&self, id: NodeId) -> Option<NodeId> {
        if self.shadows.is_empty() {
            return None;
        }
        let root = self.shadow_of(self.parent(id)?)?;
        let shadow = self.shadow(root)?;
        if shadow.manual {
            return shadow.given.iter().find(|g| g.1.contains(&id)).map(|g| g.0);
        }
        let name = match self.kind(id) {
            Kind::Element(e) => e.attr(a::SLOT).unwrap_or(""),
            Kind::Text(_) => "",
            _ => return None,
        };
        self.all(root).find(|&n| self.is(n, a::SLOT) && self.el(n).is_some_and(|e| e.attr(a::NAME).unwrap_or("") == name))
    }
    /// The children of the host that a slot shows.
    pub fn assigned(&self, slot: NodeId) -> Vec<NodeId> {
        let Some(shadow) = self.shadow(self.top(slot)) else { return Vec::new() };
        self.children(shadow.host).filter(|&c| self.slot_of(c) == Some(slot)).collect()
    }
    /// What is shown inside a node: its shadow tree, what its slot shows, or its children.
    pub fn shown_children(&self, id: NodeId) -> Vec<NodeId> {
        if !self.shadows.is_empty() {
            if let Some(root) = self.shadow_of(id) {
                return self.children(root).collect();
            }
            if self.is(id, a::SLOT) {
                let given = self.assigned(id);
                if !given.is_empty() {
                    return given;
                }
            }
        }
        self.children(id).collect()
    }
    /// The node that this one is shown in.
    pub fn shown_parent(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.parent(id)?;
        if self.shadows.is_empty() {
            return Some(parent);
        }
        if let Some(s) = self.shadows.get(&parent) {
            return Some(s.host);
        }
        if self.shadow_of(parent).is_some() {
            return self.slot_of(id);
        }
        Some(parent)
    }
}
