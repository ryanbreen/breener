//! Where the boxes of an element are, and which elements are at a place.

use crate::after::{around, go, matrix};
use crate::paint::{corner, is_context, size};
use crate::sight::Look;
use breener_css::computed::Used;
use breener_css::style::*;
use breener_css::{Len, Style};
use breener_dom::{Document, Kind as NodeKind, NodeId};
use breener_layout::{BoxId, Frag, Kind, Piece, Tree};
use breener_picture::svg::{both, invert, Matrix};
use breener_script::show::{Box4, Sizes};
use std::collections::HashSet;

/// A part of a box, and where it is on the page.
pub struct Place<'a> {
    pub frag: &'a Frag,
    pub at: Box4,
    /// Before anything turned it.
    plain: Box4,
}

struct Way<'a> {
    look: &'a Look,
    tree: &'a Tree,
    /// The boxes around the one that is looked for.
    chain: HashSet<BoxId>,
    target: BoxId,
    /// Whether the pieces of text are wanted, and not the boxes.
    texts: bool,
    out: Vec<Place<'a>>,
}
impl<'a> Way<'a> {
    fn go(&mut self, f: &'a Frag, x: f32, y: f32, turned: Option<Matrix>) {
        let is_box = matches!(f.piece, Piece::Box | Piece::Shape { .. });
        let (x, y) = corner(self.tree, f, x, y);
        let style = &self.tree[f.id].style;
        let mut turned = turned;
        if is_box {
            if let Some(m) = matrix(style, (x, y), (f.w, f.h)) {
                turned = Some(turned.map_or(m, |t| both(t, m)));
            }
        }
        if f.id == self.target && (is_box && !self.texts || self.texts && matches!(f.piece, Piece::Text(_))) {
            let plain = [x, y, f.w, f.h];
            self.out.push(Place { frag: f, at: turned.map_or(plain, |m| around(&m, &plain)), plain });
            if !self.texts {
                return;
            }
        }
        let (mut x, mut y) = (x, y);
        if is_box && style.clips() {
            if let Some(by) = self.tree[f.id].node.and_then(|n| self.look.scrolled.get(&n)) {
                (x, y) = (x - by.0, y - by.1);
            }
        }
        for c in &f.children {
            if self.chain.contains(&c.id) {
                self.go(c, x, y, turned);
            }
        }
    }
}

fn find<'a>(look: &'a Look, target: BoxId, texts: bool) -> Vec<Place<'a>> {
    let Some((tree, root)) = &look.laid else { return vec![] };
    let mut chain = HashSet::from([target]);
    let mut here = target;
    while tree[here].parent != here {
        here = tree[here].parent;
        chain.insert(here);
    }
    let mut way = Way { look, tree, chain, target, texts, out: Vec::new() };
    way.go(root, 0.0, 0.0, None);
    way.out
}
/// The first part of a box.
pub fn first(look: &Look, b: BoxId) -> Option<&Frag> {
    find(look, b, false).first().map(|p| p.frag)
}

