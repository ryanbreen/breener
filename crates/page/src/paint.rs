//! From boxes with their places to a list of things to draw, in the order of CSS 2.1, appendix E.

use crate::after;
use crate::scene::{Color, Item, Layer, Rect, Text};
use breener_css::style::*;
use breener_css::{Len, Rgba, Style};
use breener_dom::{a, Document, NodeId};
use crate::press::target;
use breener_layout::{BoxId, Dot, Edge, Frag, Kind, Natural, Piece, Replaced, Tree, What};
use breener_text::{Face, Fonts, Spec, COLOR};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// The graphics device takes no picture with a longer side, and nobody draws one with more pixels than this, even in parts.
const SIDE: f32 = 16_000.0;
const LARGEST: f32 = 6.0e7;
/// A text with more letters goes into the list as several.
const LONG: usize = 512;

/// A picture that is drawn in a certain size.
#[derive(Clone)]
pub enum Art {
    Url(Rc<str>),
    Svg(NodeId, Rc<Style>),
    /// A sign of a formula, with lines so thick in pixels.
    Sign(char, f32, Rgba),
    /// With the color of the text, and how many points a pixel of the page has.
    Gradient(Rc<Gradient>, Rgba, f32),
    /// A character that is a picture.
    Letter(char),
    /// One color that is seen where another picture is.
    Mask(Box<Art>, Rgba),
    /// A picture without what is outside the round corners of a box, both in pixels of the picture.
    Cut(Box<Art>, [f32; 4], [f32; 4]),
    /// A part of a picture of this size, turned.
    Turned(Box<Art>, (u32, u32), [f32; 6], [f32; 4], (u32, u32)),
    Filtered(Box<Art>, Rc<[Filter]>),
    /// Words that are turned, which `Change::Words` holds.
    Words(Box<Change>),
    /// Some rows of a picture of this size that is too large for one: the first of them.
    Rows(Box<Art>, (u32, u32), u32),
}
/// What can happen to a picture after it was put into the list.
#[derive(Clone, Debug)]
pub enum Change {
    Size,
    /// How its pixels move, the part of it that is seen, and how far it is to where it comes again.
    Turned([f32; 6], [f32; 4], (u32, u32)),
    Filtered(Rc<[Filter]>),
    /// Not a picture before, but words on a line that begins at 0, 0.
    Words { shown: Arc<str>, font: u16, slant: bool, bold: bool, size: f32, spacing: f32, color: Color, m: [f32; 6] },
}
/// Who has the pictures. Sizes are in pixels of the screen, and places in those of CSS.
pub trait Gallery {
    fn natural(&self, url: &str) -> Option<Natural>;
    /// The number of a picture in this size, which is so far down the page or always to be seen. None if it is not
    /// there yet or never will be.
    fn number(&mut self, art: &Art, size: (u32, u32), y: Option<f32>) -> Option<u32>;
    /// The number of what becomes of a picture that has a number, in its new size.
    fn changed(&mut self, id: u32, change: Change, size: (u32, u32), y: Option<f32>) -> Option<u32>;
}

#[derive(Clone)]
struct Line {
    /// 0 is under the text, 1 over it, and 2 through it.
    which: u8,
    color: Rgba,
    style: LineStyle,
    width: f32,
    /// How far under the base it is.
    down: f32,
}
#[derive(Clone)]
struct Env {
    fade: f32,
    /// The nearest color behind this that nothing shines through.
    behind: Rgba,
    lines: Rc<Vec<Line>>,
    /// What is behind letters that let it shine through, as one color.
    shine: Option<Rgba>,
}
struct Later<'f> {
    frag: &'f Frag,
    x: f32,
    y: f32,
    z: i32,
    /// Whether what is placed inside it is drawn with it, and not by itself.
    whole: bool,
    layers: Vec<Layer>,
    env: Env,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Blocks,
    Floats,
    Lines,
}

pub struct Painter<'a> {
    pub tree: &'a Tree,
    pub doc: &'a Document,
    pub fonts: &'a Fonts,
    pub art: &'a mut dyn Gallery,
    pub scale: f32,
    pub items: Vec<Item>,
    pub links: Vec<Arc<str>>,
    /// A whole address from one in the page.
    pub resolve: &'a dyn Fn(&str) -> String,
    numbers: HashMap<NodeId, u32>,
    /// What a click on these elements changes.
    presses: HashMap<NodeId, Option<NodeId>>,
    /// The element whose background is that of the whole page.
    root_look: Option<BoxId>,
    scrollers: u32,
    /// The boxes with round corners that cut off what is drawn now.
    round: Vec<(Rect, [f32; 4])>,
    /// In how many parts that do not scroll away with the page this is.
    staying: u32,
    /// What the pictures of a background are drawn in, if they are a mask.
    tint: Option<Rgba>,
}

/// What marks the chosen ones among the controls of a form.
const ACCENT: Color = [51, 117, 245, 255];

/// The two colors of a border that looks carved, for its sides in the shadow and in the light. CSS leaves them open; these
/// are what others show: a third of the whole range away, and for a very dark color both on the light side of it.
fn shades(c: Rgba) -> (Rgba, Rgba) {
    let [r, g, b, a] = c.0;
    let most = f32::from(r.max(g).max(b)) / 255.0;
    let each = |f: &dyn Fn(f32) -> f32| Rgba([f(f32::from(r)), f(f32::from(g)), f(f32::from(b)), f32::from(a)].map(|v| v.round().clamp(0.0, 255.0) as u8));
    if most < 0.13 {
        return (each(&|v| v + 0.33 * 255.0), each(&|v| v + 0.66 * 255.0));
    }
    let light = if most > 0.92 { 1.0 } else { (most + 0.33).min(1.0) / most };
    (each(&|v| v * (most - 0.33).max(0.0) / most), each(&|v| v * light))
}
fn rgba(c: Rgba, fade: f32) -> Color {
    c.faded(fade).0
}

/// Everything there is to draw, and the color behind all of it.
pub fn paint<'a>(tree: &'a Tree, doc: &'a Document, fonts: &'a Fonts, art: &'a mut dyn Gallery, scale: f32, dark: bool, root: &Frag, resolve: &'a dyn Fn(&str) -> String) -> (Vec<Item>, Vec<Arc<str>>, Color) {
    let mut p = Painter { tree, doc, fonts, art, scale, items: Vec::new(), links: Vec::new(), resolve, numbers: HashMap::new(), presses: HashMap::new(), root_look: None, scrollers: 0, round: Vec::new(), staying: 0, tint: None };
    let first = |f: &Frag, name| f.children.iter().find(|c| tree[c.id].node.is_some_and(|n| doc.is(n, name))).cloned();
    let seen = |id: BoxId| {
        let s = &tree[id].style;
        s.bg_color.with(s.color).alpha() > 0 || s.bg_image.iter().any(|i| *i != Image::None)
    };
    let html = first(root, a::HTML);
    let look = html.as_ref().and_then(|h| if seen(h.id) { Some(h.id) } else { first(h, a::BODY).map(|b| b.id).filter(|b| seen(*b)) });
    let plain = if dark && tree.boxes.get(1).is_some_and(|b| b.style.dark_scheme.0) { Rgba([28, 28, 30, 255]) } else { Rgba::WHITE };
    let mut canvas = plain;
    let whole = size(tree, root, 0.0, 0.0);
    if let Some(id) = look {
        let s = &tree[id].style;
        canvas = s.bg_color.with(s.color).over(plain);
        p.root_look = Some(id);
        let env = Env { fade: 1.0, behind: canvas, lines: Rc::default(), shine: None };
        let (w, h) = (whole.0.max(root.w), whole.1.max(root.h));
        // The pictures start where the root's do, and cover everything.
        let all = [0.0, 0.0, w, h];
        let own = html.as_ref().map_or(all, |h| {
            let b = h.border;
            p.snapped(h.x + b[3], h.y + b[0], h.w - b[1] - b[3], h.h - b[0] - b[2])
        });
        let s = Style { bg_clip: Rc::new([BoxPart::Border]), ..(**s).clone() };
        p.pictures(&s, all, own, [0.0; 4], html.as_ref().map_or([0.0; 4], |h| h.padding), &env);
    }
    let env = Env { fade: 1.0, behind: canvas, lines: Rc::default(), shine: None };
    p.one(root, 0.0, 0.0, &env, true);
    (p.items, p.links, canvas.0)
}

