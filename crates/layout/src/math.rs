//! Formulas (MathML Core). Each box of a formula is as tall as its ink, and its base is the line that letters stand
//! on. How far things are apart, and the larger forms of signs, come from the font.

use crate::operators::ENTRIES;
use crate::tree::{BoxId, Child, Kind};
use crate::{Frag, Layout, Out, Piece, Space, Text};
use breener_css::style::Display;
use breener_text::{At, Face, Formula, Spec};
use std::rc::Rc;

/// What a box of a formula does with those in it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Row,
    Token,
    Op,
    Space,
    Fraction,
    Root,
    /// What stands low and high behind the base.
    Scripts(bool, bool),
    /// What stands under and over it.
    Limits(bool, bool),
    Many,
    /// The border between what stands behind and before the base, in `mmultiscripts`.
    Before,
    Padded,
}
#[derive(Clone, Debug)]
pub struct Math {
    pub part: Part,
    /// How much smaller than the letters around the formula.
    pub scale: f32,
    /// Whether it has a line for itself, with room for large signs.
    pub tall: bool,
    pub text: Vec<char>,
    pub attrs: Vec<(&'static str, Box<str>)>,
}
/// The attributes that matter here.
pub const ATTRS: [&str; 18] = [
    "lspace", "rspace", "stretchy", "symmetric", "largeop", "movablelimits", "minsize", "maxsize", "form", "accent", "accentunder", "linethickness",
    "width", "height", "depth", "voffset", "mathvariant", "notation",
];
impl Math {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| &*a.1)
    }
    fn yes(&self, name: &str) -> Option<bool> {
        self.attr(name).and_then(|v| if v.eq_ignore_ascii_case("true") { Some(true) } else if v.eq_ignore_ascii_case("false") { Some(false) } else { None })
    }
}

/// How far an operator is asked to reach: above and below the line, or from side to side.
#[derive(Clone, Copy, Default)]
struct Want {
    up: Option<(f32, f32)>,
    across: Option<f32>,
}
#[derive(Clone, Copy)]
struct Op {
    before: f32,
    after: f32,
    stretchy: bool,
    symmetric: bool,
    large: bool,
    movable: bool,
}

/// The height of a small letter.
const SMALL: f32 = 0.45;
/// The line of a fraction, or over a root.
pub const LINE: char = '\u{2500}';
pub const ROOT: char = '\u{221a}';
/// Signs that grow in height.
const TALL: &str = "()[]{}|\u{2016}\u{2223}\u{2225}\u{2308}\u{2309}\u{230a}\u{230b}\u{2329}\u{232a}\u{27e8}\u{27e9}/\\";
/// Signs that grow in width.
const WIDE: &str = "^_~\u{af}\u{2c6}\u{2c7}\u{2c9}\u{2cd}\u{2dc}\u{302}\u{303}\u{304}\u{305}\u{30c}\u{332}\u{203e}\u{20d6}\u{20d7}\u{2190}\u{2192}\u{2194}\u{21a6}\u{21d0}\u{21d2}\u{21d4}\u{21bc}\u{21c0}\u{27f5}\u{27f6}\u{27f7}\u{27f8}\u{27f9}\u{27fa}\u{27fc}\u{23b4}\u{23b5}\u{23dc}\u{23dd}\u{23de}\u{23df}";

fn is_integral(c: char) -> bool {
    matches!(c, '\u{222b}'..='\u{2233}' | '\u{2a0b}'..='\u{2a1c}')
}

/// The category of an operator by figure 25 of MathML Core. FORM is 0 between two things, 1 before one, and 2 behind.
fn category(c: char, form: u16) -> Option<u16> {
    let n = c as u32;
    match (c, form) {
        ('\u{320}'..='\u{3ff}', _) => return None,
        ('|' | '\u{223c}', 0) => return Some(16),
        (',' | ':' | ';', 0) => return Some(17),
        ('\u{2145}' | '\u{2146}' | '\u{2202}' | '\u{221a}'..='\u{221c}', 1) => return Some(18),
        _ => {}
    }
    let key = match n {
        0..=0x3ff => n as u16,
        0x2000..=0x2bff => (n - 0x1c00) as u16,
        _ => return None,
    } + form * 0x1000;
    ENTRIES.iter().find(|(a, b)| a & 0x3fff <= key && key <= b & 0x3fff).map(|(a, _)| a >> 12)
}

/// The slanted letter of mathematics for a letter (MathML Core, appendix C.2).
fn slanted(c: char) -> Option<char> {
    let at = |from: u32, first: char| char::from_u32(from + c as u32 - first as u32);
    match c {
        'h' => Some('\u{210e}'),
        'A'..='Z' => at(0x1d434, 'A'),
        'a'..='z' => at(0x1d44e, 'a'),
        '\u{131}' => Some('\u{1d6a4}'),
        '\u{237}' => Some('\u{1d6a5}'),
        '\u{391}'..='\u{3a9}' if c != '\u{3a2}' => at(0x1d6e2, '\u{391}'),
        '\u{2207}' => Some('\u{1d6fb}'),
        '\u{3b1}'..='\u{3c9}' => at(0x1d6fc, '\u{3b1}'),
        '\u{2202}' => Some('\u{1d715}'),
        '\u{3f5}' => Some('\u{1d716}'),
        '\u{3d1}' => Some('\u{1d717}'),
        '\u{3f0}' => Some('\u{1d718}'),
        '\u{3d5}' => Some('\u{1d719}'),
        '\u{3f1}' => Some('\u{1d71a}'),
        '\u{3d6}' => Some('\u{1d71b}'),
        _ => None,
    }
}
fn is_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '\u{391}'..='\u{3c9}' | '\u{3d1}' | '\u{3d5}' | '\u{3d6}' | '\u{3f0}' | '\u{3f1}' | '\u{3f5}' | '\u{131}' | '\u{237}' | '\u{2202}')
}

