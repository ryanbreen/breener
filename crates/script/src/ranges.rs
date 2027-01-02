//! Ranges, whose ends move with the tree (DOM, section 5).

use crate::bind::Cx;
use crate::ops::{index, length, units};
use crate::world::World;
use breener_dom::{Document, Kind, NodeId};
use bu_js::Res;
use std::cmp::Ordering;

pub type End = (NodeId, usize);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Range {
    pub start: End,
    pub end: End,
    /// It does not move.
    pub still: bool,
}
impl Range {
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
    pub fn common(&self, doc: &Document) -> NodeId {
        let mut at = self.start.0;
        while !doc.holds(at, self.end.0) {
            match doc.parent(at) {
                Some(p) => at = p,
                None => break,
            }
        }
        at
    }
}

/// Where one end is from another, in one tree.
pub fn compare(doc: &Document, a: End, b: End) -> Ordering {
    if a.0 == b.0 {
        return a.1.cmp(&b.1);
    }
    if follows(doc, a.0, b.0) {
        return compare(doc, b, a).reverse();
    }
    if doc.holds(a.0, b.0) {
        let mut child = b.0;
        while let Some(p) = doc.parent(child).filter(|p| *p != a.0) {
            child = p;
        }
        if index(doc, child) < a.1 {
            return Ordering::Greater;
        }
    }
    Ordering::Less
}
/// Whether A comes behind B in the order of the tree.
pub fn follows(doc: &Document, a: NodeId, b: NodeId) -> bool {
    let path = |n: NodeId| { let mut all: Vec<NodeId> = doc.ancestors(n).collect(); all.reverse(); all.push(n); all };
    let (a, b) = (path(a), path(b));
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    match (a.get(same), b.get(same)) {
        (Some(x), Some(y)) => std::iter::successors(doc.next(*y), |&n| doc.next(n)).any(|n| n == *x),
        (Some(_), None) => true,
        _ => false,
    }
}

impl World {
    fn each_end(&self, f: impl Fn(&mut End)) {
        for (_, r) in self.ranges.borrow_mut().iter_mut().filter(|r| !r.1.still) {
            f(&mut r.start);
            f(&mut r.end);
        }
    }
    pub fn ranges_inserted(&self, parent: NodeId, at: usize, count: usize) {
        self.each_end(|e| if e.0 == parent && e.1 > at { e.1 += count });
    }
    pub fn ranges_removed(&self, node: NodeId, parent: NodeId) {
        let doc = self.doc.borrow();
        let at = index(&doc, node);
        self.each_end(|e| {
            if doc.holds(node, e.0) {
                *e = (parent, at);
            } else if e.0 == parent && e.1 > at {
                e.1 -= 1;
            }
        });
    }
    pub fn ranges_text(&self, n: NodeId, offset: usize, count: usize, new: usize) {
        self.each_end(|e| if e.0 == n {
            if e.1 > offset && e.1 <= offset + count {
                e.1 = offset;
            } else if e.1 > offset + count {
                e.1 = e.1 + new - count;
            }
        });
    }
}

