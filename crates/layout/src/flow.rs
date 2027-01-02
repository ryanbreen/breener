//! Blocks one below the other, the margins between them, floats beside them, and columns.

use crate::inline::Rise;
use crate::tree::{BoxId, Child, Kind, Marker};
use crate::{Frag, Inside, Layout, Out, Piece, Placed, Space, Text};
use breener_css::style::*;
use breener_css::Len;
use breener_text::Spec;

/// How far a picture that is the sign of a list's item stands from it.
pub(crate) const BESIDE: f32 = 7.0;

/// Margins that meet: the largest one, and the one that is furthest below nothing.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Strut {
    pos: f32,
    neg: f32,
}
impl Strut {
    pub fn of(m: f32) -> Self {
        Self { pos: m.max(0.0), neg: m.min(0.0) }
    }
    pub fn join(self, o: Self) -> Self {
        Self { pos: self.pos.max(o.pos), neg: self.neg.min(o.neg) }
    }
    pub fn sum(self) -> f32 {
        self.pos + self.neg
    }
}
/// The margins at the top of a box that meet, and whether they go through it to the ones below.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Top {
    strut: Strut,
    through: bool,
}

#[derive(Clone, Copy, Debug)]
struct Float_ {
    left: bool,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}
/// The floats of a block whose lines go around them, from its corner.
#[derive(Clone, Default, Debug)]
pub struct Floats {
    all: Vec<Float_>,
    /// The top of the last one: the next one is not above it.
    last: f32,
    bottom: f32,
}
impl Floats {
    /// Where the last one ends, or 0.
    pub fn bottom(&self) -> f32 {
        self.bottom
    }
    /// The edges that the floats leave between X0 and X1, for what stands at Y and is this high. They count from X0.
    pub(crate) fn band(&self, x0: f32, x1: f32, y: f32, h: f32) -> (f32, f32) {
        let (mut l, mut r) = (x0, x1);
        if y < self.bottom {
            for f in self.all.iter().filter(|f| f.x1 > f.x0 && f.y0 < y + h.max(0.01) - 0.005 && f.y1 > y + 0.005) {
                if f.left { l = l.max(f.x1) } else { r = r.min(f.x0) }
            }
        }
        (l - x0, r.max(l) - x0)
    }
    /// The next place below Y where a float ends.
    pub(crate) fn lower(&self, y: f32) -> f32 {
        let next = self.all.iter().filter(|f| f.y1 > y + 0.005).map(|f| f.y1).fold(f32::INFINITY, f32::min);
        if next.is_finite() { next } else { y + 1.0 }
    }
    /// The same for a place that counts from somewhere else. Far down a long page a sum is rounded, and the next place
    /// must be lower all the same, or the search for it would never end.
    pub(crate) fn lower_from(&self, top: f32, y: f32) -> f32 {
        let next = self.lower(top + y) - top;
        if top + next > top + y + 0.005 {
            return next;
        }
        // Where numbers are this coarse, it is below all of them.
        let least = 0.1f32.max((top.abs() + y.abs()) * 1e-6);
        (y + least).max(if self.all.is_empty() || top + y >= self.bottom || top.abs() + y.abs() < 1e6 { f32::NEG_INFINITY } else { self.bottom - top + least })
    }
    pub(crate) fn clear(&self, which: Clear) -> f32 {
        self.all.iter().filter(|f| match which {
            Clear::None => false,
            Clear::Left => f.left,
            Clear::Right => !f.left,
            Clear::Both => true,
        }).map(|f| f.y1).fold(f32::NEG_INFINITY, f32::max)
    }
    pub(crate) fn place(&mut self, left: bool, w: f32, h: f32, y: f32, x0: f32, x1: f32) -> (f32, f32) {
        let mut y = y.max(if self.all.is_empty() { f32::NEG_INFINITY } else { self.last });
        loop {
            let (l, r) = self.band(x0, x1, y, h);
            let free = l < 0.01 && r > x1 - x0 - 0.01 || y >= self.bottom;
            if r - l + 0.01 >= w || free {
                let x = x0 + if left { l } else { r - w };
                self.last = y;
                if h > 0.0 {
                    self.all.push(Float_ { left, x0: x, y0: y, x1: x + w, y1: y + h });
                }
                self.bottom = self.bottom.max(y + h);
                return (x, y);
            }
            y = self.lower(y);
        }
    }
}

