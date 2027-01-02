//! How the controls of a page look, and where each letter of a field stands. What somebody writes is drawn here and is no
//! part of the boxes, so that a letter more costs a new list of things to draw and no new layout.

use crate::paint::{Env, Painter};
use crate::scene::{Item, Layer, Look, Rect};
use breener_css::style::*;
use breener_css::{Rgba, Style};
use breener_dom::{a, Atom, NodeId};
use breener_form::parts::{self, Unit};
use breener_form::{self as form, Kind as Control};
use breener_layout::{write, BoxId, Frag, Piece, Written};
use std::collections::HashMap;
use std::rc::Rc;

/// The browser's own colors: the accent, and what somebody chose.
pub const ACCENT: Rgba = Rgba([10, 132, 255, 255]);
const CHOSEN: [Rgba; 2] = [Rgba([180, 213, 254, 255]), Rgba([63, 99, 139, 255])];

/// One line in a field.
pub struct Row {
    /// Its characters, by their places in the whole text.
    pub from: usize,
    pub to: usize,
    /// Where it begins.
    pub x: f32,
    pub y: f32,
    own: (Rc<Written>, usize),
}
/// A field as it was drawn last, in the places of the page. One that scrolls by itself is seen here as if it did not.
#[derive(Default)]
pub struct View {
    /// The whole box, and the part with the letters.
    pub all: Rect,
    pub room: Rect,
    pub rows: Vec<Row>,
    pub line: f32,
    /// How far a field of one line has gone to the right.
    off: f32,
    /// The part that scrolls, and how high and how wide it is inside.
    pub scroller: Option<(u32, f32)>,
    /// What it is in that scrolls by itself, or does not scroll with the page.
    pub around: Vec<Layer>,
    /// The parts of a date, from left to right.
    pub parts: Vec<(Unit, f32, f32)>,
    /// The sign at its end: two small arrows, a cross, or what opens a list.
    pub sign: Option<Rect>,
    /// How much of its color it has, from 0 to 1, with all that it is in.
    pub fade: f32,
    known: Vec<(Vec<char>, Rc<Written>)>,
    by: Option<(Rc<Style>, Option<f32>)>,
}

/// What the page knows of its fields beyond the document.
#[derive(Default)]
pub struct Fields {
    pub views: HashMap<NodeId, View>,
    pub focus: Option<NodeId>,
    /// Whether the caret is at the start of what is chosen.
    pub back: bool,
    /// What an input method has not finished yet, and where its own caret is in it.
    pub marked: Option<(String, usize)>,
    /// The part of a date that has the turn.
    pub part: Option<Unit>,
    /// How far down the parts are that scroll by themselves.
    pub scrolls: HashMap<u32, f32>,
    /// The room of each of these, and how high it is inside.
    pub rooms: HashMap<u32, (Rect, f32)>,
}

impl Fields {
    /// Where the text of the field with the keyboard is chosen, from its start to its end.
    pub fn chosen(&self, doc: &breener_dom::Document, n: NodeId, len: usize) -> (usize, usize) {
        let (a, b) = doc.el(n).and_then(|e| e.state.as_ref()?.chosen).unwrap_or((0, 0));
        ((a as usize).min(len), (b as usize).min(len))
    }
}

