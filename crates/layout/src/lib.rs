//! Where each box of a page stands. The result is a tree of fragments: a box, or the part of one that is in one
//! line, with its place inside the fragment around it. docs/design.md says how this fits with the rest.

mod cases;
mod counters;
mod flex;
mod flow;
mod grid;
mod images;
mod inline;
mod math;
mod operators;
mod table;
mod tree;

pub use flow::Floats;
pub use math::{LINE, ROOT};
pub use images::{choose, svg_size, Natural};
pub use tree::{Dot, build, is_list, BoxId, Child, Item, Kind, LBox, Marker, Replaced, Run, Source, Tree, What};

use breener_css::style::*;
use breener_css::{Len, Style};
use breener_dom::Quirks;
use breener_text::{Face, Fonts};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Characters that stand side by side in one font.
#[derive(Clone, Debug)]
pub struct Text {
    /// What is drawn, from the left.
    pub shown: Box<str>,
    /// What it says, in the order in which it is read, where that is something else.
    pub says: Option<Box<str>>,
    pub face: Face,
    pub size: f32,
    /// What is added behind each character.
    pub spacing: f32,
    /// The marks that stand where no pen would put them.
    pub pinned: Vec<breener_text::Pinned>,
    /// Whether a blank follows in the text.
    pub blank: bool,
    /// Whether it is the sign of a list's item, and not of the document.
    pub sign: bool,
}
#[derive(Clone, Debug)]
pub enum Piece {
    Box,
    /// A line, which only holds what is in it.
    Line,
    Text(Text),
    /// A sign of a formula that is drawn as large as its box, with lines so thick.
    Shape { what: char, thick: f32 },
}
/// A side of a table's cell whose line it shares with its neighbor.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edge {
    pub width: f32,
    pub style: BorderStyle,
    pub color: breener_css::Rgba,
}

#[derive(Clone, Debug)]
pub struct Frag {
    pub id: BoxId,
    /// The outer edges of its border, from those of the fragment around it.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub piece: Piece,
    pub children: Parts,
    /// The bases of the first line and of the last one, from the top.
    pub base: Option<f32>,
    pub last: Option<f32>,
    /// Whether this has the start and the end of an inline box.
    pub ends: (bool, bool),
    /// The borders and the padding: top, right, bottom, and left.
    pub border: [f32; 4],
    pub padding: [f32; 4],
    /// The lines that a cell shares with others, in a table whose borders collapse.
    pub edges: Option<Box<[Edge; 4]>>,
    /// For a box with a `legend` in its border: how far below its top the border begins, and from where to where the legend is.
    pub notch: Option<Box<[f32; 3]>>,
    /// How far `position: relative` moves it.
    pub shift: (f32, f32),
}

/// The fragments in a fragment. Copies share them until one is changed: boxes in flex and grid boxes are laid out in more
/// than one room, each result is kept, and without this a hundred thousand of them would be there once for each box around.
#[derive(Clone, Debug, Default)]
pub struct Parts(Rc<Vec<Frag>>);
impl Parts {
    fn into_vec(self) -> Vec<Frag> {
        Rc::try_unwrap(self.0).unwrap_or_else(|shared| (*shared).clone())
    }
}
impl From<Vec<Frag>> for Parts {
    fn from(all: Vec<Frag>) -> Self {
        Self(Rc::new(all))
    }
}
impl std::ops::Deref for Parts {
    type Target = Vec<Frag>;
    fn deref(&self) -> &Vec<Frag> {
        &self.0
    }
}
impl std::ops::DerefMut for Parts {
    fn deref_mut(&mut self) -> &mut Vec<Frag> {
        Rc::make_mut(&mut self.0)
    }
}
impl<'a> IntoIterator for &'a Parts {
    type Item = &'a Frag;
    type IntoIter = std::slice::Iter<'a, Frag>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl Frag {
    fn new(id: BoxId, piece: Piece) -> Self {
        Self {
            id,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            piece,
            children: Parts::default(),
            base: None,
            last: None,
            ends: (true, true),
            border: [0.0; 4],
            padding: [0.0; 4],
            edges: None,
            notch: None,
            shift: (0.0, 0.0),
        }
    }
    fn move_by(&mut self, x: f32, y: f32) {
        self.x += x;
        self.y += y;
    }
}

/// A box that is out of the flow, on its way up to the box that it is placed in.
#[derive(Clone, Debug)]
struct Placed {
    id: BoxId,
    /// Where it would stand in the flow.
    x: f32,
    y: f32,
    /// The width that it would have there, for text from the right.
    w: f32,
    /// How it would stand in a flex or grid box, if it were alone there.
    alone: Option<Rc<Alone>>,
}
impl Placed {
    fn new(id: BoxId, x: f32, y: f32, w: f32) -> Self {
        Self { id, x, y, w, alone: None }
    }
}
/// A box without others in a flex or grid box.
#[derive(Debug)]
struct Alone {
    /// The height of the room, and how it stands in it, across and down.
    h: f32,
    sides: [flex::Side; 2],
    /// The lines of this grid that it is placed by: left, right, upper, and lower.
    lines: Option<(BoxId, [Option<f32>; 4])>,
}
type Out = Vec<Placed>;
fn shift(out: &mut Out, from: usize, x: f32, y: f32) {
    for p in &mut out[from..] {
        p.x += x;
        p.y += y;
    }
}