impl Layout<'_> {
    /// The margins that meet at the top of a block in the flow, in a room of this width.
    fn top(&self, id: BoxId, w: f32) -> Top {
        if let Some(t) = self.tops.borrow().get(&(id, w.to_bits())) {
            return *t;
        }
        let s = self.style(id);
        let mut strut = Strut::of(s.margin[0].or_zero(w));
        let mut through = false;
        let (border, padding) = self.edges(id, w);
        if !self.apart(id) && border[0] == 0.0 && padding[0] == 0.0 && self.depth.get() < crate::DEEPEST {
            self.depth.set(self.depth.get() + 1);
            // The width matters only for margins that are a part of it.
            let inner = match s.width.of(Some(w)) {
                Some(n) => n,
                None => w - border[1] - border[3] - padding[1] - padding[3] - s.margin[1].or_zero(w) - s.margin[3].or_zero(w),
            };
            let mut all = true;
            for c in &self.tree[id].children {
                match c {
                    Child::Run(r) => {
                        if self.shape(id, r).seen {
                            all = false;
                            break;
                        }
                    }
                    Child::Block(b) => {
                        let s = self.style(*b);
                        if s.is_placed() || s.float != Float::None {
                            continue;
                        }
                        let t = self.top(*b, inner.max(0.0));
                        strut = strut.join(t.strut);
                        if !t.through {
                            all = false;
                            break;
                        }
                    }
                }
            }
            self.depth.set(self.depth.get() - 1);
            let flat = |l: &Len| l.is_auto() || *l == Len::None || l.of(None).is_some_and(|n| n <= 0.0);
            if all && border[2] == 0.0 && padding[2] == 0.0 && flat(&s.height) && (s.min_height.is_auto() || flat(&s.min_height)) && s.aspect_ratio.is_none() && self.tree[id].marker.is_none() {
                through = true;
                strut = strut.join(Strut::of(s.margin[2].or_zero(w)));
            }
        }
        let t = Top { strut, through };
        self.tops.borrow_mut().insert((id, w.to_bits()), t);
        t
    }

    /// Lay out the children of a block. AT is the corner of its content among the floats.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn flow(&self, id: BoxId, w: f32, h: Option<f32>, floats: &mut Floats, at: (f32, f32), open_above: bool, open_below: bool, out: &mut Out) -> (Inside, Strut) {
        self.flow_some(id, &self.tree[id].children, w, h, floats, at, (open_above, open_below), out)
    }
    #[allow(clippy::too_many_arguments)]
    fn flow_some(&self, id: BoxId, children: &[Child], w: f32, h: Option<f32>, floats: &mut Floats, at: (f32, f32), open: (bool, bool), out: &mut Out) -> (Inside, Strut) {
        let style = self.style(id);
        let mut inside = Inside::default();
        let mut y = 0.0f32;
        let mut strut = Strut::default();
        let mut at_top = open.0;
        let mut first = true;
        let mut left_lines = style.line_clamp.filter(|_| style.clips());
        for c in children {
            let here = if at_top { 0.0 } else { y + strut.sum() };
            let b = match c {
                Child::Run(run) => {
                    if left_lines == Some(0) {
                        continue;
                    }
                    let from = out.len();
                    let mut lines = self.lines(id, run, w, h, floats, (at.0, at.1 + here), first, left_lines, out);
                    crate::shift(out, from, 0.0, here);
                    for f in &mut lines.frags {
                        f.y += here;
                    }
                    inside.children.append(&mut lines.frags);
                    if lines.count > 0 {
                        inside.base = inside.base.or(lines.base.map(|b| b + here));
                        inside.last = lines.last.map(|b| b + here).or(inside.last);
                        y = here + lines.h;
                        strut = Strut::default();
                        (at_top, first) = (false, false);
                        left_lines = left_lines.map(|n| n.saturating_sub(lines.count));
                    }
                    continue;
                }
                Child::Block(b) => *b,
            };
            let s = self.style(b);
            if s.is_placed() {
                out.push(Placed::new(b, 0.0, here, w));
                continue;
            }
            if s.float != Float::None {
                let mut own = Out::new();
                let f = self.alone(b, &Space::shrink(w, h), &mut own);
                let f = self.float(f, own, w, here, floats, at, out);
                inside.children.push(f);
                continue;
            }
            first = false;
            let top = self.top(b, w);
            let joined = strut.join(top.strut);
            let mut here = if at_top { 0.0 } else { y + joined.sum() };
            let clear = floats.clear(s.clear) - at.1;
            let cleared = s.clear != Clear::None && clear > here;
            if cleared {
                here = clear;
            }
            let from = out.len();
            let (mut f, below) = if self.apart(b) {
                self.beside(b, w, h, floats, at, &mut here, out)
            } else {
                let m = |n: usize| s.margin[n].of(Some(w));
                let space = Space::new(w, h);
                // Lines in it have to know where the floats are, so its place across is settled first.
                let own = self.own_width(b, &space);
                let x = self.across(style, m(3), m(1), own, w);
                let space = Space { fixed: (Some(own), None), ..space };
                let (mut f, below) = self.boxed(b, &space, Some((floats, (at.0 + x, at.1 + here))), out);
                f.x = x;
                (f, below)
            };
            f.y = here;
            crate::shift(out, from, f.x, f.y);
            inside.base = inside.base.or(f.base.map(|b| b + f.y));
            inside.last = f.last.map(|b| b + f.y).or(inside.last);
            if top.through && f.h == 0.0 {
                if cleared {
                    y = here;
                    strut = Strut::of(s.margin[2].or_zero(w));
                    at_top = false;
                } else {
                    strut = joined;
                }
            } else {
                y = here + f.h;
                strut = below;
                at_top = false;
            }
            inside.children.push(f);
        }
        if at_top {
            inside.h = 0.0;
            return (inside, strut);
        }
        inside.h = if open.1 { y } else { (y + strut.sum()).max(0.0) };
        (inside, strut)
    }

    /// The width of a block in the flow that is as wide as its room, or as its style says.
    fn own_width(&self, id: BoxId, space: &Space) -> f32 {
        let s = self.style(id);
        let (border, padding) = self.edges(id, space.w);
        let around = border[1] + border[3] + padding[1] + padding[3];
        let margins = s.margin[1].or_zero(space.w) + s.margin[3].or_zero(space.w);
        let own = self.width_of(id, &s.width, space, around, margins);
        let by_ratio = || {
            let (r, _) = s.aspect_ratio.filter(|_| s.width.is_auto())?;
            let around_y = border[0] + border[2] + padding[0] + padding[2];
            let h = Self::outer(s, s.height.of(space.h), around_y)?;
            Some(if s.box_sizing == BoxSizing::Border { h * r } else { (h - around_y) * r + around })
        };
        let fit = || s.control.then(|| { let (min, max) = self.widths(id); max.min((space.w - margins).max(min)) });
        self.clamp_width(id, own.or_else(by_ratio).or_else(fit).unwrap_or(space.w - margins), space, around)
    }

    /// Where a box stands across, by its margins. None for one that is `auto`.
    fn across(&self, parent: &breener_css::Style, left: Option<f32>, right: Option<f32>, own: f32, w: f32) -> f32 {
        let free = w - own - left.unwrap_or(0.0) - right.unwrap_or(0.0);
        match (left, right) {
            (None, None) => if free > 0.0 { free / 2.0 } else if parent.is_rtl() { free } else { 0.0 },
            (None, Some(_)) => free.max(0.0),
            (Some(l), None) => if parent.is_rtl() && free < 0.0 { l + free } else { l },
            (Some(l), Some(_)) => match parent.text_align {
                TextAlign::BlockCenter => l + (free / 2.0).max(0.0),
                TextAlign::BlockRight => l + free,
                TextAlign::BlockLeft => l,
                _ => if parent.is_rtl() { l + free } else { l },
            },
        }
    }

    /// A block that is laid out apart stands beside the floats, or below them when there is too little room.
    #[allow(clippy::too_many_arguments)]
    fn beside(&self, id: BoxId, w: f32, h: Option<f32>, floats: &Floats, at: (f32, f32), y: &mut f32, out: &mut Out) -> (Frag, Strut) {
        let s = self.style(id);
        let parent = self.style(self.tree[id].parent);
        let space = Space::new(w, h);
        let (left, right) = (s.margin[3].of(Some(w)), s.margin[1].of(Some(w)));
        let (ml, mr) = (left.unwrap_or(0.0), right.unwrap_or(0.0));
        let (border, padding) = self.edges(id, w);
        let around = border[1] + border[3] + padding[1] + padding[3];
        let replaced = matches!(self.tree[id].kind, Kind::Replaced(_));
        let table = s.display == Display::Table;
        let own = match &self.tree[id].kind {
            Kind::Replaced(r) => Some(self.replaced_size(id, r, &space).0 + around),
            _ => self.width_of(id, &s.width, &space, around, ml + mr).map(|own| self.clamp_width(id, own, &space, around)),
        };
        let from = out.len();
        let mut tries = 0;
        loop {
            let (l, r) = floats.band(at.0, at.0 + w, at.1 + *y, 0.0);
            let free = l < 0.01 && r > w - 0.01 || at.1 + *y >= floats.bottom;
            let (x0, x1) = (l.max(ml), r.min(w - mr));
            // Its own border may touch a float: the margin on that side asks for no room of its own.
            let room = if own.is_some() { r.max(x1) } else { x1 } - x0;
            let least = match own {
                Some(own) => own,
                None if table => self.widths(id).0,
                None => self.clamp_width(id, around, &space, around),
            };
            if !free && least > room + 0.01 {
                *y = floats.lower_from(at.1, *y);
                continue;
            }
            let wide = own.unwrap_or_else(|| {
                let room = if free { w - ml - mr } else { room };
                let wide = if table || s.control { let (min, max) = self.widths(id); max.min(room.max(min)) } else { room };
                self.clamp_width(id, wide, &space, around)
            });
            let space = if replaced { space } else { Space { fixed: (Some(wide), None), ..space } };
            let mut f = self.alone(id, &space, out);
            tries += 1;
            let (nl, nr) = floats.band(at.0, at.0 + w, at.1 + *y, f.h);
            if (nl > l + 0.01 || nr < r - 0.01) && tries < 20 {
                // A float further down is in its way.
                let fits = if own.is_some() { nr.max(nr.min(w - mr)) } else { nr.min(w - mr) } - nl.max(ml) >= f.w - 0.01;
                if !fits {
                    out.truncate(from);
                    *y = floats.lower_from(at.1, *y);
                    continue;
                }
            }
            let (l, r) = (nl, nr);
            f.x = if free && nl < 0.01 && nr > w - 0.01 {
                self.across(parent, left, right, f.w, w)
            } else {
                let (x0, x1) = (l.max(ml), r.min(w - mr));
                let free = (x1 - x0 - f.w).max(0.0);
                x0 + match (left, right) {
                    (None, None) => free / 2.0,
                    (None, _) => free,
                    (_, None) => 0.0,
                    _ => if parent.is_rtl() { free } else { 0.0 },
                }
            };
            return (f, Strut::of(s.margin[2].or_zero(w)));
        }
    }

    /// The smallest and the largest width of blocks and lines.
    pub(crate) fn flow_widths(&self, id: BoxId) -> (f32, f32) {
        let (mut min, mut max, mut floats) = (0.0f32, 0.0f32, 0.0f32);
        for c in &self.tree[id].children {
            match c {
                Child::Run(r) => {
                    let (low, high) = self.run_widths(id, r);
                    min = min.max(low);
                    max = max.max(high + floats);
                }
                Child::Block(b) => {
                    let s = self.style(*b);
                    if s.is_placed() {
                        continue;
                    }
                    let (low, high) = self.widths_with_margins(*b);
                    min = min.max(low);
                    if s.clear != Clear::None {
                        max = max.max(floats);
                        floats = 0.0;
                    }
                    if s.float != Float::None {
                        floats += high.max(0.0);
                    } else if self.apart(*b) {
                        max = max.max(high + floats);
                        floats = 0.0;
                    } else {
                        max = max.max(high);
                    }
                }
            }
        }
        (min, max.max(floats))
    }

    /// Whether a box is a disc, a circle, or a square beside a list's item.
    fn is_dot(&self, id: BoxId) -> bool {
        matches!(self.tree[id].kind, Kind::Replaced(crate::Replaced { what: crate::What::Dot(_), .. }))
    }
    /// How high the letters beside such a sign are, and how large the sign is, as other browsers have them.
    pub(crate) fn dot(&self, s: &Style) -> (f32, f32) {
        let up = self.rise(s).up;
        (up, (((up * 2.0 / 3.0).floor() + 1.0) / 2.0).floor().max(1.0))
    }
    /// How far below the top of the letters it begins.
    pub(crate) fn dot_top(&self, up: f32) -> f32 {
        ((up - (up * 2.0 / 3.0).floor()) * 1.5).floor()
    }
    /// How high the sign of a list's item makes the line that it stands beside.
    pub(crate) fn marked(&self, m: &Marker) -> Rise {
        let rise = self.rise(&m.style);
        match m.image {
            Some(image) if !self.is_dot(image) => Rise { above: self.alone(image, &Space::shrink(0.0, None), &mut Out::new()).h, below: 0.0, ..rise },
            _ => rise,
        }
    }
    /// Put the sign of a list's item beside its first line.
    pub(crate) fn put_marker(&self, frag: &mut Frag) {
        let Some(m) = &self.tree[frag.id].marker else { return };
        let s = self.style(frag.id);
        let rise = self.marked(m);
        let own = self.rise(s);
        let base = frag.base.unwrap_or(frag.border[0] + frag.padding[0] + rise.above.max(own.above));
        if frag.base.is_none() {
            frag.h = frag.h.max(base + rise.below.max(own.below));
            frag.base = Some(base);
        }
        if let Some(image) = m.image.filter(|i| self.is_dot(*i)) {
            let (up, wide) = self.dot(&m.style);
            let thirds = (up * 2.0 / 3.0).floor();
            let mut f = self.alone(image, &Space::shrink(frag.w, None), &mut Out::new());
            (f.w, f.y) = (wide, base - up + self.dot_top(up));
            f.x = if s.is_rtl() { frag.w - frag.border[1] - frag.padding[1] + thirds + BESIDE - wide } else { frag.border[3] + frag.padding[3] - thirds - BESIDE };
            frag.children.insert(0, f);
            return;
        }
        if let Some(image) = m.image {
            let mut f = self.alone(image, &Space::shrink(frag.w, None), &mut Out::new());
            (f.x, f.y) = (if s.is_rtl() { frag.w - frag.border[1] - frag.padding[1] + BESIDE } else { frag.border[3] + frag.padding[3] - f.w - BESIDE }, base - f.h);
            frag.children.insert(0, f);
            return;
        }
        let spec = Spec::of(&m.style);
        let Some(first) = self.fonts.first(&spec) else { return };
        let mut parts: Vec<(breener_text::Face, String)> = Vec::new();
        for &c in &m.text {
            let face = self.fonts.face(&spec, c).unwrap_or(first);
            match parts.last_mut().filter(|p| p.0 == face) {
                Some(p) => p.1.push(c),
                None => parts.push((face, c.into())),
            }
        }
        let size = m.style.font_size;
        let widths: Vec<f32> = parts.iter().map(|p| self.fonts.width(p.0, size, &p.1)).collect();
        let whole: f32 = widths.iter().sum();
        let mut x = if s.is_rtl() { frag.w - frag.border[1] - frag.padding[1] } else { frag.border[3] + frag.padding[3] - whole };
        for ((face, text), w) in parts.into_iter().zip(widths) {
            let text = Text { shown: text.into(), says: None, face, size, spacing: 0.0, pinned: Vec::new(), blank: true, sign: true };
            let mut f = Frag::new(frag.id, Piece::Text(text));
            (f.x, f.y, f.w, f.h, f.base) = (x, base - rise.up, w, rise.up + rise.down, Some(rise.up));
            x += w;
            frag.children.insert(0, f);
        }
    }

    /// Lay out a block whose content stands in columns of the same height.
    pub(crate) fn columns(&self, id: BoxId, w: f32, h: Option<f32>, out: &mut Out) -> Inside {
        let s = self.style(id);
        let gap = s.column_gap.of(Some(w)).unwrap_or(s.font_size).max(0.0);
        let most = s.column_width.map_or(u32::MAX, |c| ((w + gap) / (c.max(1.0) + gap)).floor().max(1.0) as u32);
        let count = s.column_count.unwrap_or(u32::MAX).min(most).clamp(1, 200);
        let wide = ((w - gap * (count - 1) as f32) / count as f32).max(0.0);
        let mut inside = Inside::default();
        let children = &self.tree[id].children;
        let spans = |c: &Child| matches!(c, Child::Block(b) if self.style(*b).column_span);
        let mut n = 0;
        while n < children.len() {
            let mut own = Out::new();
            let mut floats = Floats::default();
            if spans(&children[n]) {
                let (mut part, _) = self.flow_some(id, &children[n..=n], w, h, &mut floats, (0.0, 0.0), (false, false), &mut own);
                part.children.iter_mut().for_each(|c| c.y += inside.h);
                crate::shift(&mut own, 0, 0.0, inside.h);
                out.extend(own);
                inside.children.append(&mut part.children);
                inside.h += part.h;
                n += 1;
                continue;
            }
            let end = (n..children.len()).find(|&k| spans(&children[k])).unwrap_or(children.len());
            let (part, _) = self.flow_some(id, &children[n..end], wide, h, &mut floats, (0.0, 0.0), (false, false), &mut own);
            n = end;
            let mut atoms = Vec::new();
            part.children.iter().for_each(|c| self.whole(c, 0.0, &mut atoms));
            atoms.sort_by(|a, b| a.0.total_cmp(&b.0));
            let total = part.h.max(floats.bottom());
            // The smallest height with which everything fits.
            let high = match h.filter(|_| end == children.len()) {
                Some(h) => h - inside.h,
                None => {
                    let (mut low, mut high) = (total / count as f32, total);
                    for _ in 0..24 {
                        let middle = (low + high) / 2.0;
                        if starts(&atoms, middle).len() as u32 <= count { high = middle } else { low = middle }
                    }
                    high
                }
            };
            let tops = starts(&atoms, high.max(1.0));
            let mut rest = part.children;
            let mut tall = 0.0f32;
            for (k, top) in tops.iter().enumerate() {
                let next = tops.get(k + 1).copied();
                let (mut here, after) = match next {
                    Some(y) => split(rest, y),
                    None => (rest, Vec::new()),
                };
                rest = after;
                let x = (wide + gap) * if s.is_rtl() { count as f32 - 1.0 - k as f32 } else { k as f32 };
                let up = if k == 0 { 0.0 } else { *top };
                for f in &mut here {
                    f.move_by(x, inside.h - up);
                    tall = tall.max(f.y + f.h - inside.h);
                }
                for p in own.iter_mut().filter(|p| p.y >= up && next.is_none_or(|n| p.y < n)) {
                    (p.x, p.y) = (p.x + x, p.y + inside.h - up);
                }
                inside.children.append(&mut here);
            }
            out.extend(own);
            inside.h += if tops.len() <= 1 { total } else { tall };
        }
        inside
    }

    /// The boxes of a flex or grid box, in the order that `order` gives them. What is placed goes to OUT.
    pub(crate) fn items(&self, id: BoxId) -> (Vec<BoxId>, Vec<BoxId>) {
        let all = self.tree[id].children.iter().filter_map(|c| match c {
            Child::Block(b) => Some(*b),
            Child::Run(_) => None,
        });
        let (placed, mut own): (Vec<BoxId>, Vec<BoxId>) = all.partition(|b| self.style(*b).is_placed());
        own.sort_by_key(|b| self.style(*b).order);
        (own, placed)
    }

    /// The top and the bottom of each thing in a column that is not cut.
    fn whole(&self, f: &Frag, y: f32, out: &mut Vec<(f32, f32)>) {
        let top = y + f.y;
        let open = matches!(f.piece, Piece::Box) && !self.style(f.id).whole && !f.children.is_empty() && f.children.iter().all(|c| matches!(c.piece, Piece::Box | Piece::Line) || c.y >= 0.0 && matches!(c.piece, Piece::Text(_)));
        if !open || f.edges.is_some() {
            out.push((top, top + f.h));
            return;
        }
        // At least two lines of a paragraph stay together at the end of a column, and at the top of the next one.
        if f.children.len() > 1 && f.children.iter().all(|c| matches!(c.piece, Piece::Line)) {
            let last = f.children.len() - 1;
            let at = |n: usize| top + f.children[n].y;
            let end = |n: usize| at(n) + f.children[n].h;
            if last < 3 {
                return out.push((at(0), end(last)));
            }
            out.push((at(0), end(1)));
            out.extend((2..last - 1).map(|n| (at(n), end(n))));
            return out.push((at(last - 1), end(last)));
        }
        f.children.iter().filter(|c| !matches!(c.piece, Piece::Text(_))).for_each(|c| self.whole(c, top, out));
    }
}