impl Cx<'_> {
    pub fn range(&self, id: u64) -> Range {
        let root = self.doc().root();
        self.w.ranges.borrow().get(id).copied().unwrap_or(Range { start: (root, 0), end: (root, 0), still: true })
    }
    pub fn check_end(&mut self, e: End) -> Res<()> {
        let (is_type, most) = { let doc = self.doc(); (matches!(doc.kind(e.0), Kind::Doctype { .. }), length(&doc, e.0)) };
        if is_type {
            return self.fail("InvalidNodeTypeError", "a doctype has no inside");
        }
        if e.1 > most {
            return self.fail("IndexSizeError", "the place is behind the end");
        }
        Ok(())
    }
    pub fn set_range(&mut self, id: u64, start: Option<End>, end: Option<End>) {
        let doc = self.w.doc.borrow();
        if let Some(r) = self.w.ranges.borrow_mut().get_mut(id) {
            let other = |a: End, b: End| doc.top(a.0) != doc.top(b.0);
            if let Some(s) = start {
                r.start = s;
                if end.is_none() && (other(s, r.end) || compare(&doc, s, r.end) == Ordering::Greater) {
                    r.end = s;
                }
            }
            if let Some(e) = end {
                r.end = e;
                if start.is_none() && (other(e, r.start) || compare(&doc, e, r.start) == Ordering::Less) {
                    r.start = e;
                }
            }
        }
    }
    /// The children of the common parent that a range has as a whole, and the ones that it has in part.
    fn parts(&self, r: Range) -> (Option<NodeId>, Option<NodeId>, Vec<NodeId>) {
        let doc = self.doc();
        let common = r.common(&doc);
        let partly = |a: NodeId, b: NodeId| doc.children(common).find(|&c| doc.holds(c, a) && !doc.holds(c, b));
        let first = if doc.holds(r.start.0, r.end.0) { None } else { partly(r.start.0, r.end.0) };
        let last = if doc.holds(r.end.0, r.start.0) { None } else { partly(r.end.0, r.start.0) };
        let whole = doc.children(common).filter(|&c| {
            compare(&doc, (c, 0), r.start) == Ordering::Greater && compare(&doc, (c, length(&doc, c)), r.end) == Ordering::Less
        }).collect();
        (first, last, whole)
    }
    /// What is in a range as a fragment, which takes it out of the tree or is a copy of it.
    pub fn contents(&mut self, r: Range, take: bool) -> Res<NodeId> {
        let out = self.new_node(Kind::Fragment, r.start.0);
        if r.is_empty() {
            return Ok(out);
        }
        let is_text = |cx: &Self, n: NodeId| cx.doc().data(n).is_some();
        let cut = |cx: &mut Self, n: NodeId, from: usize, to: usize| -> Res<NodeId> {
            let (owner, text) = {
                let doc = cx.doc();
                let own = doc.data(n).unwrap_or("").to_owned();
                (doc.owner(n), own[crate::ops::byte_at(&own, from)..crate::ops::byte_at(&own, to)].to_owned())
            };
            let copy = cx.w.doc.borrow_mut().copy(n, false, owner);
            cx.w.doc.borrow_mut().set_data(copy, text);
            if take {
                cx.replace_data(n, from, to - from, "")?;
            }
            Ok(copy)
        };
        if r.start.0 == r.end.0 && is_text(self, r.start.0) {
            let part = cut(self, r.start.0, r.start.1, r.end.1)?;
            self.insert(out, part, None, false);
            return Ok(out);
        }
        let (first, last, whole) = self.parts(r);
        if whole.iter().any(|&n| matches!(self.doc().kind(n), Kind::Doctype { .. })) {
            return self.fail("HierarchyRequestError", "a doctype cannot go into a fragment");
        }
        if let Some(n) = first {
            let part = if is_text(self, n) {
                let most = units(self.doc().data(n).unwrap_or(""));
                cut(self, n, r.start.1, most)?
            } else {
                let (owner, most) = { let doc = self.doc(); (doc.owner(n), length(&doc, n)) };
                let copy = self.w.doc.borrow_mut().copy(n, false, owner);
                let below = self.contents(Range { start: r.start, end: (n, most), still: true }, take)?;
                self.insert(copy, below, None, false);
                copy
            };
            self.insert(out, part, None, false);
        }
        for n in whole {
            let n = if take { n } else { let owner = self.doc().owner(n); self.copy_node(n, true, owner) };
            self.insert(out, n, None, false);
        }
        if let Some(n) = last {
            let part = if is_text(self, n) {
                cut(self, n, 0, r.end.1)?
            } else {
                let owner = self.doc().owner(n);
                let copy = self.w.doc.borrow_mut().copy(n, false, owner);
                let below = self.contents(Range { start: (n, 0), end: r.end, still: true }, take)?;
                self.insert(copy, below, None, false);
                copy
            };
            self.insert(out, part, None, false);
        }
        Ok(out)
    }
    /// Where a range is once what was in it is gone.
    pub fn after_taking(&self, r: Range) -> End {
        let doc = self.doc();
        if doc.holds(r.start.0, r.end.0) {
            return r.start;
        }
        let mut at = r.start.0;
        while let Some(p) = doc.parent(at) {
            if doc.holds(p, r.end.0) {
                return (p, index(&doc, at) + 1);
            }
            at = p;
        }
        r.start
    }
    pub fn copy_node(&mut self, n: NodeId, deep: bool, owner: NodeId) -> NodeId {
        let new = self.w.doc.borrow_mut().copy(n, deep, owner);
        self.w.loose.borrow_mut().insert(new);
        self.copied(n, new, deep);
        new
    }
}
