//! Changes of the tree that scripts make, with all that hangs on one: records for observers, ranges that move, classes
//! of custom elements, and scripts that run because they came into the page (DOM, section 4.2).

use crate::bind::Cx;
use crate::observe::{Record, What};
use breener_dom::{a, Atom, Attr, AttrNs, Document, Kind, NodeId, Ns};
use bu_js::{Res, Value};

/// How many UTF-16 units a text has.
pub fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}
/// The place in bytes of a place in units. One in the middle of a pair is that of the whole character.
pub fn byte_at(text: &str, unit: usize) -> usize {
    if text.is_ascii() {
        return unit.min(text.len());
    }
    let mut n = 0;
    for (at, c) in text.char_indices() {
        if n >= unit {
            return at;
        }
        n += c.len_utf16();
    }
    text.len()
}
/// The length of a node, as ranges count it.
pub fn length(doc: &Document, n: NodeId) -> usize {
    match doc.kind(n) {
        Kind::Doctype { .. } => 0,
        _ => doc.data(n).map_or_else(|| doc.children(n).count(), units),
    }
}
pub fn index(doc: &Document, n: NodeId) -> usize {
    std::iter::successors(doc.prev(n), |&p| doc.prev(p)).count()
}

impl Cx<'_> {
    /// Ensure pre-insertion validity; REPLACED is the child that goes, for `replaceChild`.
    pub fn may_insert(&mut self, parent: NodeId, node: NodeId, child: Option<NodeId>, replaced: bool) -> Res<()> {
        let bad = {
            let doc = self.doc();
            let is_parent = matches!(doc.kind(parent), Kind::Document | Kind::Fragment | Kind::Element(_));
            // A host holds its shadow tree, and a template its contents.
            let mut at = Some(parent);
            let mut around = false;
            while let Some(p) = at {
                around |= doc.holds(node, p);
                let top = doc.top(p);
                at = doc.shadow(top).map(|s| s.host).or_else(|| self.w.scripts.borrow().template_of(&doc, top));
            }
            if !is_parent {
                Some(("HierarchyRequestError", "this node has no children"))
            } else if around {
                Some(("HierarchyRequestError", "the new child holds its parent"))
            } else if child.is_some_and(|c| doc.parent(c) != Some(parent)) {
                Some(("NotFoundError", "the other node is no child of this one"))
            } else if matches!(doc.kind(node), Kind::Document) || doc.shadow(node).is_some() {
                Some(("HierarchyRequestError", "such a node cannot be a child"))
            } else if matches!(doc.kind(node), Kind::Text(_)) && matches!(doc.kind(parent), Kind::Document)
                || matches!(doc.kind(node), Kind::Doctype { .. }) && !matches!(doc.kind(parent), Kind::Document)
            {
                Some(("HierarchyRequestError", "this cannot stand there"))
            } else if matches!(doc.kind(parent), Kind::Document) && !fits_document(&doc, parent, node, child, replaced) {
                Some(("HierarchyRequestError", "a document has one element and one doctype, in this order"))
            } else {
                None
            }
        };
        match bad {
            Some((name, text)) => self.fail(name, text),
            None => Ok(()),
        }
    }
    pub fn pre_insert(&mut self, parent: NodeId, node: NodeId, child: Option<NodeId>) -> Res<()> {
        self.may_insert(parent, node, child, false)?;
        if self.doc().count() > crate::scripts::NODES {
            return self.vm.end();
        }
        let before = if child == Some(node) { self.doc().next(node) } else { child };
        self.insert(parent, node, before, true);
        Ok(())
    }
    /// Put a node, or what a fragment has, before another one.
    pub fn insert(&mut self, parent: NodeId, node: NodeId, before: Option<NodeId>, tell: bool) {
        let w = self.w.clone();
        let is_fragment = matches!(w.doc.borrow().kind(node), Kind::Fragment);
        let nodes: Vec<NodeId> = if is_fragment { w.doc.borrow().children(node).collect() } else { vec![node] };
        if nodes.is_empty() {
            return;
        }
        if is_fragment {
            for &n in &nodes {
                self.take_out(n, false);
            }
            self.observe_children(node, &[], &nodes, None, None);
        } else if w.doc.borrow().parent(node).is_some() {
            self.take_out(node, true);
        }
        let (owner, was) = { let doc = w.doc.borrow(); (doc.owner(parent), doc.owner(nodes[0])) };
        let prev = { let doc = w.doc.borrow(); before.map_or_else(|| doc.last(parent), |b| doc.prev(b)) };
        if let Some(b) = before.filter(|_| !w.ranges.borrow().is_empty()) {
            let at = index(&w.doc.borrow(), b);
            w.ranges_inserted(parent, at, nodes.len());
        }
        for &n in &nodes {
            w.doc.borrow_mut().insert(parent, n, before);
            w.loose.borrow_mut().remove(&n);
        }
        if tell {
            self.observe_children(parent, &nodes, &[], prev, before);
        }
        if owner != was && self.w.custom.borrow().is_used() {
            for &n in &nodes {
                self.adopted(n, was, owner);
            }
        }
        if w.doc.borrow().is_connected(parent) {
            for &n in &nodes {
                self.came_in(n);
            }
            self.start_scripts(&nodes);
            for n in self.frames_below(&nodes) {
                if self.doc().is_connected(n) && self.doc().owner(n) == self.doc().root() {
                    self.frame(n, "in");
                }
            }
        }
        self.slots_changed(parent, &nodes);
    }
    /// Take a node out of its parent.
    pub fn remove(&mut self, node: NodeId) {
        self.take_out(node, true);
    }
    fn take_out(&mut self, node: NodeId, tell: bool) {
        let w = self.w.clone();
        let Some(parent) = w.doc.borrow().parent(node) else { return };
        let (prev, next, was_in) = { let doc = w.doc.borrow(); (doc.prev(node), doc.next(node), doc.is_connected(node)) };
        if !w.ranges.borrow().is_empty() {
            w.ranges_removed(node, parent);
        }
        if w.iterators.get() {
            let f = w.stored(self.vm, "goes");
            let own = self.wrap(node);
            if let Err(e) = self.vm.call(f, Value::Undefined, &[own]) {
                self.report(e);
            }
        }
        self.slots_changed(parent, &[node]);
        if tell {
            self.observe_children(parent, &[], &[node], prev, next);
            self.follow_removed(node, parent);
        }
        w.doc.borrow_mut().detach(node);
        w.loose.borrow_mut().insert(node);
        if was_in {
            self.went_out(node);
            for n in self.frames_below(&[node]) {
                self.frame(n, "out");
            }
            let doc = w.doc.borrow();
            let gone = |n: &NodeId| !doc.is_connected(*n);
            for cell in [&w.focus, &w.hover, &w.active] {
                if cell.get().is_some_and(|n| doc.alive(n).is_none() || gone(&n)) {
                    cell.set(None);
                }
            }
        }
    }
    pub fn replace_child(&mut self, parent: NodeId, node: NodeId, child: NodeId) -> Res<()> {
        self.may_insert(parent, node, Some(child), true)?;
        let (mut next, prev) = { let doc = self.doc(); (doc.next(child), doc.prev(child)) };
        if next == Some(node) {
            next = self.doc().next(node);
        }
        let nodes: Vec<NodeId> = { let doc = self.doc(); if matches!(doc.kind(node), Kind::Fragment) { doc.children(node).collect() } else { vec![node] } };
        let mut gone = vec![];
        if child != node {
            gone.push(child);
            self.take_out(child, false);
        }
        self.insert(parent, node, next, false);
        self.observe_children(parent, &nodes, &gone, prev.filter(|p| *p != node), next);
        Ok(())
    }
    /// Put a node in the place of all that a parent has.
    pub fn replace_all(&mut self, parent: NodeId, node: Option<NodeId>) {
        let old: Vec<NodeId> = self.doc().children(parent).collect();
        let new: Vec<NodeId> = match node {
            None => vec![],
            Some(n) => { let doc = self.doc(); if matches!(doc.kind(n), Kind::Fragment) { doc.children(n).collect() } else { vec![n] } }
        };
        for &n in &old {
            self.take_out(n, false);
        }
        if let Some(n) = node {
            self.insert(parent, n, None, false);
        }
        if !old.is_empty() || !new.is_empty() {
            self.observe_children(parent, &new, &old, None, None);
        }
    }
    pub fn set_text(&mut self, parent: NodeId, text: &str) {
        // The same text node stays where it is the only child, and only its text is another.
        let node = (!text.is_empty()).then(|| self.new_node(Kind::Text(text.into()), parent));
        self.replace_all(parent, node);
    }
    pub fn new_node(&mut self, kind: Kind, like: NodeId) -> NodeId {
        let mut doc = self.w.doc.borrow_mut();
        let owner = doc.owner(like);
        let n = doc.create(kind);
        doc.adopt(n, owner);
        self.w.loose.borrow_mut().insert(n);
        n
    }

    /// Replace data of a text or a comment (DOM, section 4.10). Places are in units of UTF-16.
    pub fn replace_data(&mut self, n: NodeId, offset: usize, count: usize, new: &str) -> Res<()> {
        let old = self.doc().data(n).unwrap_or("").to_owned();
        let all = units(&old);
        if offset > all {
            return self.fail("IndexSizeError", "the place is behind the end of the text");
        }
        let count = count.min(all - offset);
        let (from, to) = (byte_at(&old, offset), byte_at(&old, offset + count));
        self.observe_text(n, &old);
        let text = format!("{}{new}{}", &old[..from], &old[to..]);
        self.w.doc.borrow_mut().set_data(n, text);
        if !self.w.ranges.borrow().is_empty() {
            self.w.ranges_text(n, offset, count, units(new));
        }
        let parent = self.doc().parent(n);
        if let Some(p) = parent {
            self.children_changed(p);
        }
        Ok(())
    }
    pub fn set_data(&mut self, n: NodeId, new: &str) {
        let all = self.doc().data(n).map_or(0, units);
        let _ = self.replace_data(n, 0, all, new);
    }

    // Attributes.

    pub fn put_attr(&mut self, n: NodeId, name: Atom, value: &str) {
        self.put(n, Attr::plain(name, value));
    }
    pub fn put(&mut self, n: NodeId, attr: Attr) {
        let (ns, name) = (attr.ns, attr.name);
        let value = attr.value.clone();
        let old = self.w.doc.borrow_mut().set_attr(n, attr);
        self.attr_changed(n, ns, name, old.as_deref(), Some(&value));
    }
    pub fn drop_attr(&mut self, n: NodeId, name: Atom) {
        self.drop_attr_ns(n, AttrNs::None, name);
    }
    pub fn drop_attr_ns(&mut self, n: NodeId, ns: AttrNs, name: Atom) -> Option<Attr> {
        let old = self.w.doc.borrow_mut().remove_attr(n, ns, name)?;
        for (_, l) in self.w.attrs.borrow_mut().iter_mut() {
            if l.node == Some(n) && l.attr.ns == ns && l.attr.name == name {
                (l.node, l.attr) = (None, old.clone());
            }
        }
        self.attr_changed(n, ns, name, Some(&old.value), None);
        Some(old)
    }
    fn attr_changed(&mut self, n: NodeId, ns: AttrNs, name: Atom, old: Option<&str>, new: Option<&str>) {
        if !self.w.observers.borrow().is_empty() {
            self.observe(n, |_| Record { what: What::Attributes, target: n, name: Some(name), ns, old: old.map(str::to_owned), ..Record::of(n) });
        }
        if self.w.custom.borrow().is_used() {
            self.attribute_reaction(n, ns, name, old, new);
        }
        if ns != AttrNs::None {
            return;
        }
        if let Some(kind) = name.as_str().strip_prefix("on") {
            self.handler_text(n, kind, new);
        }
        match name {
            a::SLOT | a::NAME if self.doc().has_shadows() => {
                let slots = {
                    let doc = self.doc();
                    let root = if name == a::SLOT { doc.parent(n).and_then(|p| doc.shadow_of(p)) } else { Some(doc.top(n)).filter(|&t| doc.is(n, a::SLOT) && doc.shadow(t).is_some()) };
                    let called = |want: &str| doc.all(root?).find(|&s| doc.is(s, a::SLOT) && doc.el(s).is_some_and(|e| e.attr(a::NAME).unwrap_or("") == want));
                    let mut all: Vec<NodeId> = [old, new].into_iter().filter_map(|v| called(v.unwrap_or(""))).collect();
                    if name == a::NAME {
                        all.retain(|&s| !doc.assigned(s).is_empty());
                        all.extend(root.map(|_| n));
                    }
                    all
                };
                self.signal_slots(slots);
            }
            a::SRC if old.is_none() && self.doc().is(n, a::SCRIPT) => {
                if self.doc().is_connected(n) {
                    self.start_scripts(&[n]);
                }
            }
            a::SRC | a::SRCSET if new.is_some() && self.doc().is(n, a::IMG) => {
                let known = self.w.images.borrow().last().is_some_and(|i| i.0 == n);
                if !known {
                    let v = self.wrap(n);
                    let h = self.vm.keep(v);
                    self.w.images.borrow_mut().push((n, h));
                }
            }
            a::HREF if self.doc().is(n, a::BASE) => self.find_base(),
            _ if matches!(name.as_str(), "src" | "srcdoc") && self.doc().is(n, a::IFRAME) && self.doc().is_connected(n) => self.frame(n, "goes"),
            _ => {}
        }
        crate::forms::attr_changed(self, n, name, new);
    }
    /// What `<base>` says, or else the address of the page.
    pub fn find_base(&mut self) {
        let doc = self.doc();
        let href = doc.all(doc.root()).find_map(|n| doc.el(n).filter(|e| e.is(a::BASE)).and_then(|e| e.attr(a::HREF)).map(str::to_owned));
        drop(doc);
        let url = self.w.url();
        let base = href.and_then(|h| url.join(&h)).filter(|u| !matches!(&*u.scheme, "data" | "javascript")).unwrap_or(url);
        *self.w.base.borrow_mut() = base;
    }

    /// What a function that takes nodes and texts makes of its arguments: one node.
    pub fn nodes_from(&mut self, all: &[Value], like: NodeId) -> Res<NodeId> {
        let mut out = vec![];
        for &v in all {
            out.push(match self.node_of(v) {
                Some(n) => n,
                None => {
                    let text = self.trusted(v)?;
                    self.new_node(Kind::Text(text), like)
                }
            });
        }
        if let [one] = out[..] {
            return Ok(one);
        }
        let top = self.new_node(Kind::Fragment, like);
        for n in out {
            self.pre_insert(top, n, None)?;
        }
        Ok(top)
    }
    pub fn trusted(&mut self, v: Value) -> Res<String> {
        self.text(v)
    }

    /// The children of a parent, or the text of one, are others than before.
    pub fn children_changed(&mut self, parent: NodeId) {
        let doc = self.doc();
        let is_script = doc.is(parent, a::SCRIPT) && doc.is_connected(parent);
        if doc.is(parent, a::STYLE) {
            // What scripts made of the rules is gone when the text is another one.
            self.w.sheets.borrow_mut().remove(&parent);
        }
        drop(doc);
        if is_script {
            self.start_scripts(&[parent]);
        }
    }

    /// Make an element, with the class that a script gave its name if there is one.
    pub fn make_element(&mut self, ns: Ns, prefix: Atom, name: Atom, like: NodeId, is: Option<&str>, now: bool) -> NodeId {
        let owner = self.doc().owner(like);
        let n = {
            let mut doc = self.w.doc.borrow_mut();
            let n = doc.element(ns, name, Vec::new());
            if let Some(e) = doc.el_mut(n) {
                e.prefix = prefix;
                if let Some(is) = is {
                    e.state().is = Some(is.into());
                }
            }
            doc.adopt(n, owner);
            n
        };
        self.w.loose.borrow_mut().insert(n);
        if ns == Ns::Html && (is.is_some() || name.as_str().contains('-')) {
            return self.custom_made(n, now);
        }
        n
    }
}

