//! Boxes side by side that share out the room: CSS Flexible Box Layout, section 9.

use crate::tree::{BoxId, Kind};
use crate::{Alone, Frag, Inside, Layout, Out, Placed, Space};
use breener_css::style::*;
use breener_css::{Len, Style};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

struct Item {
    id: BoxId,
    /// Before and behind it in the direction of the line, and above and below it across.
    margin: [f32; 4],
    auto: [bool; 4],
    base: f32,
    min: f32,
    max: f32,
    size: f32,
    grow: f32,
    shrink: f32,
    done: bool,
    frag: Frag,
    out: Out,
}
impl Item {
    fn whole(&self) -> f32 {
        self.size + self.margin[0] + self.margin[1]
    }
    fn across(&self, row: bool) -> f32 {
        if row { self.frag.h } else { self.frag.w }
    }
}

/// Left and right as the start and the end of the text. In a column both are the start.
fn by_text(place: Place, row: bool, parent: &Style) -> Place {
    match place {
        Place::Left | Place::Right if row && (place == Place::Right) != parent.is_rtl() => Place::End,
        Place::Left | Place::Right => Place::Start,
        p => p,
    }
}

/// What is before the first one, and what is between two, when this much room is left. BACK is whether they follow each
/// other against the direction of the text.
pub(crate) fn spread(place: Place, free: f32, n: usize, back: bool) -> (f32, f32) {
    let count = n as f32;
    match place.with(free) {
        Place::End | Place::SelfEnd | Place::LastBaseline => (if back { 0.0 } else { free }, 0.0),
        Place::Start | Place::SelfStart if back => (free, 0.0),
        Place::FlexEnd => (free, 0.0),
        Place::Center => (free / 2.0, 0.0),
        Place::Between if n > 1 && free > 0.0 => (0.0, free / (count - 1.0)),
        Place::Around if free > 0.0 => (free / count / 2.0, free / count),
        Place::Evenly if free > 0.0 => (free / (count + 1.0), free / (count + 1.0)),

        _ => (0.0, 0.0),
    }
}

/// How a box that is alone stands in one direction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    place: Place,
    /// Whether it is the direction in which the boxes of a flex box follow each other.
    main: bool,
    /// Whether the start is at the right or the lower end, and whether the box itself thinks so.
    far: bool,
    own_far: bool,
    turned: bool,
    /// Whether the boxes follow each other against the direction of the text.
    reverse: bool,
}
impl Side {
    pub fn start(self, free: f32) -> f32 {
        if self.main {
            let x = spread(self.place, free, 1, self.reverse).0;
            return if self.far { free - x } else { x };
        }
        let at_end = match self.place.with(free) {
            Place::Center => return free / 2.0,
            Place::End | Place::LastBaseline => !self.far,
            Place::SelfEnd => !self.own_far,
            Place::SelfStart => self.own_far,
            Place::FlexEnd => self.far == self.turned,
            Place::FlexStart | Place::Stretch => self.far != self.turned,
            Place::Left => false,
            Place::Right => true,
            _ => self.far,
        };
        if at_end { free } else { 0.0 }
    }
}

