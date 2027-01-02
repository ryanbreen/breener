//! Custom elements: the classes that scripts give to names, and the calls that their elements get (HTML, section
//! 4.13). Also the nodes that nobody can reach any more.

use crate::bind::{class, class_of, Cx};
use crate::events::{Mark, Target};
use crate::glue::i;
use crate::world::World;
use breener_dom::{a, Atom, AttrNs, Custom as Is, Kind, NodeId, Ns};
use bu_js::{Call, Handle, Name, ObjId, Res, Value, Vm};
use std::collections::{HashMap, HashSet, VecDeque};

pub struct Definition {
    pub name: String,
    /// The name of the element that it is made of: the same one, or one of HTML for `is`.
    pub local: Atom,
    pub make: Handle,
    connected: Option<Handle>,
    disconnected: Option<Handle>,
    adopted: Option<Handle>,
    attribute: Option<Handle>,
    form: [Option<Handle>; 4],
    watched: HashSet<String>,
    /// Elements that are made now. None stands for one that is done.
    building: Vec<Option<NodeId>>,
}
#[derive(Clone, Debug)]
pub enum Reaction {
    Upgrade(u32),
    Connected,
    Disconnected,
    Adopted(NodeId, NodeId),
    Attribute { name: Atom, old: Option<String>, new: Option<String>, ns: AttrNs },
    Form(usize, Option<String>),
}
#[derive(Default)]
pub struct Custom {
    pub all: Vec<Definition>,
    by_name: HashMap<String, u32>,
    stack: Vec<Vec<NodeId>>,
    late: Vec<NodeId>,
    queues: HashMap<NodeId, VecDeque<Reaction>>,
}
impl Custom {
    pub fn is_used(&self) -> bool {
        !self.all.is_empty()
    }
    pub fn find(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }
    fn for_element(&self, e: &breener_dom::Element) -> Option<u32> {
        if e.ns != Ns::Html {
            return None;
        }
        let name = e.state.as_ref().and_then(|s| s.is.as_deref()).unwrap_or(e.name.as_str());
        self.find(name).filter(|n| self.all[*n as usize].local == e.name)
    }
}