/// Where each column starts when none is higher than this.
fn starts(atoms: &[(f32, f32)], high: f32) -> Vec<f32> {
    let mut out = vec![0.0f32];
    let mut top = 0.0;
    for &(y0, y1) in atoms {
        if y1 - top > high + 0.01 && y0 > top + 0.01 {
            top = y0;
            out.push(top);
        }
    }
    out
}
/// Cut a list of boxes at a height. A box that goes over it is there twice.
fn split(all: Vec<Frag>, y: f32) -> (Vec<Frag>, Vec<Frag>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for mut f in all {
        if f.y >= y - 0.01 {
            after.push(f);
        } else if f.y + f.h <= y + 0.01 || !matches!(f.piece, Piece::Box) {
            before.push(f);
        } else {
            let (a, b) = split(std::mem::take(&mut f.children).into_vec(), y - f.y);
            let mut rest = f.clone();
            let (end, cut) = (f.y + f.h, y - f.y);
            f.h = cut;
            (f.border[2], f.padding[2]) = (0.0, 0.0);
            (rest.y, rest.h) = (y, end - y);
            (rest.border[0], rest.padding[0]) = (0.0, 0.0);
            f.children = a.into();
            rest.children = b.into();
            rest.children.iter_mut().for_each(|c| c.y -= cut);
            before.push(f);
            after.push(rest);
        }
    }
    (before, after)
}

