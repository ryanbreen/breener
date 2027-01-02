//! Which font draws which character, and how wide it is there. A font comes as bytes from whoever may open files.

use crate::vary::{letters, vary, Want};
use crate::woff::{build, Table};
use crate::system::Like;
use crate::{color, kerned, system, Letters};
use breener_css::style::{Family, Script};
use breener_css::{FontFace, NamedForms, Style};
use libfont::Font;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// A font as it is drawn: its number, and what is made by hand because the family has no such font.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct Face {
    /// 0 is a font of the system like any other.
    pub number: u16,
    pub bold: bool,
    pub slant: bool,
}
/// How far a line of a font goes above and below its base, in CSS pixels.
fn font_advance(font: &Font, c: char) -> f32 {
    f32::from(font.advance_units(font.glyph_for(c as u32)))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    pub gap: f32,
    /// The height of an x.
    pub x: f32,
}

/// Where the pen has to be for a mark on a letter: which character of its text it is, and the place from the start of the
/// text and from its base.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pinned {
    pub at: u32,
    pub x: f32,
    pub y: f32,
}

/// What a style asks of fonts.
#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub families: Rc<[Family]>,
    pub weight: u16,
    /// What the page sets on the axis of a font itself, whatever weight the font was named for.
    pub axis: Option<u16>,
    pub italic: bool,
    pub size: f32,
    pub script: Script,
}
impl Spec {
    pub fn of(s: &Style) -> Self {
        Self { families: s.font_family.clone(), weight: s.font_weight, axis: s.axis_weight, italic: s.italic, size: s.font_size, script: s.script }
    }
}

struct Web {
    family: String,
    weight: (u16, u16),
    italic: bool,
    ranges: Vec<(u32, u32)>,
    number: u16,
    /// Which rule of the page it came from.
    rule: usize,
    /// What it is made from for each weight, and whether also for each size.
    axes: Option<Axes>,
}
type Axes = (Vec<Table>, Vec<(u32, u16)>, bool);
/// More fonts than this are not made from those of a page that have axes.
const MOST_MADE: usize = 256;
/// How large the fonts are together that a page brings, and those that are made of them. The window holds them too.
const MOST_BYTES: usize = 48 << 20;
/// The fonts for one kind of text, in the order in which they are asked for a character.
struct Chain {
    /// Each with the characters that it is for, if the page says so.
    faces: Vec<(Face, Rc<[(u32, u32)]>)>,
    known: RefCell<HashMap<char, Face>>,
}
struct Sized {
    /// Advances and glyphs of the first 128 characters. A negative advance is not read yet.
    ascii: [(f32, u16); 128],
}

/// The number of the font that has pictures for characters. Nobody reads it as a whole.
pub const COLOR: u16 = u16::MAX;

/// Put what a page says of a font's size and lines into it.
fn adjusted(tables: &mut [Table], adjust: f32, lines: [Option<f32>; 3]) -> Option<()> {
    system::lines(tables, lines)?;
    let head = tables.iter_mut().find(|t| &t.0 == b"head")?;
    let em = f32::from(u16::from_be_bytes(head.1.get(18..20)?.try_into().ok()?));
    let em = (em / adjust).round().clamp(16.0, 16384.0) as u16;
    head.1.get_mut(18..20)?.copy_from_slice(&em.to_be_bytes());
    Some(())
}