/// Whether a shadow that is this soft reaches a place.
fn meets(a: Rect, b: Rect, soft: f32) -> bool {
    a[0] < b[0] + b[2] + soft && b[0] - soft < a[0] + a[2] && a[1] < b[1] + b[3] + soft && b[1] - soft < a[1] + a[3]
}
/// How far what can be seen of the boxes of a fragment goes to the right and down.
pub fn size(tree: &Tree, f: &Frag, x: f32, y: f32) -> (f32, f32) {
    let (x, y) = corner(tree, f, x, y);
    let s = &tree[f.id].style;
    if s.position == Position::Fixed {
        return (0.0, 0.0);
    }
    let mut far = (x + f.w, y + f.h);
    let is_box = matches!(f.piece, Piece::Box) && s.display != Display::Inline;
    // What the page's own elements cut off is cut off by the window, which scrolls.
    let top = f.id <= 2;
    if is_box && !top && s.overflow[0] != Overflow::Visible && s.overflow[1] != Overflow::Visible {
        return far;
    }
    let (wide, high) = far;
    for c in &f.children {
        let own = size(tree, c, x, y);
        far = (far.0.max(own.0), far.1.max(own.1));
    }
    if is_box && matches!(s.overflow[0], Overflow::Hidden | Overflow::Clip) {
        far.0 = wide;
    }
    if is_box && !top && matches!(s.overflow[1], Overflow::Hidden | Overflow::Clip) {
        far.1 = high;
    }
    far
}

/// The place of a fragment inside one at X and Y, with all that moves it.
pub fn corner(tree: &Tree, f: &Frag, x: f32, y: f32) -> (f32, f32) {
    let (mut x, mut y) = (x + f.x + f.shift.0, y + f.y + f.shift.1);
    if matches!(f.piece, Piece::Box) {
        let s = &tree[f.id].style;
        if let Some((a, b)) = &s.translate {
            (x, y) = (x + a.or_zero(f.w), y + b.or_zero(f.h));
        }
        for t in s.transform.iter() {
            match t {
                Transform::Move(a, b) => (x, y) = (x + a.or_zero(f.w), y + b.or_zero(f.h)),
                Transform::Matrix(m) => (x, y) = (x + m[4], y + m[5]),
                _ => {}
            }
        }
    }
    (x, y)
}

fn is_context(s: &Style) -> bool {
    s.opacity < 1.0 || !s.transform.is_empty() || s.translate.is_some() || s.rotate != 0.0 || s.scale != (1.0, 1.0) || !s.filter.is_empty() || s.isolation == Isolation::Isolate || matches!(s.position, Position::Fixed | Position::Sticky)
        || s.z_index.is_some() || s.contain != (false, false)
}

