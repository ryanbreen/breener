//! What was found out about boxes, kept until something changes that it hangs on. So a change lays out the box that it
//! is in and those around that one, and everything else is where it was.

use crate::flow::{Strut, Top};
use crate::inline::Shaped;
use crate::table::Table;
use crate::tree::{BoxId, Kind, Run, Tree};
use crate::{Frag, Out, Space};
use breener_css::style::Differs;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// A box as it came out in some room.
pub(crate) struct Known {
    pub space: Space,
    /// Whether it stood among the floats of the block around it. If so: the highest place where it asked for them, from its
    /// own top. Floats that end above that change nothing.
    pub among: Option<f32>,
    pub frag: Frag,
    pub strut: Strut,
    pub out: Out,
}
#[derive(Default)]
pub(crate) struct About {
    pub widths: Option<(f32, f32)>,
    pub tops: Vec<(u32, Top)>,
    /// The borders of a table or a cell whose borders are drawn as one.
    pub borders: Option<[f32; 4]>,
    pub table: Option<Rc<Table>>,
    pub runs: Vec<(Rc<Run>, Rc<Shaped>)>,
    pub known: Vec<Rc<Known>>,
}
impl About {
    pub fn forget(&mut self) {
        let borders = self.borders.filter(|_| self.table.is_none());
        *self = Self { borders, ..Self::default() };
    }
}

/// A box is asked for in so many rooms at most.
const ROOMS: usize = 12;

#[derive(Default)]
pub struct Memory(RefCell<Vec<About>>);
impl Memory {
    /// Everything is new, as when the fonts are others.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
    /// Forget what hung on the boxes that the last turn of the tree changed.
    pub fn follow(&self, tree: &Tree) {
        let mut all = self.0.borrow_mut();
        all.resize_with(tree.boxes.len(), About::default);
        for &b in &tree.gone {
            all[b as usize] = About::default();
        }
        // The boxes whose way up is done.
        let mut done: HashSet<BoxId> = HashSet::new();
        let mut inside: HashSet<BoxId> = HashSet::new();
        for &(b, how) in &tree.touched {
            if how < Differs::Place {
                continue;
            }
            // What stands in an inline box is laid out by the block that the box is in.
            let mut top = b;
            while matches!(tree[top].kind, Kind::Inline) && tree[top].parent != top {
                top = tree[top].parent;
            }
            if how == Differs::Inside {
                let mut waiting = vec![top];
                while let Some(b) = waiting.pop() {
                    if inside.insert(b) {
                        all[b as usize].forget();
                        waiting.extend(tree[b].inside());
                    }
                }
            } else {
                for c in tree[top].inside() {
                    all[c as usize].forget();
                }
            }
            let mut at = b;
            while done.insert(at) {
                all[at as usize].forget();
                at = tree[at].parent;
            }
        }
    }
    pub(crate) fn of<T>(&self, b: BoxId, f: impl FnOnce(&mut About) -> T) -> T {
        let mut all = self.0.borrow_mut();
        if all.len() <= b as usize {
            all.resize_with(b as usize + 1, About::default);
        }
        f(&mut all[b as usize])
    }
    /// The result for a room, if it is known. FREE is how far down the floats around it end, from its own top.
    pub(crate) fn find(&self, b: BoxId, space: &Space, free: Option<f32>) -> Option<Rc<Known>> {
        self.of(b, |a| a.known.iter().find(|k| k.space == *space && match (k.among, free) {
            (None, None) => true,
            (Some(low), Some(free)) => free <= low,
            _ => false,
        }).cloned())
    }
    pub(crate) fn keep(&self, b: BoxId, known: Known) {
        self.of(b, |a| {
            if a.known.len() >= ROOMS {
                a.known.remove(0);
            }
            a.known.push(Rc::new(known));
        });
    }
}