/// A font of a page with all that is known of it at once. Any thread can make it.
pub struct Ready {
    bytes: Vec<u8>,
    font: Font,
    forms: Option<crate::Forms>,
    axes: Option<Axes>,
}
impl Ready {
    /// From a file, and what its rule says of its size and its lines.
    pub fn of(bytes: &[u8], adjust: f32, lines: [Option<f32>; 3]) -> Option<Self> {
        let mut tables = system::alone(bytes, 0, |t| system::kept(t) || matches!(t, b"fvar" | b"avar" | b"gvar" | b"GSUB"))?;
        if tables.iter().any(|t| &t.0 == b"CFF ") {
            tables = crate::cff::convert(tables, |_| true)?;
        }
        adjusted(&mut tables, adjust, lines)?;
        let had: Vec<[u8; 4]> = tables.iter().map(|t| t.0).collect();
        let has = |name: &[u8; 4]| had.contains(name);
        // Every letter, and the other forms that the font has of some.
        let shapes = tables.iter().position(|t| &t.0 == b"GSUB").map(|n| tables.remove(n).1);
        let axes = has(b"fvar") && has(b"gvar");
        let mut all = if axes || shapes.is_some() { letters(&tables, (0x20..0x3_0000).chain(0xf_0000..0xf_2000)) } else { None };
        let forms = shapes.as_ref().zip(all.as_mut()).and_then(|(b, all)| crate::forms::read(b, all));
        if let (Some(_), Some(all)) = (&forms, &all) {
            tables.iter_mut().filter(|t| &t.0 == b"cmap").for_each(|t| t.1 = crate::vary::cmap(all));
        }
        let axes = (has(b"fvar") && has(b"gvar")).then(|| {
            let sizes = tables.iter().any(|t| &t.0 == b"fvar" && t.1.windows(4).any(|w| w == b"opsz"));
            all.map(|l| (tables.clone(), l, sizes))
        }).flatten();
        let (bytes, font) = whole(tables)?;
        Some(Self { bytes, font, forms, axes })
    }
}
fn whole(tables: Vec<Table>) -> Option<(Vec<u8>, Font)> {
    let bytes = kerned(&build(tables.into_iter().filter(|t| system::kept(&t.0)).collect())?).into_owned();
    let font = Font::parse(&bytes).ok()?;
    Some((bytes, font))
}

/// What is asked of a font of the system.
pub enum Ask<'a> {
    /// What it takes to measure a text.
    Measure,
    /// The same with the lines of these letters, and maybe of more.
    Letters(&'a str),
    All,
    /// So many bytes of its file from some place on.
    Part(u32, u32),
}
/// Gives a font by its number.
type Load = Box<dyn Fn(usize, Ask) -> Option<Vec<u8>>>;
/// The weight asked for, and what the page sets on the axis itself.
type Weight = (u16, Option<u16>);
type ChainKey = (Vec<String>, Weight, bool, Script);
pub struct Fonts {
    load: Load,
    /// The fonts that were asked for, by number. Those that the page brought come behind those of the system.
    known: RefCell<HashMap<u16, Option<Rc<Font>>>>,
    /// Those of the system of which the lines are known too, and of which letters.
    drawn: RefCell<HashMap<u16, (Letters, Option<Rc<Font>>)>>,
    color: OnceCell<Option<color::Color>>,
    web: RefCell<Vec<Web>>,
    /// Those that were made from one of a page with axes: from which, for which weight, and for which size in quarters of
    /// a pixel, or 0 for one that is the same for all.
    made: RefCell<HashMap<(u16, u16, u16), u16>>,
    origin: RefCell<HashMap<u16, (u16, u16)>>,
    /// Fonts that whoever draws does not have yet.
    fresh: RefCell<Vec<(u16, Vec<u8>)>>,
    /// The forms of letters that the fonts of the page offer.
    forms: RefCell<HashMap<u16, Rc<crate::Forms>>>,
    formulas: RefCell<HashMap<u16, Rc<crate::Formula>>>,
    named: RefCell<Vec<NamedForms>>,
    last: Cell<usize>,
    /// The bytes of the fonts of the page.
    held: Cell<usize>,
    chains: RefCell<HashMap<ChainKey, Rc<Chain>>>,
    /// The same by the address of a list of families, which nearly all elements share.
    near: RefCell<HashMap<(*const Family, Weight, bool, Script), (Rc<[Family]>, Rc<Chain>)>>,
    sized: RefCell<HashMap<(u16, i32), Box<Sized>>>,
    metrics: RefCell<HashMap<(u16, u32), Metrics>>,
    /// Pixels of the screen in one of CSS. Text is measured at the size at which it is drawn.
    scale: f32,
}

