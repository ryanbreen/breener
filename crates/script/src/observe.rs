//! MutationObserver: who wants to know what of a tree changes, and the records that they get (DOM, section 4.3).

use crate::bind::{class, Cx};
use crate::glue::i;
use breener_dom::{Atom, AttrNs, NodeId};
use bu_js::{ObjId, Value};
use std::collections::HashMap;

#[derive(Default)]
pub struct Observer {
    pub watches: Vec<Watch>,
    pub records: Vec<u64>,
}
#[derive(Clone)]
pub struct Watch {
    pub node: NodeId,
    pub children: bool,
    pub attributes: bool,
    pub text: bool,
    pub below: bool,
    pub old_attribute: bool,
    pub old_text: bool,
    pub names: Option<Vec<String>>,
    /// The node that was taken out from below this one, when this only follows what was there.
    pub follows: Option<NodeId>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What { Attributes, Text, Children }
#[derive(Clone)]
pub struct Record {
    pub what: What,
    pub target: NodeId,
    pub name: Option<Atom>,
    pub ns: AttrNs,
    pub old: Option<String>,
    pub added: Vec<NodeId>,
    pub removed: Vec<NodeId>,
    pub prev: Option<NodeId>,
    pub next: Option<NodeId>,
}
impl Record {
    pub fn of(target: NodeId) -> Self {
        Self { what: What::Children, target, name: None, ns: AttrNs::None, old: None, added: vec![], removed: vec![], prev: None, next: None }
    }
}

impl Cx<'_> {
    pub fn observe_children(&mut self, parent: NodeId, added: &[NodeId], removed: &[NodeId], prev: Option<NodeId>, next: Option<NodeId>) {
        if !self.w.observers.borrow().is_empty() {
            self.observe(parent, |_| Record { added: added.to_vec(), removed: removed.to_vec(), prev, next, ..Record::of(parent) });
        }
        if !removed.is_empty() || !added.is_empty() {
            self.children_changed(parent);
        }
    }
    pub fn observe_text(&mut self, n: NodeId, old: &str) {
        if !self.w.observers.borrow().is_empty() {
            self.observe(n, |_| Record { what: What::Text, old: Some(old.to_owned()), ..Record::of(n) });
        }
    }
    pub fn observe(&mut self, target: NodeId, make: impl Fn(&Self) -> Record) {
        let w = self.w.clone();
        let record = make(self);
        let mut wanted: HashMap<u64, Option<String>> = HashMap::new();
        {
            let doc = w.doc.borrow();
            for (id, o) in w.observers.borrow().iter() {
                for s in &o.watches {
                    if s.node != target && !(s.below && doc.ancestors(target).any(|n| n == s.node)) {
                        continue;
                    }
                    let fits = match record.what {
                        What::Attributes => s.attributes && s.names.as_ref().is_none_or(|n| record.ns == AttrNs::None && n.iter().any(|n| Some(n.as_str()) == record.name.map(Atom::as_str))),
                        What::Text => s.text,
                        What::Children => s.children,
                    };
                    if fits {
                        let old = match record.what {
                            What::Attributes => s.old_attribute,
                            What::Text => s.old_text,
                            What::Children => false,
                        };
                        let own = wanted.entry(id).or_default();
                        if old {
                            own.clone_from(&record.old);
                        }
                    }
                }
            }
        }
        if wanted.is_empty() {
            return;
        }
        let mut order: Vec<_> = wanted.into_iter().collect();
        order.sort_by_key(|o| o.0);
        for (id, old) in order {
            let number = w.records.borrow_mut().add(Record { old, ..record.clone() });
            if let Some(o) = w.observers.borrow_mut().get_mut(id) {
                o.records.push(number);
            }
        }
        self.soon("observers");
    }
    /// A node leaves: observers that see what is below its old parents go on with it until they are told.
    pub fn follow_removed(&mut self, node: NodeId, parent: NodeId) {
        let w = self.w.clone();
        if w.observers.borrow().is_empty() {
            return;
        }
        let up: Vec<NodeId> = { let doc = w.doc.borrow(); std::iter::once(parent).chain(doc.ancestors(parent)).collect() };
        for (_, o) in w.observers.borrow_mut().iter_mut() {
            let more: Vec<Watch> = o.watches.iter().filter(|s| s.below && up.contains(&s.node)).map(|s| Watch { node: node, follows: Some(s.node), ..s.clone() }).collect();
            o.watches.extend(more);
        }
    }
    /// Give each observer what it waits for.
    pub fn tell_observers(&mut self) {
        let w = self.w.clone();
        self.fire_slot_changes();
        let mut ids: Vec<u64> = w.observers.borrow().iter().map(|o| o.0).collect();
        ids.sort_unstable();
        for id in ids {
            let records = {
                let mut all = w.observers.borrow_mut();
                let Some(o) = all.get_mut(id) else { continue };
                o.watches.retain(|s| s.follows.is_none());
                std::mem::take(&mut o.records)
            };
            if records.is_empty() {
                continue;
            }
            let Some(own) = self.vm.outside(class::OBSERVER, id) else { continue };
            let from = self.vm.hold_from();
            let list = self.record_list(records);
            self.vm.hold_on(list);
            let f = self.vm.held_by(own, 0);
            let done = self.vm.call(f, own.into(), &[list, own.into()]);
            self.vm.let_go(from);
            if let Err(e) = done {
                self.report(e);
            }
        }
    }
    pub fn record_list(&mut self, records: Vec<u64>) -> Value {
        let proto = self.proto(i::MUTATION_RECORD);
        let all: Vec<Value> = records.into_iter().map(|r| Value::from(self.vm.new_outside(class::RECORD, r, proto))).collect();
        self.vm.new_array(all).into()
    }
    pub fn record_object(&self, id: u64) -> Option<ObjId> {
        self.vm.outside(class::RECORD, id)
    }
}