/// The room that a box is given.
#[derive(Clone, Copy, Debug)]
struct Space {
    /// The width and the height of the box around it, without its padding. None for a height that hangs on this box.
    w: f32,
    h: Option<f32>,
    /// The whole size, border and all, when something else decided on it.
    fixed: (Option<f32>, Option<f32>),
    /// Whether a width of `auto` is as wide as the content asks for, and not as the room.
    shrink: bool,
    /// Whether the width and the height that the box has by its own style are left aside, to see what it holds.
    loose: (bool, bool),
    /// Whether the height that something else decided on is none that a part can be taken of.
    vague: bool,
    /// Whether the least and the most that the width and the height may be are left aside.
    open: (bool, bool),
}
impl Space {
    fn new(w: f32, h: Option<f32>) -> Self {
        Self { w, h, fixed: (None, None), shrink: false, loose: (false, false), vague: false, open: (false, false) }
    }
    fn shrink(w: f32, h: Option<f32>) -> Self {
        Self { shrink: true, ..Self::new(w, h) }
    }
}

/// What a box holds when it is laid out, from the corner of its content.
#[derive(Default)]
struct Inside {
    children: Vec<Frag>,
    h: f32,
    base: Option<f32>,
    last: Option<f32>,
    /// The width that a table takes when it needs more or less than it was given.
    w: Option<f32>,
}

pub struct Layout<'a> {
    pub tree: &'a Tree,
    pub fonts: &'a Fonts,
    pub window: (f32, f32),
    pub quirks: Quirks,
    widths: RefCell<HashMap<BoxId, (f32, f32)>>,
    tops: RefCell<HashMap<(BoxId, u32), flow::Top>>,
    runs: RefCell<HashMap<*const Run, Rc<inline::Shaped>>>,
    tables: RefCell<HashMap<BoxId, Rc<table::Table>>>,
    /// The borders of tables and cells whose borders are drawn as one.
    borders: RefCell<HashMap<BoxId, [f32; 4]>>,
    /// Boxes inside flex and grid boxes, by the room that they were given.
    known: RefCell<HashMap<(BoxId, u64), (Frag, Out)>>,
    depth: Cell<u32>,
}

/// A page is laid out no deeper than this. The tree builder stops long before, and boxes that tables add count twice.
const DEEPEST: u32 = 2000;

impl<'a> Layout<'a> {
    pub fn new(tree: &'a Tree, fonts: &'a Fonts, window: (f32, f32), quirks: Quirks) -> Self {
        Self {
            tree,
            fonts,
            window,
            quirks,
            widths: RefCell::default(),
            tops: RefCell::default(),
            runs: RefCell::default(),
            tables: RefCell::default(),
            borders: RefCell::default(),
            known: RefCell::default(),
            depth: Cell::new(0),
        }
    }

    /// The whole page. Its first fragment is as large as the window, and what is taller goes out of it.
    pub fn page(&self) -> Frag {
        let mut out = Out::new();
        let space = Space { fixed: (Some(self.window.0), Some(self.window.1)), ..Space::new(self.window.0, Some(self.window.1)) };
        let mut root = self.boxed(0, &space, None, &mut out).0;
        if self.quirks == Quirks::Yes {
            self.fill(&mut root);
        }
        // What is placed in nothing nearer is placed in the window.
        root.h = root.h.max(self.window.1);
        self.place_all(&mut root, out, (0.0, 0.0, self.window.0, self.window.1));
        root
    }

    /// In the old mode the document and its body are at least as high as the window.
    fn fill(&self, root: &mut Frag) {
        let free = |s: &Style| s.height.is_auto() && s.float == Float::None && !s.is_placed() && matches!(s.display, Display::Block | Display::Flex | Display::Grid);
        let window = self.window.1;
        let Some(html) = root.children.iter_mut().find(|f| matches!(f.piece, Piece::Box) && free(self.style(f.id))) else { return };
        let more = window - html.h;
        if more > 0.0 {
            html.h += more;
            if let Some(body) = html.children.iter_mut().rfind(|f| matches!(f.piece, Piece::Box) && f.h > 0.0).filter(|f| free(self.style(f.id))) {
                body.h += more;
            }
        }
    }