impl Cx<'_> {
    /// `$.define(name, local, constructor, callbacks, watched)`, once the part in JavaScript looked at all of it.
    pub fn define_element(&mut self, name: &str, local: &str, make: Value, calls: &[Value], watched: Vec<String>) {
        let mut own = |v: Value| if v.is_object() { Some(self.vm.keep(v)) } else { None };
        let [connected, disconnected, adopted, attribute] = [0, 1, 2, 3].map(|n| own(calls.get(n).copied().unwrap_or(Value::Undefined)));
        let form = [4, 5, 6, 7].map(|n| own(calls.get(n).copied().unwrap_or(Value::Undefined)));
        let make = self.vm.keep(make);
        let w = self.w.clone();
        let number = {
            let mut c = w.custom.borrow_mut();
            let number = c.all.len() as u32;
            c.all.push(Definition { name: name.into(), local: Atom::new(local), make, connected, disconnected, adopted, attribute, form, watched: watched.into_iter().collect(), building: vec![] });
            c.by_name.insert(name.into(), number);
            number
        };
        // All that wait for it in the page, in the order of the tree.
        let root = w.doc.borrow().root();
        let waiting: Vec<NodeId> = self.shown_below(root).into_iter().filter(|&n| {
            let doc = w.doc.borrow();
            let c = w.custom.borrow();
            doc.el(n).is_some_and(|e| matches!(e.custom, Is::No | Is::Undefined) && c.for_element(e) == Some(number))
        }).collect();
        let was = self.react();
        for n in waiting {
            self.enqueue(n, Reaction::Upgrade(number));
        }
        let _ = self.reacted(was);
    }
    /// All elements below a node, with those of shadow trees.
    pub fn shown_below(&self, top: NodeId) -> Vec<NodeId> {
        let doc = self.doc();
        let mut out = vec![];
        let mut left = vec![top];
        while let Some(top) = left.pop() {
            for n in doc.all(top) {
                if let Some(e) = doc.el(n) {
                    out.push(n);
                    left.extend(e.shadow);
                }
            }
        }
        out
    }

    // Reactions.

    pub fn react(&mut self) -> bool {
        let mut c = self.w.custom.borrow_mut();
        if !c.is_used() {
            return false;
        }
        c.stack.push(vec![]);
        true
    }
    pub fn reacted(&mut self, was: bool) -> Res<()> {
        if was {
            let all = self.w.custom.borrow_mut().stack.pop().unwrap_or_default();
            self.run_reactions(all);
        }
        Ok(())
    }
    pub fn react_late(&mut self) {
        let all = std::mem::take(&mut self.w.custom.borrow_mut().late);
        self.run_reactions(all);
    }
    fn enqueue(&mut self, n: NodeId, r: Reaction) {
        let late = {
            let mut c = self.w.custom.borrow_mut();
            c.queues.entry(n).or_default().push_back(r);
            match c.stack.last_mut() {
                Some(top) => {
                    top.push(n);
                    false
                }
                None => {
                    c.late.push(n);
                    true
                }
            }
        };
        if late {
            self.soon("reactions");
        }
    }
    fn run_reactions(&mut self, all: Vec<NodeId>) {
        for n in all {
            loop {
                let next = {
                    let mut c = self.w.custom.borrow_mut();
                    let Some(q) = c.queues.get_mut(&n) else { break };
                    let next = q.pop_front();
                    if next.is_none() {
                        c.queues.remove(&n);
                    }
                    next
                };
                match next {
                    Some(Reaction::Upgrade(d)) => self.upgrade(n, d),
                    Some(r) => self.call_reaction(n, r),
                    None => break,
                }
            }
        }
    }
    fn call_reaction(&mut self, n: NodeId, r: Reaction) {
        if self.doc().alive(n).is_none() {
            return;
        }
        let Some(Is::Defined(d)) = self.doc().el(n).map(|e| e.custom) else { return };
        let w = self.w.clone();
        let f = {
            let c = w.custom.borrow();
            let d = &c.all[d as usize];
            match &r {
                Reaction::Connected => &d.connected,
                Reaction::Disconnected => &d.disconnected,
                Reaction::Adopted(..) => &d.adopted,
                Reaction::Attribute { .. } => &d.attribute,
                Reaction::Form(k, _) => &d.form[*k],
                Reaction::Upgrade(_) => return,
            }.as_ref().map(|h| self.vm.kept(h))
        };
        let Some(f) = f else { return };
        let text = |cx: &mut Self, t: Option<String>| t.map_or(Value::Null, |t| cx.vm.text(t));
        let args = match r {
            Reaction::Adopted(from, to) => vec![self.wrap(from), self.wrap(to)],
            Reaction::Attribute { name, old, new, ns } => {
                let name = self.vm.text(name.as_str());
                vec![name, text(self, old), text(self, new), text(self, ns.url().map(str::to_owned))]
            }
            Reaction::Form(0, _) => vec![crate::world::form_of(&w.doc.borrow(), n).map_or(Value::Null, |f| self.wrap(f))],
            Reaction::Form(1, v) => vec![v.is_some().into()],
            _ => vec![],
        };
        let this = self.wrap(n);
        if let Err(e) = self.vm.call(f, this, &args) {
            self.report(e);
        }
    }
    fn set_custom(&self, n: NodeId, to: Is) {
        if let Some(e) = self.w.doc.borrow_mut().el_mut(n) {
            e.custom = to;
        }
        self.w.doc.borrow_mut().note(breener_dom::Change::State(n));
    }
    fn upgrade(&mut self, n: NodeId, d: u32) {
        let w = self.w.clone();
        if !matches!(w.doc.borrow().el(n).map(|e| e.custom), Some(Is::No | Is::Undefined)) {
            return;
        }
        self.set_custom(n, Is::Failed);
        let (attrs, connected, make) = {
            let doc = w.doc.borrow();
            let c = w.custom.borrow();
            let def = &c.all[d as usize];
            let attrs: Vec<_> = doc.el(n).map(|e| e.attrs.iter().filter(|at| def.watched.contains(at.name.as_str())).map(|at| (at.name, at.value.to_string(), at.ns)).collect()).unwrap_or_default();
            (attrs, doc.is_connected(n), self.vm.kept(&def.make))
        };
        let has_attribute = w.custom.borrow().all[d as usize].attribute.is_some();
        {
            let mut c = w.custom.borrow_mut();
            let q = c.queues.entry(n).or_default();
            if has_attribute {
                for (name, v, ns) in attrs {
                    q.push_back(Reaction::Attribute { name, old: None, new: Some(v), ns });
                }
            }
            if connected {
                q.push_back(Reaction::Connected);
            }
            c.all[d as usize].building.push(Some(n));
        }
        let own = self.wrap(n);
        self.vm.hold_on(own);
        let made = self.vm.new_of(make, &[]);
        w.custom.borrow_mut().all[d as usize].building.pop();
        match made {
            Ok(o) if Value::from(o) == own => self.set_custom(n, Is::Defined(d)),
            other => {
                w.custom.borrow_mut().queues.remove(&n);
                let e = match other {
                    Err(e) => e,
                    Ok(_) => self.vm.error(bu_js::ErrorKind::Type, "the constructor gave back another object"),
                };
                self.report(e);
            }
        }
    }
    /// `customElements.upgrade`: all below a node that still wait for their class.
    pub fn upgrade_below(&mut self, top: NodeId) {
        let was = self.react();
        for n in self.shown_below(top) {
            let found = {
                let doc = self.doc();
                let c = self.w.custom.borrow();
                doc.el(n).filter(|e| matches!(e.custom, Is::No | Is::Undefined)).and_then(|e| c.for_element(e))
            };
            if let Some(d) = found {
                self.enqueue(n, Reaction::Upgrade(d));
            }
        }
        let _ = self.reacted(was);
    }
    /// An element whose name may have a class. NOW says that a script waits for it.
    pub fn custom_made(&mut self, n: NodeId, now: bool) -> NodeId {
        let w = self.w.clone();
        let found = { let doc = w.doc.borrow(); doc.el(n).and_then(|e| w.custom.borrow().for_element(e)) };
        let Some(d) = found else {
            self.set_custom(n, Is::Undefined);
            return n;
        };
        let is_own = w.custom.borrow().all[d as usize].name == w.custom.borrow().all[d as usize].local.as_str();
        if !now || !is_own {
            self.set_custom(n, Is::Undefined);
            if now {
                self.upgrade(n, d);
                self.run_reactions(vec![n]);
            } else {
                self.enqueue(n, Reaction::Upgrade(d));
            }
            return n;
        }
        let make = self.vm.kept(&w.custom.borrow().all[d as usize].make);
        match self.vm.new_of(make, &[]).map(|o| self.node_of(o.into())) {
            Ok(Some(new)) => {
                let bad = {
                    let doc = w.doc.borrow();
                    doc.el(new).is_none_or(|e| e.ns != Ns::Html || !e.attrs.is_empty() || e.name != doc.el(n).map_or(a::EMPTY, |e| e.name)) || doc.first(new).is_some() || doc.parent(new).is_some()
                };
                if !bad {
                    let owner = self.doc().owner(n);
                    self.w.doc.borrow_mut().adopt(new, owner);
                    return new;
                }
                let e = self.exception("NotSupportedError", "the constructor gave its element children, attributes, or a parent");
                self.report(e);
            }
            Ok(None) => {
                let e = self.vm.error(bu_js::ErrorKind::Type, "the constructor made no element");
                self.report(e);
            }
            Err(e) => self.report(e),
        }
        self.set_custom(n, Is::Failed);
        n
    }

    pub fn came_in(&mut self, n: NodeId) {
        if !self.w.custom.borrow().is_used() {
            return;
        }
        let all = self.shown_below(n);
        for n in all {
            let (custom, found) = {
                let doc = self.doc();
                let Some(e) = doc.el(n) else { continue };
                (e.custom, self.w.custom.borrow().for_element(e))
            };
            match (custom, found) {
                (Is::Defined(_), _) => self.enqueue(n, Reaction::Connected),
                (Is::No | Is::Undefined, Some(d)) => self.enqueue(n, Reaction::Upgrade(d)),
                _ => {}
            }
        }
    }
    pub fn went_out(&mut self, n: NodeId) {
        if !self.w.custom.borrow().is_used() {
            return;
        }
        for n in self.shown_below(n) {
            if matches!(self.doc().el(n).map(|e| e.custom), Some(Is::Defined(_))) {
                self.enqueue(n, Reaction::Disconnected);
            }
        }
    }
    pub fn adopted(&mut self, n: NodeId, from: NodeId, to: NodeId) {
        for n in self.shown_below(n) {
            if matches!(self.doc().el(n).map(|e| e.custom), Some(Is::Defined(_))) {
                self.enqueue(n, Reaction::Adopted(from, to));
            }
        }
    }
    pub fn attribute_reaction(&mut self, n: NodeId, ns: AttrNs, name: Atom, old: Option<&str>, new: Option<&str>) {
        let Some(Is::Defined(d)) = self.doc().el(n).map(|e| e.custom) else { return };
        let wants = { let c = self.w.custom.borrow(); let d = &c.all[d as usize]; d.attribute.is_some() && d.watched.contains(name.as_str()) };
        if wants {
            self.enqueue(n, Reaction::Attribute { name, old: old.map(str::to_owned), new: new.map(str::to_owned), ns });
        }
    }
    /// Elements that came as a copy, or from a text, get what a name gives them once they are in the page.
    pub fn copied(&mut self, from: NodeId, new: NodeId, deep: bool) {
        let w = self.w.clone();
        {
            let doc = w.doc.borrow();
            let mut s = w.scripts.borrow_mut();
            for (a, b) in doc.all(from).zip(doc.all(new)) {
                if doc.is(a, a::SCRIPT) && s.is_started(a) {
                    s.start(b);
                }
                if !deep {
                    break;
                }
            }
        }
        self.note_templates(new);
        if !self.w.custom.borrow().is_used() {
            return;
        }
        for n in self.shown_below(new) {
            let found = { let doc = self.doc(); doc.el(n).and_then(|e| self.w.custom.borrow().for_element(e)) };
            if let Some(d) = found {
                self.enqueue(n, Reaction::Upgrade(d));
            }
        }
    }
    /// Remember whose contents a fragment is.
    pub fn note_templates(&mut self, top: NodeId) {
        let doc = self.w.doc.borrow();
        let mut s = self.w.scripts.borrow_mut();
        for n in doc.all(top) {
            if let Some(c) = doc.el(n).and_then(|e| e.contents) {
                s.templates.insert(c, n);
            }
        }
    }
    /// What the parser put into the page while nobody of a script looked.
    pub fn after_parser(&mut self) {
        if !self.w.custom.borrow().is_used() && self.w.observers.borrow().is_empty() {
            return;
        }
        let changes = self.w.doc.borrow_mut().changes();
        let was = self.react();
        for c in &changes {
            if let breener_dom::Change::Inserted { parent, node } = c {
                if self.doc().alive(*node).is_none() || self.doc().alive(*parent).is_none() {
                    continue;
                }
                let found = { let doc = self.doc(); doc.el(*node).filter(|e| matches!(e.custom, Is::No | Is::Undefined)).and_then(|e| self.w.custom.borrow().for_element(e)) };
                if let Some(d) = found {
                    self.enqueue(*node, Reaction::Upgrade(d));
                }
                if !self.w.observers.borrow().is_empty() {
                    let (prev, next) = { let doc = self.doc(); (doc.prev(*node), doc.next(*node)) };
                    self.observe(*parent, |_| crate::observe::Record { added: vec![*node], prev, next, ..crate::observe::Record::of(*parent) });
                }
            }
        }
        let _ = self.reacted(was);
        self.w.changes.borrow_mut().extend(changes);
    }

    // Slots.

    /// Nodes came into PARENT, or are about to leave it. The slots that show others then hear of it.
    pub fn slots_changed(&mut self, parent: NodeId, nodes: &[NodeId]) {
        let slots = {
            let doc = self.doc();
            if !doc.has_shadows() {
                return;
            }
            let mut out: Vec<NodeId> = if doc.shadow_of(parent).is_some() { nodes.iter().filter_map(|&n| doc.slot_of(n)).collect() } else { vec![] };
            if let Some(s) = doc.shadow(doc.top(parent)) {
                if doc.is(parent, a::SLOT) && doc.assigned(parent).is_empty() {
                    out.push(parent);
                }
                let moved: Vec<NodeId> = nodes.iter().flat_map(|&n| doc.all(n)).filter(|&n| doc.is(n, a::SLOT)).collect();
                if !moved.is_empty() {
                    // Of slots with one name only the first shows anything.
                    let root = doc.top(parent);
                    let name = |n: NodeId| doc.el(n).and_then(|e| e.attr(a::NAME)).unwrap_or("").to_owned();
                    let others: Vec<NodeId> = doc.all(root).filter(|&n| doc.is(n, a::SLOT) && !moved.contains(&n)).collect();
                    for n in moved.iter().copied().filter(|&n| !doc.assigned(n).is_empty()) {
                        out.push(n);
                        out.extend(others.iter().copied().find(|&o| !s.manual && name(o) == name(n)));
                    }
                }
            }
            out
        };
        self.signal_slots(slots);
    }
    /// The slots of one host may all show others.
    pub fn signal_slots(&mut self, slots: Vec<NodeId>) {
        if !slots.is_empty() {
            self.w.scripts.borrow_mut().slots.extend(slots);
            self.soon("observers");
        }
    }
    pub fn fire_slot_changes(&mut self) {
        let mut all = std::mem::take(&mut self.w.scripts.borrow_mut().slots);
        all.sort_unstable();
        all.dedup();
        for n in all {
            if self.doc().alive(n).is_some() {
                self.fire(Target::Node(n), i::EVENT, "slotchange", Mark { bubbles: true, ..Mark::default() }, &[]);
            }
        }
    }

    /// Nodes that came out of the page and that no object leads to are gone for good.
    pub fn sweep(&mut self) {
        let w = self.w.clone();
        for name in self.vm.dropped() {
            if self.vm.outside(name.0, name.1).is_none() {
                w.dropped(name);
            }
        }
        if w.loose.borrow().len() < 2000 || w.scripts.borrow().parsing {
            return;
        }
        let mut held: HashSet<NodeId> = HashSet::new();
        {
            let doc = w.doc.borrow();
            for (class, id) in self.vm.all_outside() {
                if matches!(class, class::NODE | class::NAMED) {
                    let n = NodeId::from_number(id);
                    if doc.alive(n).is_some() {
                        held.insert(doc.outer_top(n));
                    }
                }
            }
            for (_, r) in w.records.borrow().iter() {
                held.extend(r.added.iter().chain(&r.removed).chain([&r.target]).filter(|n| doc.alive(**n).is_some()).map(|n| doc.outer_top(*n)));
            }
            for (_, r) in w.ranges.borrow().iter() {
                held.extend([r.start.0, r.end.0].iter().filter(|n| doc.alive(**n).is_some()).map(|n| doc.outer_top(*n)));
            }
            for (_, l) in w.lists.borrow().iter() {
                if let crate::world::List::Fixed(all) = l {
                    held.extend(all.iter().filter(|n| doc.alive(**n).is_some()).map(|n| doc.outer_top(*n)));
                }
            }
            held.extend(w.custom.borrow().queues.keys().filter(|n| doc.alive(**n).is_some()).map(|n| doc.outer_top(*n)));
            held.extend(w.infos.borrow().keys());
        }
        let mut loose = w.loose.borrow_mut();
        let all: Vec<NodeId> = loose.drain().collect();
        let mut doc = w.doc.borrow_mut();
        for n in all {
            if doc.alive(n).is_none() || doc.parent(n).is_some() || doc.shadow(n).is_some() || w.scripts.borrow().templates.contains_key(&n) {
                continue;
            }
            if held.contains(&n) {
                loose.insert(n);
            } else {
                doc.remove(n);
            }
        }
    }
}