impl Layout<'_> {
    /// Whether the height that a box is given changes what is in it.
    pub(crate) fn wants_height(&self, id: BoxId) -> bool {
        let s = self.style(id);
        !matches!(s.display, Display::Block | Display::FlowRoot | Display::ListItem | Display::InlineBlock) || s.align_content != Place::Normal || s.column_count.is_some() || s.column_width.is_some()
            || matches!(self.tree[id].kind, Kind::Replaced(_))
            || self.parts_inside(id)
            || s.position != Position::Static
    }
    /// Whether anything in a box is as high as a part of it, or stands by its height.
    fn parts_inside(&self, id: BoxId) -> bool {
        let part = |b: BoxId| {
            let s = self.style(b);
            s.height.has_part() || s.flex_basis.has_part() || s.min_height.has_part() || s.max_height.has_part() || s.is_placed() || s.position == Position::Relative && (s.inset[0].has_part() || s.inset[2].has_part())
                || self.tree[b].node.is_none() && self.parts_inside(b)
        };
        self.tree[id].children.iter().any(|c| match c {
            crate::Child::Block(b) => part(*b),
            crate::Child::Run(r) => r.items.iter().any(|i| matches!(i, crate::Item::Atom(b) | crate::Item::Placed(b) if part(*b))),
        })
    }

    /// Lay out a box that may be asked for again with the same room, as boxes inside boxes are here.
    pub(crate) fn again(&self, id: BoxId, space: &Space) -> (Frag, Out) {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        let bits = |n: Option<f32>| n.map(f32::to_bits);
        (space.w.to_bits(), bits(space.h), bits(space.fixed.0), bits(space.fixed.1), space.shrink, space.loose, space.vague, space.open).hash(&mut hash);
        let key = (id, hash.finish());
        if let Some(known) = self.known.borrow().get(&key) {
            return known.clone();
        }
        let mut out = Out::new();
        let f = self.alone(id, space, &mut out);
        let inner = matches!(self.style(id).display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid | Display::Table);
        if inner || !self.tree[id].children.is_empty() && self.wants_height(id) {
            self.known.borrow_mut().insert(key, (f.clone(), out.clone()));
        }
        (f, out)
    }

    /// Give a box that is laid out another height.
    pub(crate) fn stretch(&self, frag: &mut Frag, out: &mut Out, space: &Space, h: f32) {
        if (frag.h - h).abs() < 0.01 && !(self.parts_inside(frag.id) && self.style(frag.id).height.is_auto()) {
            return;
        }
        if self.wants_height(frag.id) {
            (*frag, *out) = self.again(frag.id, &Space { fixed: (space.fixed.0.or(Some(frag.w)), Some(h)), ..*space });
        } else {
            frag.h = h;
        }
    }

    pub(crate) fn flex_widths(&self, id: BoxId) -> (f32, f32) {
        let s = self.style(id);
        let (items, _) = self.items(id);
        let all: Vec<(f32, f32)> = items.iter().map(|b| {
            let (min, max) = self.widths_with_margins(*b);
            let own = self.style(*b);
            let basis = own.flex_basis.of(None).filter(|_| matches!(s.flex_direction, FlexDirection::Row | FlexDirection::RowReverse));
            let max = basis.map_or(max, |b| if own.flex_grow > 0.0 { max.max(b) } else { b.max(min) });
            (min, max)
        }).collect();
        let widest = all.iter().fold((0.0f32, 0.0f32), |m, w| (m.0.max(w.0), m.1.max(w.1)));
        if matches!(s.flex_direction, FlexDirection::Column | FlexDirection::ColumnReverse) {
            return widest;
        }
        let gaps = s.column_gap.of(None).unwrap_or(0.0) * all.len().saturating_sub(1) as f32;
        let sum = all.iter().fold((gaps, gaps), |m, w| (m.0 + w.0, m.1 + w.1));
        (if s.flex_wrap == FlexWrap::NoWrap { sum.0 } else { widest.0 }, sum.1)
    }

    pub(crate) fn place_of(own: &Style, parent: &Style, across: bool) -> Place {
        let (own, all) = if across { (own.align_self, parent.align_items) } else { (own.justify_self, parent.justify_items) };
        match if own == Place::Auto { all } else { own } {
            Place::Normal | Place::Auto => Place::Stretch,
            p => p,
        }
    }

    /// Whether the page itself asks for a box to fill its place, which a picture does not do on its own in a grid.
    pub(crate) fn told_to_stretch(own: &Style, parent: &Style, across: bool) -> bool {
        let (own, all) = if across { (own.align_self, parent.align_items) } else { (own.justify_self, parent.justify_items) };
        own == Place::Stretch || own == Place::Auto && all == Place::Stretch
    }

    pub(crate) fn flex(&self, id: BoxId, w: f32, h: Option<f32>, outer: &Space, out: &mut Out) -> Inside {
        let s = self.style(id);
        let row = matches!(s.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let reverse = matches!(s.flex_direction, FlexDirection::RowReverse | FlexDirection::ColumnReverse);
        let back = reverse != (row && s.is_rtl());
        let (ids, placed) = self.items(id);
        let (border, padding) = self.edges(id, outer.w);
        let around = border[0] + border[2] + padding[0] + padding[2];
        // A box with a ratio is at least as high as goes with its width.
        let h = h.or_else(|| s.aspect_ratio.filter(|r| r.0 > 0.0 && outer.fixed.1.is_none()).map(|(r, auto)| if s.box_sizing == BoxSizing::Border && !auto { ((w + border[1] + border[3] + padding[1] + padding[3]) / r - around).max(0.0) } else { w / r }));
        // The least and the most that the height may be when nothing else gives it.
        let limit = |len: &Len| Self::outer(s, len.of(outer.h), around).map(|n| (n - around).max(0.0));
        let (least, most) = if outer.open.1 { (0.0, f32::INFINITY) } else { (limit(&s.min_height).unwrap_or(0.0), limit(&s.max_height).unwrap_or(f32::INFINITY)) };
        let (gap_row, gap_column) = (s.row_gap.of(Some(h.unwrap_or(0.0))).unwrap_or(0.0), s.column_gap.of(Some(w)).unwrap_or(0.0));
        let (gap, line_gap) = if row { (gap_column, gap_row) } else { (gap_row, gap_column) };
        // What a part of the height is taken from.
        let known = h.filter(|_| !outer.vague);
        let space = Space::new(w, known);
        // Where the margins of a style go: before, behind, above, and below.
        let sides = match (row, back) {
            (true, false) => [3, 1, 0, 2],
            (true, true) => [1, 3, 0, 2],
            (false, false) => [0, 2, 3, 1],
            (false, true) => [2, 0, 3, 1],
        };
        let mut items: Vec<Item> = ids.into_iter().map(|id| {
            let own = self.style(id);
            let margin = sides.map(|n| own.margin[n].or_zero(w));
            let auto = sides.map(|n| own.margin[n].is_auto());
            let mut item = Item { id, margin, auto, base: 0.0, min: 0.0, max: f32::INFINITY, size: 0.0, grow: own.flex_grow, shrink: own.flex_shrink, done: false, frag: Frag::new(id, crate::Piece::Line), out: Out::new() };
            let (border, padding) = self.edges(id, w);
            // What is replaced never scrolls.
            let clips = !matches!(self.tree[id].kind, Kind::Replaced(_)) && own.overflow.iter().any(|o| !matches!(o, Overflow::Visible | Overflow::Clip));
            if row {
                let ax = border[1] + border[3] + padding[1] + padding[3];
                let margins = margin[0] + margin[1];
                let ay = border[0] + border[2] + padding[0] + padding[2];
                // The height of the line, when it is known already and the box will fill it.
                let tall = h.filter(|_| s.flex_wrap == FlexWrap::NoWrap && own.height.is_auto() && !auto[2] && !auto[3] && Self::place_of(own, s, true) == Place::Stretch)
                    .map(|h| self.clamp_height(id, h - margin[2] - margin[3], &space, ay));
                let replaced = match &self.tree[id].kind {
                    Kind::Replaced(r) => Some(self.replaced_size(id, r, &Space { fixed: (None, tall), loose: (true, false), open: (true, false), ..space }).0 + ax),
                    _ => None,
                };
                let own_width = self.width_of(id, &own.width, &space, ax, margins);
                let by_ratio = || {
                    let (r, _) = own.aspect_ratio?;
                    let high = Self::outer(own, own.height.of(known), ay).map(|h| self.clamp_height(id, h, &space, ay)).or(tall)?;
                    Some(if own.box_sizing == BoxSizing::Border { high * r } else { (high - ay) * r + ax })
                };
                let content = || replaced.or_else(by_ratio).unwrap_or_else(|| { let w = self.inner_widths(id); w.1 + ax });
                item.base = match &own.flex_basis {
                    Len::Auto => own_width.unwrap_or_else(content),
                    Len::Content | Len::MaxContent => content(),
                    len => self.width_of(id, len, &space, ax, margins).unwrap_or_else(content),
                }.max(ax);
                item.max = self.width_of(id, &own.max_width, &space, ax, 0.0).unwrap_or(f32::INFINITY);
                item.min = match self.width_of(id, &own.min_width, &space, ax, 0.0) {
                    Some(m) => m,
                    None if clips => ax,
                    None => {
                        // A picture that has a height is not narrower than what goes with that, nor than its own width.
                        let natural = match &self.tree[id].kind {
                            Kind::Replaced(r) => self.replaced_size(id, r, &Space { loose: (true, false), open: (true, false), ..space }).0 + ax,
                            _ => by_ratio().unwrap_or_else(|| self.inner_widths(id).0 + ax),
                        };
                        let least = replaced.map_or(natural, |r| r.min(natural));
                        own_width.map_or(least, |w| least.min(w)).min(item.max)
                    }
                }.max(ax);
            } else {
                let ay = border[0] + border[2] + padding[0] + padding[2];
                let inner = self.column_space(s, own, &item, w, known);
                // What it may be at least and at most counts later.
                let bare = Space { open: (false, own.min_height.of(known).is_some_and(|n| n > 0.0) || own.max_height.of(known).is_some()), ..inner };
                (item.frag, item.out) = self.again(id, &bare);
                let natural = item.frag.h;
                let content = || if own.height.is_auto() { natural } else { self.again(id, &Space { loose: (false, true), ..bare }).0.h };
                let outer_h = |len: &Len| Self::outer(own, len.of(known), ay);
                item.base = match &own.flex_basis {
                    Len::Auto => natural,
                    Len::Content | Len::MaxContent | Len::MinContent => content(),
                    len => outer_h(len).unwrap_or_else(content),
                }.max(ay);
                item.max = outer_h(&own.max_height).unwrap_or(f32::INFINITY);
                item.min = match outer_h(&own.min_height) {
                    Some(m) => m,
                    None if clips => ay,
                    None if own.height.is_auto() => natural.min(item.max),
                    None => natural.min(content()).min(item.max),
                }.max(ay);
            }
            item.size = item.base.min(item.max).max(item.min);
            item
        }).collect();

        // The lines.
        let room = if row { Some(w) } else { h };
        let wrap_at = if row { Some(w) } else { h.or(Some(most).filter(|m| m.is_finite())) };
        let mut lines: Vec<std::ops::Range<usize>> = Vec::new();
        let mut start = 0;
        let mut sum = 0.0;
        for n in 0..items.len() {
            let own = items[n].whole();
            if n > start && s.flex_wrap != FlexWrap::NoWrap && wrap_at.is_some_and(|r| sum + gap + own > r + 0.01) {
                lines.push(start..n);
                (start, sum) = (n, own);
            } else {
                sum += own + if n > start { gap } else { 0.0 };
            }
        }
        if start < items.len() {
            lines.push(start..items.len());
        }
        let longest = lines.iter().map(|l| items[l.clone()].iter().map(Item::whole).sum::<f32>() + gap * (l.len() - 1) as f32).fold(0.0, f32::max);
        let along = room.unwrap_or_else(|| longest.min(most).max(least));

        // How long each box is, and then how high.
        for l in &lines {
            resolve(&mut items[l.clone()], along - gap * (l.len() - 1) as f32);
        }
        let single = s.flex_wrap == FlexWrap::NoWrap;
        let whole_across = if row { h } else { Some(w) };
        let mut highs: Vec<(f32, f32)> = Vec::new();
        for l in &lines {
            let (mut up, mut down, mut high) = (0.0f32, 0.0f32, 0.0f32);
            for n in l.clone() {
                let own = self.style(items[n].id);
                if row {
                    let inner = Space { fixed: (Some(items[n].size), None), ..space };
                    (items[n].frag, items[n].out) = self.again(items[n].id, &inner);
                } else {
                    // In a column without a height nobody can have a part of one, but in a box that always keeps its own.
                    let stiff = own.flex_grow == 0.0 && own.flex_shrink == 0.0 && own.flex_basis.of(None).is_some();
                    let by_height = matches!(own.flex_basis, Len::Auto) && !own.height.is_auto();
                    let vague = known.is_none() && !by_height && own.aspect_ratio.is_none() && !stiff;
                    let inner = Space { vague, ..self.column_space(s, own, &items[n], w, known) };
                    let size = items[n].size;
                    let Item { frag, out, .. } = &mut items[n];
                    self.stretch(frag, out, &inner, size);
                }
                let i = &items[n];
                let across = i.across(row) + i.margin[2] + i.margin[3];
                if row && matches!(Self::place_of(own, s, true), Place::Baseline) && !i.auto[2] && !i.auto[3] {
                    let base = i.frag.base.unwrap_or(i.frag.h) + i.margin[2];
                    (up, down) = (up.max(base), down.max(across - base));
                } else {
                    high = high.max(across);
                }
            }
            let mut high = high.max(up + down);
            if single {
                high = match whole_across {
                    Some(n) => n,
                    None => high.min(most).max(least),
                };
            }
            highs.push((high, up));
        }
        let sum: f32 = highs.iter().map(|h| h.0).sum::<f32>() + line_gap * lines.len().saturating_sub(1) as f32;
        let across = whole_across.unwrap_or_else(|| sum.min(most).max(least));
        let free = across - sum;
        if !single && matches!(s.align_content, Place::Normal | Place::Stretch) && free > 0.0 && !highs.is_empty() {
            let add = free / highs.len() as f32;
            highs.iter_mut().for_each(|h| h.0 += add);
        }
        let turned = s.flex_wrap == FlexWrap::WrapReverse;
        let (before, line_between) = if single { (0.0, 0.0) } else { spread(s.align_content, free, lines.len(), turned) };
        let mut inside = Inside::default();
        let mut top = before;
        for (l, (high, up)) in lines.iter().zip(&highs) {
            let own = &mut items[l.clone()];
            let used: f32 = own.iter().map(Item::whole).sum::<f32>() + gap * (own.len() - 1) as f32;
            let mut free = along - used;
            let autos = own.iter().map(|i| usize::from(i.auto[0]) + usize::from(i.auto[1])).sum::<usize>();
            if autos > 0 {
                let each = (free / autos as f32).max(0.0);
                for i in own.iter_mut() {
                    for n in 0..2 {
                        if i.auto[n] {
                            i.margin[n] = each;
                        }
                    }
                }
                free = free.min(0.0);
            }
            let (mut x, between) = spread(by_text(s.justify_content, row, s), free, own.len(), reverse);
            for i in own.iter_mut() {
                let style = self.style(i.id);
                let place = Self::place_of(style, s, true);
                let room = high - i.margin[2] - i.margin[3];
                let open = place == Place::Stretch && !i.auto[2] && !i.auto[3];
                if open && !row && !single && style.width.is_auto() {
                    // As wide as its line, which is known only now.
                    let (border, padding) = self.edges(i.id, w);
                    let want = self.clamp_width(i.id, room, &space, border[1] + border[3] + padding[1] + padding[3]);
                    if (want - i.frag.w).abs() > 0.01 {
                        (i.frag, i.out) = self.again(i.id, &Space { fixed: (Some(want), Some(i.size)), ..space });
                    }
                } else if open && row && style.height.is_auto() {
                    let (border, padding) = self.edges(i.id, w);
                    let want = self.clamp_height(i.id, room, &space, border[0] + border[2] + padding[0] + padding[2]);
                    let inner = Space { fixed: (Some(i.size), None), ..space };
                    self.stretch(&mut i.frag, &mut i.out, &inner, want);
                }
                let free = room - i.across(row);
                // In a column of text from the right, the start is there.
                let far = !row && s.is_rtl();
                let own_far = !row && style.is_rtl();
                let either = |far: bool| if far { free } else { 0.0 };
                let down = match (i.auto[2], i.auto[3]) {
                    (true, true) => (free / 2.0).max(0.0),
                    (true, false) => free.max(0.0),
                    (false, true) => 0.0,
                    _ => match place.with(free) {
                        Place::Center => free / 2.0,
                        Place::End | Place::LastBaseline => either(!far),
                        Place::SelfEnd => either(!own_far),
                        Place::SelfStart => either(own_far),
                        Place::FlexEnd => either(far == turned),
                        Place::Baseline if row => up - i.frag.base.unwrap_or(i.frag.h) - i.margin[2],
                        Place::Stretch | Place::FlexStart | Place::Baseline => either(far != turned),
                        _ => either(far),
                    },
                };
                x += i.margin[0];
                let at = if back { along - x - i.size } else { x };
                x += i.size + i.margin[1] + gap + between;
                let line_top = if turned != far { across - top - high } else { top };
                let over = line_top + i.margin[2] + down;
                (i.frag.x, i.frag.y) = if row { (at, over) } else { (over, at) };
            }
            top += high + line_gap + line_between;
        }
        let first = lines.first().cloned().unwrap_or(0..0);
        let base = items[first.clone()].iter().find(|i| row && Self::place_of(self.style(i.id), s, true) == Place::Baseline).or(items.get(first.start));
        inside.base = base.map(|i| i.frag.y + i.frag.base.unwrap_or(i.frag.h));
        for mut i in items {
            crate::shift(&mut i.out, 0, i.frag.x, i.frag.y);
            out.extend(i.out);
            inside.last = i.frag.last.map(|b| b + i.frag.y).or(inside.last);
            inside.children.push(i.frag);
        }
        out.extend(placed.into_iter().map(|id| self.placed_in(id, s, w, if row { across } else { along }, None)));
        inside.h = if row { across } else { along };
        inside
    }

    /// Where a box that is placed elsewhere would stand if it were alone in a flex or grid box.
    pub(crate) fn placed_in(&self, id: BoxId, parent: &Style, w: f32, h: f32, lines: Option<(BoxId, [Option<f32>; 4])>) -> Placed {
        let own = self.style(id);
        let across = Self::place_of(own, parent, true);
        let grid = matches!(parent.display, Display::Grid | Display::InlineGrid);
        let row = matches!(parent.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let reverse = matches!(parent.flex_direction, FlexDirection::RowReverse | FlexDirection::ColumnReverse);
        let turned = !grid && parent.flex_wrap == FlexWrap::WrapReverse;
        let side = |place, main, far, own_far| Side { place, main, far, own_far, turned, reverse: !grid && reverse };
        let sides = if grid {
            [side(Self::place_of(own, parent, false), false, parent.is_rtl(), own.is_rtl()), side(across, false, false, false)]
        } else if row {
            [side(by_text(parent.justify_content, true, parent), true, reverse != parent.is_rtl(), false), side(across, false, false, false)]
        } else {
            [side(across, false, parent.is_rtl(), own.is_rtl()), side(by_text(parent.justify_content, false, parent), true, reverse, false)]
        };
        Placed { alone: Some(Rc::new(Alone { h, sides, lines })), ..Placed::new(id, 0.0, 0.0, w) }
    }

    /// The room of a box in a column: as wide as the column, or as what is in it.
    fn column_space(&self, s: &Style, own: &Style, i: &Item, w: f32, h: Option<f32>) -> Space {
        let space = Space::shrink(w, h);
        let fills = s.flex_wrap == FlexWrap::NoWrap && Self::place_of(own, s, true) == Place::Stretch && !i.auto[2] && !i.auto[3] && own.width.is_auto();
        if !fills {
            return space;
        }
        let (border, padding) = self.edges(i.id, w);
        let ax = border[1] + border[3] + padding[1] + padding[3];
        Space { fixed: (Some(self.clamp_width(i.id, w - i.margin[2] - i.margin[3], &space, ax)), None), ..space }
    }
}

/// Section 9.7: grow or shrink the boxes of a line until they fill it, or until none of them can any more.
fn resolve(items: &mut [Item], room: f32) {
    let grows = items.iter().map(Item::whole).sum::<f32>() < room;
    // A page can ask for the largest number there is, and a sum of these has to be a number too.
    let weight = |i: &Item| if grows { i.grow } else { i.shrink * i.base }.min(1e30);
    for i in items.iter_mut() {
        i.done = weight(i) == 0.0 || if grows { i.base > i.size } else { i.base < i.size };
    }
    let free = |items: &[Item]| room - items.iter().map(|i| i.margin[0] + i.margin[1] + if i.done { i.size } else { i.base }).sum::<f32>();
    let first = free(items);
    while items.iter().any(|i| !i.done) {
        let mut left = free(items);
        let factors: f32 = items.iter().filter(|i| !i.done).map(|i| if grows { i.grow } else { i.shrink }).sum();
        if factors < 1.0 && (first * factors).abs() < left.abs() {
            left = first * factors;
        }
        let sum: f32 = items.iter().filter(|i| !i.done).map(weight).sum();
        let mut off = 0.0;
        let mut wrong: Vec<f32> = Vec::with_capacity(items.len());
        for i in items.iter_mut() {
            if i.done {
                wrong.push(0.0);
                continue;
            }
            let want = i.base + if (left > 0.0) == grows && sum > 0.0 { left * weight(i) / sum } else { 0.0 };
            i.size = want.min(i.max).max(i.min);
            wrong.push(i.size - want);
            off += i.size - want;
        }
        let stuck = !wrong.iter().any(|w| off > 0.0 && *w > 0.0 || off < 0.0 && *w < 0.0);
        for (i, wrong) in items.iter_mut().zip(wrong) {
            i.done |= stuck || off.abs() < 0.001 || off > 0.0 && wrong > 0.0 || off < 0.0 && wrong < 0.0;
        }
    }
}