impl Fonts {
    /// LOAD gives the bytes of a font of the system by its number in the catalog.
    pub fn new(scale: f32, load: Load) -> Self {
        Self {
            load,
            known: RefCell::default(),
            drawn: RefCell::default(),
            color: OnceCell::new(),
            web: RefCell::default(),
            made: RefCell::default(),
            origin: RefCell::default(),
            fresh: RefCell::default(),
            forms: RefCell::default(),
            formulas: RefCell::default(),
            named: RefCell::default(),
            last: Cell::new(system::COUNT),
            held: Cell::new(0),
            chains: RefCell::default(),
            near: RefCell::default(),
            sized: RefCell::default(),
            metrics: RefCell::default(),
            scale,
        }
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }
    /// Measure for another size of the screen's pixels from now on.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
        self.metrics.borrow_mut().clear();
    }
    /// Take a font that the page brought, made ready for this rule.
    pub fn take(&self, face: &FontFace, rule: usize, font: Ready) -> Option<()> {
        let number = self.number(font.bytes, font.font)?;
        if let Some(f) = font.forms {
            self.forms.borrow_mut().insert(number, Rc::new(f));
        }
        self.web.borrow_mut().push(Web { family: face.family.to_lowercase(), weight: face.weight, italic: face.italic, ranges: face.ranges.clone(), number, axes: font.axes, rule });
        self.chains.borrow_mut().clear();
        self.near.borrow_mut().clear();
        Some(())
    }
    /// Give a font the next number.
    fn keep(&self, tables: Vec<Table>) -> Option<u16> {
        let (bytes, font) = whole(tables)?;
        self.number(bytes, font)
    }
    fn number(&self, bytes: Vec<u8>, font: Font) -> Option<u16> {
        let all = self.held.get() + bytes.len();
        if all > MOST_BYTES {
            return None;
        }
        let number = u16::try_from(self.last.get()).ok().filter(|n| *n != COLOR)?;
        self.last.set(self.last.get() + 1);
        self.held.set(all);
        self.known.borrow_mut().insert(number, Some(Rc::new(font)));
        self.fresh.borrow_mut().push((number, bytes));
        Some(number)
    }
    /// The names that the sheets of the page have for other forms of letters.
    pub fn set_named(&self, all: Vec<NamedForms>) {
        *self.named.borrow_mut() = all;
    }
    /// The features of a font that are behind the names in a style.
    pub fn named(&self, s: &Style) -> Vec<([u8; 4], u16)> {
        let named = self.named.borrow();
        let ours = |f: &str| s.font_family.iter().any(|own| matches!(own, Family::Name(n) if n.eq_ignore_ascii_case(f)));
        s.alternates.iter().filter_map(|(kind, name)| named.iter().rev().find(|n| n.kind == *kind && n.name == *name && ours(&n.family)).map(|n| kind.features(&n.numbers))).flatten().collect()
    }
    pub fn forms(&self, f: Face) -> Option<Rc<crate::Forms>> {
        self.forms.borrow().get(&f.number).cloned()
    }
    /// The fonts that came since this was asked last, for whoever draws with them.
    pub fn fresh(&self) -> Vec<(u16, Vec<u8>)> {
        self.fresh.take()
    }
    /// The font for a weight and a size out of one that has axes for them.
    fn made(&self, web: u16, weight: u16, size: f32) -> u16 {
        let all = self.web.borrow();
        let Some((tables, letters, sizes)) = all.iter().find(|w| w.number == web).and_then(|w| w.axes.as_ref()) else { return web };
        let quarter = if *sizes { (size.clamp(1.0, 400.0) * 4.0).round() as u16 } else { 0 };
        let key = (web, weight, quarter);
        if let Some(n) = self.made.borrow().get(&key) {
            return *n;
        }
        let full = self.made.borrow().len() >= MOST_MADE;
        let want = Want { weight: weight.into(), size: f32::from(quarter) / 4.0 };
        let number = if full { None } else { vary(tables.clone(), want, letters, None).and_then(|t| self.keep(t)) }.unwrap_or(web);
        let forms = self.forms.borrow().get(&web).cloned();
        if let Some(f) = forms {
            self.forms.borrow_mut().insert(number, f);
        }
        self.made.borrow_mut().insert(key, number);
        if *sizes {
            self.origin.borrow_mut().insert(number, (web, weight));
        }
        number
    }
    fn sized(&self, f: Face, size: f32) -> Face {
        let origin = self.origin.borrow().get(&f.number).copied();
        Face { number: origin.map_or_else(|| system::sized(f.number, size), |(web, weight)| self.made(web, weight, size)), ..f }
    }
    /// The number of a font of the system by its name, for `local()`.
    pub fn local(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        let (family, bold) = name.strip_suffix(" bold").map_or((&*name, false), |f| (f, true));
        let face = self.system(family, if bold { 700 } else { 400 }, false, 16.0)?;
        (face.bold, face.slant).eq(&(false, false)).then_some(face.number.into())
    }

    /// The bytes of a font of the system, for a page that names one as its own.
    pub fn bytes(&self, number: u16) -> Option<Vec<u8>> {
        (self.load)(number.into(), Ask::All)
    }
    /// A font to measure with. One of the system has no lines of its letters.
    pub fn font(&self, number: u16) -> Option<Rc<Font>> {
        if let Some(f) = self.known.borrow().get(&number) {
            return f.clone();
        }
        let font = (self.load)(number.into(), Ask::Measure).and_then(|b| Font::parse(&b).ok()).map(Rc::new);
        self.known.borrow_mut().insert(number, font.clone());
        font
    }
    /// The same font with the lines of the letters of a text.
    pub fn drawn(&self, number: u16, text: &str) -> Option<Rc<Font>> {
        if usize::from(number) >= system::COUNT {
            return self.font(number);
        }
        let mut all = self.drawn.borrow_mut();
        let (known, font) = all.entry(number).or_default();
        if font.is_none() || text.chars().any(|c| !known.has(c as u32)) {
            known.join(&Letters::usual());
            known.join(&Letters::around(text));
            *font = (self.load)(number.into(), Ask::Letters(&known.iter().collect::<String>())).and_then(|b| Font::parse(&b).ok()).map(Rc::new);
        }
        font.clone()
    }

    /// The member of a family that is nearest to what is asked, with the rest made by hand.
    fn system(&self, family: &str, weight: u16, italic: bool, size: f32) -> Option<Face> {
        let family = system::SAME.iter().find(|(own, _)| *own == family).map_or(family, |s| s.1);
        // Lighter ones first for a light text, and heavier ones for a bold one. One of usual weight has its own order.
        let far = |w: u16| match (weight, w) {
            (_, 0) => (0, 0),
            (400..=500, _) if (weight..=500).contains(&w) => (0, w - weight),
            (400..=500, _) if w < weight => (1, weight - w),
            (0..400, _) if w > weight => (1, w - weight),
            (501.., _) if w < weight => (1, weight - w),
            _ => (if (400..=500).contains(&weight) { 2 } else { 0 }, w.abs_diff(weight)),
        };
        let mut all = system::members(family);
        all.sort_by_key(|m| (m.2 != italic, far(m.1)));
        all.into_iter().filter(|m| italic || !m.2).find_map(|(number, own, leans)| {
            let number = if own == 0 { system::weighted(number, weight) } else { number };
            self.font(system::sized(number, size))?;
            Some(Face { number, bold: weight >= 600 && (1..600).contains(&own), slant: italic && !leans })
        })
    }

    fn chain(&self, spec: &Spec) -> Rc<Chain> {
        let near = (spec.families.as_ptr(), (spec.weight, spec.axis), spec.italic, spec.script);
        let [serif, sans] = system::plain(spec.script);
        if let Some((_, c)) = self.near.borrow().get(&near) {
            return c.clone();
        }
        let names: Vec<String> = spec.families.iter().map(|f| match f {
            Family::Name(n) => n.to_lowercase(),
            Family::Serif => serif.into(),
            Family::Fantasy => system::FANTASY.into(),
            Family::System => system::SYSTEM.into(),
            Family::Rounded => system::ROUNDED.into(),
            Family::SystemSerif => system::SYSTEM_SERIF.into(),
            Family::Code => system::CODE.into(),
            Family::Sans => sans.into(),
            Family::Mono => system::MONO.into(),
            Family::Cursive => system::CURSIVE.into(),
            Family::Math => system::MATH.into(),
        }).collect();
        let key = (names, (spec.weight, spec.axis), spec.italic, spec.script);
        let known = self.chains.borrow().get(&key).cloned();
        let chain = known.unwrap_or_else(|| {
            let mut faces: Vec<(Face, Rc<[(u32, u32)]>)> = Vec::new();
            for name in &key.0 {
                let web = self.web.borrow();
                let mut own: Vec<&Web> = web.iter().filter(|w| w.family == *name).collect();
                // The nearest weight and slant first, as CSS Fonts has it; each can hold other characters.
                let off = |w: &Web| {
                    let (low, high, want) = (w.weight.0, w.weight.1, spec.weight);
                    let far = if want < low { low - want } else { want.saturating_sub(high) };
                    // Thin letters become thinner first, and bold ones bolder. The usual ones first go up to 500.
                    let second = match want {
                        _ if far == 0 => 0,
                        400..=500 if high < want => 1,
                        400..=500 => if low > 500 { 2 } else { 0 },
                        501.. => u8::from(high < want),
                        _ => u8::from(low > want),
                    };
                    (w.italic != spec.italic, second, far)
                };
                // Of two rules for the same letters the later one has the word.
                own.sort_by_key(|w| (off(w), std::cmp::Reverse(w.rule)));
                let best = own.first().map(|w| off(w));
                for w in own.into_iter().filter(|w| Some(off(w)) == best) {
                    let face = Face { number: self.made(w.number, spec.axis.unwrap_or(spec.weight.clamp(w.weight.0, w.weight.1)), spec.size), bold: spec.weight >= 600 && w.weight.1 < 600, slant: spec.italic && !w.italic };
                    faces.push((face, w.ranges.clone().into()));
                }
                if best.is_none() {
                    faces.extend(self.system(name, spec.weight, spec.italic, spec.size).map(|f| (f, Rc::from([]))));
                }
            }
            if faces.is_empty() || faces.iter().all(|f| !f.1.is_empty()) {
                faces.extend(self.system(serif, spec.weight, spec.italic, spec.size).map(|f| (f, Rc::from([]))));
            }
            Rc::new(Chain { faces, known: RefCell::default() })
        });
        self.chains.borrow_mut().insert(key, chain.clone());
        self.near.borrow_mut().insert(near, (spec.families.clone(), chain.clone()));
        chain
    }

    fn colored(&self) -> Option<&color::Color> {
        self.color.get_or_init(|| color::Color::open(&|from, len| (self.load)(COLOR.into(), Ask::Part(from, len)))).as_ref()
    }
    pub fn has_picture(&self, c: char) -> bool {
        self.colored().is_some_and(|f| f.has(c))
    }
    /// How large the pictures of a text in this size are.
    pub fn picture_size(size: f32) -> f32 {
        color::Color::drawn(size)
    }
    /// The picture of a character that no letter can show, as a file.
    pub fn picture(&self, c: char) -> Option<Rc<[u8]>> {
        self.colored()?.picture(c, &|from, len| (self.load)(COLOR.into(), Ask::Part(from, len)))
    }

    fn has(&self, face: Face, c: char, size: f32) -> bool {
        self.font(self.sized(face, size).number).is_some_and(|f| f.glyph_for(c as u32) != 0)
    }

    /// What a font says of formulas, or what is usual.
    pub fn formula(&self, face: Face) -> Rc<crate::Formula> {
        if let Some(f) = self.formulas.borrow().get(&face.number) {
            return f.clone();
        }
        let f = Rc::new((self.load)(face.number.into(), Ask::Measure).and_then(|b| crate::made::formula(&b)).unwrap_or_default());
        self.formulas.borrow_mut().insert(face.number, f.clone());
        f
    }
    /// Whether a font has a character.
    pub fn holds(&self, face: Face, c: char) -> bool {
        self.font(face.number).is_some_and(|f| f.glyph_for(c as u32) != 0)
    }

    /// The font that gives a line its height: the first one that is there. None if the system has no font at all.
    pub fn first(&self, spec: &Spec) -> Option<Face> {
        let chain = self.chain(spec);
        let space = |f: &&(Face, Rc<[(u32, u32)]>)| f.1.is_empty() || f.1.iter().any(|r| r.0 <= 32 && r.1 >= 32);
        chain.faces.iter().find(space).or(chain.faces.first()).map(|f| self.sized(f.0, spec.size))
    }
    /// The font for a character.
    pub fn face(&self, spec: &Spec, c: char) -> Option<Face> {
        let chain = self.chain(spec);
        let sized = |f: Face| self.sized(f, spec.size);
        if let Some(&f) = chain.known.borrow().get(&c) {
            return Some(sized(f));
        }
        let inside = |r: &[(u32, u32)]| r.is_empty() || r.iter().any(|r| r.0 <= c as u32 && c as u32 <= r.1);
        let own = chain.faces.iter().find(|(f, r)| inside(r) && self.has(*f, c, spec.size)).map(|f| f.0);
        // A sign of a font of pictures is nowhere else, and the page has it before that font came. Looking for it would read
        // all fonts there are. Only the last one of these, the sign of the maker, is in the fonts of the system.
        let own = own.or_else(|| chain.faces.first().filter(|_| ('\u{e000}'..'\u{f8ff}').contains(&c)).map(|f| f.0));
        let found = own.or_else(|| {
            // The first font that is there decides what the others are like.
            let like = spec.families.iter().find_map(|f| match f {
                Family::Serif | Family::SystemSerif | Family::Cursive => Some(Like::Serif),
                Family::Name(n) => system::like(&n.to_lowercase()),
                Family::System | Family::Rounded => Some(Like::System),
                Family::Mono | Family::Code => Some(Like::Mono),
                _ => Some(Like::Sans),
            }).unwrap_or(Like::Serif);
            let own = if spec.script == Script::Other { None } else { Some(system::plain(spec.script)[usize::from(like != Like::Serif)]) };
            own.iter().chain(system::first_for(c, like)).chain(system::FALLBACK).find_map(|f| self.system(f, spec.weight, spec.italic, spec.size).filter(|f| self.has(*f, c, spec.size)))
        }).or_else(|| {
            let is_picture = c as u32 >= 0x2000 && self.colored().is_some_and(|f| f.has(c));
            is_picture.then_some(Face { number: COLOR, ..Face::default() })
        }).or_else(|| chain.faces.first().map(|f| f.0))?;
        chain.known.borrow_mut().insert(c, found);
        Some(sized(found))
    }

    fn size26(&self, size: f32) -> Option<i32> {
        Font::size26(size * self.scale).ok()
    }

    /// The widths of characters that stand side by side in one font, each with the kerning before it, in CSS pixels.
    pub fn widths(&self, face: Face, size: f32, text: impl Iterator<Item = char>, mut each: impl FnMut(f32)) {
        if let Some(f) = (face.number == COLOR).then(|| self.colored()).flatten() {
            return text.for_each(|c| each(if f.has(c) { f.advance * color::Color::drawn(size) } else { 0.0 }));
        }
        let (Some(font), Some(size26)) = (self.font(face.number), self.size26(size)) else {
            return text.for_each(|_| each(0.0));
        };
        let mut table = self.sized.borrow_mut();
        let sized = table.entry((face.number, size26)).or_insert_with(|| Box::new(Sized { ascii: [(-1.0, 0); 128] }));
        let mut prev: Option<u16> = None;
        // Widths are not rounded: a line of a hundred letters would be off by a part of a pixel that decides where it breaks.
        let unit = size / f32::from(font.units_per_em().max(1));
        for c in text {
            if crate::is_invisible(c) {
                each(0.0);
                continue;
            }
            let (advance, glyph) = match sized.ascii.get(c as usize) {
                Some(&(w, g)) if w >= 0.0 => (w, g),
                known => {
                    let g = font.glyph_for(c as u32);
                    let w = f32::from(font.advance_units(g)) * unit;
                    if known.is_some() {
                        sized.ascii[c as usize] = (w, g);
                    }
                    (w, g)
                }
            };
            if crate::is_loose(c) {
                each(0.0);
                continue;
            }
            let kern = prev.map_or(0.0, |p| font.kern_units(p, glyph) as f32 * unit);
            each(advance + kern);
            prev = Some(glyph);
        }
    }
    /// Where the marks of a text go whose letters stand side by side with this much room added behind each. They go in the
    /// middle over or under the ink of their letter, and over each other.
    pub fn pinned(&self, face: Face, size: f32, spacing: f32, text: &str) -> Vec<Pinned> {
        let mut out = Vec::new();
        let Some(font) = text.chars().any(crate::is_loose).then(|| self.drawn(face.number, text)).flatten() else { return out };
        let mut wide = Vec::new();
        self.widths(face, size, text.chars(), |w| wide.push(w));
        let px = size / f32::from(font.units_per_em().max(1));
        let ink = |c: char| {
            let m = font.glyph_metrics(font.glyph_for(c as u32)).ok().filter(|m| m.x_max > m.x_min)?;
            Some([m.x_min, m.x_max, m.y_min, m.y_max].map(|n| f32::from(n) * px))
        };
        let high = self.metrics(face, size).x;
        // The pen behind what came so far, and the ink of the last letter with its marks.
        let (mut pen, mut under) = (0.0, None);
        for ((n, c), w) in text.chars().enumerate().zip(wide) {
            if !crate::is_loose(c) {
                under = ink(c).map(|[x0, x1, y0, y1]| [pen + w + x0 - font_advance(&font, c) * px, pen + w + x1 - font_advance(&font, c) * px, y0.min(0.0), y1]);
                pen += w + spacing;
                continue;
            }
            let (Some(b), Some(m)) = (under.as_mut(), ink(c)) else { continue };
            let side = matches!(c, '\u{315}' | '\u{31a}' | '\u{31b}' | '\u{358}');
            let x = if side { b[1] - m[0] } else { (b[0] + b[1] - m[0] - m[1]) / 2.0 };
            let mut y = 0.0;
            if m[2] + m[3] > 1.6 * high && !side {
                let gap = (m[2] - high).clamp(0.0, size * 0.1);
                y = (b[3] + gap - m[2]).max(high - size);
                b[3] = m[3] + y;
            } else if m[3] < high * 0.2 {
                y = b[2] - (-m[3]).clamp(0.0, size * 0.1) - m[3];
                b[2] = m[2] + y;
            }
            out.push(Pinned { at: n as u32, x, y: -y });
        }
        out
    }
    pub fn width(&self, face: Face, size: f32, text: &str) -> f32 {
        let mut sum = 0.0;
        self.widths(face, size, text.chars(), |w| sum += w);
        sum
    }

    pub fn metrics(&self, face: Face, size: f32) -> Metrics {
        let key = (face.number, size.to_bits());
        if let Some(m) = self.metrics.borrow().get(&key) {
            return *m;
        }
        let picture = (face.number == COLOR).then(|| self.colored()).flatten().map(|f| {
            let size = color::Color::drawn(size);
            Metrics { ascent: (f.tall.0 * size).round(), descent: (f.tall.1 * size).round(), gap: 0.0, x: size / 2.0 }
        });
        let m = match self.font(face.number).filter(|_| picture.is_none()) {
            Some(font) => {
                let m = font.metrics(size);
                let top = font.glyph_metrics(font.glyph_for('x' as u32)).map_or(0, |g| g.y_max);
                let x = if top > 0 { f32::from(top) * size / f32::from(font.units_per_em()) } else { size / 2.0 };
                let (mut ascent, descent) = (m.ascender.round(), (-m.descender).round());
                if system::is_higher(face.number) {
                    ascent += ((ascent + descent) * 0.15).round();
                }
                Metrics { ascent, descent, gap: m.line_gap.max(0.0).round(), x }
            }
            None => picture.unwrap_or(Metrics { ascent: size * 0.8, descent: size * 0.2, gap: 0.0, x: size / 2.0 }),
        };
        self.metrics.borrow_mut().insert(key, m);
        m
    }
    /// What `ex`, `ch`, and a `normal` line are, as parts of the font's size.
    pub fn units(&self, s: &Style) -> (f32, f32, f32) {
        let Some(face) = self.first(&Spec::of(s)) else { return (0.5, 0.5, 1.2) };
        let m = self.metrics(face, 100.0);
        // As wide as it will be in a line, or a box for eight letters has room for seven.
        let zero = self.width(face, s.font_size.max(1.0), "0") / s.font_size.max(1.0);
        let own = self.metrics(face, s.font_size);
        (m.x / 100.0, zero, (own.ascent + own.descent + own.gap) / s.font_size.max(0.01))
    }
}