impl View {
    /// Where the edge before a character is: from the left, from the top, and how high.
    pub fn edge(&self, at: usize) -> Rect {
        let n = self.rows.iter().rposition(|r| r.from <= at).unwrap_or(0);
        let Some(row) = self.rows.get(n) else { return [self.room[0], self.room[1], 0.0, self.line] };
        let edges = row.edges();
        let x = match (edges.get(at - row.from.min(at)), edges.last()) {
            (Some(e), _) => e.0,
            (None, Some(e)) => e.1,
            _ => 0.0,
        };
        [row.x + x, row.y, 0.0, self.line]
    }
    /// The place between two characters that is nearest to a point.
    pub fn near(&self, x: f32, y: f32) -> usize {
        let n = self.rows.partition_point(|r| r.y + self.line <= y).min(self.rows.len().saturating_sub(1));
        self.rows.get(n).map_or(0, |r| self.in_row(r, x))
    }
    fn in_row(&self, row: &Row, x: f32) -> usize {
        let x = x - row.x;
        let edges = row.edges();
        let mut best = (f32::MAX, row.from);
        let wraps = self.rows.iter().any(|r| r.from == row.to && r.y > row.y);
        for (n, e) in edges.iter().enumerate() {
            for (at, edge) in [(n, e.0), (n + 1, e.1)] {
                let last = at == edges.len() && wraps;
                if (edge - x).abs() < best.0 && !last {
                    best = ((edge - x).abs(), row.from + at);
                }
            }
        }
        best.1
    }
    /// The place so many lines further down, at the distance X from the left. None beyond the first and the last line.
    pub fn beside(&self, at: usize, by: isize, x: f32) -> Option<usize> {
        let n = self.rows.iter().rposition(|r| r.from <= at)?;
        let to = n.checked_add_signed(by).filter(|t| *t < self.rows.len())?;
        Some(self.in_row(&self.rows[to], x))
    }
    /// The first and the last place in the line of a character.
    pub fn line_of(&self, at: usize) -> (usize, usize) {
        let n = self.rows.iter().rposition(|r| r.from <= at).unwrap_or(0);
        let Some(r) = self.rows.get(n) else { return (0, 0) };
        let wraps = self.rows.get(n + 1).is_some_and(|next| next.from == r.to);
        (r.from, if wraps { r.to.saturating_sub(1).max(r.from) } else { r.to })
    }
    /// How many lines are seen at once.
    pub fn page(&self) -> isize {
        ((self.room[3] / self.line.max(1.0)) as isize - 1).max(1)
    }
}
impl Row {
    fn edges(&self) -> &[(f32, f32)] {
        &self.own.0.rows[self.own.1].edges
    }
}

/// Where the first line in a box is.
fn first_line(f: &Frag, y: f32) -> Option<(f32, f32)> {
    f.children.iter().find_map(|c| if matches!(c.piece, Piece::Line) { Some((y + c.y, c.h)) } else { first_line(c, y + c.y) })
}
fn accent(s: &Style) -> Rgba {
    s.accent.map_or(ACCENT, |c| c.with(s.color))
}