impl World {
    /// Which objects of the host live on besides those that somebody has: all of a tree of which one is there, and all
    /// of the page.
    pub fn reach(&self, live: &[Name], waiting: &[Name]) -> Vec<Name> {
        let Ok(doc) = self.doc.try_borrow() else { return waiting.to_vec() };
        let node = |n: &Name| matches!(n.0, class::NODE | class::NAMED).then(|| NodeId::from_number(n.1)).filter(|n| doc.alive(*n).is_some());
        let mut tops: HashSet<NodeId> = live.iter().filter_map(node).map(|n| doc.outer_top(n)).collect();
        tops.insert(doc.root());
        let lists = self.lists.borrow();
        for l in live.iter().filter(|n| n.0 == class::LIST) {
            if let Some(n) = lists.get(l.1).and_then(crate::world::List::of).filter(|n| doc.alive(*n).is_some()) {
                tops.insert(doc.outer_top(n));
            }
        }
        waiting.iter().filter(|w| match node(w) {
            Some(n) => tops.contains(&doc.outer_top(n)),
            // An observer lives as long as it watches something of the page.
            None => w.0 == class::OBSERVER && self.observers.borrow().get(w.1).is_some_and(|o| o.watches.iter().any(|s| doc.alive(s.node).is_some_and(|n| tops.contains(&doc.outer_top(n))))),
        }).copied().collect()
    }
}

