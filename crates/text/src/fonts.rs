//! Which font draws which character, and how wide it is there. A font comes as bytes from whoever may open files.

use crate::{color, kerned};
use breener_css::style::Family;
use breener_css::{FontFace, Style};
use libfont::Font;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// A family of the system: its name in small letters and the files of its regular, bold, italic, and bold italic
/// fonts. An empty name is one that is not there.
type Entry = (&'static str, [&'static str; 4]);

/// The fonts that a page can have from the system, by the files that hold them.
pub mod catalog {
    use super::Entry;

    #[cfg(target_os = "macos")]
    mod own {
        use super::Entry;
        pub const FOLDERS: &[&str] = &["/System/Library/Fonts/Supplemental/", "/System/Library/Fonts/"];
        pub const FAMILIES: &[Entry] = &[
            ("times new roman", ["Times New Roman.ttf", "Times New Roman Bold.ttf", "Times New Roman Italic.ttf", "Times New Roman Bold Italic.ttf"]),
            ("arial", ["Arial.ttf", "Arial Bold.ttf", "Arial Italic.ttf", "Arial Bold Italic.ttf"]),
            ("monaco", ["Monaco.ttf", "", "", ""]),
            ("courier new", ["Courier New.ttf", "Courier New Bold.ttf", "Courier New Italic.ttf", "Courier New Bold Italic.ttf"]),
            ("georgia", ["Georgia.ttf", "Georgia Bold.ttf", "Georgia Italic.ttf", "Georgia Bold Italic.ttf"]),
            ("verdana", ["Verdana.ttf", "Verdana Bold.ttf", "Verdana Italic.ttf", "Verdana Bold Italic.ttf"]),
            ("trebuchet ms", ["Trebuchet MS.ttf", "Trebuchet MS Bold.ttf", "Trebuchet MS Italic.ttf", "Trebuchet MS Bold Italic.ttf"]),
            ("tahoma", ["Tahoma.ttf", "Tahoma Bold.ttf", "", ""]),
            ("arial narrow", ["Arial Narrow.ttf", "Arial Narrow Bold.ttf", "Arial Narrow Italic.ttf", "Arial Narrow Bold Italic.ttf"]),
            ("arial black", ["Arial Black.ttf", "", "", ""]),
            ("comic sans ms", ["Comic Sans MS.ttf", "Comic Sans MS Bold.ttf", "", ""]),
            ("impact", ["Impact.ttf", "", "", ""]),
            ("andale mono", ["Andale Mono.ttf", "", "", ""]),
            ("geneva", ["Geneva.ttf", "", "", ""]),
            ("sf pro text", ["SFNS.ttf", "", "SFNSItalic.ttf", ""]),
            ("new york", ["NewYork.ttf", "", "NewYorkItalic.ttf", ""]),
            ("sf mono", ["SFNSMono.ttf", "", "SFNSMonoItalic.ttf", ""]),
            ("stix two text", ["STIXTwoText.ttf", "", "STIXTwoText-Italic.ttf", ""]),
            ("apple chancery", ["Apple Chancery.ttf", "", "", ""]),
            ("symbol", ["Symbol.ttf", "", "", ""]),
            ("arial unicode ms", ["Arial Unicode.ttf", "", "", ""]),
            ("apple symbols", ["Apple Symbols.ttf", "", "", ""]),
            ("zapf dingbats", ["ZapfDingbats.ttf", "", "", ""]),
            ("sf hebrew", ["SFHebrew.ttf", "", "", ""]),
            ("applegothic", ["AppleGothic.ttf", "", "", ""]),
            ("sf armenian", ["SFArmenian.ttf", "", "", ""]),
            ("sf georgian", ["SFGeorgian.ttf", "", "", ""]),
            ("noto sans syriac", ["NotoSansSyriac-Regular.ttf", "", "", ""]),
            ("noto sans thaana", ["NotoSansThaana-Regular.ttf", "", "", ""]),
            ("noto sans mongolian", ["NotoSansMongolian-Regular.ttf", "", "", ""]),
            ("noto sans gothic", ["NotoSansGothic-Regular.ttf", "", "", ""]),
            ("noto sans coptic", ["NotoSansCoptic-Regular.ttf", "", "", ""]),
            ("noto sans egyptian hieroglyphs", ["NotoSansEgyptianHieroglyphs-Regular.ttf", "", "", ""]),
            ("noto sans cuneiform", ["NotoSansCuneiform-Regular.ttf", "", "", ""]),
            ("khmer sangam mn", ["Khmer Sangam MN.ttf", "", "", ""]),
            ("lao sangam mn", ["Lao Sangam MN.ttf", "", "", ""]),
            ("kokonor", ["Kokonor.ttf", "", "", ""]),
            ("gurmukhi mt", ["Gurmukhi.ttf", "", "", ""]),
            ("kefa", ["KefaIII.ttf", "", "", ""]),
        ];
        pub const SERIF: &str = "times new roman";
        pub const SANS: &str = "arial";
        pub const MONO: &str = "monaco";
        pub const CURSIVE: &str = "apple chancery";
        pub const MATH: &str = "stix two text";
        pub const PICTURES: &str = "/System/Library/Fonts/Apple Color Emoji.ttc";
        pub const FALLBACK: &[&str] = &[
            "arial", "arial unicode ms", "apple symbols", "zapf dingbats", "stix two text", "sf hebrew", "applegothic", "sf armenian", "sf georgian", "noto sans syriac",
            "noto sans thaana", "noto sans mongolian", "noto sans gothic", "noto sans coptic", "noto sans egyptian hieroglyphs", "noto sans cuneiform",
            "khmer sangam mn", "lao sangam mn", "kokonor", "gurmukhi mt", "kefa",
        ];
        pub const SAME: &[(&str, &str)] = &[
            ("times", "times new roman"), ("helvetica", "arial"), ("helvetica neue", "arial"), ("courier", "courier new"), ("menlo", "sf mono"),
            ("-apple-system", "sf pro text"), ("liberation sans", "arial"), ("liberation serif", "times new roman"),
        ];
    }
    #[cfg(not(target_os = "macos"))]
    mod own {
        use super::Entry;
        pub const FOLDERS: &[&str] = &["/usr/share/fonts/"];
        pub const FAMILIES: &[Entry] = &[
            ("noto serif", ["NotoSerif-Regular.ttf", "NotoSerif-Bold.ttf", "NotoSerif-Italic.ttf", "NotoSerif-BoldItalic.ttf"]),
            ("noto sans", ["NotoSans-Regular.ttf", "NotoSans-Bold.ttf", "NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf"]),
            ("dejavu sans mono", ["DejaVuSansMono.ttf", "DejaVuSansMono-Bold.ttf", "DejaVuSansMono-Oblique.ttf", "DejaVuSansMono-BoldOblique.ttf"]),
            ("dejavu sans", ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf", "DejaVuSans-Oblique.ttf", "DejaVuSans-BoldOblique.ttf"]),
            ("roboto", ["Roboto-Regular.ttf", "Roboto-Bold.ttf", "Roboto-Italic.ttf", ""]),
            ("merriweather", ["Merriweather-Regular.ttf", "", "", ""]),
            ("hack", ["Hack-Regular.ttf", "", "", ""]),
            ("noto sans cjk", ["NotoSansCJK-Regular.ttf", "", "", ""]),
            ("noto sans math", ["NotoSansMath-Regular.ttf", "", "", ""]),
        ];
        pub const SERIF: &str = "noto serif";
        pub const SANS: &str = "noto sans";
        pub const MONO: &str = "dejavu sans mono";
        pub const CURSIVE: &str = "noto serif";
        pub const MATH: &str = "noto sans math";
        pub const PICTURES: &str = "";
        pub const FALLBACK: &[&str] = &["noto sans", "dejavu sans", "noto serif", "noto sans cjk", "noto sans math", "dejavu sans mono", "roboto", "hack"];
        pub const SAME: &[(&str, &str)] = &[
            ("arial", "noto sans"), ("helvetica", "noto sans"), ("helvetica neue", "noto sans"), ("verdana", "dejavu sans"), ("times", "noto serif"),
            ("times new roman", "noto serif"), ("georgia", "merriweather"), ("courier", "dejavu sans mono"), ("courier new", "dejavu sans mono"),
            ("liberation sans", "noto sans"), ("liberation serif", "noto serif"),
        ];
    }
    pub(super) use own::*;

