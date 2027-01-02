//! Where each element of a page stands, as a text that can be laid beside the same from another browser.
//!
//! A line for each element, in the order of the document: how deep it is, its name, and its rectangle, as
//! `getBoundingClientRect` says it while the page is at its top. Behind that stands a rectangle for each piece of the
//! text that is directly in it, where a line can have several. An element without a box has its name alone. What is
//! inside of a drawing, of a list to choose from, or of the head is left out.

use crate::after::{around, matrix};
use breener_css::style::{Display, Float, Overflow, Position};
use breener_dom::{a, Document, NodeId, Ns};
use breener_layout::{BoxId, Frag, Kind, Piece, Tree};
use breener_picture::svg::{both, Matrix, SAME};
use std::collections::HashMap;
use std::fmt::Write;

type Rect = [f32; 4];

fn with(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
}

#[derive(Default)]
struct Found {
    whole: Option<Rect>,
    lines: Vec<Rect>,
}
impl Found {
    fn add(&mut self, r: Rect) {
        // One without an area says nothing while there are others.
        let empty = |r: Rect| r[2] == 0.0 && r[3] == 0.0;
        self.whole = Some(match self.whole {
            Some(w) if empty(r) => w,
            Some(w) if !empty(w) => with(w, r),
            _ => r,
        });
    }
}

/// The element whose own text is in a box. None for text that the sheets made.
fn owner(tree: &Tree, mut id: BoxId) -> Option<NodeId> {
    loop {
        let b = &tree[id];
        if b.made {
            return None;
        }
        if b.node.is_some() || b.parent == id {
            return b.node;
        }
        id = b.parent;
    }
}

/// Put what a fragment has into the list. HIGH is the height of the window, and ROOM is from where to where the content of the block around it goes.
fn gather(tree: &Tree, f: &Frag, x: f32, y: f32, room: (f32, f32), high: f32, turned: &Matrix, all: &mut HashMap<NodeId, Found>) {
    let (x, y) = crate::paint::corner(tree, f, x, y);
    let more = if matches!(f.piece, Piece::Box) { matrix(&tree[f.id].style, (x, y), (f.w, f.h)) } else { None };
    let turned = &more.map_or(*turned, |m| both(*turned, m));
    let own = if *turned == SAME { [x, y, f.w, f.h] } else { around(turned, &[x, y, f.w, f.h]) };
    match f.piece {
        Piece::Box | Piece::Shape { .. } => {
            if let Some(n) = tree[f.id].node {
                all.entry(n).or_default().add(own);
            }
            // A block in a box of a line parts that box, which then is as wide as the room there.
            let s = &tree[f.id].style;
            let mut up = tree[f.id].parent;
            if !s.display.is_inline() && !s.is_placed() && s.float == Float::None && *turned == SAME {
                while matches!(tree[up].kind, Kind::Inline) && tree[up].style.display == Display::Inline {
                    if let Some(n) = tree[up].node {
                        all.entry(n).or_default().add([room.0, y, room.1 - room.0, f.h]);
                    }
                    up = tree[up].parent;
                }
            }
        }
        Piece::Text(ref t) => {
            if let Some(n) = owner(tree, f.id).filter(|_| f.w > 0.0 && !t.sign && !t.shown.trim().is_empty()) {
                all.entry(n).or_default().lines.push(own);
            }
        }
        // A table with its captions.
        Piece::Line => {
            if let Some(n) = tree[f.id].node.filter(|_| matches!(tree[f.id].style.display, Display::Table | Display::InlineTable)) {
                all.entry(n).or_default().add(own);
            }
        }
    }
    let room = match f.piece {
        Piece::Box if !matches!(tree[f.id].kind, Kind::Inline) => (x + f.border[3] + f.padding[3], x + f.w - f.border[1] - f.padding[1]),
        _ => room,
    };
    // In a box that scrolls by itself, its own edges are the ones, and nobody has scrolled it.
    let scrolls = matches!(f.piece, Piece::Box) && tree[f.id].style.overflow.iter().any(|o| !matches!(o, Overflow::Visible | Overflow::Clip));
    let high = if scrolls { f32::INFINITY } else { high };
    for c in &f.children {
        // What sticks to an edge of the window does so before anybody scrolls.
        let s = &tree[c.id].style;
        let by = if s.position == Position::Sticky && matches!(c.piece, Piece::Box) {
            let own = crate::paint::corner(tree, c, x, y).1;
            let (from, to) = (y + f.border[0], y + f.h - f.border[2]);
            let up = s.inset[2].of(Some(high)).map_or(0.0, |b| (high - b - c.h - own).min(0.0).max((from - own).min(0.0)));
            let down = s.inset[0].of(Some(high)).map_or(0.0, |t| (t - own).max(0.0).min((to - c.h - own).max(0.0)));
            if down > 0.0 { down } else { up }
        } else {
            0.0
        };
        gather(tree, c, x, y + by, room, high, turned, all);
    }
}

pub fn list(doc: &Document, tree: &Tree, root: &Frag, high: f32) -> String {
    let mut all = HashMap::new();
    gather(tree, root, 0.0, 0.0, (0.0, root.w), high, &SAME, &mut all);
    let mut out = String::new();
    let Some(html) = doc.html() else { return out };
    let put = |out: &mut String, r: &Rect| {
        for v in r {
            // Without a negative zero, and with no more than the others say.
            let _ = write!(out, " {}", (v * 100.0).round() / 100.0 + 0.0);
        }
    };
    let (mut here, mut depth) = (Some(html), 0);
    while let Some(n) = here {
        let Some(e) = doc.el(n) else { break };
        let _ = write!(out, "{depth} {}", e.name.as_str());
        if let Some(f) = all.remove(&n) {
            // The element of a text that stands in no box of its own has none either.
            if let Some(r) = f.whole {
                put(&mut out, &r);
                // The text in a field is not text of the page.
                if !e.is(a::INPUT) && !e.is(a::TEXTAREA) && !e.is(a::SELECT) {
                    f.lines.iter().for_each(|r| put(&mut out, r));
                }
            }
        }
        out.push('\n');
        let closed = e.ns == Ns::Svg || e.is(a::SELECT) || e.is(a::HEAD);
        let element = |mut k: Option<NodeId>| {
            while k.is_some_and(|n| doc.el(n).is_none()) {
                k = k.and_then(|n| doc.next(n));
            }
            k
        };
        here = element(if closed { None } else { doc.first(n) });
        if here.is_some() {
            depth += 1;
            continue;
        }
        let mut at = n;
        while at != html && here.is_none() {
            here = element(doc.next(at));
            if here.is_none() {
                let Some(up) = doc.parent(at) else { break };
                at = up;
                depth -= 1;
            }
        }
    }
    out
}