/// The constructor of each interface of an element of HTML.
pub fn html_constructor(vm: &mut Vm, c: &Call) -> Res {
    let cx = &mut Cx::new(vm);
    if !c.new_target.is_object() {
        return cx.type_error("Illegal constructor");
    }
    let w = cx.w.clone();
    let found = w.custom.borrow().all.iter().position(|d| cx.vm.kept(&d.make) == c.new_target);
    let Some(d) = found else { return cx.type_error("Illegal constructor") };
    let usual = cx.proto(i::HTML_ELEMENT);
    let (local, name, last) = {
        let all = w.custom.borrow();
        let d = &all.all[d];
        (d.local, d.name.clone(), d.building.last().copied())
    };
    // The interface that this is the constructor of has to be the one of the element.
    let proto = cx.vm.wanted_proto(c, usual)?;
    match last {
        None => {
            let root = cx.doc().root();
            let n = {
                let mut doc = w.doc.borrow_mut();
                let n = doc.element(Ns::Html, local, vec![]);
                doc.adopt(n, root);
                if let Some(e) = doc.el_mut(n) {
                    e.custom = Is::Defined(d as u32);
                    if name != local.as_str() {
                        e.state().is = Some(name.as_str().into());
                    }
                }
                n
            };
            w.loose.borrow_mut().insert(n);
            let class = class_of(&w.doc.borrow(), n);
            Ok(cx.vm.new_outside(class, n.number(), proto).into())
        }
        Some(None) => cx.type_error("the element was made already"),
        Some(Some(n)) => {
            let own = cx.wrap(n);
            if let Some(o) = own.obj() {
                cx.vm.set_prototype(o, proto);
            }
            if let Some(last) = w.custom.borrow_mut().all[d].building.last_mut() {
                *last = None;
            }
            Ok(own)
        }
    }
}
/// The object of an element for somebody who has only the engine.
pub fn object_of(cx: &mut Cx, n: NodeId) -> Option<ObjId> {
    let is = matches!(cx.doc().kind(n), Kind::Element(_));
    if is { cx.wrap(n).obj() } else { None }
}