    /// How many fonts there are. Each has a number below this.
    pub const COUNT: usize = FAMILIES.len() * 4;
    /// The paths where the font with this number can be.
    pub fn paths(number: usize) -> Vec<String> {
        if number == usize::from(super::COLOR) {
            return vec![PICTURES.into()];
        }
        let file = FAMILIES.get(number / 4).map_or("", |f| f.1[number % 4]);
        if file.is_empty() { Vec::new() } else { FOLDERS.iter().map(|d| format!("{d}{file}")).collect() }
    }
}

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
    pub italic: bool,
}
impl Spec {
    pub fn of(s: &Style) -> Self {
        Self { families: s.font_family.clone(), weight: s.font_weight, italic: s.italic }
    }
}

enum Slot {
    Unread,
    Missing,
    Font(Rc<Font>),
}
struct Web {
    family: String,
    weight: (u16, u16),
    italic: bool,
    ranges: Vec<(u32, u32)>,
    number: u16,
}
/// The fonts for one kind of text, in the order in which they are asked for a character.
struct Chain {
    /// Each with the characters that it is for, if the page says so.
    faces: Vec<(Face, Rc<[(u32, u32)]>)>,
    known: RefCell<HashMap<char, Face>>,
}
struct Sized {
    /// Advances in 64ths of a pixel, and glyphs, of the first 128 characters. A negative advance is not read yet.
    ascii: [(i32, u16); 128],
}