/// The pieces of text in a field, each with its place, and the room for them.
fn words<'a>(look: &'a Look, n: NodeId) -> Option<(Box4, Vec<(&'a breener_layout::Text, Box4)>, &'a Style)> {
    fn all<'a>(tree: &Tree, f: &'a Frag, x: f32, y: f32, out: &mut Vec<(&'a breener_layout::Text, Box4)>) {
        for c in &f.children {
            let at = corner(tree, c, x, y);
            if let Piece::Text(t) = &c.piece {
                out.push((t, [at.0, at.1, c.w, c.h]));
            }
            all(tree, c, at.0, at.1, out);
        }
    }
    let (tree, _) = look.laid.as_ref()?;
    let b = tree.box_of(n)?;
    let places = find(look, b, false);
    let p = places.first()?;
    let mut out = Vec::new();
    all(tree, p.frag, p.plain[0], p.plain[1], &mut out);
    let f = p.frag;
    let room = [p.at[0] + f.border[3] + f.padding[3], p.at[1] + f.border[0] + f.padding[0], f.w - f.border[1] - f.border[3] - f.padding[1] - f.padding[3], f.h - f.border[0] - f.border[2] - f.padding[0] - f.padding[2]];
    Some((room, out, &tree[b].style))
}
/// The pieces with the characters of the value that each has: where it starts, and how many they are.
fn spread(value: &[char], pieces: &[(&breener_layout::Text, Box4)]) -> Vec<(usize, usize)> {
    let mut at = 0;
    pieces.iter().map(|(t, _)| {
        let count = t.shown.chars().count();
        let first = t.shown.chars().next();
        // Between two lines stand the blanks and the ends of lines that are not drawn.
        while at < value.len() && first != Some(value[at]) && value[at].is_whitespace() {
            at += 1;
        }
        let from = at;
        at = (at + count).min(value.len());
        (from, count)
    }).collect()
}
/// Where the bar stands in front of a character of a field.
pub fn caret(look: &Look, doc: &Document, n: NodeId, at: u32) -> Option<Box4> {
    let (room, pieces, style) = words(look, n)?;
    let value: Vec<char> = breener_script::forms::value(doc, n).chars().collect();
    let high = style.font_size * 1.2;
    let top = if doc.is(n, breener_dom::a::TEXTAREA) { room[1] } else { room[1] + (room[3] - high) / 2.0 };
    if value.is_empty() || pieces.is_empty() {
        return Some([room[0], top, room[2], high]);
    }
    let at = at as usize;
    let spread = spread(&value, &pieces);
    let k = spread.iter().rposition(|(from, _)| *from <= at).unwrap_or(0);
    let (from, count) = spread[k];
    let (t, place) = pieces[k];
    let inside = at.saturating_sub(from);
    // Every line end behind the last piece is one line down.
    let down = value[(from + count).min(value.len())..at.clamp((from + count).min(value.len()), value.len())].iter().filter(|c| **c == '\n').count();
    if down > 0 {
        return Some([room[0], place[1] + place[3] * down as f32, room[2], place[3]]);
    }
    let part: String = t.shown.chars().take(inside).collect();
    let x = if inside >= count { place[2] } else { look.fonts.width(t.face, t.size, &part) + t.spacing * part.chars().count() as f32 };
    Some([place[0] + x, place[1], room[2], place[3]])
}
/// The character of a field that is nearest to a place on the page.
pub fn offset(look: &Look, doc: &Document, n: NodeId, (x, y): (f32, f32)) -> u32 {
    let Some((_, pieces, _)) = words(look, n) else { return 0 };
    let value: Vec<char> = breener_script::forms::value(doc, n).chars().collect();
    if value.is_empty() || pieces.is_empty() {
        return 0;
    }
    let spread = spread(&value, &pieces);
    let far = |p: &Box4| if y < p[1] { p[1] - y } else { (y - p[1] - p[3]).max(0.0) };
    let k = (0..pieces.len()).min_by(|a, b| {
        let key = |k: usize| (far(&pieces[k].1), (x - pieces[k].1[0]).min(0.0).abs() + (x - pieces[k].1[0] - pieces[k].1[2]).max(0.0));
        key(*a).partial_cmp(&key(*b)).unwrap_or(std::cmp::Ordering::Equal)
    }).unwrap_or(0);
    let (t, place) = pieces[k];
    let (from, count) = spread[k];
    let mut part = String::new();
    let mut before = 0.0;
    for (n, c) in t.shown.chars().enumerate() {
        part.push(c);
        let w = look.fonts.width(t.face, t.size, &part) + t.spacing * (n + 1) as f32;
        if x < place[0] + (before + w) / 2.0 {
            return (from + n).min(value.len()) as u32;
        }
        before = w;
    }
    (from + count).min(value.len()) as u32
}

/// The parts of an element's box.
pub fn places<'a>(look: &'a Look, doc: &Document, n: NodeId) -> Vec<Place<'a>> {
    let Some((tree, _)) = &look.laid else { return vec![] };
    if let Some(b) = tree.box_of(n) {
        return find(look, b, false);
    }
    // What has no box of its own, as `display: contents`, is where its children are.
    if doc.el(n).is_some() && look.style(n).is_some_and(|s| s.display == Display::Contents) {
        return doc.shown_children(n).into_iter().flat_map(|c| places(look, doc, c)).collect();
    }
    vec![]
}