impl Painter<'_> {
    /// Whether the page as a whole is dark.
    pub(crate) fn is_all_dark(&self) -> bool {
        self.tree.boxes.get(1).is_some_and(|b| self.is_dark(&b.style))
    }
    fn is_dark(&self, s: &Style) -> bool {
        s.dark_scheme.1 || s.dark_scheme.0 && self.dark
    }
    /// Whoever clicks in AT means this element.
    pub fn press(&mut self, n: NodeId, at: Rect, s: &Style, own: bool) {
        let look = match s.cursor {
            Cursor::Pointer => Look::Hand,
            Cursor::Text => Look::Text,
            _ => Look::Arrow,
        };
        self.items.push(Item::Press { at, what: n.index() as u32, own, look });
    }

    /// A control: what it says, its signs, and where it is clicked.
    pub(crate) fn control(&mut self, f: &Frag, x: f32, y: f32, env: &Env) {
        let Some(n) = self.tree[f.id].node else { return };
        let Some(e) = self.doc.el(n).filter(|e| matches!(e.name, a::INPUT | a::TEXTAREA | a::SELECT | a::BUTTON | a::PROGRESS | a::METER)) else { return };
        let style = self.tree[f.id].style.clone();
        let s = &*style;
        if s.visibility != Visibility::Visible || !matches!(f.piece, Piece::Box) {
            return;
        }
        let all = self.snapped(x, y, f.w, f.h);
        let (b, p) = (f.border, f.padding);
        let room = self.snapped(x + b[3] + p[3], y + b[0] + p[0], f.w - b[1] - b[3] - p[1] - p[3], f.h - b[0] - b[2] - p[0] - p[2]);
        let Some(kind) = Control::of(e) else { return self.gauge(n, room, s, env.fade) };
        let free = !form::is_disabled(self.doc, n);
        let fade = env.fade * if free { 1.0 } else { 0.45 };
        match kind {
            Control::Checkbox | Control::Radio if s.appearance == Appearance::Auto => self.tick(n, kind, room, s, fade),
            Control::Range => self.slider(n, room, s, fade),
            Control::Color => {
                if let Some([r, g, b]) = form::color(&form::value(self.doc, n)) {
                    self.rect(room, Rgba([r, g, b, 255]), fade);
                    let line = 1.0 / self.scale;
                    self.items.push(Item::Ring { at: room, radius: [0.0; 4], width: [line; 4], color: [128, 128, 128, 120] });
                }
            }
            Control::Select if form::rows(self.doc, n) == 1 && !form::is_multiple(self.doc, n) => {
                if s.appearance == Appearance::Auto {
                    let wide = 14.0f32.min(room[2]);
                    let left = if s.is_rtl() { room[0] } else { room[0] + room[2] - wide };
                    self.arrow([left, all[1], wide, all[3]], 1.0, s.color, fade);
                }
            }
            k if k.is_typed() || k.is_dated() => return self.written(n, kind, f, (x, y), (all, room), &style, env),
            _ => {}
        }
        self.press(n, all, s, true);
        self.fields.views.insert(n, View { all, room, around: self.around.clone(), fade: env.fade, ..View::default() });
    }

    /// A small arrow in the middle of a place, which points down or up.
    fn arrow(&mut self, at: Rect, way: f32, color: Rgba, fade: f32) {
        let (x, y) = (at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
        let (w, h) = (3.5, 2.0 * way);
        self.items.push(Item::Shape { points: vec![(x - w, y - h), (x + w, y - h), (x, y + h)], color: color.faded(fade * 0.7).0 });
    }

    fn tick(&mut self, n: NodeId, kind: Control, room: Rect, s: &Style, fade: f32) {
        let Some(e) = self.doc.el(n) else { return };
        let side = room[2].min(room[3]);
        let at = self.snapped(room[0] + (room[2] - side) / 2.0, room[1] + (room[3] - side) / 2.0, side, side);
        let round = kind == Control::Radio;
        let radius = [if round { side / 2.0 } else { side * 0.22 }; 4];
        let half = !round && e.state.as_ref().is_some_and(|s| s.indeterminate);
        let (on, own) = (e.is_checked() || half, accent(s));
        if !on {
            let (fill, line) = if self.is_dark(s) { (Rgba([44, 44, 46, 255]), Rgba([140, 140, 146, 255])) } else { (Rgba::WHITE, Rgba([128, 128, 138, 255])) };
            self.items.push(Item::Round { at, radius, color: fill.faded(fade).0 });
            return self.items.push(Item::Ring { at, radius, width: [1.0; 4], color: line.faded(fade).0 });
        }
        self.items.push(Item::Round { at, radius, color: own.faded(fade).0 });
        // On a light color the sign is dark.
        let light = (u32::from(own.0[0]) * 3 + u32::from(own.0[1]) * 6 + u32::from(own.0[2])) / 10 > 170;
        let color = if light { Rgba([20, 20, 20, 255]) } else { Rgba::WHITE }.faded(fade).0;
        let p = |x: f32, y: f32| (at[0] + x * side, at[1] + y * side);
        if round {
            let d = side * 0.31;
            self.items.push(Item::Round { at: [at[0] + d, at[1] + d, side - 2.0 * d, side - 2.0 * d], radius: [side; 4], color });
        } else if half {
            self.items.push(Item::Shape { points: vec![p(0.22, 0.43), p(0.78, 0.43), p(0.78, 0.57), p(0.22, 0.57)], color });
        } else {
            self.items.push(Item::Shape { points: vec![p(0.18, 0.53), p(0.28, 0.43), p(0.46, 0.61), p(0.42, 0.77)], color });
            self.items.push(Item::Shape { points: vec![p(0.72, 0.22), p(0.83, 0.32), p(0.42, 0.77), p(0.37, 0.62)], color });
        }
    }

    fn slider(&mut self, n: NodeId, room: Rect, s: &Style, fade: f32) {
        let Some(e) = self.doc.el(n) else { return };
        let r = form::range(e, Control::Range);
        let (low, high) = (r.min.unwrap_or(0.0), r.max.unwrap_or(100.0));
        let part = |v: f64| if high > low { ((v - low) / (high - low)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let at = part(form::number::loose(&form::value(self.doc, n)).unwrap_or(low));
        let side = room[3].clamp(4.0, 16.0);
        let (wide, middle) = ((room[2] - side).max(0.0), room[1] + room[3] / 2.0);
        let x = |part: f32| room[0] + side / 2.0 + wide * if s.is_rtl() { 1.0 - part } else { part };
        if s.appearance == Appearance::Auto {
            let bar = self.snapped(room[0], middle - 2.0, room[2], 4.0);
            self.items.push(Item::Round { at: bar, radius: [2.0; 4], color: Rgba([128, 128, 128, 90]).faded(fade).0 });
            let (from, to) = if s.is_rtl() { (x(at), room[0] + room[2]) } else { (room[0], x(at)) };
            self.items.push(Item::Round { at: [from, bar[1], to - from, bar[3]], radius: [2.0; 4], color: accent(s).faded(fade).0 });
        }
        for (v, _) in form::offers(self.doc, n).iter().take(200) {
            let fits = |v: &f64| (low..=high).contains(v) && r.step.is_none_or(|s| ((v - r.base) / s - ((v - r.base) / s).round()).abs() < 1e-6);
            if let Some(v) = form::number::strict(v).filter(fits) {
                let line = self.snapped(x(part(v)) - 0.5, middle + 5.0, 1.0, 3.0);
                self.rect(line, s.color, fade * 0.6);
            }
        }
        let thumb = [x(at) - side / 2.0, middle - side / 2.0, side, side];
        self.items.push(Item::Shadow { at: thumb, radius: side / 2.0, blur: 2.0, color: [0, 0, 0, (90.0 * fade) as u8] });
        self.items.push(Item::Round { at: thumb, radius: [side / 2.0; 4], color: Rgba::WHITE.faded(fade).0 });
        self.items.push(Item::Ring { at: thumb, radius: [side / 2.0; 4], width: [1.0; 4], color: Rgba([128, 128, 128, 150]).faded(fade).0 });
    }

    /// How far something has come, or how much of something there is.
    fn gauge(&mut self, n: NodeId, room: Rect, s: &Style, fade: f32) {
        let Some(e) = self.doc.el(n) else { return };
        let plain = s.appearance != Appearance::Auto;
        let high = if plain { room[3] } else { (room[3] * 0.55).clamp(4.0, 24.0).min(room[3]) };
        let at = self.snapped(room[0], room[1] + (room[3] - high) / 2.0, room[2], high);
        let radius = [if plain { 0.0 } else { (at[3] / 2.0).min(4.0) }; 4];
        self.items.push(Item::Round { at, radius, color: Rgba([128, 128, 128, 80]).faded(fade).0 });
        let (from, part, color) = match form::gauge(e) {
            // Nobody knows how far it is.
            None => (0.35, 0.3, accent(s)),
            Some((part, _)) if e.name == a::PROGRESS => (0.0, part as f32, accent(s)),
            Some((part, state)) => (0.0, part as f32, [Rgba([48, 168, 84, 255]), Rgba([232, 168, 32, 255]), Rgba([214, 64, 50, 255])][usize::from(state)]),
        };
        if part > 0.0 {
            let from = if s.is_rtl() { 1.0 - from - part } else { from };
            self.items.push(Item::Round { at: [at[0] + at[2] * from, at[1], at[2] * part, at[3]], radius, color: color.faded(fade).0 });
        }
    }

    /// A field with letters in it.
    #[allow(clippy::too_many_arguments)]
    fn written(&mut self, n: NodeId, kind: Control, f: &Frag, (_, top): (f32, f32), (all, mut room): (Rect, Rect), style: &Rc<Style>, env: &Env) {
        let Some(e) = self.doc.el(n) else { return };
        let area = kind == Control::Area;
        let own = self.fields.focus == Some(n);
        let writable = form::is_writable(self.doc, n);
        let mut view = self.fields.views.remove(&n).unwrap_or_default();
        (view.all, view.sign, view.fade) = (all, None, env.fade);
        view.around.clone_from(&self.around);

        // The signs take their room from the end.
        let raw = form::raw(self.doc, n);
        let auto = style.appearance == Appearance::Auto;
        let wide = match kind {
            Control::Number if auto && writable => 13.0,
            Control::Date | Control::Local | Control::Month | Control::Week if auto && writable => 17.0,
            Control::Search if auto && writable && !raw.is_empty() => 15.0,
            k if k.is_typed() && !area && writable && form::has_offers(self.doc, n) => 13.0,
            _ => 0.0,
        };
        if wide > 0.0 && room[2] > wide * 2.0 {
            room[2] -= wide;
            let at = if style.is_rtl() { room[0] += wide; room[0] - wide } else { room[0] + room[2] };
            view.sign = Some([at, all[1], wide, all[3]]);
        }
        // The indent of the page is before the first letter.
        let indent = if area { 0.0 } else { style.text_indent.or_zero(room[2]) };
        if indent != 0.0 {
            (room[0], room[2]) = (room[0] + if style.is_rtl() { 0.0 } else { indent }, (room[2] - indent).max(0.0));
        }
        view.room = room;

        let mut shown: Vec<char> = Vec::new();
        let mut looks = style.clone();
        let mut under = None;
        let mut hints: Vec<(usize, usize)> = Vec::new();
        let mut units: Vec<(Unit, usize, usize)> = Vec::new();
        let mut is_hint = false;
        if kind.is_dated() {
            for p in parts::shown(kind, &raw, form::range(e, kind).has_seconds()) {
                let from = shown.len();
                shown.extend(p.text.chars());
                if let Some(u) = p.unit {
                    units.push((u, from, shown.len()));
                }
                if p.hint {
                    hints.push((from, shown.len()));
                }
            }
        } else {
            shown.extend(raw.chars());
            if kind == Control::Password {
                shown.fill('\u{2022}');
            }
            if let (true, Some((text, _))) = (own, &self.fields.marked) {
                let (_, at) = self.fields.chosen(self.doc, n, shown.len());
                let count = text.chars().count();
                shown.splice(at..at, text.chars());
                under = Some((at, at + count));
            }
            if shown.is_empty() {
                if let Some(h) = e.attr(Atom::new("placeholder")) {
                    shown.extend(h.chars().map(|c| if matches!(c, '\n' | '\r') && !area { ' ' } else { c }).filter(|c| *c != '\r'));
                    is_hint = true;
                    if let Some(h) = &self.tree[f.id].hint {
                        looks = h.clone();
                    }
                }
            }
        }

        // The lines, of which only those are made again that changed.
        let room_for = (area && style.wrap != Wrap::NoWrap).then_some(room[2]);
        if view.by.as_ref().is_none_or(|(s, r)| !Rc::ptr_eq(s, &looks) || *r != room_for) {
            view.known.clear();
            view.by = Some((looks.clone(), room_for));
        }
        let mut old = std::mem::take(&mut view.known);
        let lines: Vec<&[char]> = if area { shown.split(|c| *c == '\n').collect() } else { vec![&shown] };
        let same = old.iter().zip(&lines).take_while(|(o, l)| o.0 == **l).count();
        let most = old.len().min(lines.len()) - same;
        let tail = old.iter().rev().zip(lines.iter().rev()).take(most).take_while(|(o, l)| o.0 == **l).count();
        let last = old.split_off(old.len() - tail);
        old.truncate(same);
        old.extend(lines[same..lines.len() - tail].iter().map(|l| (l.to_vec(), Rc::new(write(self.fonts, &looks, l, room_for)))));
        old.extend(last);
        view.known = old;

        // Whoever does not write in it sees three dots where a line goes on.
        let mut cut = None;
        if let (false, true, false, [(text, w)]) = (own, style.ellipsis, area, &view.known[..]) {
            if let Some(r) = w.rows.first().filter(|r| r.w > room[2]) {
                let dots = write(self.fonts, &looks, &['\u{2026}'], None).rows.first().map_or(0.0, |r| r.w);
                let fits = r.edges.iter().position(|e| if w.rtl { r.w - e.0.min(e.1) } else { e.0.max(e.1) } > room[2] - dots).unwrap_or(0).min(text.len());
                let less: Vec<char> = text[..fits].iter().copied().chain(['\u{2026}']).collect();
                cut = Some((less.clone(), Rc::new(write(self.fonts, &looks, &less, None))));
            }
        }
        let (line, up) = view.known.first().map_or((0.0, 0.0), |k| (k.1.line, k.1.up));
        view.line = line;
        let mut y = if area { room[1] } else { first_line(f, top).map_or(room[1] + (room[3] - line) / 2.0, |(y, h)| y + (h - line) / 2.0) };
        view.rows.clear();
        let mut from = 0;
        let mut widest = 0.0f32;
        for (text, w) in cut.as_ref().map_or(&view.known[..], std::slice::from_ref) {
            for (k, r) in w.rows.iter().enumerate() {
                let (own, hangs) = (r.w - r.hangs, if w.rtl { r.hangs } else { 0.0 });
                let left = room[2] - own;
                // What is too wide goes over the edge at its end.
                let x = match style.text_align {
                    _ if left < 0.0 => if w.rtl { left } else { 0.0 },
                    TextAlign::Center | TextAlign::BlockCenter => left / 2.0,
                    TextAlign::Right | TextAlign::BlockRight => left,
                    TextAlign::Left | TextAlign::BlockLeft => 0.0,
                    TextAlign::End => if w.rtl { 0.0 } else { left },
                    _ => if w.rtl { left } else { 0.0 },
                };
                widest = widest.max(if area { own } else { r.w });
                view.rows.push(Row { from: from + r.from, to: from + r.to, x: room[0] + x - hangs, y, own: (w.clone(), k) });
                y += line;
            }
            from += text.len() + 1;
        }
        let end = y;

        let chosen = self.fields.chosen(self.doc, n, raw.chars().count());
        let mut caret = if self.fields.back { chosen.0 } else { chosen.1 };
        if let (Some((at, _)), Some((_, inner))) = (under, &self.fields.marked) {
            caret = at + inner;
        }
        if area {
            view.off = 0.0;
        } else {
            // A line that is too long for its field shows the part with the caret.
            let x = view.edge(caret)[0] - room[0];
            let free = (widest + 1.0 - room[2]).max(0.0);
            let rtl = view.known.first().is_some_and(|k| k.1.rtl);
            view.off = if !own || kind.is_dated() || is_hint { 0.0 } else if x - view.off > room[2] - 1.0 { x - room[2] + 1.0 } else { view.off.min(x) };
            view.off = if rtl { view.off.clamp(-free, 0.0) } else { view.off.clamp(0.0, free) };
            view.rows.iter_mut().for_each(|r| r.x -= view.off);
        }
        view.parts = units.iter().map(|(u, a, b)| (*u, view.edge(*a)[0], view.edge(*b)[0])).collect();

        // What is seen of it: an area scrolls by itself, and a line is cut at its sides.
        let b = f.border;
        let pad = self.snapped(all[0] + b[3], all[1] + b[0], all[2] - b[1] - b[3], all[3] - b[0] - b[2]);
        let inner = ((end - pad[1] + f.padding[2]).max(pad[3]), if room_for.is_some() { pad[2] } else { (widest + f.padding[1] + f.padding[3] + 1.0).max(pad[2]) });
        let scrolls = area && (inner.0 > pad[3] + 0.5 || inner.1 > pad[2] + 0.5);
        view.scroller = scrolls.then_some((f.id, inner.0));
        let layer = if scrolls {
            Layer::Scroll { id: f.id, at: pad, size: (inner.1, inner.0) }
        } else if area {
            Layer::Clip { at: pad, radius: [0.0; 4] }
        } else {
            Layer::Clip { at: [room[0] - 1.0, pad[1], room[2] + 2.0, pad[3]], radius: [0.0; 4] }
        };
        let down = self.fields.scrolls.get(&f.id).copied().unwrap_or(0.0);
        // Of a long text only what is near is in the list.
        let near = (pad[1] + down - 2.0 * pad[3], pad[1] + down + 3.0 * pad[3]);
        let is_near = |r: &&Row| !scrolls || r.y + line >= near.0 && r.y <= near.1;
        let color = looks.color;
        let (fade, dark) = (env.fade, self.is_dark(style));
        self.press(n, all, style, true);
        if let Some(sign) = view.sign {
            self.sign_of(kind, sign, style, fade * if writable { 1.0 } else { 0.45 });
            self.items.push(Item::Press { at: sign, what: n.index() as u32, own: true, look: Look::Arrow });
        }
        let part = self.fields.part;
        let has_mark = under.is_some();
        self.inside(&[layer], |p| {
            if area {
                p.press(n, [pad[0], pad[1], inner.1, inner.0], style, true);
            }
            let bar = |p: &mut Self, r: &Row, from: usize, to: usize, color: Rgba| {
                let (from, to) = (from.max(r.from), to.min(r.to));
                let mut runs: Vec<(f32, f32)> = Vec::new();
                for e in r.edges().get(from - r.from..to.max(from) - r.from).unwrap_or(&[]) {
                    let (a, b) = (e.0.min(e.1), e.0.max(e.1));
                    match runs.last_mut() {
                        Some(l) if (l.1 - a).abs() < 0.01 => l.1 = b,
                        Some(l) if (l.0 - b).abs() < 0.01 => l.0 = a,
                        _ => runs.push((a, b)),
                    }
                }
                for (a, b) in runs {
                    let at = p.snapped(r.x + a, r.y, b - a, line);
                    p.rect(at, color, fade);
                }
            };
            let light = CHOSEN[usize::from(dark)];
            if own && !has_mark {
                if let Some((_, a, b)) = units.iter().find(|u| Some(u.0) == part && writable) {
                    view.rows.iter().for_each(|r| bar(p, r, *a, *b, light));
                } else if chosen.0 != chosen.1 && !is_hint {
                    for r in view.rows.iter().filter(is_near) {
                        bar(p, r, chosen.0, chosen.1, light);
                        // The end of a line is chosen too.
                        if area && (chosen.0..chosen.1).contains(&r.to) && shown.get(r.to) == Some(&'\n') {
                            let x = r.edges().last().map_or(0.0, |e| e.1);
                            let at = p.snapped(r.x + x, r.y, 4.0, line);
                            p.rect(at, light, fade);
                        }
                    }
                }
            }
            for r in view.rows.iter().filter(is_near) {
                let base = p.snap(r.y + up);
                for (x, w, t) in &r.own.0.rows[r.own.1].texts {
                    p.letters(t, r.x + x, base, *w, color, fade, env.behind);
                }
                if let Some((a, b)) = under {
                    let (from, to) = (a.max(r.from), b.min(r.to));
                    if from < to {
                        let edges = &r.edges()[from - r.from..to - r.from];
                        let left = edges.iter().map(|e| e.0.min(e.1)).fold(f32::MAX, f32::min);
                        let right = edges.iter().map(|e| e.0.max(e.1)).fold(f32::MIN, f32::max);
                        let at = p.snapped(r.x + left, base + 2.0, right - left, 1.0);
                        p.rect(at, color, fade);
                    }
                }
            }
            // What is only asked for is lighter.
            for (a, b) in &hints {
                for r in &view.rows {
                    let behind = Rgba(env.behind.0).faded(0.45);
                    if !(own && units.iter().any(|u| Some(u.0) == part && u.1 == *a)) {
                        bar(p, r, *a, *b, behind);
                    }
                }
            }
            if own && !kind.is_dated() && (chosen.0 == chosen.1 || has_mark) {
                let at = view.edge(caret);
                let color = style.caret.map_or(style.color, |c| c.with(style.color)).faded(fade).0;
                let x = p.snap(at[0]).min(pad[0] + inner.1 - 1.0);
                if writable {
                    p.items.push(Item::Caret { at: [x, p.snap(at[1]), 1.0f32.max(1.0 / p.scale), line], color });
                }
            }
        });
        self.fields.views.insert(n, view);
    }
    fn sign_of(&mut self, kind: Control, at: Rect, s: &Style, fade: f32) {
        let (x, y) = (at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
        match kind {
            Control::Number => {
                self.arrow([at[0], y - 7.0, at[2], 6.0], -1.0, s.color, fade);
                self.arrow([at[0], y + 1.0, at[2], 6.0], 1.0, s.color, fade);
            }
            Control::Search => {
                let d = 3.0;
                let color = s.color.faded(fade * 0.6).0;
                self.items.push(Item::Shape { points: vec![(x - d, y - d + 1.0), (x - d + 1.0, y - d), (x + d, y + d - 1.0), (x + d - 1.0, y + d)], color });
                self.items.push(Item::Shape { points: vec![(x + d - 1.0, y - d), (x + d, y - d + 1.0), (x - d + 1.0, y + d), (x - d, y + d - 1.0)], color });
            }
            k if k.is_dated() => {
                let own = self.snapped(x - 5.0, y - 5.0, 11.0, 10.0);
                let color = s.color.faded(fade * 0.7);
                self.items.push(Item::Ring { at: own, radius: [1.5; 4], width: [1.0; 4], color: color.0 });
                self.rect([own[0], own[1], own[2], 3.0], color, 1.0);
                for (dx, dy) in [(2.5, 4.5), (5.0, 4.5), (7.5, 4.5), (2.5, 7.0), (5.0, 7.0)] {
                    self.rect([own[0] + dx, own[1] + dy, 1.0, 1.0], color, 1.0);
                }
            }
            _ => self.arrow(at, 1.0, s.color, fade),
        }
    }
}

/// The letters of a page's own part, such as a list that is open.
pub fn plain(size: f32, color: Rgba, bold: bool) -> Rc<Style> {
    Rc::new(Style { color, font_family: Rc::new([Family::Sans]), font_size: size, font_weight: if bold { 700 } else { 400 }, ..Style::initial(false) })
}
/// The box of an element, as the list of boxes knows it.
pub fn box_of(tree: &breener_layout::Tree, n: NodeId) -> Option<BoxId> {
    tree.boxes.iter().position(|b| b.node == Some(n)).map(|b| b as BoxId)
}
