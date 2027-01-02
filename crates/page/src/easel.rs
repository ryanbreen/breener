//! What was drawn the last time. A box in which nothing changed, and that stands where it stood, is taken from there, so
//! that a page whose script changes one word is not drawn anew as a whole.

use crate::paint::{Env, Gallery};
use crate::scene::{Color, Item};
use breener_dom::NodeId;
use breener_layout::{BoxId, Frag, Parts, Tree};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Which pass over a box it is: those of CSS 2.1, appendix E, or all of them for a box that is drawn as one.
#[derive(Clone, Copy)]
pub enum Pass {
    Blocks,
    Floats,
    Lines,
    Whole,
}
/// A part of the list, and of the pictures in it.
#[derive(Clone, Copy)]
struct Part {
    turn: u32,
    items: (usize, usize),
    uses: (usize, usize),
}
struct Record {
    at: (f32, f32),
    size: (f32, f32),
    edges: [[f32; 4]; 2],
    parts: Parts,
    env: Env,
    drawn: [Option<Part>; 4],
    /// Nothing in it is drawn by itself.
    flat: bool,
}

#[derive(Default)]
pub struct Easel {
    /// The list for the window, and the addresses in it. They stay where they are as long as anything is taken from here.
    pub items: Vec<Item>,
    pub links: Vec<Arc<str>>,
    pub canvas: Color,
    /// The list before this one.
    pub before: Vec<Item>,
    /// Whether anything is kept for the next time.
    pub keeps: bool,
    /// The list was too long, and its end was left out.
    pub short: bool,
    pub(crate) uses: Vec<(u32, Option<f32>)>,
    used: Vec<(u32, Option<f32>)>,
    pub(crate) numbers: HashMap<NodeId, u32>,
    records: Vec<Option<Box<Record>>>,
    turn: u32,
    of: Option<(f32, bool, Option<BoxId>)>,
    /// How often something was drawn that can look different the next time though its box is the same.
    pub(crate) loose: usize,
}

impl Easel {
    /// Everything can be different.
    pub fn clear(&mut self) {
        self.records.clear();
        self.links.clear();
        self.numbers.clear();
    }
    /// Begin a new list for a page of so many boxes, in this size, in light or dark, and with this box behind it.
    pub(crate) fn begin(&mut self, boxes: usize, scale: f32, dark: bool, look: Option<BoxId>) {
        let of = Some((scale, dark, look));
        if self.of != of || !self.keeps || std::mem::take(&mut self.short) || self.links.len() > 100_000 {
            self.clear();
        }
        self.of = of;
        self.turn = self.turn.wrapping_add(1);
        self.before = std::mem::take(&mut self.items);
        self.used = std::mem::take(&mut self.uses);
        self.items.reserve(self.before.len() + 64);
        if self.keeps {
            self.records.resize_with(boxes, || None);
        }
    }
    /// A box looks different, and so does everything around it.
    pub fn mark(&mut self, tree: &Tree, b: BoxId, done: &mut HashSet<BoxId>) {
        let mut at = b;
        while done.insert(at) {
            if let Some(r) = self.records.get_mut(at as usize) {
                *r = None;
            }
            at = tree[at].parent;
        }
    }
    /// Forget what the last turn of the tree changed.
    pub fn follow(&mut self, tree: &Tree) {
        if self.records.is_empty() {
            return;
        }
        for &b in &tree.gone {
            if let Some(r) = self.records.get_mut(b as usize) {
                *r = None;
            }
        }
        let mut done = HashSet::new();
        for &(b, _) in &tree.touched {
            self.mark(tree, b, &mut done);
        }
    }

    fn record(&mut self, f: &Frag, at: (f32, f32), env: &Env) -> Option<&mut Record> {
        self.records.get_mut(f.id as usize)?.as_deref_mut()
            .filter(|r| r.at == at && r.size == (f.w, f.h) && r.parts.is(&f.children) && r.edges == [f.border, f.padding] && r.env == *env)
    }
    pub(crate) fn is_flat(&mut self, f: &Frag, at: (f32, f32), env: &Env) -> bool {
        self.record(f, at, env).is_some_and(|r| r.flat)
    }
    pub(crate) fn set_flat(&mut self, f: &Frag, at: (f32, f32), env: &Env) {
        if let Some(r) = self.make(f, at, env) {
            r.flat = true;
        }
    }
    fn make(&mut self, f: &Frag, at: (f32, f32), env: &Env) -> Option<&mut Record> {
        if self.record(f, at, env).is_none() {
            let new = Record { at, size: (f.w, f.h), edges: [f.border, f.padding], parts: f.children.clone(), env: env.clone(), drawn: [None; 4], flat: false };
            *self.records.get_mut(f.id as usize)? = Some(Box::new(new));
        }
        self.records.get_mut(f.id as usize)?.as_deref_mut()
    }
    /// Take a box from the list before, if it was there just so.
    pub(crate) fn again(&mut self, f: &Frag, at: (f32, f32), env: &Env, pass: Pass, art: &mut dyn Gallery) -> bool {
        let before = self.turn.wrapping_sub(1);
        let Some(part) = self.record(f, at, env).and_then(|r| r.drawn[pass as usize]).filter(|p| p.turn == before) else { return false };
        let (Some(items), Some(uses)) = (self.before.get(part.items.0..part.items.1), self.used.get(part.uses.0..part.uses.1)) else { return false };
        if !uses.iter().all(|u| art.again(u.0, u.1)) {
            return false;
        }
        let from = (self.items.len(), self.uses.len());
        self.items.extend_from_slice(items);
        self.uses.extend_from_slice(uses);
        self.keep(f, at, env, pass, from);
        true
    }
    /// What was drawn since FROM is this box.
    pub(crate) fn keep(&mut self, f: &Frag, at: (f32, f32), env: &Env, pass: Pass, from: (usize, usize)) {
        let part = Part { turn: self.turn, items: (from.0, self.items.len()), uses: (from.1, self.uses.len()) };
        if let Some(r) = self.make(f, at, env) {
            r.drawn[pass as usize] = Some(part);
        }
    }
}