pub fn sizes(look: &Look, doc: &Document, n: NodeId) -> Option<Sizes> {
    let (tree, _) = look.laid.as_ref()?;
    let b = tree.box_of(n)?;
    let all = find(look, b, false);
    let first = all.first()?;
    let s = &tree[b].style;
    let f = first.frag;
    let (mut w, mut h) = (0.0f32, 0.0f32);
    for c in &f.children {
        let far = size(tree, c, 0.0, 0.0);
        (w, h) = (w.max(far.0 - f.border[3]), h.max(far.1 - f.border[0]));
    }
    let fixed = std::iter::once(n).chain(doc.ancestors(n)).any(|n| look.style(n).is_some_and(|s| s.position == Position::Fixed));
    Some(Sizes {
        at: first.plain,
        border: f.border,
        padding: f.padding,
        inside: (w, h + if s.clips() { f.padding[2] } else { 0.0 }),
        scrolled: look.scrolled.get(&n).copied().unwrap_or_default(),
        is_inline: matches!(tree[b].kind, Kind::Inline),
        positioned: s.position != Position::Static || !s.transform.is_empty(),
        fixed,
    })
}
/// The sizes of a box as `getComputedStyle` says them.
pub fn used(look: &Look, _doc: &Document, n: NodeId) -> Option<Used> {
    let (tree, _) = look.laid.as_ref()?;
    let b = tree.box_of(n)?;
    if matches!(tree[b].kind, Kind::Inline) {
        return None;
    }
    let all = find(look, b, false);
    let f = all.first()?.frag;
    let s: &Style = &tree[b].style;
    let around = |v: &[f32; 4], a: usize, b: usize| v[a] + v[b];
    let inner = (f.w - around(&f.border, 1, 3) - around(&f.padding, 1, 3), f.h - around(&f.border, 0, 2) - around(&f.padding, 0, 2));
    let size = if s.box_sizing == BoxSizing::Border { (f.w, f.h) } else { inner };
    let room = look.width_around(tree, b);
    let margin = [0, 1, 2, 3].map(|n| match &s.margin[n] {
        Len::Auto if n % 2 == 1 && !s.display.is_inline() && s.float == Float::None && !s.is_placed() => {
            let free = room - f.w - s.margin[4 - n].or_zero(room);
            (free / if s.margin[4 - n].is_auto() { 2.0 } else { 1.0 }).max(0.0)
        }
        l => l.or_zero(room),
    });
    let inset = (s.position != Position::Static).then(|| [0, 1, 2, 3].map(|n| s.inset[n].or_zero(room)));
    Some(Used { size, margin, padding: f.padding, inset: inset.filter(|_| s.inset.iter().any(|l| !l.is_auto())) })
}

/// Where the bytes FROM to TO of a text stand.
pub fn text_places(look: &Look, doc: &Document, n: NodeId, from: usize, to: usize) -> Vec<Box4> {
    let Some((tree, _)) = &look.laid else { return vec![] };
    let Some(own) = doc.data(n) else { return vec![] };
    let Some((parent, b)) = doc.ancestors(n).find_map(|p| Some((p, tree.box_of(p)?))) else { return vec![] };
    let seen = |t: &str| t.chars().filter(|c| !c.is_whitespace()).count();
    // How many letters of the same box stand before it: blanks can be gone, and letters cannot.
    let before: usize = doc.all(parent).skip(1).take_while(|&k| k != n).filter(|&k| doc.ancestors(k).find(|p| tree.box_of(*p).is_some()) == Some(parent))
        .filter_map(|k| matches!(doc.kind(k), NodeKind::Text(_)).then(|| doc.data(k)).flatten()).map(seen).sum();
    let cut = |n: usize| (0..=n.min(own.len())).rev().find(|n| own.is_char_boundary(*n)).unwrap_or(0);
    let (from, to) = (cut(from), cut(to));
    let (start, end) = (before + seen(&own[..from]), before + seen(&own[..to]));
    let mut at = 0;
    let mut out = Vec::new();
    for p in find(look, b, true) {
        let Piece::Text(t) = &p.frag.piece else { continue };
        let count = seen(&t.shown);
        let (a, z) = (at, at + count);
        at = z;
        let inside = if start == end { a <= start && start <= z } else { a < end && start < z };
        if !inside {
            continue;
        }
        let x_of = |k: usize| {
            let mut left = k;
            let part: String = t.shown.chars().take_while(|c| {
                if left == 0 && !c.is_whitespace() {
                    return false;
                }
                left = left.saturating_sub(usize::from(!c.is_whitespace()));
                true
            }).collect();
            if k >= count { p.frag.w } else { look.fonts.width(t.face, t.size, &part) + t.spacing * part.chars().count() as f32 }
        };
        let (x0, x1) = (x_of(start.saturating_sub(a)), x_of((end - a).min(count)));
        out.push([p.at[0] + x0, p.at[1], (x1 - x0).max(0.0), p.at[3]]);
        if start == end {
            break;
        }
    }
    out
}