fn fits_document(doc: &Document, parent: NodeId, node: NodeId, child: Option<NodeId>, replaced: bool) -> bool {
    let is_el = |n: NodeId| doc.el(n).is_some();
    let is_type = |n: NodeId| matches!(doc.kind(n), Kind::Doctype { .. });
    let other = |f: &dyn Fn(NodeId) -> bool| doc.children(parent).any(|c| f(c) && !(replaced && Some(c) == child));
    let behind = |f: &dyn Fn(NodeId) -> bool| child.is_some_and(|c| std::iter::successors(doc.next(c), |&n| doc.next(n)).any(f));
    let before = |f: &dyn Fn(NodeId) -> bool| match child {
        Some(c) => std::iter::successors(doc.prev(c), |&n| doc.prev(n)).any(f),
        None => doc.children(parent).any(f),
    };
    let element_fits = || !other(&is_el) && !(child.is_some_and(is_type) && !replaced) && !behind(&is_type);
    match doc.kind(node) {
        Kind::Fragment => {
            let count = doc.children(node).filter(|&n| is_el(n)).count();
            let text = doc.children(node).any(|n| matches!(doc.kind(n), Kind::Text(_)));
            count <= 1 && !text && (count == 0 || element_fits())
        }
        Kind::Element(_) => element_fits(),
        Kind::Doctype { .. } => !other(&is_type) && !before(&is_el),
        _ => true,
    }
}