/// The number of the font that has pictures for characters. Nobody reads it as a whole.
pub const COLOR: u16 = u16::MAX;

/// Gives a font by its number, or so many bytes of it from some place on.
type Load = Box<dyn Fn(usize, Option<(u32, u32)>) -> Option<Vec<u8>>>;
type ChainKey = (Vec<String>, u16, bool);
pub struct Fonts {
    load: Load,
    slots: RefCell<Vec<Slot>>,
    color: OnceCell<Option<color::Color>>,
    web: RefCell<Vec<Web>>,
    chains: RefCell<HashMap<ChainKey, Rc<Chain>>>,
    /// The same by the address of a list of families, which nearly all elements share.
    near: RefCell<HashMap<(*const Family, u16, bool), (Rc<[Family]>, Rc<Chain>)>>,
    sized: RefCell<HashMap<(u16, i32), Box<Sized>>>,
    metrics: RefCell<HashMap<(u16, u32), Metrics>>,
    /// Pixels of the screen in one of CSS. Text is measured at the size at which it is drawn.
    scale: f32,
}

impl Fonts {
    /// LOAD gives the bytes of a font of the system by its number in the catalog.
    pub fn new(scale: f32, load: Load) -> Self {
        let slots = (0..catalog::COUNT).map(|_| Slot::Unread).collect();
        Self {
            load,
            slots: RefCell::new(slots),
            color: OnceCell::new(),
            web: RefCell::default(),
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
    /// Take a font that the page brought, whose kerning was looked up (`kerned`). Its number is given back, for whoever
    /// draws with it.
    pub fn add(&self, face: &FontFace, bytes: &[u8]) -> Option<u16> {
        let font = Font::parse(bytes).ok()?;
        let mut slots = self.slots.borrow_mut();
        let number = u16::try_from(slots.len()).ok()?;
        slots.push(Slot::Font(Rc::new(font)));
        self.web.borrow_mut().push(Web { family: face.family.to_lowercase(), weight: face.weight, italic: face.italic, ranges: face.ranges.clone(), number });
        self.chains.borrow_mut().clear();
        self.near.borrow_mut().clear();
        Some(number)
    }
    /// The number of a font of the system by its name, for `local()`.
    pub fn local(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        let (family, which) = match name.strip_suffix(" bold") {
            Some(f) => (f, 1),
            None => (name.as_str(), 0),
        };
        let at = catalog::FAMILIES.iter().position(|f| f.0 == family)?;
        Some(at * 4 + which).filter(|&n| self.font(n as u16).is_some())
    }

    pub fn font(&self, number: u16) -> Option<Rc<Font>> {
        let at = number as usize;
        match self.slots.borrow().get(at)? {
            Slot::Font(f) => return Some(f.clone()),
            Slot::Missing => return None,
            Slot::Unread => {}
        }
        let font = (self.load)(at, None).and_then(|b| Font::parse(&kerned(&b)).ok()).map(Rc::new);
        self.slots.borrow_mut()[at] = font.clone().map_or(Slot::Missing, Slot::Font);
        font
    }

    fn system(&self, family: &str, weight: u16, italic: bool) -> Option<Face> {
        let family = catalog::SAME.iter().find(|(own, _)| *own == family).map_or(family, |s| s.1);
        let at = catalog::FAMILIES.iter().position(|f| f.0 == family)?;
        let bold = weight >= 600;
        // The font itself, or the nearest one with the rest made by hand.
        [(bold, italic), (bold, false), (false, italic), (false, false)].into_iter().filter(|(b, i)| (*b <= bold) && (*i <= italic)).find_map(|(b, i)| {
            let number = (at * 4 + usize::from(b) + 2 * usize::from(i)) as u16;
            let there = !catalog::FAMILIES[at].1[number as usize % 4].is_empty() && self.font(number).is_some();
            there.then_some(Face { number, bold: bold && !b, slant: italic && !i })
        })
    }

    fn chain(&self, spec: &Spec) -> Rc<Chain> {
        let near = (spec.families.as_ptr(), spec.weight, spec.italic);
        if let Some((_, c)) = self.near.borrow().get(&near) {
            return c.clone();
        }
        let names: Vec<String> = spec.families.iter().map(|f| match f {
            Family::Name(n) => n.to_lowercase(),
            Family::Serif | Family::Fantasy => catalog::SERIF.into(),
            Family::Sans => catalog::SANS.into(),
            Family::Mono => catalog::MONO.into(),
            Family::Cursive => catalog::CURSIVE.into(),
            Family::Math => catalog::MATH.into(),
        }).collect();
        let key = (names, spec.weight, spec.italic);
        let known = self.chains.borrow().get(&key).cloned();
        let chain = known.unwrap_or_else(|| {
            let mut faces: Vec<(Face, Rc<[(u32, u32)]>)> = Vec::new();
            for name in &key.0 {
                let web = self.web.borrow();
                let mut own: Vec<&Web> = web.iter().filter(|w| w.family == *name).collect();
                // The nearest weight and slant first; each can hold other characters.
                let off = |w: &Web| {
                    let (low, high) = w.weight;
                    let far = if spec.weight < low { low - spec.weight } else { spec.weight.saturating_sub(high) };
                    (w.italic != spec.italic, far)
                };
                own.sort_by_key(|w| off(w));
                let best = own.first().map(|w| off(w));
                for w in own.into_iter().filter(|w| Some(off(w)) == best) {
                    let face = Face { number: w.number, bold: spec.weight >= 600 && w.weight.1 < 600, slant: spec.italic && !w.italic };
                    faces.push((face, w.ranges.clone().into()));
                }
                if best.is_none() {
                    faces.extend(self.system(name, spec.weight, spec.italic).map(|f| (f, Rc::from([]))));
                }
            }
            if faces.is_empty() || faces.iter().all(|f| !f.1.is_empty()) {
                faces.extend(self.system(catalog::SERIF, spec.weight, spec.italic).map(|f| (f, Rc::from([]))));
            }
            Rc::new(Chain { faces, known: RefCell::default() })
        });
        self.chains.borrow_mut().insert(key, chain.clone());
        self.near.borrow_mut().insert(near, (spec.families.clone(), chain.clone()));
        chain
    }

    fn colored(&self) -> Option<&color::Color> {
        self.color.get_or_init(|| color::Color::open(&|from, len| (self.load)(COLOR.into(), Some((from, len))))).as_ref()
    }
    pub fn has_picture(&self, c: char) -> bool {
        self.colored().is_some_and(|f| f.has(c))
    }
    /// The picture of a character that no letter can show, as a file.
    pub fn picture(&self, c: char) -> Option<Rc<[u8]>> {
        self.colored()?.picture(c, &|from, len| (self.load)(COLOR.into(), Some((from, len))))
    }

    fn has(&self, face: Face, c: char) -> bool {
        self.font(face.number).is_some_and(|f| f.glyph_for(c as u32) != 0)
    }

    /// The font that gives a line its height: the first one that is there. None if the system has no font at all.
    pub fn first(&self, spec: &Spec) -> Option<Face> {
        let chain = self.chain(spec);
        let space = |f: &&(Face, Rc<[(u32, u32)]>)| f.1.is_empty() || f.1.iter().any(|r| r.0 <= 32 && r.1 >= 32);
        chain.faces.iter().find(space).or(chain.faces.first()).map(|f| f.0)
    }
    /// The font for a character.
    pub fn face(&self, spec: &Spec, c: char) -> Option<Face> {
        let chain = self.chain(spec);
        if let Some(&f) = chain.known.borrow().get(&c) {
            return Some(f);
        }
        let inside = |r: &[(u32, u32)]| r.is_empty() || r.iter().any(|r| r.0 <= c as u32 && c as u32 <= r.1);
        let own = chain.faces.iter().find(|(f, r)| inside(r) && self.has(*f, c)).map(|f| f.0);
        let found = own.or_else(|| {
            catalog::FALLBACK.iter().find_map(|f| self.system(f, spec.weight, spec.italic).filter(|f| self.has(*f, c)))
        }).or_else(|| {
            let is_picture = c as u32 >= 0x2000 && self.colored().is_some_and(|f| f.has(c));
            is_picture.then_some(Face { number: COLOR, ..Face::default() })
        }).or_else(|| self.first(spec))?;
        chain.known.borrow_mut().insert(c, found);
        Some(found)
    }

    fn size26(&self, size: f32) -> Option<i32> {
        Font::size26(size * self.scale).ok()
    }

    /// The widths of characters that stand side by side in one font, each with the kerning before it, in CSS pixels.
    pub fn widths(&self, face: Face, size: f32, text: impl Iterator<Item = char>, mut each: impl FnMut(f32)) {
        if let Some(f) = self.colored().filter(|_| face.number == COLOR) {
            return text.for_each(|c| each(if f.has(c) { f.advance * size } else { 0.0 }));
        }
        let (Some(font), Some(size26)) = (self.font(face.number), self.size26(size)) else {
            return text.for_each(|_| each(0.0));
        };
        let mut table = self.sized.borrow_mut();
        let sized = table.entry((face.number, size26)).or_insert_with(|| Box::new(Sized { ascii: [(-1, 0); 128] }));
        let mut prev: Option<u16> = None;
        let unit = 1.0 / (64.0 * self.scale);
        for c in text {
            if crate::is_invisible(c) {
                each(0.0);
                continue;
            }
            let (advance, glyph) = match sized.ascii.get(c as usize) {
                Some(&(w, g)) if w >= 0 => (w, g),
                known => {
                    let g = font.glyph_for(c as u32);
                    let w = font.advance26(g, size26);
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
            let kern = prev.map_or(0, |p| font.kern26(p, glyph, size26));
            each((advance + kern) as f32 * unit);
            prev = Some(glyph);
        }
    }
    /// Where the marks of a text go whose letters stand side by side with this much room added behind each. They go in the
    /// middle over or under the ink of their letter, and over each other.
    pub fn pinned(&self, face: Face, size: f32, spacing: f32, text: &str) -> Vec<Pinned> {
        let mut out = Vec::new();
        let Some(font) = self.font(face.number).filter(|_| text.chars().any(crate::is_loose)) else { return out };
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
        let m = match self.font(face.number) {
            Some(font) => {
                let m = font.metrics(size);
                let top = font.glyph_metrics(font.glyph_for('x' as u32)).map_or(0, |g| g.y_max);
                let x = if top > 0 { f32::from(top) * size / f32::from(font.units_per_em()) } else { size / 2.0 };
                Metrics { ascent: m.ascender.round(), descent: (-m.descender).round(), gap: m.line_gap.max(0.0), x }
            }
            None => Metrics { ascent: size * 0.8, descent: size * 0.2, gap: 0.0, x: size / 2.0 },
        };
        self.metrics.borrow_mut().insert(key, m);
        m
    }
    /// What `ex` and `ch` are, as parts of the font's size.
    pub fn units(&self, s: &Style) -> (f32, f32) {
        let Some(face) = self.first(&Spec::of(s)) else { return (0.5, 0.5) };
        let m = self.metrics(face, 100.0);
        // As wide as it will be in a line, or a box for eight letters has room for seven.
        let zero = self.width(face, s.font_size.max(1.0), "0") / s.font_size.max(1.0);
        (m.x / 100.0, zero)
    }
}