impl Layout<'_> {
    fn part(&self, id: BoxId) -> Option<&Math> {
        match &self.tree[id].kind {
            Kind::Math(m) => Some(m),
            _ => None,
        }
    }
    fn kids(&self, id: BoxId) -> impl Iterator<Item = BoxId> + '_ {
        self.tree[id].children.iter().filter_map(|c| if let Child::Block(b) = c { Some(*b) } else { None })
    }
    /// The font of a formula, and what it says of formulas.
    fn says(&self, id: BoxId) -> (Face, Rc<Formula>) {
        let face = self.fonts.first(&Spec::of(self.style(id))).unwrap_or_default();
        (face, self.fonts.formula(face))
    }
    /// A glyph of the font of a formula, as the sign of a character. The answer has how far it leans.
    fn glyph(&self, id: BoxId, c: char, glyph: u16, size: f32) -> Option<(Frag, f32)> {
        let (face, says) = self.says(id);
        let font = self.fonts.drawn(face.number, Formula::sign(glyph).encode_utf8(&mut [0; 4]))?;
        let g = font.glyph_metrics(glyph).ok()?;
        let unit = size / f32::from(font.units_per_em().max(1));
        let (up, down, w) = (f32::from(g.y_max) * unit, -f32::from(g.y_min) * unit, f32::from(g.advance) * unit);
        let m = self.fonts.metrics(face, size);
        let shown = String::from(Formula::sign(glyph));
        let mut f = Frag::new(id, Piece::Text(Text { shown: shown.into(), says: Some(String::from(c).into()), face, size, spacing: 0.0, pinned: Vec::new(), blank: false, sign: false }));
        (f.y, f.w, f.h, f.base) = (up - m.ascent, w, m.ascent + m.descent, Some(m.ascent));
        Some((boxed(id, vec![f], w, up, down), says.lean(glyph).unwrap_or(0.0) * size))
    }
    /// The same of the smallest form of a character that is so high. None if the font has none.
    fn taller(&self, id: BoxId, c: char, size: f32, least: f32) -> Option<(Frag, f32)> {
        let (face, says) = self.says(id);
        let plain = self.fonts.font(face.number)?.glyph_for(c as u32);
        self.glyph(id, c, says.taller(plain, least / size.max(0.01))?, size)
    }
    /// The size of the letters.
    fn em(&self, id: BoxId) -> f32 {
        self.style(id).font_size * self.part(id).map_or(1.0, |m| m.scale)
    }
    fn length(&self, id: BoxId, text: Option<&str>, whole: f32) -> Option<f32> {
        let text = text?.trim();
        let end = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(text.len());
        let n: f32 = text[..end].parse().ok()?;
        let em = self.em(id);
        let one = match text[end..].trim() {
            "em" => em,
            "ex" => em * SMALL,
            "px" => 1.0,
            "%" => whole / 100.0,
            "" => if n == 0.0 { 0.0 } else { whole },
            "pt" => 96.0 / 72.0,
            "pc" => 16.0,
            "in" => 96.0,
            "cm" => 96.0 / 2.54,
            "mm" => 9.6 / 2.54,
            _ => return None,
        };
        Some((n * one).clamp(-100_000.0, 100_000.0))
    }

    /// The operator that decides how a box stands beside its neighbors, if it is one with something around it.
    fn core(&self, id: BoxId) -> Option<BoxId> {
        let mut id = id;
        loop {
            match self.part(id)?.part {
                Part::Op => return Some(id),
                Part::Row | Part::Padded => {
                    let mut own = self.kids(id).filter(|k| !self.is_space(*k));
                    id = own.next()?;
                    if own.next().is_some() {
                        return None;
                    }
                }
                Part::Scripts(..) | Part::Limits(..) | Part::Fraction | Part::Many => id = self.kids(id).next()?,
                _ => return None,
            }
        }
    }
    fn is_space(&self, id: BoxId) -> bool {
        self.part(id).is_some_and(|m| m.part == Part::Space)
    }
    fn op(&self, id: BoxId, form: u16) -> Op {
        let Some(m) = self.part(id) else { return Op { before: 0.0, after: 0.0, stretchy: false, symmetric: false, large: false, movable: false } };
        let own = match m.attr("form") {
            Some("infix") => Some(0),
            Some("prefix") => Some(1),
            Some("postfix") => Some(2),
            _ => None,
        };
        let form = own.unwrap_or(form);
        let found = match m.text[..] {
            [c] | [c, '\u{338}' | '\u{20d2}'] => category(c, form).or_else(|| [0, 2, 1].iter().filter(|_| own.is_none()).find_map(|f| category(c, *f))),
            ['|', '|'] => category('\u{2016}', form),
            ['!', '!'] | ['+', '+'] | ['-', '-'] => Some(2),
            _ => None,
        };
        let em = self.em(id);
        let (a, b) = match found {
            None | Some(0 | 16) => (5.0, 5.0),
            Some(4) => (4.0, 4.0),
            Some(8 | 9 | 13) => (3.0, 3.0),
            Some(17) => (0.0, 3.0),
            Some(18) => (3.0, 0.0),
            _ => (0.0, 0.0),
        };
        let (a, b) = (a * em / 18.0, b * em / 18.0);
        Op {
            before: self.length(id, m.attr("lspace"), a).unwrap_or(a),
            after: self.length(id, m.attr("rspace"), b).unwrap_or(b),
            stretchy: m.yes("stretchy").unwrap_or(matches!(found, Some(0 | 5 | 6 | 10))),
            symmetric: m.yes("symmetric").unwrap_or(matches!(found, Some(5 | 6 | 9 | 13))),
            large: m.yes("largeop").unwrap_or(matches!(found, Some(9 | 13))),
            movable: m.yes("movablelimits").unwrap_or(found == Some(13)),
        }
    }
    /// The form of an operator that stands alone.
    fn alone_op(&self, id: BoxId) -> Op {
        self.op(id, 1)
    }

    /// A whole formula.
    pub(crate) fn math(&self, id: BoxId, space: &Space, out: &mut Out) -> Frag {
        let mut f = self.formula(id, Want::default(), 1, out).0;
        // The line around it needs a place inside the box.
        let base = f.base.unwrap_or(f.h);
        if base > f.h {
            f.h = base;
        }
        if self.style(id).display == Display::Math {
            let (border, padding) = self.edges(id, space.w);
            let s = self.style(id);
            let around = border[1] + border[3] + padding[1] + padding[3];
            let margins = s.margin[1].of(Some(space.w)).unwrap_or(0.0) + s.margin[3].of(Some(space.w)).unwrap_or(0.0);
            let room = space.fixed.0.or_else(|| Self::outer(s, s.width.of(Some(space.w)), around)).unwrap_or(if space.shrink || !space.w.is_finite() { f.w } else { space.w - margins });
            let free = room - f.w;
            if free > 0.0 {
                f.children.iter_mut().for_each(|c| c.x += free / 2.0);
            }
            f.w = room.max(0.0);
        }
        f
    }
    /// How wide it is.
    pub(crate) fn math_width(&self, id: BoxId) -> f32 {
        self.formula(id, Want::default(), 1, &mut Out::new()).0.w
    }

    /// A box and how far its ink leans over its right side. FORM is that of an operator.
    fn formula(&self, id: BoxId, want: Want, form: u16, out: &mut Out) -> (Frag, f32) {
        let above = self.tree[id].parent;
        let axis = || self.says(above).1.at(At::Axis) * self.em(above);
        let Some(m) = self.part(id) else {
            // A table stands with its middle on the line of fractions.
            let mut f = self.alone(id, &Space::shrink(100_000.0, None), out);
            f.base = Some(f.h / 2.0 + axis());
            return (f, 0.0);
        };
        if self.depth.get() > crate::DEEPEST {
            return (Frag::new(id, Piece::Box), 0.0);
        }
        self.depth.set(self.depth.get() + 1);
        let (mut f, lean) = match m.part {
            Part::Row => self.row(id, want, out),
            Part::Token => self.token(id, m, self.em(id)),
            Part::Op => self.sign(id, m, want, form),
            Part::Space | Part::Before => {
                let get = |name| self.length(id, m.attr(name), 0.0).unwrap_or(0.0);
                (boxed(id, Vec::new(), get("width"), get("height"), get("depth")), 0.0)
            }
            Part::Fraction => self.fraction(id, m, out),
            Part::Root => self.root(id, out),
            Part::Scripts(low, high) => self.scripts(id, low, high, want, form, out),
            Part::Limits(low, high) => {
                let movable = !m.tall && self.core(id).is_some_and(|c| self.alone_op(c).movable);
                if movable { self.scripts(id, low, high, want, form, out) } else { self.limits(id, m, low, high, want, form, out) }
            }
            Part::Many => self.many(id, want, form, out),
            Part::Padded => {
                let (f, lean) = self.row(id, want, out);
                let (up, down) = ends(&f);
                let size = |name, own: f32| match m.attr(name) {
                    Some(v) if v.trim_start().starts_with(['+', '-']) => own + self.length(id, Some(v), own).unwrap_or(0.0),
                    v => self.length(id, v, own).unwrap_or(own),
                };
                let mut g = boxed(id, f.children.into_vec(), size("width", f.w).max(0.0), size("height", up), size("depth", down));
                let (x, y) = (self.length(id, m.attr("lspace"), f.w).unwrap_or(0.0), self.length(id, m.attr("voffset"), up).unwrap_or(0.0));
                let lower = ends(&g).0 - up;
                g.children.iter_mut().for_each(|c| c.move_by(x, lower - y));
                (g, lean)
            }
        };
        self.depth.set(self.depth.get() - 1);
        let (border, padding) = self.edges(id, 0.0);
        let side = |n: usize| border[n] + padding[n];
        if (0..4).any(|n| side(n) > 0.0) {
            f.children.iter_mut().for_each(|c| c.move_by(side(3), side(0)));
            f.w += side(1) + side(3);
            f.h += side(0) + side(2);
            f.base = f.base.map(|b| b + side(0));
            (f.border, f.padding) = (border, padding);
        }
        (f, lean)
    }

    /// Things side by side. Signs that grow are as tall as the rest.
    fn row(&self, id: BoxId, want: Want, out: &mut Out) -> (Frag, f32) {
        let kids: Vec<BoxId> = self.kids(id).collect();
        let solid: Vec<usize> = (0..kids.len()).filter(|n| !self.is_space(kids[*n])).collect();
        let single = solid.len() == 1;
        let ops: Vec<Option<(Op, u16)>> = (0..kids.len()).map(|n| {
            let core = self.core(kids[n])?;
            let form = if single { 1 } else if solid.first() == Some(&n) { 1 } else if solid.last() == Some(&n) { 2 } else { 0 };
            Some((self.op(core, form), form))
        }).collect();
        let grows = |n: usize| ops[n].is_some_and(|o| o.0.stretchy) && self.core(kids[n]).and_then(|c| self.part(c)).is_some_and(|m| matches!(m.text[..], [c] if TALL.contains(c)));
        let mut frags: Vec<Option<(Frag, f32)>> = kids.iter().map(|_| None).collect();
        let mut reach: Option<(f32, f32)> = None;
        let mut join = |f: &Frag| {
            let (up, down) = ends(f);
            reach = Some(reach.map_or((up, down), |r: (f32, f32)| (r.0.max(up), r.1.max(down))));
        };
        for n in (0..kids.len()).filter(|n| !grows(*n)) {
            let f = self.formula(kids[n], if single { want } else { Want::default() }, ops[n].map_or(1, |o| o.1), out);
            if !self.is_space(kids[n]) || f.0.h > 0.0 {
                join(&f.0);
            }
            frags[n] = Some(f);
        }
        let up = if single { want.up } else { reach };
        for n in (0..kids.len()).filter(|n| grows(*n)) {
            let f = self.formula(kids[n], Want { up, across: None }, ops[n].map_or(1, |o| o.1), out);
            let (a, b) = ends(&f.0);
            reach = Some(reach.map_or((a, b), |r| (r.0.max(a), r.1.max(b))));
            frags[n] = Some(f);
        }
        let (up, down) = reach.unwrap_or((0.0, 0.0));
        let (mut x, mut lean) = (0.0f32, 0.0);
        let mut children = Vec::new();
        for (n, one) in frags.into_iter().enumerate() {
            let Some((mut f, own)) = one else { continue };
            let space = ops[n].filter(|_| !single).map_or((0.0, 0.0), |o| (o.0.before, o.0.after));
            x += space.0;
            f.move_by(x, up - ends(&f).0);
            x += f.w + space.1;
            if !self.is_space(kids[n]) {
                lean = own;
            }
            children.push(f);
        }
        (boxed(id, children, x.max(0.0), up, down), lean)
    }

    /// Characters in a line, in a size. The answer has their ink: up, down, and to the right of their end.
    fn letters(&self, id: BoxId, text: &[char], size: f32, slanted: Option<bool>, bold: bool) -> (Vec<Frag>, f32, f32, f32, f32) {
        let mut spec = Spec::of(self.style(id));
        spec.italic = slanted.unwrap_or(spec.italic);
        if bold {
            spec.weight = 700;
        }
        let (mut up, mut down, mut x, mut lean) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0.0, 0.0);
        let mut out: Vec<Frag> = Vec::new();
        for &c in text.iter().filter(|c| !matches!(c, '\u{2060}'..='\u{2064}')) {
            let Some(face) = self.fonts.face(&spec, c) else { continue };
            let c = if c == '-' && self.part(id).is_some_and(|m| m.part == Part::Op) { '\u{2212}' } else { c };
            let w = self.fonts.width(face, size, c.encode_utf8(&mut [0; 4]));
            let ink = self.fonts.drawn(face.number, c.encode_utf8(&mut [0; 4])).and_then(|f| {
                let g = f.glyph_metrics(f.glyph_for(c as u32)).ok()?;
                let unit = size / f32::from(f.units_per_em());
                Some((f32::from(g.y_max) * unit, -f32::from(g.y_min) * unit, (f32::from(g.x_max) - f32::from(g.advance)) * unit))
            });
            if let Some(ink) = ink.filter(|i| i.0 + i.1 > 0.0) {
                (up, down, lean) = (up.max(ink.0), down.max(ink.1), ink.2);
            }
            let m = self.fonts.metrics(face, size);
            match out.last_mut() {
                Some(Frag { piece: Piece::Text(t), w: own, .. }) if t.face == face => {
                    t.shown = format!("{}{c}", t.shown).into();
                    *own += w;
                }
                _ => {
                    let mut f = Frag::new(id, Piece::Text(Text { shown: String::from(c).into(), says: None, face, size, spacing: 0.0, pinned: Vec::new(), blank: false, sign: false }));
                    // From the line that the letters stand on, for now.
                    (f.x, f.y, f.w, f.h, f.base) = (x, -m.ascent, w, m.ascent + m.descent, Some(m.ascent));
                    out.push(f);
                }
            }
            x += w;
        }
        if up + down <= 0.0 || !up.is_finite() {
            (up, down) = (0.0, 0.0);
        }
        (out, x, up, down, lean.max(0.0))
    }
    fn token(&self, id: BoxId, m: &Math, size: f32) -> (Frag, f32) {
        // A letter alone is the slanted one that fonts for formulas have beside the letters of texts (MathML Core, section
        // 2.1.1).
        if let (None, Some(_), [c]) = (m.attr("mathvariant"), m.attr("slanted"), &m.text[..]) {
            if let Some(c) = slanted(*c).filter(|c| self.fonts.face(&Spec::of(self.style(id)), *c).is_some_and(|f| self.fonts.holds(f, *c))) {
                let (mut text, w, up, down, lean) = self.letters(id, &[c], size, None, false);
                text.iter_mut().for_each(|t| t.y += up);
                return (boxed(id, text, w, up, down), lean);
            }
        }
        let (slanted, bold) = match (m.attr("mathvariant"), &m.text[..]) {
            (Some("normal"), _) => (Some(false), false),
            (Some("bold"), _) => (Some(false), true),
            (Some("italic"), _) => (Some(true), false),
            (Some("bold-italic"), _) => (Some(true), true),
            (_, [c]) if m.attr("slanted").is_some() && is_letter(*c) => (Some(true), false),
            _ => (None, false),
        };
        let (mut text, w, up, down, lean) = self.letters(id, &m.text, size, slanted, bold);
        text.iter_mut().for_each(|t| t.y += up);
        (boxed(id, text, w, up, down), lean)
    }

    /// An operator, as large as it is asked to be.
    fn sign(&self, id: BoxId, m: &Math, want: Want, form: u16) -> (Frag, f32) {
        let em = self.em(id);
        let says = self.says(id).1;
        let axis = says.at(At::Axis) * em;
        let op = self.op(id, form);
        let [c] = m.text[..] else { return self.token(id, m, em) };
        let (plain, mut lean) = self.token(id, m, em);
        let (up, down) = ends(&plain);
        let thick = says.at(At::Rule) * em;
        if let (Some(w), true, true) = (want.across, op.stretchy, WIDE.contains(c)) {
            let high = match c {
                '^' | '\u{2c6}' | '\u{302}' | '\u{2c7}' | '\u{30c}' => 0.22,
                '~' | '\u{2dc}' | '\u{303}' => 0.18,
                '_' | '\u{af}' | '\u{2c9}' | '\u{2cd}' | '\u{304}' | '\u{305}' | '\u{332}' | '\u{203e}' => says.at(At::Rule),
                '\u{23dc}'..='\u{23df}' | '\u{23b4}' | '\u{23b5}' => 0.3,
                _ => 0.4,
            } * em;
            // An arrow in a line stands on the line of fractions.
            let low = if high > 0.35 * em { high / 2.0 - axis } else { 0.0 };
            return (self.grown(id, c, w.max(0.4 * em), high - low, low, thick), 0.0);
        }
        if op.large && m.tall {
            if let Some((f, lean)) = self.taller(id, c, em, says.tall * em) {
                return (raised(f, axis), lean);
            }
            let target = if is_integral(c) { 2.2 } else { 1.4 } * em;
            let (f, own) = self.token(id, m, em * (target / (up + down).max(0.1 * em)).clamp(1.0, 3.0));
            lean = if is_integral(c) { f.h * 0.16 } else { own.min(0.0) };
            // The middle of a large sign is on the line of fractions.
            return (raised(f, axis), lean);
        }
        if is_integral(c) {
            let lean = self.taller(id, c, em, 0.0).map_or((up + down) * 0.16, |v| v.1);
            return (raised(plain, axis), lean);
        }
        if op.stretchy && TALL.contains(c) {
            let least = self.length(id, m.attr("minsize"), up + down);
            let (mut a, mut b) = want.up.unwrap_or((up, down));
            if op.symmetric {
                let half = (a - axis).max(b + axis);
                (a, b) = (half + axis, half - axis);
            }
            let t = a + b;
            let fits = t.max(least.unwrap_or(0.0)).min(self.length(id, m.attr("maxsize"), up + down).unwrap_or(f32::INFINITY).max(least.unwrap_or(0.0)));
            let middle = (a - b) / 2.0;
            if fits > up + down {
                if let Some((f, _)) = self.taller(id, c, em, fits) {
                    return (raised(f, middle), 0.0);
                }
                let tall = fits / em;
                let w = em * match c {
                    '(' | ')' => 0.3 + 0.06 * tall,
                    '{' | '}' => 0.38 + 0.03 * tall,
                    '|' | '\u{2223}' => 0.24,
                    '\u{2016}' | '\u{2225}' => 0.4,
                    '/' | '\\' => 0.3 * tall,
                    '[' | ']' | '\u{2308}'..='\u{230b}' => 0.34,
                    _ => 0.3 + 0.05 * tall,
                }.min(0.8);
                return (self.grown(id, c, w, fits / 2.0 + middle, fits / 2.0 - middle, thick), 0.0);
            }
            return (if op.symmetric { raised(plain, axis) } else { plain }, 0.0);
        }
        (plain, lean)
    }
    fn grown(&self, id: BoxId, c: char, w: f32, up: f32, down: f32, thick: f32) -> Frag {
        let mut f = Frag::new(id, Piece::Shape { what: c, thick });
        (f.w, f.h) = (w, up + down);
        boxed(id, vec![f], w, up, down)
    }
    fn rule(&self, id: BoxId, x: f32, y: f32, w: f32, thick: f32) -> Frag {
        let mut f = Frag::new(id, Piece::Shape { what: LINE, thick });
        (f.x, f.y, f.w, f.h) = (x, y, w, thick);
        f
    }

    fn fraction(&self, id: BoxId, m: &Math, out: &mut Out) -> (Frag, f32) {
        let em = self.em(id);
        let kids: Vec<BoxId> = self.kids(id).take(2).collect();
        let [a, b] = kids[..] else { return self.row(id, Want::default(), out) };
        let (mut top, mut low) = (self.formula(a, Want::default(), 1, out).0, self.formula(b, Want::default(), 1, out).0);
        let says = self.says(id).1;
        let at = |short: At, tall: At| says.at(if m.tall { tall } else { short }) * em;
        let rule = says.at(At::Rule) * em;
        let thick = self.length(id, m.attr("linethickness"), rule).unwrap_or(rule).max(0.0);
        let px = 1.0 / self.fonts.scale();
        let line = if thick > 0.0 { thick.max(px) } else { 0.0 };
        let axis = says.at(At::Axis) * em;
        let w = top.w.max(low.w);
        let ((up1, down1), (up2, down2)) = (ends(&top), ends(&low));
        let (rise, fall) = if line > 0.0 {
            let (above, below) = (at(At::TopGap, At::TopGapTall), at(At::LowGap, At::LowGapTall));
            (at(At::TopUp, At::TopUpTall).max(axis + line / 2.0 + above + down1), at(At::LowDown, At::LowDownTall).max(line / 2.0 + below + up2 - axis))
        } else {
            let (r, f) = (at(At::StackTop, At::StackTopTall), at(At::StackBottom, At::StackBottomTall));
            let short = ((at(At::StackGap, At::StackGapTall) - (r - down1 - (up2 - f))) / 2.0).max(0.0);
            (r + short, f + short)
        };
        let up = (rise + up1).max(axis + line);
        // The rendering section of MathML Core gives it this much room at its sides.
        let side = 1.0;
        top.move_by(side + (w - top.w) / 2.0, up - rise - up1);
        low.move_by(side + (w - low.w) / 2.0, up + fall - up2);
        let mut children = vec![top, low];
        if line > 0.0 {
            children.push(self.rule(id, side, up - axis - line / 2.0, w, line));
        }
        (boxed(id, children, w + 2.0 * side, up, fall + down2), 0.0)
    }

    /// A root. The box in it that is not the last one is how often it is taken.
    fn root(&self, id: BoxId, out: &mut Out) -> (Frag, f32) {
        let em = self.em(id);
        let kids: Vec<BoxId> = self.kids(id).collect();
        let Some(&first) = kids.first() else { return (boxed(id, Vec::new(), 0.0, 0.0, 0.0), 0.0) };
        let mut inner = self.formula(first, Want::default(), 1, out).0;
        let (up, down) = ends(&inner);
        let says = self.says(id).1;
        let tall = self.part(id).is_some_and(|m| m.tall);
        let line = (says.at(At::RootRule) * em).max(1.0 / self.fonts.scale());
        let gap = says.at(if tall { At::RootGapTall } else { At::RootGap }) * em;
        let sign = self.taller(id, ROOT, em, up + down + gap + line);
        let top = up + gap + line;
        let (w, low) = match &sign {
            Some((f, _)) => (f.w, (f.h - top).max(down)),
            None => ((0.62 + 0.04 * (top + down) / em).min(0.95) * em, down),
        };
        let index = kids.get(1).map(|k| self.formula(*k, Want::default(), 1, out).0);
        // The index stands above the hook.
        let (mut before, mut high) = (0.0, top + says.at(At::RootExtra) * em);
        let mut children = Vec::new();
        if let Some(mut f) = index {
            let (first, last) = (says.at(At::BeforeDegree) * em, says.at(At::AfterDegree) * em);
            before = (first.max(0.0) + f.w + last.max(-f.w)).max(0.0);
            let bottom = -low + says.degree * (top + low);
            let (a, b) = ends(&f);
            high = high.max(bottom + a + b);
            f.move_by(first.max(0.0), high - bottom - a - b);
            children.push(f);
        }
        let mut hook = match sign {
            Some((f, _)) => f,
            None => Frag::new(id, Piece::Shape { what: ROOT, thick: line }),
        };
        (hook.x, hook.y, hook.w) = (before, high - top, w);
        if matches!(hook.piece, Piece::Shape { .. }) {
            hook.h = top + low;
        }
        children.push(hook);
        children.push(self.rule(id, before + w, high - top, inner.w, line));
        inner.move_by(before + w, high - ends(&inner).0);
        let whole = before + w + inner.w;
        children.push(inner);
        (boxed(id, children, whole, high, low), 0.0)
    }

    /// How far down and up what stands behind BASE goes.
    fn shifts(&self, id: BoxId, base: &Frag, letter: bool, low: Option<(f32, f32)>, high: Option<(f32, f32)>) -> (f32, f32) {
        let em = self.em(id);
        let (up, down) = ends(base);
        let says = self.says(id).1;
        let at = |what: At| says.at(what) * em;
        // What is high stands on letters at the height that the font asks for, and on a larger box near its top.
        let rise = if letter { 0.0 } else { up - at(At::SupDrop) };
        let mut sub = at(At::SubDown).max(down + at(At::SubDrop));
        let mut sup = at(At::SupUp).max(rise);
        if let Some((a, _)) = low {
            sub = sub.max(a - at(At::SubTopMost));
        }
        if let Some((_, b)) = high {
            sup = sup.max(b + at(At::SupBottomLeast));
        }
        if let (Some((a, _)), Some((_, b))) = (low, high) {
            let short = at(At::SubSupGap) - ((sup - b) - (a - sub));
            if short > 0.0 {
                let more = (at(At::SupBottomMost) - (sup - b)).clamp(0.0, short);
                sup += more;
                sub += short - more;
            }
        }
        (sub, sup)
    }
    fn is_letter(&self, id: BoxId) -> bool {
        match self.part(id) {
            Some(m) => match m.part {
                Part::Token => true,
                Part::Op => !m.tall || !self.alone_op(id).large,
                Part::Row => { let mut k = self.kids(id); matches!((k.next(), k.next()), (Some(one), None) if self.is_letter(one)) }
                _ => false,
            },
            None => false,
        }
    }
    fn scripts(&self, id: BoxId, has_low: bool, has_high: bool, want: Want, form: u16, out: &mut Out) -> (Frag, f32) {
        let em = self.em(id);
        let mut kids = self.kids(id);
        let Some(first) = kids.next() else { return (boxed(id, Vec::new(), 0.0, 0.0, 0.0), 0.0) };
        let (base, lean) = self.formula(first, want, form, out);
        let mut next = |is: bool, out: &mut Out| if is { kids.next().map(|k| self.formula(k, Want::default(), 1, out).0) } else { None };
        let (low, high) = (next(has_low, out), next(has_high, out));
        let (sub, sup) = self.shifts(id, &base, self.is_letter(first) && base.children.iter().all(|c| !matches!(c.piece, Piece::Shape { .. })), low.as_ref().map(ends), high.as_ref().map(ends));
        let integral = self.core(first).and_then(|c| self.part(c)).is_some_and(|m| matches!(m.text[..], [c] if is_integral(c)));
        // What is low moves in under a sign that leans, and what is high moves away from a letter that does.
        let (x1, x2) = if integral { (base.w - lean, base.w) } else { (base.w, base.w + lean) };
        let (up, down) = ends(&base);
        let after = self.says(id).1.at(At::AfterScript) * em;
        let (up, down) = (high.as_ref().map_or(up, |h| up.max(sup + ends(h).0)), low.as_ref().map_or(down, |l| down.max(sub + ends(l).1)));
        let mut w = base.w;
        let mut children = Vec::new();
        let mut put = |mut f: Frag, x: f32, line: f32| {
            f.move_by(x, up + line - ends(&f).0);
            w = w.max(x + f.w + if line != 0.0 { after } else { 0.0 });
            children.push(f);
        };
        put(base, 0.0, 0.0);

        if let Some(l) = low {
            put(l, x1, sub);
        }
        if let Some(h) = high {
            put(h, x2, -sup);
        }
        (boxed(id, children, w, up, down), 0.0)
    }

    /// `mmultiscripts`: pairs behind the base, and pairs before it.
    fn many(&self, id: BoxId, want: Want, form: u16, out: &mut Out) -> (Frag, f32) {
        let em = self.em(id);
        let kids: Vec<BoxId> = self.kids(id).collect();
        let Some(&first) = kids.first() else { return (boxed(id, Vec::new(), 0.0, 0.0, 0.0), 0.0) };
        let (base, _) = self.formula(first, want, form, out);
        let cut = kids.iter().position(|k| self.part(*k).is_some_and(|m| m.part == Part::Before)).unwrap_or(kids.len());
        let mut pairs = |list: &[BoxId]| -> Vec<Vec<Frag>> { list.chunks(2).map(|p| p.iter().map(|k| self.formula(*k, Want::default(), 1, out).0).collect()).collect() };
        let (behind, before) = (pairs(&kids[1..cut]), pairs(kids.get(cut + 1..).unwrap_or(&[])));
        let most = |n: usize| {
            let all = behind.iter().chain(&before).filter_map(|p| p.get(n)).filter(|f| f.w > 0.0).map(ends);
            all.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
        };
        let (low, high) = (most(0), most(1));
        let (sub, sup) = self.shifts(id, &base, self.is_letter(first), low, high);
        let (up, down) = ends(&base);
        let (up, down) = (high.map_or(up, |h| up.max(sup + h.0)), low.map_or(down, |l| down.max(sub + l.1)));
        let (mut x, mut children) = (0.0, Vec::new());
        let columns = |pairs: Vec<Vec<Frag>>, x: &mut f32, children: &mut Vec<Frag>, left: bool| {
            for pair in pairs {
                let w = pair.iter().map(|f| f.w).fold(0.0, f32::max);
                for (n, mut f) in pair.into_iter().enumerate() {
                    f.move_by(*x + if left { w - f.w } else { 0.0 }, up + if n == 0 { sub } else { -sup } - ends(&f).0);
                    children.push(f);
                }
                *x += w + self.says(id).1.at(At::AfterScript) * em;
            }
        };
        columns(before, &mut x, &mut children, true);
        let mut base = base;
        base.move_by(x, up - ends(&base).0);
        x += base.w;
        children.push(base);
        columns(behind, &mut x, &mut children, false);
        (boxed(id, children, x, up, down), 0.0)
    }

    fn limits(&self, id: BoxId, m: &Math, has_low: bool, has_high: bool, want: Want, form: u16, out: &mut Out) -> (Frag, f32) {
        let em = self.em(id);
        let kids: Vec<BoxId> = self.kids(id).collect();
        let Some(&first) = kids.first() else { return (boxed(id, Vec::new(), 0.0, 0.0, 0.0), 0.0) };
        let wide = |k: BoxId| self.core(k).is_some_and(|c| self.part(c).is_some_and(|m| matches!(m.text[..], [c] if WIDE.contains(c))) && (self.op(c, 2).stretchy || self.op(c, 0).stretchy));
        let others = [(has_low).then(|| kids.get(1)).flatten().copied(), (has_high).then(|| kids.get(1 + usize::from(has_low))).flatten().copied()];
        let mut ready = others.map(|k| k.filter(|k| !wide(*k)).map(|k| self.formula(k, Want::default(), 1, out).0));
        // An arrow is as long as what stands over it.
        let across = ready.iter().flatten().map(|f| f.w + 0.4 * em).reduce(f32::max).or(want.across);
        let (base, lean) = self.formula(first, if wide(first) { Want { across, up: None } } else { want }, form, out);
        for n in 0..2 {
            if let (None, Some(k)) = (&ready[n], others[n]) {
                ready[n] = Some(self.formula(k, Want { across: Some(base.w), up: None }, 2, out).0);
            }
        }
        let [low, high] = ready;
        let (up, down) = ends(&base);
        let w = [low.as_ref(), high.as_ref()].into_iter().flatten().map(|f| f.w).fold(base.w, f32::max);
        let near = |k: Option<BoxId>, name: &str| m.yes(name) == Some(true) || k.is_some_and(wide);
        let (mut top, mut bottom) = (up, down);
        let says = self.says(id).1;
        let at = |what: At| says.at(what) * em;
        let large = m.tall && self.core(first).is_some_and(|c| self.alone_op(c).large);
        let lean = if self.is_letter(first) || large { lean } else { 0.0 };
        let mut children = Vec::new();
        if let Some(mut f) = high {
            let (a, b) = ends(&f);
            let drawn = f.children.iter().any(|c| matches!(c.piece, Piece::Shape { .. }));
            let line = if drawn {
                up + 0.09 * em + b
            } else if near(others[1], "accent") {
                // It stands over a small letter as the font has it, and as much higher as the base is.
                up - up.min(at(At::AccentBase))
            } else if large {
                up + (at(At::UpperGap) + b).max(at(At::UpperRise))
            } else if wide(first) {
                up + (at(At::StretchGapAbove) + b).max(at(At::StretchTop) - up)
            } else {
                up + at(At::OverGap) + b
            };
            top = top.max(line + a + if large || drawn || near(others[1], "accent") { 0.0 } else { at(At::OverExtra) });
            f.move_by((w - f.w) / 2.0 + lean / 2.0, -line - a);
            children.push(f);
        }
        if let Some(mut f) = low {
            let (a, b) = ends(&f);
            let line = if large {
                down + (at(At::LowerGap) + a).max(at(At::LowerDrop))
            } else if wide(first) {
                down + (at(At::StretchGapBelow) + a).max(at(At::StretchBottom) - down)
            } else if near(others[0], "accentunder") {
                down + a
            } else {
                down + at(At::UnderGap) + a
            };
            bottom = bottom.max(line + b + if large || near(others[0], "accentunder") { 0.0 } else { at(At::UnderExtra) });
            f.move_by((w - f.w) / 2.0 - lean / 2.0, line - a);
            children.push(f);
        }
        let mut base = base;
        base.move_by((w - base.w) / 2.0, -up);
        children.insert(0, base);
        children.iter_mut().for_each(|c| c.y += top);
        (boxed(id, children, w, top, bottom), 0.0)
    }
}

/// How far a box goes up and down from its base.
fn ends(f: &Frag) -> (f32, f32) {
    let up = f.base.unwrap_or(f.h);
    (up, f.h - up)
}
fn boxed(id: BoxId, children: Vec<Frag>, w: f32, up: f32, down: f32) -> Frag {
    let mut f = Frag::new(id, Piece::Box);
    (f.w, f.h, f.base, f.children) = (w, (up + down).max(0.0), Some(up), children.into());
    f.last = f.base;
    f
}
/// Move the middle of a box to a height above the line.
fn raised(mut f: Frag, axis: f32) -> Frag {
    f.base = Some(f.h / 2.0 + axis);
    f.last = f.base;
    f
}