impl<'a> Painter<'a> {
    fn style(&self, id: BoxId) -> &'a Style {
        let tree: &'a Tree = self.tree;
        &tree[id].style
    }
    /// The nearest edge of a pixel of the screen.
    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }
    fn snapped(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let (x0, y0) = (self.snap(x), self.snap(y));
        [x0, y0, self.snap(x + w) - x0, self.snap(y + h) - y0]
    }
    fn rect(&mut self, at: Rect, color: Rgba, fade: f32) {
        let color = rgba(color, fade);
        if at[2] > 0.0 && at[3] > 0.0 && color[3] > 0 {
            // What fills a box with round corners has them too.
            if let Some((b, r)) = self.round.last() {
                let (x0, y0) = (at[0].max(b[0]), at[1].max(b[1]));
                let (x1, y1) = ((at[0] + at[2]).min(b[0] + b[2]), (at[1] + at[3]).min(b[1] + b[3]));
                let (left, right) = (x0 <= b[0] + 0.5, x1 >= b[0] + b[2] - 0.5);
                let (high, low) = (y0 <= b[1] + 0.5, y1 >= b[1] + b[3] - 0.5);
                let own = [left && high, right && high, right && low, left && low];
                let radius = [0, 1, 2, 3].map(|n: usize| if own[n] { r[n] } else { 0.0 });
                if radius != [0.0; 4] && x1 > x0 && y1 > y0 {
                    return self.items.push(Item::Round { at: [x0, y0, x1 - x0, y1 - y0], radius, color });
                }
            }
            self.items.push(Item::Rect { at, color });
        }
    }
    /// Draw what EACH draws inside some layers, and leave them out if that was nothing.
    fn inside(&mut self, layers: &[Layer], each: impl FnOnce(&mut Self)) {
        let (first, round) = (self.items.len(), self.round.len());
        self.round.extend(layers.iter().filter_map(|l| match l {
            Layer::Clip { at, radius } if *radius != [0.0; 4] => Some((*at, *radius)),
            _ => None,
        }));
        self.items.extend(layers.iter().cloned().map(|layer| Item::Begin { layer }));
        each(self);
        self.round.truncate(round);
        if self.items.len() == first + layers.len() {
            self.items.truncate(first);
        } else {
            self.items.extend(layers.iter().map(|_| Item::End));
        }
    }

    fn corner(&self, f: &Frag, x: f32, y: f32) -> (f32, f32) {
        corner(self.tree, f, x, y)
    }
    /// What cuts off the content of a box. None if nothing does.
    fn layer(&mut self, f: &Frag, x: f32, y: f32) -> Option<Layer> {
        let s = self.style(f.id);
        if !matches!(f.piece, Piece::Box) || !s.clips() || matches!(s.display, Display::Inline | Display::Row | Display::RowGroup | Display::HeaderGroup | Display::FooterGroup) || matches!(self.tree[f.id].kind, Kind::Replaced(_)) {
            return None;
        }
        let at = self.snapped(x + f.border[3], y + f.border[0], f.w - f.border[1] - f.border[3], f.h - f.border[0] - f.border[2]);
        if s.overflow.iter().any(|o| matches!(o, Overflow::Auto | Overflow::Scroll)) && f.id > 2 {
            let (mut w, mut h) = (0.0f32, 0.0f32);
            for c in &f.children {
                let (cw, ch) = size(self.tree, c, x, y);
                (w, h) = (w.max(cw - at[0]), h.max(ch - at[1]));
            }
            if w > at[2] + 1.0 || h > at[3] + 1.0 {
                self.scrollers += 1;
                return Some(Layer::Scroll { id: f.id, at, size: (w.max(at[2]), h.max(at[3])) });
            }
        }
        // The window cuts the page off by itself.
        if f.id <= 2 && self.tree[f.id].node.is_some_and(|n| self.doc.is(n, a::HTML) || self.doc.is(n, a::BODY)) {
            return None;
        }
        let r = self.radii(s, f.w, f.h);
        let inner = |n: usize, a: usize, b: usize| (r[n] - f.border[a].max(f.border[b])).max(0.0);
        // Only one direction is cut when the other may show what goes over.
        let mut at = at;
        if s.overflow[0] == Overflow::Visible {
            (at[0], at[2]) = (at[0] - 10_000.0, at[2] + 20_000.0);
        }
        if s.overflow[1] == Overflow::Visible {
            (at[1], at[3]) = (at[1] - 10_000.0, at[3] + 20_000.0);
        }
        Some(Layer::Clip { at, radius: [inner(0, 0, 3), inner(1, 0, 1), inner(2, 2, 1), inner(3, 2, 3)] })
    }
    /// `clip` and `clip-path`. The second answer says that nothing at all is left.
    fn cut(&self, f: &Frag, x: f32, y: f32) -> (Option<Layer>, bool) {
        let s = self.style(f.id);
        if !matches!(f.piece, Piece::Box) {
            return (None, false);
        }
        let [t, r, b, l] = match (&s.clip, &s.clip_path) {
            (Some(c), _) if s.is_placed() => {
                let get = |n: usize, other: f32| c[n].of(Some(0.0)).unwrap_or(other);
                [get(0, 0.0), get(1, f.w), get(2, f.h), get(3, 0.0)]
            }
            (_, Some(c)) => [c[0].or_zero(f.h), f.w - c[1].or_zero(f.w), f.h - c[2].or_zero(f.h), c[3].or_zero(f.w)],
            _ => return (None, false),
        };
        if r - l <= 1.0 || b - t <= 1.0 {
            return (None, true);
        }
        (Some(Layer::Clip { at: self.snapped(x + l, y + t, r - l, b - t), radius: [0.0; 4] }), false)
    }

    /// Draw a box that is drawn as one: a stacking context if REAL, or a float or another box whose inside comes before
    /// what is behind it in the text.
    fn one(&mut self, f: &Frag, x: f32, y: f32, env: &Env, real: bool) {
        // The rest would be cut off.
        if self.items.len() > crate::LIST / size_of::<Item>() {
            return;
        }
        let s = self.style(f.id);
        let (x, y) = self.corner(f, x, y);
        // Pages lay a box that cannot be seen over what opens and closes.
        if real && s.opacity <= 0.0 && matches!(self.tree[f.id].kind, Kind::Replaced(Replaced { what: What::Check { .. }, .. })) && s.visibility == Visibility::Visible {
            self.link(f.id, [x, y, f.w, f.h]);
        }
        if real && (s.opacity <= 0.0 || s.transform.iter().any(|t| matches!(t, Transform::Scale(a, b) if *a == 0.0 || *b == 0.0)) || s.scale.0 == 0.0 || s.scale.1 == 0.0) {
            return;
        }
        let (cut, gone) = self.cut(f, x, y);
        if gone {
            return;
        }
        let mut env = env.clone();
        if real {
            env.fade *= s.opacity * s.filter.iter().map(|f| if let Filter::Opacity(n) = f { *n } else { 1.0 }).product::<f32>();
        }
        let env = self.look(f, &env);
        let first = self.items.len();
        self.inside(cut.as_slice(), |p| {
            p.decorate(f, x, y, &env);
            p.replaced(f, x, y, &env);
            let layer = p.layer(f, x, y);
            p.inside(layer.as_slice(), |p| {
                let mut later: Vec<Later> = Vec::new();
                if real {
                    p.gather(f, x, y, &[], &env, &mut later);
                    later.sort_by_key(|l| (l.z, l.frag.id));
                }
                let below = later.iter().position(|l| l.z >= 0).unwrap_or(later.len());
                later[..below].iter().for_each(|l| p.late(l));
                p.walk(f, x, y, Phase::Blocks, &env);
                // A cell or a row that is drawn by itself covers the lines that the table has drawn there.
                if matches!(s.display, Display::Table | Display::InlineTable) || s.display.is_table_part() && f.edges.is_none() {
                    p.cell_edges(f, x, y, env.fade);
                } else if let (Some(edges), Visibility::Visible) = (&f.edges, s.visibility) {
                    p.edges(edges, [x, y, f.w, f.h], env.fade);
                }
                p.walk(f, x, y, Phase::Floats, &env);
                p.walk(f, x, y, Phase::Lines, &env);
                later[below..].iter().for_each(|l| p.late(l));
            });
        });
        if real && matches!(f.piece, Piece::Box) && first < self.items.len() {
            after::filter(&mut self.items[first..], &s.filter, self.art, self.scale);
            if let Some(m) = after::matrix(s, (x, y), (f.w, f.h)) {
                after::turn(&mut self.items[first..], &m, self.art, self.fonts, self.scale);
            }
        }
    }
    fn late(&mut self, l: &Later) {
        let stays = l.layers.iter().any(|l| matches!(l, Layer::Fixed | Layer::Sticky { .. }));
        self.staying += u32::from(stays);
        self.inside(&l.layers, |p| p.one(l.frag, l.x, l.y, &l.env, l.whole));
        self.staying -= u32::from(stays);
    }

    /// What goes down from a box to those in it.
    fn look(&self, f: &Frag, env: &Env) -> Env {
        let mut env = env.clone();
        if matches!(f.piece, Piece::Text(_) | Piece::Line) {
            return env;
        }
        let s = self.style(f.id);
        let bg = s.bg_color.with(s.color);
        if bg.alpha() > 0 {
            env.behind = bg.over(env.behind);
        }
        if s.bg_clip.last() == Some(&BoxPart::Text) {
            let all: Vec<Rgba> = match s.bg_image.last() {
                Some(Image::Gradient(g)) => g.stops.iter().map(|(c, _)| c.with(s.color)).filter(|c| c.alpha() > 0).collect(),
                _ => vec![bg],
            };
            let middle = |n: usize| (all.iter().map(|c| u32::from(c.0[n])).sum::<u32>() / all.len().max(1) as u32) as u8;
            let own = Rgba([middle(0), middle(1), middle(2), middle(3)]);
            // A picture that is not known to be dark or light is as if it were gray.
            env.shine = Some(if own.alpha() > 0 { own } else { Rgba([128, 128, 128, 255]) });
        }
        if s.float != Float::None || s.is_placed() || matches!(s.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable) {
            env.lines = Rc::default();
        }
        if s.decoration.contains(&true) {
            let rise = self.fonts.first(&Spec::of(s)).map(|face| self.fonts.metrics(face, s.font_size));
            let width = s.decoration_width.exact(Some(s.font_size)).unwrap_or(s.font_size / 16.0).max(1.0 / self.scale);
            let down = match &s.underline_offset {
                Some(l) => l.exact(Some(s.font_size)).unwrap_or(s.font_size / 10.0),
                None => (s.font_size / 10.0).max(1.0),
            };
            let mut lines = (*env.lines).clone();
            for which in [0u8, 1, 2].into_iter().filter(|n| s.decoration[*n as usize]) {
                let down = match which {
                    0 => down,
                    1 => -rise.map_or(s.font_size * 0.9, |m| m.ascent),
                    _ => -rise.map_or(s.font_size * 0.25, |m| m.x / 2.0) - width / 2.0,
                };
                lines.push(Line { which, color: s.decoration_color.with(s.color), style: s.decoration_style, width, down });
            }
            env.lines = Rc::new(lines);
        }
        env
    }

    /// Find what is drawn by itself inside a stacking context: what is placed, and the contexts in it.
    fn gather<'f>(&mut self, f: &'f Frag, x: f32, y: f32, layers: &[Layer], env: &Env, out: &mut Vec<Later<'f>>) {
        for c in &f.children {
            if matches!(c.piece, Piece::Text(_)) {
                continue;
            }
            let (cx, cy) = self.corner(c, x, y);
            let s = self.style(c.id);
            let own = self.look(c, env);
            let mut whole = false;
            if matches!(c.piece, Piece::Box) && (s.position != Position::Static || is_context(s)) {
                whole = is_context(s);
                let mut layers = layers.to_vec();
                if s.position == Position::Fixed && f.id == 0 {
                    layers.insert(0, Layer::Fixed);
                }
                if s.position == Position::Sticky && (s.inset[0].of(Some(0.0)).is_some() || s.inset[2].of(Some(0.0)).is_some()) {
                    let limit = [x + f.border[3], y + f.border[0], f.w - f.border[1] - f.border[3], f.h - f.border[0] - f.border[2]];
                    layers.push(Layer::Sticky { at: [cx, cy, c.w, c.h], top: s.inset[0].of(Some(f.h)), bottom: s.inset[2].of(Some(f.h)), limit });
                }
                out.push(Later { frag: c, x, y, z: s.z_index.unwrap_or(0), whole, layers, env: env.clone() });
            }
            if !whole {
                let (cut, gone) = self.cut(c, cx, cy);
                if gone {
                    continue;
                }
                let layer = self.layer(c, cx, cy);
                let mut all = layers.to_vec();
                all.extend(cut);
                all.extend(layer);
                self.gather(c, cx, cy, &all, &own, out);
            }
        }
    }

    /// Whether `gather` has it.
    fn is_apart(&self, f: &Frag) -> bool {
        let s = self.style(f.id);
        matches!(f.piece, Piece::Box) && (s.position != Position::Static || is_context(s))
    }

    fn walk(&mut self, f: &Frag, x: f32, y: f32, phase: Phase, env: &Env) {
        // What is in a flex or grid box is drawn as one, like a box in a line.
        let whole = matches!(f.piece, Piece::Box) && matches!(self.style(f.id).display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
        for c in &f.children {
            if self.is_apart(c) {
                continue;
            }
            if whole {
                if phase == Phase::Lines {
                    self.one(c, x, y, env, false);
                }
                continue;
            }
            match &c.piece {
                Piece::Text(_) => {
                    if phase == Phase::Lines {
                        self.text(c, x, y, env);
                    }
                    continue;
                }
                Piece::Line if self.tree[c.id].style.display != Display::Table => {
                    if phase == Phase::Lines {
                        self.line(c, x, y, env);
                    }
                    continue;
                }
                // A table with its captions.
                Piece::Line => {
                    self.walk(c, x + c.x + c.shift.0, y + c.y + c.shift.1, phase, env);
                    continue;
                }
                Piece::Shape { what, thick } => {
                    if phase == Phase::Lines {
                        self.sign(c, x, y, *what, *thick, env);
                    }
                    continue;
                }
                Piece::Box => {}
            }
            let s = self.style(c.id);
            if matches!(s.display, Display::Column | Display::ColumnGroup) {
                if phase == Phase::Blocks && (s.bg_color.with(s.color).alpha() > 0 || s.bg_image.iter().any(|i| *i != Image::None)) {
                    let at = self.snapped(x + c.x, y + c.y, c.w, c.h);
                    let mut cells = Vec::new();
                    self.cells(f, x, y, &mut cells);
                    // Those that start in it.
                    cells.retain(|r| r[0] + 0.5 >= at[0] && r[0] + 0.5 < at[0] + at[2]);
                    self.behind(s, at, &cells, env);
                }
                continue;
            }
            if s.float != Float::None {
                if phase == Phase::Floats {
                    self.one(c, x, y, env, false);
                }
                continue;
            }
            let (cx, cy) = self.corner(c, x, y);
            let (cut, gone) = self.cut(c, cx, cy);
            if gone {
                continue;
            }
            let own = self.look(c, env);
            self.inside(cut.as_slice(), |p| {
                match phase {
                    Phase::Blocks => p.decorate(c, cx, cy, &own),
                    Phase::Lines => p.replaced(c, cx, cy, &own),
                    Phase::Floats => {}
                }
                let layer = p.layer(c, cx, cy);
                p.inside(layer.as_slice(), |p| p.walk(c, cx, cy, phase, &own));
                if phase == Phase::Blocks && matches!(s.display, Display::Table | Display::InlineTable) {
                    p.cell_edges(c, cx, cy, own.fade);
                }
            });
        }
    }

    /// What stands in a line: inline boxes with what is in them, text, and boxes that are one.
    fn line(&mut self, f: &Frag, x: f32, y: f32, env: &Env) {
        let (x, y) = (x + f.x + f.shift.0, y + f.y + f.shift.1);
        for c in &f.children {
            if self.is_apart(c) {
                continue;
            }
            if let Piece::Text(_) = c.piece {
                self.text(c, x, y, env);
            } else if matches!(self.tree[c.id].kind, Kind::Inline) {
                let env = self.look(c, env);
                self.decorate(c, x + c.x, y + c.y, &env);
                self.line(c, x, y, &env);
            } else {
                self.one(c, x, y, env, false);
            }
        }
    }

    /// The link that a box is in, or the summary or the label.
    fn link(&mut self, id: BoxId, at: Rect) {
        let mut here = id;
        let tree: &'a Tree = self.tree;
        let doc: &'a Document = self.doc;
        loop {
            let b = &tree[here];
            if let Some(n) = b.node {
                // From here on the elements are enough.
                let own = std::iter::once(n).chain(doc.ancestors(n)).find(|n| doc.el(*n).is_some_and(|e| match e.name {
                    a::A | a::AREA => e.attr(a::HREF).is_some(),
                    a::SUMMARY | a::LABEL | a::INPUT => self.presses.entry(*n).or_insert_with(|| target(doc, *n)).is_some(),
                    _ => false,
                }));
                let Some(link) = own else { return };
                if let Some(Some(n)) = self.presses.get(&link) {
                    return self.items.push(Item::Press { at, what: n.index() as u32 });
                }
                let to = match self.numbers.get(&link) {
                    Some(n) => *n,
                    None => {
                        let href = doc.el(link).and_then(|e| e.attr(a::HREF)).unwrap_or("");
                        let n = self.links.len() as u32;
                        self.links.push((self.resolve)(href).into());
                        self.numbers.insert(link, n);
                        n
                    }
                };
                self.items.push(Item::Link { at, to });
                return;
            }
            if b.parent == here {
                return;
            }
            here = b.parent;
        }
    }

    /// Where a picture is on the page, or nothing for one that can be seen from everywhere.
    fn height(&self, y: f32) -> Option<f32> {
        (self.staying == 0).then_some(y)
    }

    /// Put a picture of this size in pixels into the list. A very large one goes in as several, so that the window has
    /// only those that are seen.
    fn place(&mut self, art: &Art, (pw, ph): (f32, f32), area: Rect, first: Rect, step: (f32, f32), y: f32) {
        let most = crate::PICTURE as f32 / 4.0;
        let high = self.height(y);
        if pw * ph <= most && ph <= SIDE {
            if let Some(id) = self.art.number(art, (pw as u32, ph as u32), high) {
                self.items.push(Item::Picture { id, area, first, step });
            }
            return;
        }
        let once = area[0] + 0.5 >= first[0] && area[1] + 0.5 >= first[1] && area[0] + area[2] <= first[0] + first[2] + 0.5 && area[1] + area[3] <= first[1] + first[3] + 0.5;
        if pw * ph > LARGEST || pw > SIDE || !once {
            return;
        }
        let rows = (most / pw).floor().min(SIDE);
        let mut from = 0.0;
        while from < ph {
            let own = rows.min(ph - from);
            let (top, high) = (first[1] + from / self.scale, own / self.scale);
            let (y0, y1) = (top.max(area[1]), (top + high).min(area[1] + area[3]));
            let part = Art::Rows(Box::new(art.clone()), (pw as u32, ph as u32), from as u32);
            if y1 > y0 {
                let at = self.height(y + from / self.scale);
                if let Some(id) = self.art.number(&part, (pw as u32, own as u32), at) {
                    self.items.push(Item::Picture { id, area: [area[0], y0, area[2], y1 - y0], first: [first[0], top, first[2], high], step: (0.0, 0.0) });
                }
            }
            from += own;
        }
    }

    fn text(&mut self, f: &Frag, x: f32, y: f32, env: &Env) {
        let Piece::Text(t) = &f.piece else { return };
        let marker = self.tree[f.id].marker.as_ref().filter(|m| f.x < 0.0 || t.shown.chars().eq(m.text.iter().copied()));
        let s = marker.map_or_else(|| self.style(f.id), |m| &m.style);
        if s.visibility != Visibility::Visible {
            return;
        }
        let (x, y) = (x + f.x, y + f.y);
        let base = self.snap(y + f.base.unwrap_or(f.h));
        let color = Rgba(rgba(env.shine.filter(|_| s.color.alpha() == 0).unwrap_or(s.color), env.fade));
        for l in env.lines.iter().filter(|l| l.which < 2) {
            self.rule(l, x, base, f.w, env);
        }
        let empty = t.shown.chars().all(|c| c == ' ');
        if color.alpha() > 0 || t.blank || !empty {
            // Letters through which something shines are mixed here with what is behind them.
            let color = if color.alpha() == 255 || color.alpha() == 0 { color } else { color.over(env.behind) };
            let whole = Text {
                x,
                y: base,
                w: f.w,
                size: t.size,
                font: t.face.number,
                bold: t.face.bold,
                slant: t.face.slant,
                color: color.0,
                spacing: t.spacing,
                pinned: t.pinned.iter().map(|p| (p.at, (p.x, p.y))).collect(),
                shown: (*t.shown).into(),
                says: t.says.as_deref().map(Arc::from),
                blank: t.blank,
            };
            if t.shown.len() > LONG {
                self.long(whole, t.face);
            } else {
                self.items.push(Item::Text { text: whole });
            }
        }
        if t.face.number == COLOR && env.fade > 0.0 {
            let shown: Vec<char> = t.shown.chars().collect();
            let mut pen = x;
            let mut wide = Vec::new();
            self.fonts.widths(t.face, t.size, shown.iter().copied(), |w| wide.push(w));
            for (c, w) in shown.into_iter().zip(wide) {
                if w > 0.0 {
                    let size = Fonts::picture_size(t.size);
                    let side = self.snap(size).max(1.0);
                    let at = [self.snap(pen + (w - side) / 2.0), self.snap(base - size * if t.size <= 16.0 { 0.86 } else { 0.9 }), side, side];
                    let px = (side * self.scale).round() as u32;
                    if let Some(id) = self.art.number(&Art::Letter(c), (px, px), self.height(y)) {
                        self.items.push(Item::Picture { id, area: at, first: at, step: (side, side) });
                    }
                }
                pen += w + t.spacing;
            }
        }
        for l in env.lines.iter().filter(|l| l.which == 2) {
            self.rule(l, x, base, f.w, env);
        }
        self.link(f.id, [x, y, f.w, f.h]);
    }
    /// A very long line, in parts that the window can leave out.
    fn long(&mut self, whole: Text, face: Face) {
        let mut wide = Vec::new();
        self.fonts.widths(face, whole.size, whole.shown.chars(), |w| wide.push(w));
        let chars: Vec<char> = whole.shown.chars().collect();
        let mut pen = whole.x;
        for (n, part) in chars.chunks(LONG).enumerate() {
            let from = n * LONG;
            let w: f32 = wide.iter().skip(from).take(part.len()).map(|w| w + whole.spacing).sum();
            let inside = |p: &&(u32, (f32, f32))| (p.0 as usize).checked_sub(from).is_some_and(|i| i < part.len());
            let text = Text {
                x: pen,
                w,
                pinned: whole.pinned.iter().filter(inside).map(|p| (p.0 - from as u32, (p.1 .0 - (pen - whole.x), p.1 .1))).collect(),
                shown: part.iter().collect::<String>().into(),
                // What it says stands at its start, if that is something else.
                says: whole.says.as_ref().map(|s| if n == 0 { s.clone() } else { "".into() }),
                blank: whole.blank && from + part.len() == chars.len(),
                ..whole.clone()
            };
            self.items.push(Item::Text { text });
            pen += w;
        }
    }
    /// A line or a bracket of a formula.
    fn sign(&mut self, f: &Frag, x: f32, y: f32, what: char, thick: f32, env: &Env) {
        let s = self.style(f.id);
        if s.visibility != Visibility::Visible {
            return;
        }
        let (x, y) = (x + f.x, y + f.y);
        let px = 1.0 / self.scale;
        if what == breener_layout::LINE {
            let y = self.snap(y);
            self.rect([self.snap(x), y, self.snap(x + f.w) - self.snap(x), self.snap(f.h).max(px)], s.color, env.fade);
            return;
        }
        let at = [self.snap(x), self.snap(y), self.snap(f.w).max(px), self.snap(f.h).max(px)];
        let size = ((at[2] * self.scale).round() as u32, (at[3] * self.scale).round() as u32);
        if f.w * f.h > 4.0e6 {
            return;
        }
        let art = Art::Sign(what, (thick * self.scale).max(1.0), Rgba(rgba(s.color, env.fade)));
        if let Some(id) = self.art.number(&art, size, self.height(y)) {
            self.items.push(Item::Picture { id, area: at, first: at, step: (at[2], at[3]) });
        }
        self.link(f.id, at);
    }
    fn rule(&mut self, l: &Line, x: f32, base: f32, w: f32, env: &Env) {
        let px = 1.0 / self.scale;
        let thick = self.snap(l.width).max(px);
        let y = self.snap(base + l.down);
        match l.style {
            LineStyle::Solid => self.rect([x, y, w, thick], l.color, env.fade),
            LineStyle::Double => {
                self.rect([x, y, w, thick], l.color, env.fade);
                self.rect([x, y + 2.0 * thick, w, thick], l.color, env.fade);
            }
            LineStyle::Dotted | LineStyle::Dashed | LineStyle::Wavy => {
                let (long, gap) = match l.style {
                    LineStyle::Dotted => (thick, thick),
                    LineStyle::Dashed => (thick * 3.0, thick * 2.0),
                    _ => (thick * 2.0, 0.0),
                };
                // The pattern goes on from one piece of text to the next.
                let first = (x / (long + gap)).floor();
                for k in 0..20_000 {
                    let n = first + k as f32;
                    if n * (long + gap) >= x + w {
                        break;
                    }
                    let (from, to) = ((n * (long + gap)).max(x), (n * (long + gap) + long).min(x + w));
                    let down = if l.style == LineStyle::Wavy && n.rem_euclid(2.0) == 1.0 { thick } else { 0.0 };
                    if to > from {
                        self.rect([from, y + down, to - from, thick], l.color, env.fade);
                    }
                }
            }
        }
    }

    fn radii(&self, s: &Style, w: f32, h: f32) -> [f32; 4] {
        let mut r = [0, 1, 2, 3].map(|n: usize| {
            let (a, b) = &s.radius[n];
            a.or_zero(w).min(b.or_zero(h)).max(0.0)
        });
        let fit = [(r[0] + r[1], w), (r[2] + r[3], w), (r[0] + r[3], h), (r[1] + r[2], h)].iter().map(|(sum, room)| if *sum > *room { room / sum } else { 1.0 }).fold(1.0, f32::min);
        r.iter_mut().for_each(|n| *n *= fit);
        r
    }

    /// A shadow that falls into the box AT. A soft one is a few rings, one inside the other, of a part of the color each.
    fn inset(&mut self, sh: &Shadow, at: Rect, radius: [f32; 4], color: Rgba, fade: f32) {
        const DEPTHS: [f32; 16] = [0.93, 0.66, 0.5, 0.39, 0.29, 0.2, 0.12, 0.04, -0.04, -0.12, -0.2, -0.29, -0.39, -0.5, -0.66, -0.93];
        let soft = sh.blur > 0.5;
        let depths = if soft { &DEPTHS[..] } else { &[0.0][..] };
        let mut color = rgba(color, fade);
        let (all, step) = (f32::from(color[3]) / 255.0, 1.0 / depths.len() as f32);
        if color[3] == 0 || at[2] <= 0.0 || at[3] <= 0.0 {
            return;
        }
        for (n, depth) in depths.iter().enumerate() {
            // So much more of the color that all rings up to this one make an even step.
            let (before, now) = (all * step * n as f32, all * step * (n + 1) as f32);
            color[3] = ((1.0 - (1.0 - now) / (1.0 - before)) * 255.0).round().clamp(0.0, 255.0) as u8;
            let d = sh.spread + depth * sh.blur;
            let width = [d + sh.y, d - sh.x, d - sh.y, d + sh.x].map(|n| n.max(0.0));
            if width == [0.0; 4] {
                continue;
            }
            self.items.push(if width[0] + width[2] >= at[3] || width[1] + width[3] >= at[2] {
                Item::Round { at, radius, color }
            } else {
                Item::Ring { at, radius, width, color }
            });
        }
    }

    /// The line around a control that no page gave another one, which is thinner than the room that it has, and the arrow of
    /// a list. Whether that is all of its border.
    fn control(&mut self, f: &Frag, s: &Style, at: Rect, r: [f32; 4], fade: f32) -> bool {
        let Some(e) = self.tree[f.id].node.and_then(|n| self.doc.el(n)) else { return false };
        if s.plain {
            return false;
        }
        if e.is(a::SELECT) && !breener_layout::is_list(e) {
            let (x, y) = (at[0] + at[2] - s.border_width[1] - 9.0, at[1] + at[3] / 2.0);
            let points = vec![(x, y - 2.5), (x + 1.0, y - 3.5), (x + 4.0, y - 0.5), (x + 7.0, y - 3.5), (x + 8.0, y - 2.5), (x + 4.0, y + 1.5)];
            let points = points.into_iter().map(|(x, y)| (x - 1.0, y + 1.0)).collect();
            self.items.push(Item::Shape { points, color: rgba(s.color, fade) });
        }
        let own = [breener_css::Color::Is(Rgba([118, 118, 118, 255])), breener_css::Color::Is(Rgba([118, 118, 118, 77]))];
        let thin = f.border == [2.0; 4] && matches!(s.border_style, [BorderStyle::Inset | BorderStyle::Outset, ..]) && own.iter().any(|c| s.border_color.iter().all(|b| b == c));
        if thin {
            self.items.push(Item::Ring { at, radius: r, width: [1.0; 4], color: rgba(s.border_color[0].with(s.color), fade) });
        }
        thin
    }
    /// The background, the shadow, and the border of a box.
    fn decorate(&mut self, f: &Frag, x: f32, y: f32, env: &Env) {
        let s = self.style(f.id);
        if !matches!(f.piece, Piece::Box) {
            return;
        }
        if s.visibility == Visibility::Visible && !(s.display == Display::Cell && s.empty_cells == EmptyCells::Hide && s.border_collapse == BorderCollapse::Separate && f.children.is_empty()) {
            // The border of a box with a legend goes through the middle of that.
            let down = f.notch.as_ref().map_or(0.0, |n| n[0]);
            let at = self.snapped(x, y + down, f.w, f.h - down);
            let mut r = self.radii(s, f.w, f.h);
            if matches!(self.tree[f.id].kind, Kind::Inline) {
                if !f.ends.0 {
                    (r[0], r[3]) = (0.0, 0.0);
                }
                if !f.ends.1 {
                    (r[1], r[2]) = (0.0, 0.0);
                }
            }
            for sh in s.shadows.iter().rev().filter(|sh| !sh.inset) {
                let color = rgba(sh.color.with(s.color), env.fade);
                let at = [at[0] + sh.x - sh.spread, at[1] + sh.y - sh.spread, at[2] + 2.0 * sh.spread, at[3] + 2.0 * sh.spread];
                if color[3] == 0 || at[2] <= 0.0 || at[3] <= 0.0 {
                    continue;
                }
                let radius = (r[0] + if r[0] > 0.0 { sh.spread } else { 0.0 }).max(0.0);
                let item = if sh.blur > 0.5 {
                    Item::Shadow { at, radius, blur: sh.blur, color }
                } else if radius > 0.0 {
                    Item::Round { at, radius: [radius; 4], color }
                } else {
                    Item::Rect { at, color }
                };
                if s.bg_color.with(s.color).alpha() == 255 {
                    self.items.push(item);
                    continue;
                }
                // A box that can be looked through shows nothing of its own shadow.
                let far = sh.blur + 1.0;
                let (x0, y0, x1, y1) = (at[0] - far, at[1] - far, at[0] + at[2] + far, at[1] + at[3] + far);
                let own = self.snapped(x, y, f.w, f.h);
                let (bx, by) = (own[0] + own[2], own[1] + own[3]);
                for part in [[x0, y0, x1 - x0, own[1] - y0], [x0, by, x1 - x0, y1 - by], [x0, own[1], own[0] - x0, own[3]], [bx, own[1], x1 - bx, own[3]]] {
                    if part[2] > far.fract() && part[3] > 0.0 && meets(part, at, sh.blur) {
                        self.inside(&[Layer::Clip { at: part, radius: [0.0; 4] }], |p| p.items.push(item.clone()));
                    }
                }
            }
            let masked = s.mask_image.iter().any(|i| *i != Image::None);
            if masked {
                // A mask over a color is how pages draw their icons. Nothing is seen before it is there.
                let bg = s.bg_color.with(s.color).faded(env.fade);
                if bg.alpha() > 0 {
                    let own = Style {
                        bg_image: s.mask_image.clone(), bg_x: s.mask_x.clone(), bg_y: s.mask_y.clone(), bg_size: s.mask_size.clone(), bg_repeat: s.mask_repeat.clone(),
                        bg_origin: Rc::new([BoxPart::Border]), bg_clip: Rc::new([BoxPart::Border]), ..s.clone()
                    };
                    self.tint = Some(bg);
                    self.pictures(&own, at, at, [0.0; 4], [0.0; 4], env);
                    self.tint = None;
                }
            } else if matches!(s.display, Display::Row | Display::RowGroup | Display::HeaderGroup | Display::FooterGroup) {
                if s.bg_color.with(s.color).alpha() > 0 || s.bg_image.iter().any(|i| *i != Image::None) {
                    let mut cells = Vec::new();
                    self.cells(f, x, y, &mut cells);
                    self.behind(s, at, &cells, env);
                }
            } else if self.root_look != Some(f.id) {
                let bg = s.bg_color.with(s.color);
                let clip = s.bg_clip.last().copied().unwrap_or(BoxPart::Border);
                if bg.alpha() > 0 && clip != BoxPart::Text && f.edges.is_none() {
                    let b = self.part(f, at, clip);
                    let inset = b[0] - at[0];
                    let r = r.map(|n| (n - inset).max(0.0));
                    let color = rgba(bg, env.fade);
                    if r == [0.0; 4] { self.rect(b, bg, env.fade) } else if b[2] > 0.0 && b[3] > 0.0 { self.items.push(Item::Round { at: b, radius: r, color }) }
                } else if bg.alpha() > 0 && clip != BoxPart::Text {
                    self.rect(at, bg, env.fade);
                }
                if s.bg_image.iter().any(|i| *i != Image::None) && clip != BoxPart::Text {
                    let pad = self.part(f, at, BoxPart::Padding);
                    self.pictures(s, at, pad, r, [f.padding[0], f.padding[1], f.padding[2], f.padding[3]], env);
                }
            }
            for sh in s.shadows.iter().rev().filter(|sh| sh.inset) {
                let pad = self.part(f, at, BoxPart::Padding);
                let edge = [pad[1] - at[1], at[0] + at[2] - pad[0] - pad[2], at[1] + at[3] - pad[1] - pad[3], pad[0] - at[0]];
                let radius = [r[0] - edge[3].max(edge[0]), r[1] - edge[1].max(edge[0]), r[2] - edge[1].max(edge[2]), r[3] - edge[3].max(edge[2])].map(|n| n.max(0.0));
                self.inset(sh, pad, radius, sh.color.with(s.color), env.fade);
            }
            if let Some(n) = &f.notch {
                let (x0, x1, low) = (self.snap(x + n[1]), self.snap(x + n[2]), at[1] + self.snap(f.border[0]));
                let bottom = at[1] + at[3];
                for part in [[at[0], at[1], x0 - at[0], at[3]], [x1, at[1], at[0] + at[2] - x1, at[3]], [x0, low, x1 - x0, bottom - low]] {
                    if part[2] > 0.0 && part[3] > 0.0 {
                        self.inside(&[Layer::Clip { at: part, radius: [0.0; 4] }], |p| p.border(s, at, f.border, r, env.fade));
                    }
                }
            } else if f.edges.is_none() && !(s.control && self.control(f, s, at, r, env.fade)) {
                self.border(s, at, f.border, r, env.fade);
            }
            if s.outline_style != BorderStyle::None && s.outline_width > 0.0 {
                let d = s.outline_width + s.outline_offset;
                let around = [at[0] - d, at[1] - d, at[2] + 2.0 * d, at[3] + 2.0 * d];
                let own = Style { border_style: [s.outline_style; 4], border_color: [s.outline_color; 4], ..s.clone() };
                self.border(&own, around, [s.outline_width; 4], r.map(|n| if n > 0.0 { n + d } else { 0.0 }), env.fade);
            }
        }
        if self.tree[f.id].node.is_some_and(|n| matches!(self.doc.el(n), Some(e) if matches!(e.name, a::A | a::SUMMARY | a::LABEL))) {
            self.link(f.id, [x, y, f.w, f.h]);
        }
    }
    /// Where the cells of a table or of a part of it are.
    fn cells(&self, f: &Frag, x: f32, y: f32, out: &mut Vec<Rect>) {
        for c in f.children.iter().filter(|c| matches!(c.piece, Piece::Box)) {
            let (cx, cy) = (x + c.x + c.shift.0, y + c.y + c.shift.1);
            match self.style(c.id).display {
                Display::Cell => out.push(self.snapped(cx, cy, c.w, c.h)),
                Display::Row | Display::RowGroup | Display::HeaderGroup | Display::FooterGroup => self.cells(c, cx, cy, out),
                _ => {}
            }
        }
    }
    /// A picture whose first pixel is at FIRST, without the corners that the boxes around it round off.
    fn rounded(&self, art: Art, first: (f32, f32), area: Rect) -> Art {
        self.round.iter().fold(art, |art, (at, r)| {
            let corners = [(at[0], at[1]), (at[0] + at[2] - r[1], at[1]), (at[0] + at[2] - r[2], at[1] + at[3] - r[2]), (at[0], at[1] + at[3] - r[3])];
            let touched = corners.iter().zip(r).any(|(c, r)| *r > 0.0 && meets([c.0, c.1, *r, *r], area, 0.0));
            if !touched {
                return art;
            }
            let k = self.scale;
            Art::Cut(Box::new(art), [(at[0] - first.0) * k, (at[1] - first.1) * k, at[2] * k, at[3] * k], r.map(|r| r * k))
        })
    }

    /// The background of a row or a column, which is seen in its cells and not between them.
    fn behind(&mut self, s: &Style, at: Rect, cells: &[Rect], env: &Env) {
        let bg = s.bg_color.with(s.color);
        for &cell in cells {
            self.rect(cell, bg, env.fade);
        }
        if s.bg_image.iter().any(|i| *i != Image::None) {
            for &cell in cells {
                self.inside(&[Layer::Clip { at: cell, radius: [0.0; 4] }], |p| p.pictures(s, at, at, [0.0; 4], [0.0; 4], env));
            }
        }
    }

    fn part(&self, f: &Frag, at: Rect, which: BoxPart) -> Rect {
        let (b, p) = (f.border.map(|n| self.snap(n).max(if n > 0.0 { 1.0 / self.scale } else { 0.0 })), f.padding);
        let cut = |d: [f32; 4]| [at[0] + d[3], at[1] + d[0], at[2] - d[1] - d[3], at[3] - d[0] - d[2]];
        match which {
            BoxPart::Padding => cut(b),
            BoxPart::Content => cut([b[0] + p[0], b[1] + p[1], b[2] + p[2], b[3] + p[3]]),
            _ => at,
        }
    }

    /// The pictures of a background, the last one first. AT is the whole box, and PAD what is inside its border.
    fn pictures(&mut self, s: &Style, at: Rect, pad: Rect, radius: [f32; 4], padding: [f32; 4], env: &Env) {
        for (n, image) in s.bg_image.iter().enumerate().rev() {
            let art = match image {
                Image::None => continue,
                Image::Url(u) => Art::Url(u.clone()),
                Image::Gradient(g) => Art::Gradient(g.clone(), s.color, self.scale),
            };
            let plain = art.clone();
            let art = match self.tint {
                Some(c) => Art::Mask(Box::new(art), c),
                None => art,
            };
            let inner = [pad[0] + padding[3], pad[1] + padding[0], pad[2] - padding[1] - padding[3], pad[3] - padding[0] - padding[2]];
            let of = |p: BoxPart| match p { BoxPart::Padding => pad, BoxPart::Content => inner, _ => at };
            let origin = of(s.bg_origin[n % s.bg_origin.len()]);
            let clip = of(s.bg_clip[n % s.bg_clip.len()]);
            if origin[2] <= 0.0 || origin[3] <= 0.0 || clip[2] <= 0.0 || clip[3] <= 0.0 {
                continue;
            }
            let natural = match &plain {
                Art::Url(u) => match self.art.natural(u) {
                    Some(n) => n,
                    None => {
                        // Say that it is wanted.
                        self.art.number(&art, (0, 0), self.height(at[1]));
                        continue;
                    }
                },
                _ => Natural::default(),
            };
            let (w, h) = fit(&s.bg_size[n % s.bg_size.len()], &natural, (origin[2], origin[3]));
            let (rx, ry) = s.bg_repeat[n % s.bg_repeat.len()];
            let (mut w, mut h) = (w, h);
            if rx == Repeat::Round && w > 0.0 {
                w = origin[2] / (origin[2] / w).round().max(1.0);
            }
            if ry == Repeat::Round && h > 0.0 {
                h = origin[3] / (origin[3] / h).round().max(1.0);
            }
            let (pw, ph) = ((w * self.scale).round().max(1.0), (h * self.scale).round().max(1.0));
            (w, h) = (pw / self.scale, ph / self.scale);
            let place = |l: &Len, room: f32, own: f32| l.of(Some(room - own)).unwrap_or(0.0);
            let x = origin[0] + place(&s.bg_x[n % s.bg_x.len()], origin[2], w);
            let y = origin[1] + place(&s.bg_y[n % s.bg_y.len()], origin[3], h);
            let mut area = clip;
            let gap = |r: Repeat, own: f32, room: f32| if r == Repeat::Space { let n = (room / own).floor(); if n > 1.0 { (room - n * own) / (n - 1.0) } else { 0.0 } } else { 0.0 };
            let step = (w + gap(rx, w, origin[2]), h + gap(ry, h, origin[3]));
            if rx == Repeat::No {
                let (x0, x1) = (x.max(area[0]), (x + w).min(area[0] + area[2]));
                (area[0], area[2]) = (x0, x1 - x0);
            }
            if ry == Repeat::No {
                let (y0, y1) = (y.max(area[1]), (y + h).min(area[1] + area[3]));
                (area[1], area[3]) = (y0, y1 - y0);
            }
            if area[2] <= 0.0 || area[3] <= 0.0 || env.fade < 0.05 {
                continue;
            }
            let first = (self.snap(x), self.snap(y));
            let layers = [Layer::Clip { at: clip, radius }];
            self.inside(if radius == [0.0; 4] { &[] } else { &layers }, |p| {
                // One that is seen once loses its corners, and a pattern keeps them.
                let once = area[0] + 0.5 >= first.0 && area[1] + 0.5 >= first.1 && area[0] + area[2] <= first.0 + w + 0.5 && area[1] + area[3] <= first.1 + h + 0.5;
                let art = if once { p.rounded(art, first, area) } else { art };
                p.place(&art, (pw, ph), area, [first.0, first.1, w, h], step, at[1]);
            });
        }
    }

    fn border(&mut self, s: &Style, at: Rect, width: [f32; 4], r: [f32; 4], fade: f32) {
        if width == [0.0; 4] {
            return;
        }
        let px = 1.0 / self.scale;
        let w = width.map(|n| if n > 0.0 { ((n * self.scale + 0.01).floor() / self.scale).max(px) } else { 0.0 });
        let colors = [0, 1, 2, 3].map(|n: usize| s.border_color[n].with(s.color));
        let there: Vec<usize> = (0..4).filter(|n| w[*n] > 0.0 && !matches!(s.border_style[*n], BorderStyle::None | BorderStyle::Hidden)).collect();
        let Some(&one) = there.first() else { return };
        let solid = there.iter().all(|n| s.border_style[*n] == BorderStyle::Solid);
        let same = there.iter().all(|n| colors[*n] == colors[one]);
        if r != [0.0; 4] && same && (solid || there.len() == 4) {
            let color = rgba(colors[one], fade);
            if color[3] > 0 {
                self.items.push(Item::Ring { at, radius: r, width: w, color });
            }
            return;
        }
        let [x, y, bw, bh] = at;
        // Sides of other colors meet at a slant. That is also how pages draw triangles.
        let lines = there.iter().all(|n| !matches!(s.border_style[*n], BorderStyle::Dotted | BorderStyle::Dashed));
        let slanted = there.len() > 1 && lines && (!same || !solid) && there.iter().any(|n| w[*n] * self.scale >= 2.0);
        if slanted {
            let round = [Layer::Clip { at, radius: r }];
            self.inside(if r == [0.0; 4] { &[] } else { &round }, |p| {
                // Each side has one strip or two, from a part of its width to another one.
                let strips = [0, 1, 2, 3].map(|n| p.strips(n, s.border_style[n], colors[n], w[n]));
                for k in 0..2 {
                    let of = |n: usize, inner: usize| if w[n] > 0.0 { strips[n][k].map_or(inner as f32 * w[n], |t| t.0[inner]) } else { 0.0 };
                    let ring = |inner: usize| {
                        let d = [0, 1, 2, 3].map(|n| of(n, inner));
                        [(x + d[3], y + d[0]), (x + bw - d[1], y + d[0]), (x + bw - d[1], y + bh - d[2]), (x + d[3], y + bh - d[2])]
                    };
                    let (o, i) = (ring(0), ring(1));
                    let whole = (0..4).all(|n| strips[n][k].is_some_and(|t| Some(t.1) == strips[0][k].map(|t| t.1)));
                    for n in 0..4 {
                        let Some((_, color)) = strips[n][k].filter(|t| t.1.alpha() > 0 && w[n] > 0.0) else { continue };
                        let m = (n + 1) % 4;
                        if whole {
                            // Nothing is seen of a slant between sides of one color.
                            p.rect(match n {
                                0 => [o[0].0, o[0].1, o[1].0 - o[0].0, i[0].1 - o[0].1],
                                1 => [i[1].0, i[1].1, o[1].0 - i[1].0, i[2].1 - i[1].1],
                                2 => [o[3].0, i[3].1, o[2].0 - o[3].0, o[3].1 - i[3].1],
                                _ => [o[0].0, i[0].1, i[0].0 - o[0].0, i[3].1 - i[0].1],
                            }, color, fade);
                        } else {
                            p.items.push(Item::Shape { points: vec![o[n], o[m], i[m], i[n]], color: rgba(color, fade) });
                        }
                    }
                }
            });
            return;
        }
        for n in there {
            let color = colors[n];
            if color.alpha() == 0 {
                continue;
            }
            let side = match n {
                0 => [x, y, bw, w[0]],
                2 => [x, y + bh - w[2], bw, w[2]],
                1 => [x + bw - w[1], y + w[0], w[1], bh - w[0] - w[2]],
                _ => [x, y + w[0], w[3], bh - w[0] - w[2]],
            };
            self.side(side, n, s.border_style[n], color, fade);
        }
    }
    /// What a side of a border is made of: strips from so far inside the outer edge to so far, and their colors.
    fn strips(&self, n: usize, style: BorderStyle, color: Rgba, w: f32) -> [Option<([f32; 2], Rgba)>; 2] {
        let first = n == 0 || n == 3;
        let (dark, light) = shades(color);
        let half = self.snap(w / 2.0).clamp(0.0, w);
        let third = self.snap(w / 3.0).max(1.0 / self.scale).min(w);
        match style {
            BorderStyle::None | BorderStyle::Hidden => [None, None],
            BorderStyle::Double if w * self.scale >= 3.0 => [Some(([0.0, third], color)), Some(([w - third, w], color))],
            BorderStyle::Groove | BorderStyle::Ridge => {
                let (a, b) = if first == (style == BorderStyle::Groove) { (dark, light) } else { (light, dark) };
                [Some(([0.0, half], a)), Some(([half, w], b))]
            }
            BorderStyle::Inset | BorderStyle::Outset => [Some(([0.0, w], if first == (style == BorderStyle::Inset) { dark } else { light })), None],
            _ => [Some(([0.0, w], color)), None],
        }
    }
    /// One side of a border as a strip.
    fn side(&mut self, at: Rect, n: usize, style: BorderStyle, color: Rgba, fade: f32) {
        let across = n % 2 == 0;
        let (dark, light) = shades(color);
        let first = n == 0 || n == 3;
        let split = |p: &mut Self, one: Rgba, two: Rgba, part: f32| {
            let (mut a, mut b) = (at, at);
            if across {
                let h = p.snap(at[3] * part).max(1.0 / p.scale);
                a[3] = h;
                (b[1], b[3]) = (at[1] + at[3] - h, h);
            } else {
                let w = p.snap(at[2] * part).max(1.0 / p.scale);
                a[2] = w;
                (b[0], b[2]) = (at[0] + at[2] - w, w);
            }
            p.rect(a, one, fade);
            p.rect(b, two, fade);
        };
        match style {
            BorderStyle::Dotted | BorderStyle::Dashed => {
                let (long, thick) = if across { (at[2], at[3]) } else { (at[3], at[2]) };
                let own = if style == BorderStyle::Dotted { thick } else { thick * 3.0 };
                let gap = if style == BorderStyle::Dotted { thick } else { thick * 2.0 };
                // As many as fit, with one at each end.
                let count = ((long + gap) / (own + gap)).round().clamp(1.0, 20_000.0);
                let step = if count > 1.0 { (long - own) / (count - 1.0) } else { 0.0 };
                for k in 0..count as usize {
                    let d = self.snap(k as f32 * step);
                    let r = if across { [at[0] + d, at[1], own, thick] } else { [at[0], at[1] + d, thick, own] };
                    if style == BorderStyle::Dotted && thick * self.scale >= 3.0 {
                        self.items.push(Item::Round { at: r, radius: [thick / 2.0; 4], color: rgba(color, fade) });
                    } else {
                        self.rect(r, color, fade);
                    }
                }
            }
            BorderStyle::Double => split(self, color, color, 1.0 / 3.0),
            BorderStyle::Groove => split(self, if first { dark } else { light }, if first { light } else { dark }, 0.5),
            BorderStyle::Ridge => split(self, if first { light } else { dark }, if first { dark } else { light }, 0.5),
            BorderStyle::Inset => self.rect(at, if first { dark } else { light }, fade),
            BorderStyle::Outset => self.rect(at, if first { light } else { dark }, fade),
            _ => self.rect(at, color, fade),
        }
    }

    /// The lines of a table whose borders are shared, over all of its cells.
    fn cell_edges(&mut self, f: &Frag, x: f32, y: f32, fade: f32) {
        for c in &f.children {
            let (cx, cy) = self.corner(c, x, y);
            if let Some(edges) = &c.edges {
                if self.style(c.id).visibility == Visibility::Visible {
                    self.edges(edges, [cx, cy, c.w, c.h], fade);
                }
            } else if self.style(c.id).display.is_table_part() {
                self.cell_edges(c, cx, cy, fade);
            }
        }
    }
    fn edges(&mut self, edges: &[Edge; 4], at: Rect, fade: f32) {
        let px = 1.0 / self.scale;
        let w = edges.map(|e| if e.width > 0.0 { self.snap(e.width).max(px) } else { 0.0 });
        let [x, y, bw, bh] = at;
        // The middle of each line is on the edge of the cell, and a corner belongs to both lines.
        let start = |middle: f32, w: f32| ((middle - w / 2.0) * self.scale + 0.49).floor() / self.scale;
        let (x0, x1, y0, y1) = (start(x, w[3]), start(x + bw, w[1]), start(y, w[0]), start(y + bh, w[2]));
        let strips = [[x0, y0, x1 + w[1] - x0, w[0]], [x1, y0, w[1], y1 + w[2] - y0], [x0, y1, x1 + w[1] - x0, w[2]], [x0, y0, w[3], y1 + w[2] - y0]];
        for n in 0..4 {
            if w[n] > 0.0 {
                self.side(strips[n], n, edges[n].style, edges[n].color, fade);
            }
        }
    }

    /// A picture, or what stands for something that is not shown yet.
    fn replaced(&mut self, f: &Frag, x: f32, y: f32, env: &Env) {
        let tree: &'a Tree = self.tree;
        let Kind::Replaced(r) = &tree[f.id].kind else { return };
        let s = self.style(f.id);
        if s.visibility != Visibility::Visible || !matches!(f.piece, Piece::Box) {
            return;
        }
        let (b, p) = (f.border, f.padding);
        let room = self.snapped(x + b[3] + p[3], y + b[0] + p[0], f.w - b[1] - b[3] - p[1] - p[3], f.h - b[0] - b[2] - p[0] - p[2]);
        if room[2] <= 0.0 || room[3] <= 0.0 {
            return;
        }
        let art = match &r.what {
            What::Image(u) if u.is_empty() => return,
            What::Image(u) => Art::Url(u.clone()),
            What::Svg(n) => Art::Svg(*n, tree[f.id].style.clone()),
            What::Frame { .. } => {
                // One that would show something says that it does not.
                let doc: &'a Document = self.doc;
                let has = |n: &str| tree[f.id].node.and_then(|k| doc.el(k)).is_some_and(|e| e.attr(breener_dom::Atom::new(n)).is_some_and(|v| !v.is_empty()));
                if has("src") || has("srcdoc") || has("data") {
                    self.rect(room, Rgba([128, 128, 128, 40]), env.fade);
                }
                return;
            }
            What::Check { round, on } => {
                let side = room[2].min(room[3]);
                let radius = [if *round { side / 2.0 } else { side / 5.0 }; 4];
                let off = tree[f.id].node.and_then(|n| self.doc.el(n)).is_some_and(|e| e.attr(a::DISABLED).is_some());
                let at = [room[0], room[1], side, side];
                if *on {
                    let color = if off { [118, 118, 118, 120] } else { ACCENT };
                    if *round {
                        let d = side * 0.23;
                        self.items.push(Item::Round { at, radius, color: [255; 4] });
                        self.items.push(Item::Ring { at, radius, width: [1.0; 4], color });
                        self.items.push(Item::Round { at: [at[0] + d, at[1] + d, side - 2.0 * d, side - 2.0 * d], radius: [side / 2.0 - d; 4], color });
                    } else {
                        self.items.push(Item::Round { at, radius, color });
                        let p = |x: f32, y: f32| (at[0] + side * x, at[1] + side * y);
                        self.items.push(Item::Shape { points: vec![p(0.18, 0.52), p(0.29, 0.41), p(0.42, 0.54), p(0.72, 0.22), p(0.83, 0.33), p(0.42, 0.76)], color: [255; 4] });
                    }
                } else {
                    self.items.push(Item::Round { at, radius, color: [255; 4] });
                    self.items.push(Item::Ring { at, radius, width: [1.0; 4], color: [118, 118, 118, if off { 120 } else { 255 }] });
                }
                return self.link(f.id, at);
            }
            What::Swatch(color) => {
                self.rect(room, *color, env.fade);
                return;
            }
            What::Dot(kind) => {
                let (d, color) = (room[3], rgba(s.color, env.fade));
                let at = [room[0], room[1], d, d];
                // The middle of the line of a circle is at the edge of its room.
                let round = [at[0] - 0.5, at[1] - 0.5, d + 1.0, d + 1.0];
                match kind {
                    Dot::Disc => self.items.push(Item::Round { at, radius: [d / 2.0; 4], color }),
                    Dot::Circle => self.items.push(Item::Ring { at: round, radius: [d / 2.0 + 0.5; 4], width: [1.0; 4], color }),
                    Dot::Square => self.rect(at, s.color, env.fade),
                }
                return;
            }
            What::Turn { open } => {
                let [x, y, w, h] = room;
                let points = if *open { vec![(x, y), (x + w, y), (x + w / 2.0, y + h)] } else { vec![(x, y), (x + w, y + h / 2.0), (x, y + h)] };
                self.items.push(Item::Shape { points, color: rgba(s.color, env.fade) });
                return;
            }
            What::Bar(part) => {
                let high = room[3].min(8.0);
                let at = [room[0], room[1] + (room[3] - high) / 2.0, room[2], high];
                self.items.push(Item::Round { at, radius: [high / 2.0; 4], color: [239, 239, 239, 255] });
                self.items.push(Item::Ring { at, radius: [high / 2.0; 4], width: [1.0; 4], color: [178, 178, 178, 255] });
                if *part > 0.0 {
                    self.items.push(Item::Round { at: [at[0], at[1], at[2] * part, high], radius: [high / 2.0; 4], color: ACCENT });
                }
                if tree[f.id].node.is_some_and(|n| self.doc.is(n, a::INPUT)) {
                    let d = room[3].min(16.0);
                    self.items.push(Item::Round { at: [room[0] + (room[2] - d) * part, room[1] + (room[3] - d) / 2.0, d, d], radius: [d / 2.0; 4], color: ACCENT });
                }
                return;
            }
        };
        let (w, h) = (r.natural.width, r.natural.height);
        let fits = |way: fn(f32, f32) -> f32| match (w, h) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => { let k = way(room[2] / w, room[3] / h); (w * k, h * k) }
            _ => (room[2], room[3]),
        };
        let (iw, ih) = match s.object_fit {
            ObjectFit::Fill => (room[2], room[3]),
            ObjectFit::Contain => fits(f32::min),
            ObjectFit::Cover => fits(f32::max),
            ObjectFit::None => fits(|_, _| 1.0),
            ObjectFit::ScaleDown => fits(|a, b| a.min(b).min(1.0)),
        };
        let (pw, ph) = ((iw * self.scale).round().max(1.0), (ih * self.scale).round().max(1.0));
        let (px, py) = (s.object_position.0.or_zero(room[2] - iw), s.object_position.1.or_zero(room[3] - ih));
        {
            let first = [self.snap(room[0] + px), self.snap(room[1] + py), pw / self.scale, ph / self.scale];
            let (x0, y0) = (first[0].max(room[0]), first[1].max(room[1]));
            let area = [x0, y0, (first[0] + first[2]).min(room[0] + room[2]) - x0, (first[1] + first[3]).min(room[1] + room[3]) - y0];
            let radius = self.radii(s, f.w, f.h).map(|r| (r - b[0] - p[0]).max(0.0));
            let layers = [Layer::Clip { at: room, radius }];
            self.inside(if radius == [0.0; 4] { &[] } else { &layers }, |p| {
                let art = p.rounded(art, (first[0], first[1]), area);
                p.place(&art, (pw, ph), area, first, (first[2], first[3]), y);
            });
        }
        self.link(f.id, [x, y, f.w, f.h]);
    }
}

/// The size of a picture in a background (CSS Backgrounds 3, section 3.9).
fn fit(size: &BgSize, n: &Natural, (w, h): (f32, f32)) -> (f32, f32) {
    let ratio = n.ratio();
    let inside = |way: fn(f32, f32) -> f32| match ratio {
        Some(r) => { let own = way(w, h * r); (own, own / r) }
        None => (w, h),
    };
    match size {
        BgSize::Contain => inside(f32::min),
        BgSize::Cover => inside(f32::max),
        BgSize::Is(a, b) => match (a.of(Some(w)), b.of(Some(h))) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) => (a, ratio.map(|r| a / r).or(n.height).unwrap_or(h)),
            (None, Some(b)) => (ratio.map(|r| b * r).or(n.width).unwrap_or(w), b),
            (None, None) => match (n.width, n.height) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) => (a, ratio.map_or(h, |r| a / r)),
                (None, Some(b)) => (ratio.map_or(w, |r| b * r), b),
                (None, None) => inside(f32::min),
            },
        },
    }
}