struct Finder<'a> {
    look: &'a Look,
    tree: &'a Tree,
    out: Vec<NodeId>,
}
struct Later<'a> {
    frag: &'a Frag,
    at: (f32, f32),
    point: (f32, f32),
    z: i32,
}
impl<'a> Finder<'a> {
    /// A box that is one in the order of what is above what. The last that is found is the uppermost.
    fn one(&mut self, f: &'a Frag, x: f32, y: f32, mut p: (f32, f32)) {
        let s = &self.tree[f.id].style;
        let (x, y) = corner(self.tree, f, x, y);
        if matches!(f.piece, Piece::Box) {
            if let Some(m) = matrix(s, (x, y), (f.w, f.h)) {
                match invert(m) {
                    Some(back) => p = go(&back, p),
                    None => return,
                }
            }
        }
        let mut later = Vec::new();
        self.own(f, x, y, p);
        let Some((x, y)) = self.inner(f, x, y, p) else { return };
        self.gather(f, x, y, p, &mut later);
        later.sort_by_key(|l| l.z);
        let below = later.iter().position(|l| l.z >= 0).unwrap_or(later.len());
        for l in &later[..below] {
            self.one(l.frag, l.at.0, l.at.1, l.point);
        }
        self.walk(f, x, y, p);
        for l in &later[below..] {
            self.one(l.frag, l.at.0, l.at.1, l.point);
        }
    }
    fn own(&mut self, f: &Frag, x: f32, y: f32, p: (f32, f32)) {
        let b = &self.tree[f.id];
        let Some(n) = b.node.filter(|_| matches!(f.piece, Piece::Box | Piece::Shape { .. })) else { return };
        let inside = p.0 >= x && p.1 >= y && p.0 < x + f.w && p.1 < y + f.h;
        if inside && b.style.visibility == Visibility::Visible && b.style.pointer_events != PointerEvents::None {
            self.out.push(n);
        }
    }
    /// Where the content of a box starts, or None if the place is in a part of it that is cut off.
    fn inner(&self, f: &Frag, x: f32, y: f32, p: (f32, f32)) -> Option<(f32, f32)> {
        let b = &self.tree[f.id];
        if !matches!(f.piece, Piece::Box) || !b.style.clips() || self.tree.is_top(f.id) {
            return Some((x, y));
        }
        let at = [x + f.border[3], y + f.border[0], f.w - f.border[1] - f.border[3], f.h - f.border[0] - f.border[2]];
        let inside = p.0 >= at[0] && p.1 >= at[1] && p.0 < at[0] + at[2] && p.1 < at[1] + at[3];
        let by = b.node.and_then(|n| self.look.scrolled.get(&n)).copied().unwrap_or_default();
        inside.then_some((x - by.0, y - by.1))
    }
    fn is_apart(&self, f: &Frag) -> bool {
        let s = &self.tree[f.id].style;
        matches!(f.piece, Piece::Box) && (s.position != Position::Static || is_context(s))
    }
    fn gather(&self, f: &'a Frag, x: f32, y: f32, p: (f32, f32), out: &mut Vec<Later<'a>>) {
        for c in &f.children {
            if matches!(c.piece, Piece::Text(_)) {
                continue;
            }
            let s = &self.tree[c.id].style;
            if self.is_apart(c) {
                // What stays in the window while the page scrolls is looked for where the window is.
                let point = if s.position == Position::Fixed && f.id == 0 { (p.0 - self.look.scroll.0, p.1 - self.look.scroll.1) } else { p };
                out.push(Later { frag: c, at: (x, y), point, z: s.z_index.unwrap_or(0) });
                continue;
            }
            let (cx, cy) = corner(self.tree, c, x, y);
            if let Some((cx, cy)) = self.inner(c, cx, cy, p) {
                self.gather(c, cx, cy, p, out);
            }
        }
    }
    fn walk(&mut self, f: &'a Frag, x: f32, y: f32, p: (f32, f32)) {
        for c in &f.children {
            if matches!(c.piece, Piece::Text(_)) || self.is_apart(c) {
                continue;
            }
            let (cx, cy) = corner(self.tree, c, x, y);
            self.own(c, cx, cy, p);
            if let Some((cx, cy)) = self.inner(c, cx, cy, p) {
                self.walk(c, cx, cy, p);
            }
        }
    }
}

/// The elements at a place of the window, the uppermost first.
pub fn at(look: &Look, doc: &Document, modal: Option<NodeId>, x: f32, y: f32) -> Vec<NodeId> {
    let Some((tree, root)) = &look.laid else { return vec![] };
    if x < 0.0 || y < 0.0 || x >= look.view.w || y >= look.view.h {
        return vec![];
    }
    let mut f = Finder { look, tree, out: Vec::new() };
    f.one(root, 0.0, 0.0, (x + look.scroll.0, y + look.scroll.1));
    let mut out: Vec<NodeId> = Vec::new();
    // Below a dialog that keeps the page from being used, nothing is there. Around it is what lies behind it.
    if let Some(m) = modal {
        out.extend(f.out.into_iter().rev().filter(|n| doc.holds(m, *n) || breener_script::top::is_popover_part(doc, *n)));
        out.dedup();
        if out.is_empty() {
            out.push(m);
        }
        return out;
    }
    for n in f.out.into_iter().rev().chain(doc.html()) {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// The cursor that is asked for at an element.
pub fn cursor(look: &Look, n: NodeId) -> Option<Cursor> {
    look.style(n).map(|s| s.cursor)
}