    fn style(&self, id: BoxId) -> &'a Style {
        &self.tree[id].style
    }

    /// Whether a box lays out what is in it apart from what is around it.
    fn apart(&self, id: BoxId) -> bool {
        let b = &self.tree[id];
        let s = &b.style;
        matches!(b.kind, Kind::Replaced(_)) || s.float != Float::None || s.is_placed() || !matches!(s.display, Display::Block | Display::ListItem)
            || s.overflow.iter().any(|o| !matches!(o, Overflow::Visible | Overflow::Clip)) || s.column_count.is_some() || s.column_width.is_some()
            // The margins in the root of the document end at it.
            || s.column_span || b.parent == id || b.parent == 0
            || matches!(self.style(b.parent).display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
            || !matches!(s.align_content, Place::Normal) || s.contain != (false, false)
    }
    /// Whether what is placed inside a box is placed by it.
    fn holds_placed(s: &Style) -> bool {
        s.position != Position::Static || Self::holds_fixed(s)
    }
    fn holds_fixed(s: &Style) -> bool {
        !s.transform.is_empty() || s.translate.is_some() || s.rotate != 0.0 || s.scale != (1.0, 1.0) || !s.filter.is_empty() || s.contain != (false, false)
    }

    fn edges(&self, id: BoxId, w: f32) -> ([f32; 4], [f32; 4]) {
        let s = self.style(id);
        let p = |n: usize| s.padding[n].or_zero(w).max(0.0);
        let padding = [p(0), p(1), p(2), p(3)];
        match (s.display, s.border_collapse) {
            (Display::Table | Display::InlineTable, BorderCollapse::Collapse) => {
                if !self.borders.borrow().contains_key(&id) {
                    self.table_of(id);
                }
                (self.borders.borrow().get(&id).copied().unwrap_or([0.0; 4]), [0.0; 4])
            }
            (Display::Cell, BorderCollapse::Collapse) => (self.borders.borrow().get(&id).copied().unwrap_or(s.border_width), padding),
            // These have no border and no padding of their own.
            (Display::Row | Display::RowGroup | Display::HeaderGroup | Display::FooterGroup | Display::Column | Display::ColumnGroup, _) => ([0.0; 4], [0.0; 4]),
            _ => (s.border_width, padding),
        }
    }
    /// A width or a height of a style as that of the whole box.
    fn outer(s: &Style, len: Option<f32>, around: f32) -> Option<f32> {
        len.map(|n| if s.box_sizing == BoxSizing::Border { n.max(around) } else { n + around })
    }

    /// What a width with a word in it comes to. None is `auto`.
    fn width_of(&self, id: BoxId, len: &Len, space: &Space, around: f32, margins: f32) -> Option<f32> {
        let s = self.style(id);
        match len {
            Len::MinContent => Some(self.widths(id).0),
            Len::MaxContent => Some(self.widths(id).1),
            Len::FitContent(most) => {
                let (min, max) = self.widths(id);
                let room = most.as_ref().and_then(|m| m.of(Some(space.w))).map_or(space.w - margins, |m| m + around);
                Some(max.min(room.max(min)))
            }
            Len::Stretch => Some((space.w - margins).max(around)),
            len => Self::outer(s, len.of(Some(space.w)), around),
        }
    }
    /// Keep a width inside what the style allows.
    fn clamp_width(&self, id: BoxId, w: f32, space: &Space, around: f32) -> f32 {
        let s = self.style(id);
        let most = self.width_of(id, &s.max_width, space, around, 0.0).unwrap_or(f32::INFINITY);
        let least = self.width_of(id, &s.min_width, space, around, 0.0).unwrap_or(0.0);
        w.min(most).max(least).max(around)
    }
    fn clamp_height(&self, id: BoxId, h: f32, space: &Space, around: f32) -> f32 {
        if space.open.1 {
            return h.max(around);
        }
        let s = self.style(id);
        let most = Self::outer(s, s.max_height.of(space.h), around).unwrap_or(f32::INFINITY);
        let least = Self::outer(s, s.min_height.of(space.h), around).unwrap_or(0.0);
        h.min(most).max(least).max(around)
    }

    /// The size of a replaced box without its border and padding (section 10.3.2 of CSS 2.1, and `object-fit`'s
    /// neighbor `aspect-ratio`).
    fn replaced_size(&self, id: BoxId, r: &Replaced, space: &Space) -> (f32, f32) {
        let s = self.style(id);
        let (border, padding) = self.edges(id, space.w);
        let (ax, ay) = (border[1] + border[3] + padding[1] + padding[3], border[0] + border[2] + padding[0] + padding[2]);
        let mut n = r.natural;
        if let What::Dot(_) = r.what {
            // As wide as the room that it takes in a line, and as high as it is.
            let (up, wide) = self.dot(s);
            n = images::Natural { width: Some(up), height: Some(wide), ratio: None };
        }
        let ratio = match s.aspect_ratio {
            Some((own, true)) => n.ratio().or(Some(own)),
            Some((own, false)) => Some(own),
            None => n.ratio().filter(|_| !matches!(r.what, What::Frame { keeps: false } | What::Bar(_) | What::Check { .. })),
        };
        let inner = |len: Option<f32>, around: f32| len.map(|l| if s.box_sizing == BoxSizing::Border { (l - around).max(0.0) } else { l });
        let w = match space.fixed.0 {
            Some(w) => Some((w - ax).max(0.0)),
            None if space.loose.0 => None,
            None => match &s.width {
                Len::Stretch => Some((space.w - ax).max(0.0)),
                len => inner(len.of(Some(space.w)), ax),
            },
        };
        let h = match space.fixed.1 {
            Some(h) => Some((h - ay).max(0.0)),
            None if space.loose.1 => None,
            None => inner(s.height.of(space.h), ay),
        };
        let (auto_w, auto_h) = (w.is_none(), h.is_none());
        let (mut rw, mut rh) = match (w, h) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, ratio.map(|r| w / r).or(n.height).unwrap_or(if matches!(r.what, What::Image(_)) && n == Natural::default() { 0.0 } else { 150.0 })),
            (None, Some(h)) => (ratio.map(|r| h * r).or(n.width).unwrap_or(if matches!(r.what, What::Image(_)) && n == Natural::default() { 0.0 } else { 300.0 }), h),
            (None, None) => match (n.width, n.height, ratio) {
                (Some(w), Some(h), _) => (w, h),
                (Some(w), None, Some(r)) => (w, w / r),
                (None, Some(h), Some(r)) => (h * r, h),
                (Some(w), None, None) => (w, 150.0),
                (None, Some(h), None) => (300.0, h),
                // A picture without any size of its own is as wide as there is room.
                (None, None, Some(r)) => {
                    let w = if space.w.is_finite() { (space.w - ax).max(0.0) } else { 300.0 };
                    (w, w / r)
                }
                (None, None, None) => if matches!(r.what, What::Image(_)) { (0.0, 0.0) } else { (300.0, 150.0) },
            },
        };
        let least = |l: &Len, whole: Option<f32>, a: f32| inner(l.of(whole), a).unwrap_or(0.0);
        let most = |l: &Len, whole: Option<f32>, a: f32| inner(l.of(whole), a).unwrap_or(f32::INFINITY);
        let all = (0.0, f32::INFINITY);
        let (lw, mw) = if space.open.0 { all } else { (least(&s.min_width, Some(space.w), ax), most(&s.max_width, Some(space.w), ax)) };
        let (lh, mh) = if space.open.1 { all } else { (least(&s.min_height, space.h, ay), most(&s.max_height, space.h, ay)) };
        let fixed = (space.fixed.0.is_some(), space.fixed.1.is_some());
        if auto_w && auto_h && ratio.is_some() && rw > 0.0 && rh > 0.0 {
            // Both keep their relation when one of them has to give way.
            let down = (mw / rw).min(mh / rh).min(1.0);
            let up = (lw / (rw * down)).max(lh / (rh * down)).max(1.0);
            (rw, rh) = (rw * down * up, rh * down * up);
        } else if auto_h && !fixed.1 && ratio.is_some() {
            let cut = rw.min(mw).max(lw);
            if cut != rw && !fixed.0 {
                rh = cut / ratio.unwrap_or(1.0);
            }
        } else if auto_w && !fixed.0 && ratio.is_some() {
            rh = rh.min(mh).max(lh);
            rw = rh * ratio.unwrap_or(1.0);
        }
        if !fixed.0 {
            rw = rw.min(mw).max(lw);
        }
        if !fixed.1 {
            rh = rh.min(mh).max(lh);
        }
        (rw, rh)
    }

    /// The borders and the padding above and below.
    fn around(&self, id: BoxId) -> f32 {
        let (border, padding) = self.edges(id, 0.0);
        border[0] + border[2] + padding[0] + padding[2]
    }

    /// The height in which a box stands, if the sheets alone say it. A picture as high as that has its width from there.
    fn room_above(&self, id: BoxId, deep: usize) -> Option<f32> {
        let p = self.tree[id].parent;
        if p == id || deep > 24 || self.style(id).is_placed() {
            return None;
        }
        let (b, s) = (&self.tree[p], self.style(p));
        if matches!(b.kind, Kind::Inline) || b.node.is_none() && s.height.is_auto() && s.display == Display::Block {
            return self.room_above(p, deep + 1);
        }
        let around = self.around(p);
        let over = if s.height.is_auto() || s.height.has_part() { self.room_above(p, deep + 1) } else { None };
        let h = if s.height.is_auto() { self.stretched(p, over?)? } else { Self::outer(s, s.height.of(over), around)? };
        let h = Self::outer(s, s.max_height.of(over), around).map_or(h, |m| h.min(m));
        Some((Self::outer(s, s.min_height.of(over), around).map_or(h, |m| h.max(m)) - around).max(0.0))
    }

    /// The height of a box that fills a row of boxes, of which H is the height.
    fn stretched(&self, id: BoxId, h: f32) -> Option<f32> {
        let (s, over) = (self.style(id), self.style(self.tree[id].parent));
        let row = matches!(over.display, Display::Flex | Display::InlineFlex) && matches!(over.flex_direction, FlexDirection::Row | FlexDirection::RowReverse) && over.flex_wrap == FlexWrap::NoWrap;
        let fills = row && s.height.is_auto() && !s.margin[0].is_auto() && !s.margin[2].is_auto() && Self::place_of(s, over, true) == Place::Stretch;
        fills.then(|| (h - s.margin[0].or_zero(0.0) - s.margin[2].or_zero(0.0)).max(0.0))
    }

    /// The smallest and the largest width that a box asks for by what is in it, border and all.
    fn widths(&self, id: BoxId) -> (f32, f32) {
        if let Some(&w) = self.widths.borrow().get(&id) {
            return w;
        }
        let b = &self.tree[id];
        let s = &b.style;
        let (border, padding) = self.edges(id, 0.0);
        let around = border[1] + border[3] + padding[1] + padding[3];
        let own = Self::outer(s, s.width.of(None), around);
        let inner = || {
            if let Kind::Replaced(r) = &b.kind {
                let tall = self.room_above(id, 0);
                let fills = tall.filter(|_| s.height.is_auto()).and_then(|h| self.stretched(id, h));
                // One that has only a relation of its sides asks for no room: it takes what there is.
                let n = r.natural;
                if n.ratio.is_some() && n.width.is_none() && n.height.is_none() && s.width.is_auto() && fills.is_none() && s.height.of(tall).is_none() {
                    return (around, around);
                }
                // A part of a room that hangs on it says nothing.
                let (w, _) = self.replaced_size(id, r, &Space { fixed: (None, fills), loose: (s.width.has_part(), false), ..Space::new(f32::INFINITY, tall) });
                let w = w + around;
                // One that is a part of its room can become as narrow as that is.
                return if s.width.has_part() || s.max_width.has_part() { (around, w) } else { (w, w) };
            }
            if let Kind::Math(_) = &b.kind {
                let w = self.math_width(id);
                return (w, w);
            }
            if let Some((ratio, _)) = s.aspect_ratio {
                let (inside, h) = (self.around(id), if s.height.is_auto() || s.height.has_part() { self.room_above(id, 0) } else { None });
                let h = if s.height.is_auto() { h.and_then(|h| self.stretched(id, h)) } else { Self::outer(s, s.height.of(h), inside) };
                if let Some(h) = h {
                    let w = if s.box_sizing == BoxSizing::Border { (h * ratio).max(around) } else { (h - inside).max(0.0) * ratio + around };
                    return (w, w);
                }
            }
            let (min, max) = self.inner_widths(id);
            // A field that is a part of its room can become as narrow as that is.
            (if b.yields && s.width.has_part() { 0.0 } else { min } + around, max.max(min) + around)
        };
        let (mut min, mut max) = match (own, &s.width) {
            (Some(w), _) if matches!(b.kind, Kind::Replaced(_)) && s.max_width.has_part() => (around.min(w), w),
            // A table is never more narrow than what is in it.
            (Some(w), _) if matches!(s.display, Display::Table | Display::InlineTable) => { let w = w.max(inner().0); (w, w) }
            (Some(w), _) => (w, w),
            (None, Len::MinContent) => { let w = inner(); (w.0, w.0) }
            (None, Len::MaxContent) => { let w = inner(); (w.1, w.1) }
            _ => inner(),
        };
        let word = |len: &Len| match len {
            Len::MinContent => Some(inner().0),
            Len::MaxContent => Some(inner().1),
            len => Self::outer(s, len.of(None), around),
        };
        if let Some(most) = word(&s.max_width) {
            (min, max) = (min.min(most), max.min(most));
        }
        if let Some(least) = word(&s.min_width) {
            (min, max) = (min.max(least), max.max(least));
        }
        self.widths.borrow_mut().insert(id, (min, max));
        (min, max)
    }
    fn inner_widths(&self, id: BoxId) -> (f32, f32) {
        if self.depth.get() > DEEPEST {
            return (0.0, 0.0);
        }
        let s = self.style(id);
        if let Some(w) = s.field {
            return (w, w);
        }
        // What is in a box whose width can be asked for has no say in that.
        if s.container != Container::No && !matches!(s.display, Display::Table | Display::InlineTable) {
            return (0.0, 0.0);
        }
        self.depth.set(self.depth.get() + 1);
        let mut out = match s.display {
            Display::Table | Display::InlineTable => self.table_widths(id),
            Display::Flex | Display::InlineFlex => self.flex_widths(id),
            Display::Grid | Display::InlineGrid => self.grid_widths(id),
            _ => self.flow_widths(id),
        };
        if let Some(l) = self.tree[id].legend {
            let own = self.widths_with_margins(l);
            out = (out.0.max(own.0), out.1.max(own.1));
        }
        self.depth.set(self.depth.get() - 1);
        match (s.column_count, s.column_width) {
            (None, None) => out,
            (count, width) => {
                let n = count.unwrap_or(1).max(1) as f32;
                let gap = s.column_gap.of(None).unwrap_or(s.font_size);
                let one = width.map_or(out.1, |w| w.max(out.0));
                (width.unwrap_or(out.0).min(out.0), one * n + gap * (n - 1.0))
            }
        }
    }
    /// The widths with the margins, as the box around it counts them.
    fn widths_with_margins(&self, id: BoxId) -> (f32, f32) {
        let s = self.style(id);
        let (min, max) = self.widths(id);
        let m = s.margin[1].of(None).unwrap_or(0.0) + s.margin[3].of(None).unwrap_or(0.0);
        (min + m, max + m)
    }

    /// Lay out a box that takes no part in the lines and floats around it.
    fn alone(&self, id: BoxId, space: &Space, out: &mut Out) -> Frag {
        self.boxed(id, space, None, out).0
    }

    /// Lay out a box. AROUND are the floats of the block around it and the place of this box among them, for one
    /// whose lines go around those floats. The margin that is left at its lower end comes with it.
    fn boxed(&self, id: BoxId, space: &Space, around: Option<(&mut Floats, (f32, f32))>, out: &mut Out) -> (Frag, flow::Strut) {
        let b = &self.tree[id];
        let s: &Style = &b.style;
        let (border, padding) = self.edges(id, space.w);
        let (ax, ay) = (border[1] + border[3] + padding[1] + padding[3], border[0] + border[2] + padding[0] + padding[2]);
        let mut frag = Frag::new(id, Piece::Box);
        (frag.border, frag.padding) = (border, padding);
        let margin = |n: usize| s.margin[n].of(Some(space.w)).unwrap_or(0.0);
        let below = flow::Strut::of(margin(2));
        if let Kind::Replaced(r) = &b.kind {
            let (w, h) = self.replaced_size(id, r, space);
            (frag.w, frag.h) = (w + ax, h + ay);
            self.relative(&mut frag, space);
            return (frag, below);
        }
        if let Kind::Math(_) = &b.kind {
            let mut frag = self.math(id, space, out);
            self.relative(&mut frag, space);
            return (frag, below);
        }
        if self.depth.get() > DEEPEST {
            return (frag, below);
        }
        self.depth.set(self.depth.get() + 1);
        let margins = margin(1) + margin(3);
        let table = matches!(s.display, Display::Table | Display::InlineTable);
        let height = space.fixed.1.or_else(|| Self::outer(s, s.height.of(space.h).filter(|_| !space.loose.1), ay).map(|h| self.clamp_height(id, h, space, ay)));
        let w = match space.fixed.0 {
            // A cell is as wide as its column, whatever it has inside.
            Some(w) => if s.display == Display::Cell { w } else { w.max(ax) },
            None => {
                let own = self.width_of(id, &s.width, space, ax, margins);
                let by_ratio = || match (height, s.aspect_ratio, s.width.is_auto()) {
                    (Some(h), Some((r, _)), true) if s.box_sizing == BoxSizing::Border => Some(h * r),
                    (Some(h), Some((r, _)), true) => Some((h - ay) * r + ax),
                    _ => None,
                };
                let w = own.or_else(by_ratio).unwrap_or_else(|| {
                    let room = space.w - margins;
                    if space.shrink || table || s.control {
                        let (min, max) = self.widths(id);
                        max.min(room.max(min))
                    } else {
                        room
                    }
                });
                self.clamp_width(id, w, space, ax)
            }
        };
        frag.w = w;
        let mut inner_w = (w - ax).max(0.0);
        if s.overflow[1] == Overflow::Scroll {
            inner_w = (inner_w - s.bars[0]).max(0.0);
        }
        let plain = matches!(s.display, Display::Block | Display::FlowRoot | Display::ListItem | Display::InlineBlock);
        // A legend stands in the border above, which then takes as much room as it does.
        let mut legend = b.legend.map(|l| {
            let mut own = Out::new();
            let f = self.alone(l, &Space::shrink(inner_w, None), &mut own);
            (l, f, own)
        });
        let high = legend.as_ref().map_or(0.0, |(l, f, _)| f.h + self.style(*l).margin[0].or_zero(inner_w) + self.style(*l).margin[2].or_zero(inner_w));
        let spill = (high - border[0]).max(0.0);
        let inner_h = height.filter(|_| !(space.vague && plain)).map(|h| (h - ay - spill).max(0.0))
            // A box that nobody wrote is not there for a height in percent.
            .or(space.h.filter(|_| b.node.is_none() && s.display == Display::Block && !space.vague));
        let corner = (border[3] + padding[3], border[0] + padding[0] + spill);
        let first = out.len();
        let mut left = below;
        let mut around = around.filter(|_| !self.apart(id));
        let mut inside = loop {
            let inside = match s.display {
                Display::Table | Display::InlineTable => self.table(id, inner_w, inner_h, &mut *out),
                Display::Flex | Display::InlineFlex => self.flex(id, inner_w, inner_h, space, &mut *out),
                Display::Grid | Display::InlineGrid => self.grid(id, inner_w, inner_h, space, &mut *out),
                _ if s.column_count.is_some() || s.column_width.is_some() => self.columns(id, inner_w, inner_h, out),
                _ => {
                    let open_below = height.is_none() && border[2] == 0.0 && padding[2] == 0.0;
                    match around.as_mut() {
                        Some((floats, at)) => {
                            let open_above = border[0] == 0.0 && padding[0] == 0.0;
                            let (inside, strut) = self.flow(id, inner_w, inner_h, floats, (at.0 + corner.0, at.1 + corner.1), open_above, open_below, out);
                            if open_below {
                                left = strut.join(below);
                            }
                            inside
                        }
                        None => {
                            let mut floats = Floats::default();
                            let (mut inside, _) = self.flow(id, inner_w, inner_h, &mut floats, (0.0, 0.0), false, false, out);
                            // A box that is apart is as tall as the floats in it.
                            inside.h = inside.h.max(floats.bottom());
                            inside
                        }
                    }
                }
            };
            // A bar that has to come leaves less room beside it.
            if s.overflow[1] == Overflow::Auto && s.bars[0] > 0.0 && inner_w == (w - ax).max(0.0) && inner_h.is_some_and(|h| inside.h > h + 0.5) {
                inner_w = (inner_w - s.bars[0]).max(0.0);
                out.truncate(first);
                continue;
            }
            break inside;
        };
        if s.bars[1] > 0.0 && (s.overflow[0] == Overflow::Scroll || s.overflow[0] == Overflow::Auto && self.right(&inside.children) > inner_w + 0.5) {
            inside.h += s.bars[1];
        }
        shift(out, first, corner.0, corner.1);
        if let Some(w) = inside.w {
            frag.w = w + ax;
        }
        if let Some(n) = s.field_lines {
            let rise = self.rise(s);
            inside.h = n * (rise.above + rise.below);
        }
        let mut natural = if s.container == Container::Both && !table { 0.0 } else { inside.h } + ay + spill;
        if let (None, Some((r, auto))) = (height, s.aspect_ratio) {
            // A box with a ratio grows with what is in it, unless it cuts that off.
            let by_width = if s.box_sizing == BoxSizing::Border && !auto { frag.w / r } else { (frag.w - ax) / r + ay };
            natural = if s.clips() { by_width } else { natural.max(by_width) };
        }
        frag.h = match height {
            Some(h) if table || s.display == Display::Cell => h.max(natural),
            Some(h) => h,
            None => self.clamp_height(id, natural, space, ay),
        };
        if frag.h != natural {
            // A margin at the end of the content ends in a box that is taller or lower than that.
            left = below;
        }
        frag.children = inside.children.into();
        // What is left of a height can go above the content.
        let free = frag.h - ay - spill - inside.h;
        let down = match s.align_content {
            Place::Center if free > 0.0 => free / 2.0,
            Place::End | Place::FlexEnd if free > 0.0 => free,
            _ => 0.0,
        };
        let down = if matches!(s.display, Display::Block | Display::ListItem | Display::InlineBlock | Display::FlowRoot) { down } else { 0.0 };
        for c in frag.children.iter_mut() {
            c.move_by(corner.0, corner.1 + down);
        }
        shift(out, first, 0.0, down);
        frag.base = inside.base.map(|b| b + corner.1 + down);
        frag.last = inside.last.map(|b| b + corner.1 + down);
        if let Some((l, mut f, mut own)) = legend.take() {
            let m = |n: usize| self.style(l).margin[n].or_zero(inner_w);
            let free = (inner_w - f.w - m(1) - m(3)).max(0.0);
            let autos = (self.style(l).margin[3].is_auto(), self.style(l).margin[1].is_auto());
            let over = match (autos, self.style(l).justify_self) {
                ((true, true), _) | ((false, false), Place::Center) => free / 2.0,
                ((true, false), _) | ((false, false), Place::Right | Place::End | Place::FlexEnd) => free,
                _ => if s.is_rtl() && self.style(l).justify_self != Place::Left { free } else { 0.0 },
            };
            (f.x, f.y) = (corner.0 + m(3) + over, m(0) + ((border[0] - high) / 2.0).max(0.0));
            frag.notch = Some(Box::new([(high - border[0]).max(0.0) / 2.0, f.x, f.x + f.w]));
            shift(&mut own, 0, f.x, f.y);
            out.extend(own);
            frag.children.insert(0, f);
        }
        if b.marker.is_some() {
            self.put_marker(&mut frag);
        }
        self.keep_placed(&mut frag, out, first);
        if table {
            frag = self.with_captions(id, frag, out, first);
        }
        self.relative(&mut frag, space);
        self.depth.set(self.depth.get() - 1);
        (frag, left)
    }

    /// How far to the right something goes.
    fn right(&self, all: &[Frag]) -> f32 {
        all.iter().map(|f| {
            let cut = matches!(f.piece, Piece::Box) && self.style(f.id).clips();
            f.x + if cut { f.w } else { f.w.max(self.right(&f.children)) }
        }).fold(0.0, f32::max)
    }

    /// A table with its captions, which stand outside of its border.
    fn with_captions(&self, id: BoxId, mut frag: Frag, out: &mut Out, first: usize) -> Frag {
        let captions = self.captions(id);
        if captions.is_empty() {
            return frag;
        }
        let mut whole = Frag::new(id, Piece::Line);
        whole.w = frag.w;
        let mut below = Vec::new();
        let mut y = 0.0;
        let mut others = Out::new();
        let caption = |c: BoxId, y: &mut f32| {
            let s = self.style(c);
            let m = |n: usize| s.margin[n].or_zero(frag.w);
            let mut own = Out::new();
            let mut f = self.alone(c, &Space::new(frag.w, None), &mut own);
            let free = frag.w - f.w - m(1) - m(3);
            (f.x, f.y) = (m(3) + if s.margin[1].is_auto() && s.margin[3].is_auto() { free / 2.0 } else { 0.0 }, *y + m(0));
            shift(&mut own, 0, f.x, f.y);
            *y += f.h + m(0) + m(2);
            (f, own)
        };
        for c in captions {
            if self.style(c).caption_side == CaptionSide::Bottom {
                below.push(c);
                continue;
            }
            let (f, own) = caption(c, &mut y);
            whole.children.push(f);
            others.extend(own);
        }
        let top = y;
        shift(out, first, 0.0, top);
        out.extend(others);
        y += frag.h;
        let mut rest = Vec::new();
        for c in below {
            let (f, own) = caption(c, &mut y);
            rest.push(f);
            out.extend(own);
        }
        frag.y = top;
        whole.h = y;
        whole.base = frag.base.map(|b| b + top);
        whole.last = frag.last.map(|b| b + top);
        whole.children.push(frag);
        whole.children.append(&mut rest);
        whole
    }

    /// Lay out what was placed inside a fragment, if its box is the one that places it.
    fn keep_placed(&self, frag: &mut Frag, out: &mut Out, first: usize) {
        let s = self.style(frag.id);
        if out.len() == first || !Self::holds_placed(s) {
            return;
        }
        let fixed = Self::holds_fixed(s);
        let (own, rest): (Out, Out) = out.drain(first..).partition(|p| fixed || self.style(p.id).position == Position::Absolute);
        out.extend(rest);
        let b = frag.border;
        let area = (b[3], b[0], frag.w - b[1] - b[3], frag.h - b[0] - b[2]);
        self.place_all(frag, own, area);
    }

    fn place_all(&self, frag: &mut Frag, all: Out, area: (f32, f32, f32, f32)) {
        let mut waiting = all;
        // One that is placed can hold others that are placed by the same box.
        while !waiting.is_empty() {
            let mut next = Out::new();
            for mut p in waiting {
                let from = next.len();
                let mut area = area;
                // In a grid that places it, the lines that it names are the edges of its area.
                if let Some((_, [l, r, t, b])) = p.alone.as_ref().and_then(|a| a.lines).filter(|l| l.0 == frag.id) {
                    let (x, y) = (frag.border[3] + frag.padding[3], frag.border[0] + frag.padding[0]);
                    let (x0, y0) = (l.map_or(area.0, |l| x + l), t.map_or(area.1, |t| y + t));
                    let (x1, y1) = (r.map_or(area.0 + area.2, |r| x + r), b.map_or(area.1 + area.3, |b| y + b));
                    area = (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0));
                    (p.x, p.y, p.w) = (area.0, area.1, area.2);
                    p.alone = p.alone.map(|a| Rc::new(Alone { h: area.3, sides: a.sides, lines: None }));
                }
                let own = self.place(&p, area, &mut next);
                shift(&mut next, from, own.x, own.y);
                frag.children.push(own);
            }
            waiting = next;
        }
    }

    /// The place of a box that is out of the flow (sections 10.3.7 and 10.6.4 of CSS 2.1).
    fn place(&self, p: &Placed, area: (f32, f32, f32, f32), out: &mut Out) -> Frag {
        let s = self.style(p.id);
        let (ox, oy, w, h) = area;
        let rtl = self.style(self.tree[p.id].parent).is_rtl();
        let side = |n: usize| s.inset[n].of(Some(if n % 2 == 0 { h } else { w }));
        let (top, right, bottom, left) = (side(0), side(1), side(2), side(3));
        let margin = |n: usize| s.margin[n].of(Some(w));
        let zero = |m: Option<f32>| m.unwrap_or(0.0);
        let sized = !matches!(self.tree[p.id].kind, Kind::Box) || matches!(s.display, Display::Table);
        let room = w - zero(left) - zero(right) - zero(margin(1)) - zero(margin(3));
        let mut space = Space::shrink(w, Some(h));
        let (border, padding) = self.edges(p.id, w);
        let ax = border[1] + border[3] + padding[1] + padding[3];
        let ay = border[0] + border[2] + padding[0] + padding[2];
        if s.width.is_auto() && !sized {
            let own = match (left, right) {
                (Some(_), Some(_)) if s.aspect_ratio.is_none() || s.height.is_auto() && !(top.is_some() && bottom.is_some()) => room,
                _ => {
                    let (min, max) = self.widths(p.id);
                    // From where it stands, for one whose sides are both open.
                    let open = left.is_none() && right.is_none();
                    let from = if rtl { p.x + p.w - ox } else { w - (p.x - ox) };
                    let room = if open { from - zero(margin(1)) - zero(margin(3)) } else { room };
                    max.min(room.max(min))
                }
            };
            space.fixed.0 = Some(self.clamp_width(p.id, own, &space, ax));
        }
        if s.height.is_auto() && !sized {
            if let (Some(t), Some(b), None) = (top, bottom, s.aspect_ratio) {
                space.fixed.1 = Some(self.clamp_height(p.id, h - t - b - zero(margin(0)) - zero(margin(2)), &space, ay));
            }
        }
        let mut frag = self.alone(p.id, &space, out);
        // What is left of the room goes to margins that are open.
        let solve = |start: Option<f32>, end: Option<f32>, before: Option<f32>, after: Option<f32>, size: f32, whole: f32, flow: f32, back: bool, across: bool| match (start, end) {
            (Some(a), Some(b)) => {
                let free = whole - a - b - size;
                let m = match (before, after) {
                    (None, None) if free < 0.0 && across => if back { free } else { 0.0 },
                    (None, None) => free / 2.0,
                    (None, Some(m)) => free - m,
                    (Some(m), None) => m,
                    (Some(_), Some(n)) if back => free - n,
                    (Some(m), Some(_)) => m,
                };
                a + m
            }
            (Some(a), None) => a + zero(before),
            (None, Some(b)) => whole - b - zero(after) - size,
            (None, None) => flow,
        };
        let flow_x = if rtl { p.x + p.w - frag.w - zero(margin(1)) } else { p.x + zero(margin(3)) } - ox;
        let mut flow = (flow_x, p.y + zero(margin(0)) - oy);
        if let Some(a) = &p.alone {
            let free = (p.w - frag.w - zero(margin(1)) - zero(margin(3)), a.h - frag.h - zero(margin(0)) - zero(margin(2)));
            flow = (p.x + a.sides[0].start(free.0) + zero(margin(3)) - ox, p.y + a.sides[1].start(free.1) + zero(margin(0)) - oy);
        }
        frag.x = ox + solve(left, right, margin(3), margin(1), frag.w, w, flow.0, rtl, true);
        frag.y = oy + solve(top, bottom, margin(0), margin(2), frag.h, h, flow.1, false, false);
        frag
    }

    fn relative(&self, frag: &mut Frag, space: &Space) {
        // A block that stands in an inline box goes where that one goes.
        let mut inline = frag.id;
        let blocks = !self.style(frag.id).display.is_inline() && !self.style(frag.id).is_placed();
        for deep in 0..64 {
            if deep > 0 {
                let over = self.tree[inline].parent;
                if !blocks || over == inline || !matches!(self.tree[over].kind, Kind::Inline) {
                    break;
                }
                inline = over;
            }
            let (x, y) = self.moved(inline, space);
            frag.shift = (frag.shift.0 + x, frag.shift.1 + y);
        }
    }

    /// How far a box is from the place where it would be without its relative position.
    fn moved(&self, id: BoxId, space: &Space) -> (f32, f32) {
        let s = self.style(id);
        if s.position == Position::Relative {
            let x = |n: usize| s.inset[n].of(Some(space.w));
            let y = |n: usize| s.inset[n].of(space.h);
            let rtl = self.style(self.tree[id].parent).is_rtl();
            let dx = match (x(3), x(1)) {
                (Some(l), Some(r)) => if rtl { -r } else { l },
                (Some(l), None) => l,
                (None, Some(r)) => -r,
                _ => 0.0,
            };
            let dy = y(0).or(y(2).map(|b| -b)).unwrap_or(0.0);
            return (dx, dy);
        }
        (0.0, 0.0)
    }
}
