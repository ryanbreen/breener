//! Lines: text and what stands in it, cut where the lines end, and put into the order in which it is seen.

use crate::tree::{BoxId, Item, Kind, Run};
use crate::{flow::Floats, shift, Frag, Layout, Out, Piece, Placed, Space, Text};
use breener_css::style::*;
use breener_css::Style;
use breener_dom::Quirks;
use breener_text::breaks::{breaks, Break, Rules};
use breener_text::{arabic, bidi, Face, Spec};
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Word,
    /// A blank, and whether it goes away at the ends of a line.
    Blank(bool),
    Tab,
    Newline,
    Open(bool),
    Close(bool),
    Atom,
    Br,
    Float,
    Placed,
}
/// A part of a run that no line cuts, except in need.
#[derive(Clone, Copy, Debug)]
struct Bit {
    what: What,
    id: BoxId,
    from: u32,
    to: u32,
    w: f32,
    face: Face,
    size: f32,
    level: u8,
    /// Whether a line may end before this, and with which bit the next line would start then.
    ends: Break,
    at: u32,
}
/// A run with the forms and the widths of its characters. None of it hangs on the width of the lines.
pub(crate) struct Shaped {
    bits: Vec<Bit>,
    chars: Vec<char>,
    adv: Vec<f32>,
    /// Whether any of it runs from right to left, and whether the lines do.
    bidi: bool,
    /// Whether there is anything that makes a line.
    pub seen: bool,
}

#[derive(Default)]
pub(crate) struct Lines {
    pub frags: Vec<Frag>,
    pub h: f32,
    pub base: Option<f32>,
    pub last: Option<f32>,
    pub count: u32,
}

/// What a line asks of a font: how far it goes up and down, alone and with the room around it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rise {
    pub up: f32,
    pub down: f32,
    pub above: f32,
    pub below: f32,
    pub x: f32,
}

struct Leaf {
    bit: Bit,
    node: usize,
    lead: f32,
    trail: f32,
    w: f32,
    x: f32,
    blank: bool,
    hyphen: bool,
    dots: bool,
}
enum Kid {
    Leaf(usize),
    Node(usize),
    /// A box that is placed elsewhere, which would stand before this leaf, so far into its lead.
    Placed(BoxId, usize, f32),
}
struct Node {
    id: BoxId,
    parent: usize,
    kids: Vec<Kid>,
    open: bool,
    close: bool,
    x0: f32,
    x1: f32,
    parts: Vec<Part>,
    /// Where it stands if nothing is in it: before this leaf, so far into its lead.
    place: (usize, f32),
    group: usize,
    /// Its base, down from that of its group.
    base: f32,
    rise: Rise,
}
/// A part of an inline box in one line. There is more than one if text that runs the other way comes between.
#[derive(Clone, Copy)]
struct Part {
    /// The first and the last leaf of it, as they are seen from the left.
    leaves: (usize, usize),
    x0: f32,
    x1: f32,
    /// Whether the left and the right edge of the box are here.
    ends: (bool, bool),
    first: bool,
}
impl Part {
    const ALL: Part = Part { leaves: (0, usize::MAX), x0: 0.0, x1: 0.0, ends: (true, true), first: true };
    fn holds(&self, seen: usize) -> bool {
        (self.leaves.0..=self.leaves.1).contains(&seen)
    }
}
struct Group {
    top: f32,
    bottom: f32,
    at_top: bool,
    base: f32,
}

const SMALL_CAPS: f32 = 0.7;

impl Layout<'_> {
    pub(crate) fn rise(&self, s: &Style) -> Rise {
        let Some(face) = self.fonts.first(&Spec::of(s)) else {
            return Rise { up: s.font_size * 0.8, down: s.font_size * 0.2, above: s.font_size * 0.8, below: s.font_size * 0.2, x: s.font_size / 2.0 };
        };
        self.rise_of(face, s)
    }
    fn rise_of(&self, face: Face, s: &Style) -> Rise {
        let m = self.fonts.metrics(face, s.font_size);
        let line = match s.line_height {
            LineHeight::Normal => m.ascent + m.descent + m.gap,
            LineHeight::Times(n) => n * s.font_size,
            LineHeight::Px(px) => px,
        };
        let line = breener_css::whole_parts(line);
        let above = m.ascent + ((line - m.ascent - m.descent) / 2.0).floor();
        Rise { up: m.ascent, down: m.descent, above, below: line - above, x: m.x }
    }

    /// The margin of an inline box at its start or its end, and its border with the padding.
    fn side(&self, id: BoxId, start: bool, w: f32) -> (f32, f32) {
        let s = self.style(id);
        let n = if start != s.is_rtl() { 3 } else { 1 };
        (s.margin[n].or_zero(w), s.border_width[n] + s.padding[n].or_zero(w).max(0.0))
    }

    /// The same of a part of it in one line, at the left and at the right.
    fn sides(&self, n: &Node, w: f32) -> ((f32, f32), (f32, f32)) {
        let start = if n.open { self.side(n.id, true, w) } else { (0.0, 0.0) };
        let end = if n.close { self.side(n.id, false, w) } else { (0.0, 0.0) };
        if self.style(n.id).is_rtl() { (end, start) } else { (start, end) }
    }

    pub(crate) fn shape(&self, block: BoxId, run: &Rc<Run>) -> Rc<Shaped> {
        let key = Rc::as_ptr(run);
        if let Some(s) = self.runs.borrow().get(&key) {
            return s.clone();
        }
        let out = Rc::new(self.shape_now(block, run));
        self.runs.borrow_mut().insert(key, out.clone());
        out
    }
    fn shape_now(&self, block: BoxId, run: &Run) -> Shaped {
        let base = u8::from(self.style(block).is_rtl());
        // Which box each character is in.
        let mut owners: Vec<BoxId> = vec![block; run.text.len()];
        for i in &run.items {
            if let Item::Text(from, to, id) = *i {
                owners[from as usize..to as usize].fill(id);
            }
        }
        let mut ends = breaks(&run.text, |n| {
            let s = self.style(owners[n.min(owners.len() - 1)]);
            Rules {
                all: s.word_break == WordBreak::BreakAll,
                keep: s.word_break == WordBreak::KeepAll,
                anywhere: s.line_break == LineBreak::Anywhere,
                loose: s.line_break == LineBreak::Loose,
                spaces: s.collapse == Collapse::BreakSpaces,
            }
        });
        // A line may end beside a box in it whatever stands there, but for what only joins (CSS Text, section 5.1), and
        // behind a blank whatever comes, as in all browsers.
        let joins = |c: char| c != '\u{a0}' && (c == '\u{200d}' || breener_text::breaks::only_joins(c));
        for n in 1..run.text.len() {
            let (x, y) = (run.text[n - 1], run.text[n]);
            let beside = (x == '\u{fffc}' || y == '\u{fffc}') && !joins(x) && !joins(y);
            if ends[n] == Break::No && (beside || x == ' ') && !matches!(y, ' ' | '\t' | '\n' | '\r' | '\u{200b}' | '\u{fe0f}') && !breener_text::is_mark(y) {
                ends[n] = Break::May;
            }
        }
        let forced = matches!(self.style(block).unicode_bidi, UnicodeBidi::Override | UnicodeBidi::IsolateOverride) && (base == 1 || bidi::needed(&run.text));
        let base = if self.style(block).unicode_bidi == UnicodeBidi::Plaintext { bidi::first_level(&run.text).unwrap_or(base) } else { base };
        let asks = forced || run.items.iter().any(|i| matches!(i, Item::Open(id, _) if self.style(*id).unicode_bidi != UnicodeBidi::Normal));
        let two_ways = base == 1 || bidi::needed(&run.text) || asks && run.items.iter().any(|i| matches!(i, Item::Open(id, _) if self.style(*id).is_rtl()));
        let levels = if two_ways { self.levels(run, base, self.style(block).unicode_bidi == UnicodeBidi::Plaintext, if forced { Some(if self.style(block).is_rtl() { '\u{202e}' } else { '\u{202d}' }) } else { None }) } else { Vec::new() };
        let mut out = Shaped { bits: Vec::new(), chars: run.text.clone(), adv: vec![0.0; run.text.len()], bidi: two_ways, seen: false };
        let bit = |what, id, from, to| Bit { what, id, from, to, w: 0.0, face: Face::default(), size: 0.0, level: base, ends: Break::No, at: 0 };
        let mut at_char = 0u32;
        for i in &run.items {
            match *i {
                Item::Open(id, first) => {
                    out.seen |= first && self.side(id, true, 0.0) != (0.0, 0.0);
                    out.bits.push(bit(What::Open(first), id, at_char, at_char));
                }
                Item::Close(id, last) => {
                    out.seen |= last && self.side(id, false, 0.0) != (0.0, 0.0);
                    out.bits.push(bit(What::Close(last), id, at_char, at_char));
                }
                Item::Float(id) => out.bits.push(bit(What::Float, id, at_char, at_char)),
                Item::Placed(id) => out.bits.push(bit(What::Placed, id, at_char, at_char)),
                Item::Br(id) => {
                    out.seen = true;
                    out.bits.push(bit(What::Br, id, at_char, at_char));
                }
                Item::Atom(id) => {
                    // Its sign is the next character that belongs to no text.
                    let at = at_char;
                    at_char += 1;
                    out.seen = true;
                    let mut b = bit(What::Atom, id, at, at + 1);
                    b.level = levels.get(at as usize).copied().filter(|&l| l != bidi::NO_LEVEL).unwrap_or(base);
                    self.push(&mut out.bits, b, ends[at as usize], self.tree[id].parent);
                }
                Item::Text(from, to, id) => {
                    at_char = to;
                    self.shape_text(&mut out, (from as usize, to as usize), id, &ends, &levels, base);
                }
            }
        }
        out
    }

    /// Put a bit behind the others, with the place where a line that ends before it is cut.
    fn push(&self, bits: &mut Vec<Bit>, mut b: Bit, ends: Break, inside: BoxId) {
        b.at = bits.len() as u32;
        b.ends = ends;
        if ends != Break::No {
            let mut inside = inside;
            while let Some(before) = b.at.checked_sub(1).map(|n| bits[n as usize]).filter(|p| matches!(p.what, What::Open(_))) {
                b.at -= 1;
                inside = self.tree[before.id].parent;
            }
            if ends == Break::May && self.style(inside).wrap == Wrap::NoWrap {
                b.ends = Break::No;
            }
        }
        bits.push(b);
    }

    /// Put the forms of the fonts for letters where the page does not say that it wants the plain ones.
    fn forms(&self, s: &Style, chars: &mut [char], looks: &[(Face, f32)], ends: &[Break]) {
        let mut features: Vec<([u8; 4], u16)> = s.features.iter().chain(s.numeric.iter()).copied().chain(self.fonts.named(s)).collect();
        match s.variant {
            Variant::Normal => {}
            Variant::AllSmallCaps => features.extend([(*b"smcp", 1), (*b"c2sc", 1)]),
            _ => features.push((*b"smcp", 1)),
        }
        let joins = s.letter_spacing == 0.0 && !s.separate && !features.contains(&(*b"liga", 0));
        let mut last: Option<(Face, Option<Rc<breener_text::Forms>>)> = None;
        let mut n = 0;
        while n < chars.len() {
            let (face, size) = looks[n];
            if last.as_ref().is_none_or(|l| l.0 != face) {
                last = Some((face, self.fonts.forms(face)));
            }
            let here = n;
            n += 1;
            let Some(forms) = last.as_ref().and_then(|l| l.1.as_ref()) else { continue };
            if let Some((sign, many)) = forms.joined(&chars[here..]).filter(|_| joins) {
                if looks[here..here + many].iter().all(|l| *l == (face, size)) && ends[here + 1..here + many].iter().all(|e| *e == Break::No) {
                    chars[here] = sign;
                    chars[here + 1..here + many].fill(breener_text::NOTHING);
                    n = here + many;
                    continue;
                }
            }
            if let Some(c) = forms.with(chars[here], &features).filter(|_| !features.is_empty()) {
                chars[here] = c;
            }
        }
    }

    fn shape_text(&self, out: &mut Shaped, (from, to): (usize, usize), id: BoxId, ends: &[Break], levels: &[u8], base: u8) {
        let s = self.style(id);
        let spec = Spec::of(s);
        let Some(first) = self.fonts.first(&spec) else { return };
        let chars = &mut out.chars[from..to];
        let has = |c: char| self.fonts.face(&spec, c).and_then(|f| self.fonts.font(f.number)).is_some_and(|f| f.glyph_for(c as u32) != 0);
        if chars.iter().any(|&c| c as u32 >= 0x300) {
            breener_text::compose(chars, has);
            // The letters of formulas that no font here has are as good as plain ones.
            for c in chars.iter_mut().filter(|c| matches!(**c, '\u{1d400}'..='\u{1d6a3}' | '\u{1d7ce}'..='\u{1d7ff}')) {
                if !has(*c) {
                    let n = *c as u32;
                    let plain = if n >= 0x1d7ce { b'0' + ((n - 0x1d7ce) % 10) as u8 } else { let at = ((n - 0x1d400) % 52) as u8; if at < 26 { b'A' + at } else { b'a' + at - 26 } };
                    *c = char::from(plain);
                }
            }
            if arabic::needed(chars) {
                arabic::shape(chars, has);
            }
        }
        let caps = s.variant != Variant::Normal;
        let collapses = matches!(s.collapse, Collapse::Collapse | Collapse::PreserveBreaks);
        // The font and the size of each character.
        let mut face = first;
        let mut looks: Vec<(Face, f32)> = Vec::with_capacity(chars.len());
        for n in 0..chars.len() {
            // A sign asks for the picture of the character before it, or for another color of its skin.
            let asked = chars.get(n + 1) == Some(&'\u{fe0f}');
            if matches!(chars[n], '\u{1f3fb}'..='\u{1f3ff}') && looks.last().is_some_and(|l| l.0.number == breener_text::COLOR) {
                chars[n] = breener_text::NOTHING;
            }
            // The letters of a flag, which is not made of them here.
            if let Some(l) = (chars[n] as u32).checked_sub(0x1f1e6).filter(|l| *l < 26) {
                chars[n] = char::from(b'A' + l as u8);
            }
            let c = &mut chars[n];
            let mut size = s.font_size;
            let own = |tag| self.fonts.face(&spec, *c).and_then(|f| self.fonts.forms(f)).is_some_and(|f| f.with(*c, &[(tag, 1)]).is_some());
            if caps && own(if c.is_lowercase() { *b"smcp" } else { *b"c2sc" }) {
                // The font has small letters of its own for this, which it gets with the other forms.
            } else if caps && (c.is_lowercase() || s.variant == Variant::AllSmallCaps) {
                let mut up = c.to_uppercase();
                if let (Some(u), None) = (up.next(), up.next()) {
                    *c = u;
                }
                size *= SMALL_CAPS;
            }
            if c.is_control() && !breener_text::is_invisible(*c) {
                // The first font shows that it does not know these.
                face = first;
            } else if *c == ' ' || (*c as u32) < 0x7f {
                face = self.fonts.face(&spec, *c).unwrap_or(first);
            } else if !breener_text::is_invisible(*c) && !breener_text::is_mark(*c) {
                face = Some(Face { number: breener_text::COLOR, ..Face::default() }).filter(|_| asked && self.fonts.has_picture(*c)).or_else(|| self.fonts.face(&spec, *c)).unwrap_or(first);
            }
            looks.push((face, size));
        }
        if looks.iter().any(|l| l.0 != first || self.fonts.forms(l.0).is_some()) {
            self.forms(s, &mut out.chars[from..to], &looks, &ends[from..to]);
        }
        let mut start = 0;
        while start < looks.len() {
            let look = looks[start];
            let end = (start..looks.len()).find(|&n| looks[n] != look).unwrap_or(looks.len());
            let mut n = from + start;
            let adv = &mut out.adv;
            self.fonts.widths(look.0, look.1, out.chars[from + start..from + end].iter().copied(), |w| {
                adv[n] = w;
                n += 1;
            });
            start = end;
        }
        for n in from..to {
            let c = out.chars[n];
            if !breener_text::is_mark(c) && !breener_text::is_invisible(c) {
                out.adv[n] += s.letter_spacing;
            }
            if c == ' ' || c == '\u{a0}' {
                out.adv[n] += s.word_spacing;
            }
        }
        let solid = s.collapse == Collapse::BreakSpaces;
        let kind = |c: char| match c {
            // These blanks go to the next line like letters when there is no room for them.
            ' ' | '\u{3000}' if solid => What::Word,
            ' ' => What::Blank(collapses),
            // The wide blank may hang over the end of a line, and never goes away.
            '\u{3000}' => What::Blank(false),
            '\n' => What::Newline,
            '\t' => What::Tab,
            _ => What::Word,
        };
        let level = |n: usize| levels.get(n).copied().filter(|&l| l != bidi::NO_LEVEL);
        let mut n = from;
        while n < to {
            let what = kind(out.chars[n]);
            let (face, size) = looks[n - from];
            let own = level(n);
            let mut end = n + 1;
            while end < to && ends[end] == Break::No && kind(out.chars[end]) == what && looks[end - from] == (face, size) && (out.chars[end - 1] != '\u{a0}' || s.word_spacing == 0.0) && what != What::Newline && what != What::Tab
                && (level(end) == own || level(end).is_none() || own.is_none())
            {
                end += 1;
            }
            let b = Bit {
                what,
                id,
                from: n as u32,
                to: end as u32,
                w: out.adv[n..end].iter().sum(),
                face,
                size,
                level: own.unwrap_or(base),
                ends: Break::No,
                at: 0,
            };
            out.seen |= !matches!(what, What::Blank(true));
            self.push(&mut out.bits, b, ends[n], id);
            n = end;
        }
    }

    /// The level of each character, where `direction` and `unicode-bidi` stand for the signs of Unicode.
    fn levels(&self, run: &Run, base: u8, plain: bool, forced: Option<char>) -> Vec<u8> {
        let mut text: Vec<char> = forced.into_iter().collect();
        let mut places: Vec<usize> = Vec::new();
        let mut atom = 0;
        let mut open: Vec<BoxId> = Vec::new();
        let signs = |id: BoxId, open: bool| -> &'static [char] {
            let s = self.style(id);
            let rtl = s.is_rtl();
            match (s.unicode_bidi, open) {
                (UnicodeBidi::Normal, _) => &[],
                (UnicodeBidi::Embed, true) => if rtl { &['\u{202b}'] } else { &['\u{202a}'] },
                (UnicodeBidi::Override, true) => if rtl { &['\u{202e}'] } else { &['\u{202d}'] },
                (UnicodeBidi::Embed | UnicodeBidi::Override, false) => &['\u{202c}'],
                (UnicodeBidi::Isolate, true) => if rtl { &['\u{2067}'] } else { &['\u{2066}'] },
                (UnicodeBidi::Plaintext, true) => &['\u{2068}'],
                (UnicodeBidi::IsolateOverride, true) => if rtl { &['\u{2068}', '\u{202e}'] } else { &['\u{2068}', '\u{202d}'] },
                (UnicodeBidi::IsolateOverride, false) => &['\u{202c}', '\u{2069}'],
                (_, false) => &['\u{2069}'],
            }
        };
        for i in &run.items {
            match *i {
                Item::Open(id, _) => {
                    open.push(id);
                    text.extend(signs(id, true));
                }
                Item::Close(id, _) => {
                    open.pop();
                    text.extend(signs(id, false));
                }
                Item::Text(from, to, _) => {
                    for n in from..to {
                        places.push(text.len());
                        text.push(run.text[n as usize]);
                        if run.text[n as usize] == '\n' {
                            text.extend(forced);
                            open.iter().for_each(|o| text.extend(signs(*o, true)));
                        }
                    }
                    atom = to;
                }
                Item::Atom(_) => {
                    places.push(text.len());
                    text.push(run.text[atom as usize]);
                    atom += 1;
                }
                Item::Br(_) => {
                    text.push('\u{2029}');
                    text.extend(forced);
                    open.iter().for_each(|o| text.extend(signs(*o, true)));
                }
                _ => {}
            }
        }
        // Each paragraph stands for itself, and what is open goes on in the next one.
        let mut all = Vec::with_capacity(text.len());
        for part in text.split_inclusive(|c| matches!(c, '\n' | '\u{2029}')) {
            all.extend(bidi::levels(part, if plain { bidi::first_level(part).unwrap_or(base) } else { base }));
        }
        places.iter().map(|&p| all[p]).collect()
    }

    /// The width of a run when it breaks wherever it may, and when it never does.
    pub(crate) fn run_widths(&self, block: BoxId, run: &Rc<Run>) -> (f32, f32) {
        let shaped = self.shape(block, run);
        let (mut min, mut max) = (0.0f32, 0.0f32);
        // What cannot be cut, the line so far, and the blanks at the end of both.
        let indent = self.style(block).text_indent.of(None).unwrap_or(0.0);
        let (mut word, mut line, mut blank) = (indent, 0.0f32, 0.0f32);
        // The part of those that is never left out.
        let mut stays = 0.0f32;
        for b in &shaped.bits {
            if b.ends != Break::No {
                min = min.max(word + self.hyphen_before(&shaped, b));
                word = 0.0;
            }
            match b.what {
                What::Word => {
                    line += blank + b.w;
                    let s = self.style(b.id);
                    if s.overflow_wrap == OverflowWrap::Anywhere && s.wrap != Wrap::NoWrap || s.word_break == WordBreak::BreakWord {
                        word = word.max(shaped.adv[b.from as usize..b.to as usize].iter().fold(0.0, |m: f32, w| m.max(*w)));
                    } else {
                        word += if word > 0.0 { blank } else { 0.0 } + b.w;
                    }
                    blank = 0.0;
                }
                What::Blank(goes) => {
                    if !goes && self.style(b.id).wrap == Wrap::NoWrap {
                        line += blank + b.w;
                        word += if word > 0.0 { blank } else { 0.0 } + b.w;
                        blank = 0.0;
                    } else {
                        if line > 0.0 || !goes {
                            blank += b.w;
                        }
                        stays += if goes { 0.0 } else { b.w };
                        continue;
                    }
                }
                What::Tab => blank += self.tab(b.id, block),
                What::Newline | What::Br => {
                    (min, max) = (min.max(word), max.max(line + stays));
                    (word, line, blank, stays) = (0.0, 0.0, 0.0, 0.0);
                    continue;
                }
                What::Open(true) | What::Close(true) => {
                    let (m, p) = self.side(b.id, matches!(b.what, What::Open(_)), 0.0);
                    line += m + p;
                    word += m + p;
                }
                What::Atom => {
                    let (low, high) = self.widths_with_margins(b.id);
                    line += blank + high;
                    word += if word > 0.0 { blank } else { 0.0 } + low;
                    blank = 0.0;
                }
                What::Float => {
                    let (low, high) = self.widths_with_margins(b.id);
                    min = min.max(low);
                    line += high;
                }
                _ => {}
            }
            if blank == 0.0 {
                stays = 0.0;
            }
        }
        line += stays;
        min = min.max(word);
        // A little more, so that what was added up in another order still fits.
        (min, max.max(line + indent).max(min) + if max.max(line) > 0.0 { 0.02 } else { 0.0 })
    }

    /// How far apart the stops are. They are the same for all the text in a BLOCK.
    fn tab(&self, id: BoxId, block: BoxId) -> f32 {
        let (n, pixels) = self.style(id).tab_size;
        let s = self.style(block);
        if pixels {
            return n;
        }
        self.fonts.first(&Spec::of(s)).map_or(0.0, |f| (self.fonts.width(f, s.font_size, " ") + s.letter_spacing + s.word_spacing) * n)
    }

    /// Put a run into lines inside BLOCK. AT is the corner of the first line among the floats.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lines(&self, block: BoxId, run: &Rc<Run>, w: f32, h: Option<f32>, floats: &mut Floats, at: (f32, f32), first: bool, most: Option<u32>, out: &mut Out) -> Lines {
        let simple = !run.items.iter().any(|i| matches!(i, Item::Float(_) | Item::Placed(_)));
        if self.style(block).wrap != Wrap::Balance || !simple || at.1 < floats.bottom() || w <= 1.0 {
            return self.lines_within(block, run, w, h, floats, at, first, most, 0.0, out);
        }
        // `text-wrap: balance`: as narrow as it can be in the same number of lines.
        let mut count = |less: f32| self.lines_within(block, run, w, h, floats, at, first, None, less, &mut Out::new()).count;
        let all = count(0.0);
        // No word is cut for it.
        let (mut longest, mut word) = (0.0f32, 0.0f32);
        for b in &self.shape(block, run).bits {
            word = if b.ends != Break::No || !matches!(b.what, What::Word | What::Open(_) | What::Close(_)) { 0.0 } else { word } + b.w;
            longest = longest.max(word);
        }
        let (mut good, mut bad) = (0.0f32, (w - longest).max(0.0));
        if (2..=10).contains(&all) && most.is_none_or(|m| all <= m) {
            while bad - good > 1.0 {
                let less = (good + bad) / 2.0;
                if count(less) > all { bad = less } else { good = less }
            }
        }
        self.lines_within(block, run, w, h, floats, at, first, most, good, out)
    }

    /// The same, with so much LESS room before a line is cut than there is.
    #[allow(clippy::too_many_arguments)]
    fn lines_within(&self, block: BoxId, run: &Rc<Run>, w: f32, h: Option<f32>, floats: &mut Floats, at: (f32, f32), first: bool, most: Option<u32>, less: f32, out: &mut Out) -> Lines {
        let s = self.style(block);
        let shaped = self.shape(block, run);
        let mut bits: Cow<[Bit]> = Cow::Borrowed(&shaped.bits);
        let strut = self.rise(s);
        let mut all = Lines::default();
        let mut atoms: HashMap<BoxId, (Frag, Out)> = HashMap::new();
        let mut carry: Vec<BoxId> = Vec::new();
        let (mut i, mut y) = (0, 0.0f32);
        let marked = self.tree[block].marker.as_ref().filter(|_| first).map(|m| self.marked(m));
        // Floats before this bit have their place.
        let mut done = 0;
        let mut waiting: Vec<(Frag, Out)> = Vec::new();
        while i < bits.len() {
            let mut guess = (strut.above + strut.below).max(1.0);
            let indent = if first && all.count == 0 { s.text_indent.or_zero(w) } else { 0.0 };
            let mut tries = 0;
            let (end, forced, band) = loop {
                let (mut l, mut r) = floats.band(at.0, at.0 + w, at.1 + y, guess);
                let mut room = r - l - less;
                // Places are kept to a 64th of a pixel, and one of those is nothing. A float is a little wider than its text,
                // and takes that from what stands beside it.
                let slack = if room < w - less - 0.005 { 0.04 } else { 1.0 / 64.0 };
                let (mut x, mut blank) = (indent, 0.0f32);
                let mut cut: Option<usize> = None;
                let mut any = false;
                let mut k = i;
                let mut lower = false;
                let (end, forced) = loop {
                    let Some(&b) = bits.get(k) else { break (k, true) };
                    if any && b.ends != Break::No && b.at as usize > i {
                        let hyphen = self.hyphen_before(&shaped, &b);
                        if b.ends == Break::Must {
                            break (b.at as usize, true);
                        }
                        if x - blank > room + slack {
                            break (b.at as usize, false);
                        }
                        if x - blank + hyphen <= room + slack || cut.is_none() {
                            cut = Some(b.at as usize);
                        }
                    }
                    let mut adds = b.w;
                    let mut counts = true;
                    match b.what {
                        What::Word => {}
                        What::Blank(goes) => {
                            if !any && goes {
                                k += 1;
                                continue;
                            }
                            x += adds;
                            if goes || self.style(b.id).wrap != Wrap::NoWrap {
                                blank += adds;
                            }
                            any |= !goes;
                            k += 1;
                            continue;
                        }
                        What::Tab => {
                            let tab = self.tab(b.id, block);
                            adds = if tab > 0.0 { ((x / tab + 0.001).floor() + 1.0) * tab - x } else { 0.0 };
                        }
                        What::Newline | What::Br => {
                            k += 1;
                            while matches!(bits.get(k), Some(b) if matches!(b.what, What::Close(_))) {
                                k += 1;
                            }
                            break (k, true);
                        }
                        What::Open(here) | What::Close(here) => {
                            adds = if here { let (m, p) = self.side(b.id, matches!(b.what, What::Open(_)), w); m + p } else { 0.0 };
                            counts = adds != 0.0;
                        }
                        What::Atom => {
                            let (f, _) = atoms.entry(b.id).or_insert_with(|| {
                                let mut own = Out::new();
                                let f = self.alone(b.id, &Space::shrink(w, h), &mut own);
                                (f, own)
                            });
                            let s = self.style(b.id);
                            adds = f.w + s.margin[1].or_zero(w) + s.margin[3].or_zero(w);
                        }
                        What::Float => {
                            if k >= done {
                                done = k + 1;
                                let mut own = Out::new();
                                let f = self.alone(b.id, &Space::shrink(w, h), &mut own);
                                let s = self.style(b.id);
                                let wide = f.w + s.margin[1].or_zero(w) + s.margin[3].or_zero(w);
                                if waiting.is_empty() && (!any || x - blank + wide <= room + slack) {
                                    all.frags.push(self.float(f, own, w, y, floats, at, out));
                                    (l, r) = floats.band(at.0, at.0 + w, at.1 + y, guess);
                                    room = r - l - less;
                                } else {
                                    waiting.push((f, own));
                                }
                            }
                            k += 1;
                            continue;
                        }
                        What::Placed => {
                            k += 1;
                            continue;
                        }
                    }
                    // What ends right behind it can take some of the room back.
                    let back = |b: &Bit| if b.what == What::Close(true) { let (m, p) = self.side(b.id, false, w); Some(m + p) } else { None };
                    let over = counts && adds > 0.0 && x + adds > room + slack;
                    if over && x + adds + bits[k + 1..].iter().map_while(back).sum::<f32>().min(0.0) > room + slack {
                        if let Some(at) = cut {
                            break (at, false);
                        }
                        // Below the floats there is more room.
                        if room < w - less - 0.01 && at.1 + y < floats.bottom() {
                            lower = true;
                            break (i, false);
                        }
                        let s = self.style(b.id);
                        let splits = b.what == What::Word && s.wrap != Wrap::NoWrap && (s.overflow_wrap != OverflowWrap::Normal || s.word_break == WordBreak::BreakWord);
                        if splits {
                            let mut wide = x;
                            let mut n = b.from;
                            while n < b.to && wide + shaped.adv[n as usize] <= room + slack {
                                wide += shaped.adv[n as usize];
                                n += 1;
                            }
                            if n == b.from && any {
                                let mut at = k;
                                while at > i && matches!(bits[at - 1].what, What::Open(_)) {
                                    at -= 1;
                                }
                                if at > i {
                                    break (at, false);
                                }
                            }
                            n = n.max(b.from + 1);
                            while n < b.to && (breener_text::is_mark(shaped.chars[n as usize]) || shaped.chars[n as usize] == breener_text::NOTHING) {
                                n += 1;
                            }
                            if n < b.to {
                                let own = bits.to_mut();
                                let sum = |from: u32, to: u32| shaped.adv[from as usize..to as usize].iter().sum::<f32>();
                                own[k] = Bit { to: n, w: sum(b.from, n), ..b };
                                own.insert(k + 1, Bit { from: n, w: sum(n, b.to), ends: Break::No, at: k as u32 + 1, ..b });
                                for later in &mut own[k + 2..] {
                                    later.at += 1;
                                }
                                break (k + 1, false);
                            }
                        }
                    }
                    x += adds;
                    any |= counts;
                    if adds != 0.0 {
                        blank = 0.0;
                    }
                    k += 1;
                };
                if lower {
                    y = floats.lower_from(at.1, y);
                    continue;
                }
                let line = self.line(block, &shaped, &bits[i..end], &carry, (w, h), (l, room + less, indent), forced || end == bits.len(), most == Some(all.count + 1) && end < bits.len(), &atoms, strut, marked.filter(|_| all.count == 0));
                // A line that became higher than it was thought to be can meet a float further down.
                let Some((mut frag, mut own)) = line else { break (end, forced, None) };
                if frag.h > guess && tries < 3 {
                    tries += 1;
                    guess = frag.h;
                    let (nl, nr) = floats.band(at.0, at.0 + w, at.1 + y, guess);
                    if nl > l + 0.01 || nr < r - 0.01 {
                        continue;
                    }
                }
                frag.y = y;
                shift(&mut own, 0, 0.0, y);
                break (end, forced, Some((frag, own)));
            };
            // Which inline boxes go on in the next line.
            for b in &bits[i..end] {
                match b.what {
                    What::Open(_) => carry.push(b.id),
                    What::Close(_) => drop(carry.pop()),
                    _ => {}
                }
            }
            if let Some((frag, own)) = band.as_ref().filter(|b| b.0.base.is_none()) {
                out.extend(own.iter().cloned());
                if !frag.children.is_empty() {
                    all.frags.push(frag.clone());
                }
            } else if let Some((frag, own)) = band {
                if most.is_none_or(|m| all.count < m) {
                    let base = frag.base.map(|b| b + y);
                    all.base = all.base.or(base);
                    all.last = base.or(all.last);
                    y += frag.h;
                    out.extend(own);
                    all.frags.push(frag);
                }
                all.count += 1;
            }
            if forced && end > i {
                let br = bits[i..end].iter().rev().find(|b| b.what == What::Br);
                if let Some(clear) = br.map(|b| self.style(b.id).clear).filter(|c| *c != Clear::None) {
                    y = y.max(floats.clear(clear) - at.1);
                }
            }
            for (f, own) in waiting.drain(..) {
                let f = self.float(f, own, w, y, floats, at, out);
                all.frags.push(f);
            }
            debug_assert!(end > i, "a line without an end");
            i = end.max(i + 1);
        }
        all.h = y;
        all
    }

    fn hyphen(&self, id: BoxId) -> &str {
        self.style(id).hyphen.as_deref().unwrap_or("-")
    }
    /// The room that the sign of a word cut in two takes, if this bit starts behind a soft hyphen.
    fn hyphen_before(&self, shaped: &Shaped, b: &Bit) -> f32 {
        match (b.from as usize).checked_sub(1).map(|n| shaped.chars[n]) {
            Some('\u{ad}') => self.fonts.width(b.face, b.size, self.hyphen(b.id)),
            _ => 0.0,
        }
    }

    /// Give a float its place, as near to Y as it fits.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn float(&self, mut f: Frag, mut own: Out, w: f32, y: f32, floats: &mut Floats, at: (f32, f32), out: &mut Out) -> Frag {
        let s = self.style(f.id);
        let m = |n: usize| s.margin[n].or_zero(w);
        let y = (at.1 + y).max(floats.clear(s.clear));
        let (fx, fy) = floats.place(s.float == Float::Left, f.w + m(1) + m(3), f.h + m(0) + m(2), y, at.0, at.0 + w);
        (f.x, f.y) = (fx - at.0 + m(3), fy - at.1 + m(0));
        shift(&mut own, 0, f.x, f.y);
        out.extend(own);
        f
    }

    /// One line. None if there is nothing in it that anybody sees.
    #[allow(clippy::too_many_arguments)]
    fn line(&self, block: BoxId, shaped: &Shaped, bits: &[Bit], carry: &[BoxId], (w, h): (f32, Option<f32>), (left, room, indent): (f32, f32, f32), last: bool, clamped: bool,
        atoms: &HashMap<BoxId, (Frag, Out)>, strut: Rise, marked: Option<Rise>) -> Option<(Frag, Out)> {
        let s = self.style(block);
        let quirks = self.quirks == Quirks::Yes;
        let node = |id, parent, open, place, rise| Node { id, parent, kids: Vec::new(), open, close: false, x0: f32::INFINITY, x1: f32::NEG_INFINITY, parts: Vec::new(), place, group: 0, base: 0.0, rise };
        let mut nodes = vec![node(block, 0, false, (0, 0.0), strut)];
        let mut leaves: Vec<Leaf> = Vec::new();
        let mut here = 0;
        for &id in carry {
            let n = nodes.len();
            nodes[here].kids.push(Kid::Node(n));
            nodes.push(node(id, here, false, (0, 0.0), self.rise(self.style(id))));
            here = n;
        }
        let solid = |b: &Bit| matches!(b.what, What::Word | What::Tab | What::Atom | What::Blank(false));
        // Blanks at the ends are left out.
        let end = bits.iter().rposition(solid).map_or(0, |n| n + 1);
        let (mut lead, mut started, mut any) = (0.0f32, false, false);
        for (n, b) in bits.iter().enumerate() {
            match b.what {
                What::Open(first) => {
                    let new = nodes.len();
                    nodes[here].kids.push(Kid::Node(new));
                    nodes.push(node(b.id, here, first, (leaves.len(), lead), self.rise(self.style(b.id))));
                    here = new;
                    if first {
                        let (m, p) = self.side(b.id, true, w);
                        lead += m + p;
                        any |= (m, p) != (0.0, 0.0);
                    }
                }
                What::Close(is_last) => {
                    nodes[here].close = is_last;
                    here = nodes[here].parent;
                    if is_last {
                        let (m, p) = self.side(b.id, false, w);
                        any |= (m, p) != (0.0, 0.0);
                        match leaves.last_mut().filter(|_| lead == 0.0) {
                            Some(l) => l.trail += m + p,
                            None => lead += m + p,
                        }
                    }
                }
                What::Placed => nodes[here].kids.push(Kid::Placed(b.id, leaves.len(), lead)),
                What::Float => {}
                _ => {
                    let goes = matches!(b.what, What::Blank(true)) && (!started || n >= end);
                    if goes || matches!(b.what, What::Br | What::Newline) {
                        if let Some(l) = leaves.last_mut() {
                            l.blank = true;
                        }
                        any |= !goes;
                        continue;
                    }
                    (started, any) = (true, true);
                    nodes[here].kids.push(Kid::Leaf(leaves.len()));
                    leaves.push(Leaf { bit: *b, node: here, lead: std::mem::take(&mut lead), trail: 0.0, w: b.w, x: 0.0, blank: false, hyphen: false, dots: false });
                }
            }
        }
        if !any {
            // What is placed elsewhere still needs to know where it was.
            let own: Out = bits.iter().filter(|b| b.what == What::Placed).map(|b| if self.style(b.id).in_line { Placed::new(b.id, left, 0.0, room) } else { Placed::new(b.id, 0.0, 0.0, w) }).collect();
            // So does an empty box, which a link can lead to.
            let boxes: Vec<Frag> = bits.iter().filter(|b| b.what == What::Open(true)).map(|b| {
                let mut f = Frag::new(b.id, Piece::Box);
                f.x = if s.is_rtl() { room } else { 0.0 };
                f
            }).collect();
            if own.is_empty() && boxes.is_empty() {
                return None;
            }
            let mut frag = Frag::new(block, Piece::Line);
            (frag.x, frag.w) = (left, room);
            frag.children = boxes.into();
            return Some((frag, own));
        }
        if let (Some(l), true) = (leaves.last_mut(), lead != 0.0) {
            l.trail += std::mem::take(&mut lead);
        }

        // Across. Tabs and blanks at the end first.
        let mut x = indent;
        for l in &mut leaves {
            x += l.lead;
            match l.bit.what {
                What::Tab => {
                    let tab = self.tab(l.bit.id, block);
                    l.w = if tab > 0.0 { ((x / tab + 0.001).floor() + 1.0) * tab - x } else { 0.0 };
                }
                What::Atom => {
                    let s = self.style(l.bit.id);
                    l.w = atoms[&l.bit.id].0.w + s.margin[1].or_zero(w) + s.margin[3].or_zero(w);
                }
                _ => {}
            }
            x += l.w + l.trail;
        }
        let mut wide = x + lead;
        if let Some(l) = leaves.last_mut().filter(|l| l.bit.what == What::Word && !last) {
            if shaped.chars[l.bit.to as usize - 1] == '\u{ad}' {
                l.hyphen = true;
                let add = self.fonts.width(l.bit.face, l.bit.size, self.hyphen(l.bit.id));
                l.w += add;
                wide += add;
            }
        }
        // Blanks that stay but hang over the end.
        let hangs = leaves.iter().rev().take_while(|l| l.bit.what == What::Blank(false) && l.trail == 0.0 && self.style(l.bit.id).wrap != Wrap::NoWrap).count();
        let hang: f32 = leaves[leaves.len() - hangs..].iter().map(|l| l.w).sum();
        // At the end of a paragraph only what does not fit hangs.
        let hang = if last { hang.min((wide - room).max(0.0)) } else { hang };
        let mut free = room - (wide - hang);
        if free < -0.02 && s.ellipsis && s.clips() {
            self.cut_short(shaped, &mut leaves, room, indent);
            free = 0.0;
        } else if clamped {
            // More would follow, and is not shown.
            self.cut_short(shaped, &mut leaves, room, indent);
            if let (false, Some(l)) = (leaves.iter().any(|l| l.dots), leaves.iter_mut().rev().find(|l| l.bit.what == What::Word)) {
                l.dots = true;
                l.w += self.fonts.width(l.bit.face, l.bit.size, "\u{2026}");
            }
            free = (room - leaves.iter().map(|l| l.lead + l.w + l.trail).sum::<f32>() - indent).max(0.0);
        }
        let rtl = if s.unicode_bidi == UnicodeBidi::Plaintext && shaped.bidi {
            let at = bits.first().map_or(0, |b| b.from as usize).min(shaped.chars.len());
            let from = shaped.chars[..at].iter().rposition(|c| *c == '\n').map_or(0, |n| n + 1);
            let to = shaped.chars[at..].iter().position(|c| *c == '\n').map_or(shaped.chars.len(), |n| at + n);
            bidi::first_level(&shaped.chars[from..to]).map_or(s.is_rtl(), |l| l % 2 == 1)
        } else {
            s.is_rtl()
        };
        let align = match (last, s.text_align_last, s.text_align) {
            (true, TextAlignLast::Auto, TextAlign::Justify) => TextAlign::Start,
            (_, TextAlignLast::Auto, TextAlign::JustifyAll) | (false, _, TextAlign::JustifyAll) => TextAlign::Justify,
            (true, TextAlignLast::Start, _) => TextAlign::Start,
            (true, TextAlignLast::End, _) => TextAlign::End,
            (true, TextAlignLast::Left, _) => TextAlign::Left,
            (true, TextAlignLast::Right, _) => TextAlign::Right,
            (true, TextAlignLast::Center, _) => TextAlign::Center,
            (true, TextAlignLast::Justify, _) => TextAlign::Justify,
            (_, _, align) => align,
        };
        let mut stretched = false;
        if align == TextAlign::Justify && free > 0.0 {
            let inside = leaves.len() - if hang > 0.0 { hangs } else { 0 };
            let blanks = leaves[..inside].iter().filter(|l| matches!(l.bit.what, What::Blank(_))).count();
            if blanks > 0 {
                let add = free / blanks as f32;
                leaves[..inside].iter_mut().filter(|l| matches!(l.bit.what, What::Blank(_))).for_each(|l| l.w += add);
                stretched = true;
                free = 0.0;
            }
        }
        let over = free.max(0.0);
        let start = match align {
            TextAlign::Left | TextAlign::BlockLeft => 0.0,
            TextAlign::Right | TextAlign::BlockRight => over,
            TextAlign::Center | TextAlign::BlockCenter => over / 2.0,
            TextAlign::End => if rtl { 0.0 } else { over },
            TextAlign::Start | TextAlign::Justify | TextAlign::JustifyAll => if rtl { free } else { 0.0 },
        };
        if shaped.bidi {
            // Blanks at the end of a line go in the direction of the paragraph (UAX 9, rule L1).
            leaves.iter_mut().rev().take_while(|l| matches!(l.bit.what, What::Blank(_))).for_each(|l| l.bit.level = u8::from(rtl));
        }
        let order: Vec<usize> = if shaped.bidi { bidi::order(&leaves.iter().map(|l| l.bit.level).collect::<Vec<_>>()) } else { (0..leaves.len()).collect() };
        let mut x = start + if rtl { -hang } else { indent };
        // Where each leaf is seen, and the leaves of each box as they are seen.
        let mut seen = vec![0; leaves.len()];
        order.iter().enumerate().for_each(|(at, &n)| seen[n] = at);
        let turned = shaped.bidi && nodes.len() > 1 && leaves.iter().any(|l| l.bit.level != 0);
        let mut within: Vec<Vec<usize>> = vec![Vec::new(); if turned { nodes.len() } else { 0 }];
        if turned {
            for (at, l) in leaves.iter().enumerate() {
                let mut n = l.node;
                while n != 0 {
                    within[n].push(seen[at]);
                    n = nodes[n].parent;
                }
            }
            within.iter_mut().for_each(|w| w.sort_unstable());
            // The edges of the boxes stand where the boxes are seen to begin and to end.
            leaves.iter_mut().for_each(|l| (l.lead, l.trail) = (0.0, 0.0));
            for n in 1..nodes.len() {
                let (l, r) = self.sides(&nodes[n], w);
                let (l, r) = (l.0 + l.1, r.0 + r.1);
                let mut add = |leaf: usize, left: bool, wide: f32| {
                    let leaf = &mut leaves[leaf];
                    if left == (leaf.bit.level % 2 == 0) { leaf.lead += wide } else { leaf.trail += wide }
                };
                match (within[n].first(), within[n].last()) {
                    (Some(&a), Some(&b)) => {
                        add(order[a], true, l);
                        add(order[b], false, r);
                    }
                    _ if nodes[n].place.0 < order.len() => {
                        let leaf = &mut leaves[nodes[n].place.0];
                        nodes[n].place.1 = leaf.lead;
                        leaf.lead += l + r;
                    }
                    _ => {
                        nodes[n].place.1 = 0.0;
                        if let Some(leaf) = leaves.last_mut() {
                            leaf.trail += l + r;
                        }
                    }
                }
            }
        }
        for n in order {
            let l = &mut leaves[n];
            let back = l.bit.level % 2 == 1;
            x += if back { l.trail } else { l.lead };
            l.x = x;
            x += l.w + if back { l.lead } else { l.trail };
        }
        let ends = (start + if rtl { 0.0 } else { indent }, x);
        let place = |(leaf, lead): (usize, f32)| match leaves.get(leaf) {
            Some(l) if l.bit.level % 2 == 1 => l.x + l.w + l.lead - lead,
            Some(l) => l.x - l.lead + lead,
            None => leaves.last().map_or(ends.0 + lead, |l| if l.bit.level % 2 == 1 { l.x - l.trail } else { l.x + l.w + l.trail }),
        };
        for l in &leaves {
            let n = &mut nodes[l.node];
            (n.x0, n.x1) = (n.x0.min(l.x), n.x1.max(l.x + l.w));
        }
        for n in (1..nodes.len()).rev() {
            let own = &nodes[n];
            let (mut x0, mut x1) = (own.x0, own.x1);
            let (l, r) = self.sides(own, w);
            let ends = if self.style(own.id).is_rtl() { (own.close, own.open) } else { (own.open, own.close) };
            if x0 > x1 {
                x0 = place(own.place) + l.0;
                x1 = x0 + l.1 + r.1;
            } else {
                (x0, x1) = (x0 - l.1, x1 + r.1);
            }
            let parent = own.parent;
            if let Some(within) = within.get(n).filter(|w| !w.is_empty()) {
                let mut parts: Vec<Part> = Vec::new();
                for &at in within {
                    match parts.last_mut().filter(|p| p.leaves.1 + 1 == at) {
                        Some(p) => p.leaves.1 = at,
                        None => parts.push(Part { leaves: (at, at), x0: f32::INFINITY, x1: f32::NEG_INFINITY, ends: (false, false), first: parts.is_empty() }),
                    }
                }
                for k in &own.kids {
                    let inside: Vec<(usize, f32, f32)> = match *k {
                        Kid::Leaf(at) => vec![(seen[at], leaves[at].x, leaves[at].x + leaves[at].w)],
                        Kid::Node(k) => {
                            let (l, r) = self.sides(&nodes[k], w);
                            nodes[k].parts.iter().filter(|p| p.leaves.0 <= p.leaves.1).map(|p| (p.leaves.0, p.x0 - if p.ends.0 { l.0 } else { 0.0 }, p.x1 + if p.ends.1 { r.0 } else { 0.0 })).collect()
                        }
                        Kid::Placed(..) => Vec::new(),
                    };
                    for (at, a, b) in inside {
                        if let Some(p) = parts.iter_mut().find(|p| p.holds(at)) {
                            (p.x0, p.x1) = (p.x0.min(a), p.x1.max(b));
                        }
                    }
                }
                if let Some(p) = parts.first_mut() {
                    (p.x0, p.ends.0) = (p.x0 - l.1, ends.0);
                }
                if let Some(p) = parts.last_mut() {
                    (p.x1, p.ends.1) = (p.x1 + r.1, ends.1);
                }
                nodes[n].parts = parts;
            } else {
                let leaves = if within.is_empty() { (0, usize::MAX) } else { (1, 0) };
                nodes[n].parts = vec![Part { leaves, x0, x1, ends, first: true }];
            }
            (nodes[n].x0, nodes[n].x1) = (x0, x1);
            let up = &mut nodes[parent];
            (up.x0, up.x1) = (up.x0.min(x0 - l.0), up.x1.max(x1 + r.0));
        }

        // Up and down. In the old mode a box counts only if text is directly in it.
        let text_in = |n: usize, nodes: &[Node]| nodes[n].kids.iter().any(|k| matches!(k, Kid::Leaf(l) if leaves[*l].bit.what != What::Atom))
            || n == 0 && leaves.is_empty() && bits.iter().any(|b| matches!(b.what, What::Br | What::Newline));
        let counts = |n: usize, nodes: &[Node]| !quirks || text_in(n, nodes);
        let mut groups = vec![Group { top: f32::INFINITY, bottom: f32::NEG_INFINITY, at_top: true, base: 0.0 }];
        let add = |groups: &mut Vec<Group>, g: usize, top: f32, bottom: f32| {
            groups[g].top = groups[g].top.min(top);
            groups[g].bottom = groups[g].bottom.max(bottom);
        };
        if counts(0, &nodes) {
            add(&mut groups, 0, -strut.above, strut.below);
        }
        if let Some(m) = marked {
            add(&mut groups, 0, -m.above, m.below);
        }
        for n in 1..nodes.len() {
            let (parent, rise, style) = (nodes[n].parent, nodes[n].rise, self.style(nodes[n].id));
            let (up_rise, up_style) = (nodes[parent].rise, self.style(nodes[parent].id));
            let (group, base) = match &style.vertical_align {
                v @ (VerticalAlign::Top | VerticalAlign::Bottom) => {
                    groups.push(Group { top: f32::INFINITY, bottom: f32::NEG_INFINITY, at_top: *v == VerticalAlign::Top, base: 0.0 });
                    (groups.len() - 1, 0.0)
                }
                v => (nodes[parent].group, nodes[parent].base + lift(v, up_rise, up_style, (rise.above, rise.below), (rise.up, rise.down), rise.above + rise.below)),
            };
            (nodes[n].group, nodes[n].base) = (group, base);
            if counts(n, &nodes) {
                add(&mut groups, group, base - rise.above, base + rise.below);
            }
        }
        // A letter from another font needs its own room in a line that is as high as its fonts want.
        for l in leaves.iter().filter(|l| l.bit.what == What::Word) {
            let (node, style) = (&nodes[l.node], self.style(nodes[l.node].id));
            if style.line_height == LineHeight::Normal && self.fonts.first(&Spec::of(style)) != Some(l.bit.face) {
                let rise = self.rise_of(l.bit.face, style);
                add(&mut groups, node.group, node.base - rise.above, node.base + rise.below);
            }
        }
        // The group and the top of each box in the line.
        let mut tops: HashMap<usize, (usize, f32)> = HashMap::new();
        for (i, l) in leaves.iter().enumerate().filter(|(_, l)| l.bit.what == What::Atom) {
            let (f, _) = &atoms[&l.bit.id];
            let style = self.style(l.bit.id);
            let (mt, mb) = (style.margin[0].or_zero(w), style.margin[2].or_zero(w));
            let whole = f.h + mt + mb;
            let scrolls = style.overflow.iter().any(|o| !matches!(o, Overflow::Visible | Overflow::Clip));
            let up = match (f.last, scrolls, &self.tree[l.bit.id].kind) {
                // What stands for a mark of a form stands on the line itself.
                (_, _, Kind::Replaced(crate::tree::Replaced { what: crate::tree::What::Check { .. } | crate::tree::What::Bar(_) | crate::tree::What::Swatch(_), .. })) => whole - mb,
                (_, _, Kind::Replaced(crate::tree::Replaced { what: crate::tree::What::Dot(_), .. })) => {
                    let (up, _) = self.dot(style);
                    up - self.dot_top(up)
                }
                (_, _, Kind::Replaced(_)) => whole,
                // Only a box of blocks stands on its lower edge when it cuts what is in it.
                (last, _, _) if f.base.or(last).is_some() && matches!(style.display, Display::InlineTable | Display::InlineFlex | Display::InlineGrid) => mt + f.base.or(last).unwrap_or(0.0),
                (Some(b), false, _) => mt + b,
                _ => whole,
            };
            let parent = &nodes[l.node];
            let (group, base) = match &style.vertical_align {
                v @ (VerticalAlign::Top | VerticalAlign::Bottom) => {
                    groups.push(Group { top: f32::INFINITY, bottom: f32::NEG_INFINITY, at_top: *v == VerticalAlign::Top, base: 0.0 });
                    (groups.len() - 1, 0.0)
                }
                v => {
                    let rise = self.rise(style);
                    (parent.group, parent.base + lift(v, parent.rise, self.style(parent.id), (up, whole - up), (up, whole - up), rise.above + rise.below))
                }
            };
            add(&mut groups, group, base - up, base - up + whole);
            tops.insert(i, (group, base - up + mt));
        }
        let (mut top, mut bottom) = (groups[0].top, groups[0].bottom);
        if top > bottom {
            (top, bottom) = (0.0, 0.0);
        }
        for g in groups[1..].iter().filter(|g| g.top <= g.bottom) {
            let high = g.bottom - g.top;
            if g.at_top { bottom = bottom.max(top + high) } else { top = top.min(bottom - high) }
        }
        let high = bottom - top;
        groups[0].base = -top;
        for g in &mut groups[1..] {
            g.base = if g.top > g.bottom { 0.0 } else if g.at_top { -g.top } else { high - g.bottom };
        }

        let drawn = Drawn { layout: self, shaped, leaves: &leaves, nodes: &nodes, groups: &groups, tops: &tops, seen: &seen, atoms, size: (w, h), stretched, place: &place, at: (left, high) };
        let (children, mut own) = drawn.kids(0, &Part::ALL, (0.0, 0.0));
        let mut frag = Frag::new(block, Piece::Line);
        (frag.x, frag.w, frag.h) = (left, room, high);
        (frag.base, frag.last) = (Some(-top), Some(-top));
        frag.children = children.into();
        shift(&mut own, 0, left, 0.0);
        Some((frag, own))
    }

    /// Leave out what goes over the end of a line and put three dots there.
    fn cut_short(&self, shaped: &Shaped, leaves: &mut Vec<Leaf>, room: f32, indent: f32) {
        let Some(like) = leaves.iter().find(|l| l.bit.what == What::Word).map(|l| l.bit) else { return };
        let dots = self.fonts.width(like.face, like.size, "\u{2026}");
        let mut x = indent;
        for n in 0..leaves.len() {
            let l = &mut leaves[n];
            x += l.lead;
            if x + l.w + l.trail + dots <= room {
                x += l.w + l.trail;
                continue;
            }
            if l.bit.what == What::Word {
                let mut wide = 0.0;
                let mut to = l.bit.from;
                while to < l.bit.to && x + wide + shaped.adv[to as usize] + dots <= room {
                    wide += shaped.adv[to as usize];
                    to += 1;
                }
                l.bit.to = to;
                l.w = wide + dots;
                l.dots = true;
            } else if n > 0 {
                l.w = 0.0;
                let before = &mut leaves[n - 1];
                if before.bit.what == What::Word {
                    before.dots = true;
                    before.w += dots;
                }
            }
            // The others stay in the list, for the boxes that point at them, and take no room.
            for l in &mut leaves[n + 1..] {
                (l.w, l.lead, l.trail) = (0.0, 0.0, 0.0);
                l.bit.to = l.bit.from;
            }
            if leaves[n].bit.what != What::Word {
                let l = &mut leaves[n];
                l.bit.to = l.bit.from;
            }
            return;
        }
    }
}

/// How far the base of a box goes down from that of the box around it.
fn lift(v: &VerticalAlign, up: Rise, style: &Style, (above, below): (f32, f32), (asc, desc): (f32, f32), line: f32) -> f32 {
    match v {
        // As far as other browsers move them.
        VerticalAlign::Sub => style.font_size / 5.0 + 1.0,
        VerticalAlign::Super => -style.font_size / 3.0 - 1.0,
        VerticalAlign::Middle => (above - below) / 2.0 - up.x / 2.0,
        VerticalAlign::TextTop => asc - up.up + (above - asc),
        VerticalAlign::TextBottom => up.down - desc - (below - desc),
        VerticalAlign::Up(len) => -len.or_zero(line),
        _ => 0.0,
    }
}

/// A line whose places are known, for making its fragments.
struct Drawn<'a, 'b> {
    layout: &'a Layout<'b>,
    shaped: &'a Shaped,
    leaves: &'a [Leaf],
    nodes: &'a [Node],
    groups: &'a [Group],
    tops: &'a HashMap<usize, (usize, f32)>,
    seen: &'a [usize],
    atoms: &'a HashMap<BoxId, (Frag, Out)>,
    size: (f32, Option<f32>),
    stretched: bool,
    place: &'a dyn Fn((usize, f32)) -> f32,
    /// How far the line is from the edge of the block, and how high it is.
    at: (f32, f32),
}
impl Drawn<'_, '_> {
    /// What is in a part of a node, from CORNER.
    fn kids(&self, n: usize, part: &Part, corner: (f32, f32)) -> (Vec<Frag>, Out) {
        let node = &self.nodes[n];
        let base = self.groups[node.group].base + node.base;
        let (mut frags, mut out): (Vec<Frag>, Out) = (Vec::new(), Out::new());
        let mut before: Option<(usize, u32)> = None;
        let style = self.layout.style(node.id);
        for k in &node.kids {
            match *k {
                Kid::Placed(..) if !part.first => {}
                // A block would begin at the edge, below what is before it in the line.
                Kid::Placed(id, leaf, _) if !self.layout.style(id).in_line => out.push(Placed::new(id, -self.at.0 - corner.0, if leaf > 0 { self.at.1 } else { 0.0 } - corner.1, self.size.0)),
                Kid::Placed(id, leaf, lead) => out.push(Placed::new(id, (self.place)((leaf, lead)) - corner.0, -corner.1, self.size.0)),
                Kid::Node(k) => {
                    for p in self.nodes[k].parts.iter().filter(|p| if p.leaves.0 > p.leaves.1 { part.first } else { part.holds(p.leaves.0) }) {
                        let (f, own) = self.node(k, p, corner);
                        frags.push(f);
                        out.extend(own);
                        before = None;
                    }
                }
                Kid::Leaf(i) if !part.holds(self.seen[i]) => before = None,
                Kid::Leaf(i) => {
                    let l = &self.leaves[i];
                    if l.bit.what == What::Atom {
                        let (f, own) = &self.atoms[&l.bit.id];
                        let (group, top) = self.tops[&i];
                        let (mut f, mut own) = (f.clone(), own.clone());
                        f.x = l.x + self.layout.style(l.bit.id).margin[3].or_zero(self.size.0) - corner.0;
                        f.y = self.groups[group].base + top - corner.1;
                        shift(&mut own, 0, f.x, f.y);
                        out.extend(own);
                        if l.w > 0.0 || l.bit.to > l.bit.from {
                            frags.push(f);
                        }
                        before = None;
                        continue;
                    }
                    if l.bit.from == l.bit.to && !l.dots {
                        before = None;
                        continue;
                    }
                    let text = self.text(l);
                    // Words of one kind stay together.
                    let fits = before.is_some_and(|(b, to)| {
                        let p = &self.leaves[b].bit;
                        to == l.bit.from && p.face == l.bit.face && p.size == l.bit.size && p.level == l.bit.level && p.level % 2 == 0
                    }) && !self.stretched && style.word_spacing == 0.0 && l.lead == 0.0;
                    before = Some((i, l.bit.to)).filter(|_| l.bit.what != What::Tab && !l.hyphen);
                    match frags.last_mut() {
                        Some(Frag { piece: Piece::Text(t), w, .. }) if fits => {
                            let says = t.says.is_some() || text.says.is_some();
                            if says {
                                let whole = format!("{}{}", t.says.as_ref().unwrap_or(&t.shown), text.says.as_ref().unwrap_or(&text.shown));
                                t.says = Some(whole.into());
                            }
                            t.shown = format!("{}{}", t.shown, text.shown).into();
                            t.blank = text.blank;
                            if !t.pinned.is_empty() || !text.pinned.is_empty() {
                                t.pinned = self.layout.fonts.pinned(t.face, t.size, t.spacing, &t.shown);
                            }
                            *w += l.w;
                        }
                        _ => {
                            let mut f = Frag::new(node.id, Piece::Text(text));
                            (f.x, f.y) = (l.x - corner.0, base - node.rise.up - corner.1);
                            (f.w, f.h) = (l.w, node.rise.up + node.rise.down);
                            f.base = Some(node.rise.up);
                            frags.push(f);
                        }
                    }
                }
            }
        }
        (frags, out)
    }

    fn node(&self, n: usize, part: &Part, corner: (f32, f32)) -> (Frag, Out) {
        let node = &self.nodes[n];
        let mut f = Frag::new(node.id, Piece::Box);
        let (mut border, mut padding) = self.layout.edges(node.id, self.size.0);
        let (l, r) = part.ends;
        if !l {
            (border[3], padding[3]) = (0.0, 0.0);
        }
        if !r {
            (border[1], padding[1]) = (0.0, 0.0);
        }
        f.ends = (l, r);
        let base = self.groups[node.group].base + node.base;
        let top = base - node.rise.up - border[0] - padding[0];
        (f.x, f.y) = (part.x0 - corner.0, top - corner.1);
        (f.w, f.h) = (part.x1 - part.x0, node.rise.up + node.rise.down + border[0] + border[2] + padding[0] + padding[2]);
        f.base = Some(node.rise.up + border[0] + padding[0]);
        (f.border, f.padding) = (border, padding);
        let (children, mut out) = self.kids(n, part, (part.x0, top));
        f.children = children.into();
        self.layout.keep_placed(&mut f, &mut out, 0);
        self.layout.relative(&mut f, &Space::new(self.size.0, self.size.1));
        shift(&mut out, 0, f.x, f.y);
        (f, out)
    }

    fn text(&self, l: &Leaf) -> Text {
        let b = &l.bit;
        let chars = &self.shaped.chars[b.from as usize..b.to as usize];
        let mut shown = String::with_capacity(chars.len());
        if b.what == What::Tab {
            shown.push(' ');
        } else if b.level % 2 == 1 {
            // From the right: the letters turn around. A mark comes before its letter then, at whose left edge its
            // shape begins: the fonts are made for a pen that goes to the left.
            shown.extend(chars.iter().rev().filter(|c| !breener_text::is_invisible(**c)).map(|c| bidi::mirrored(*c)));
        } else {
            shown.extend(chars.iter().filter(|c| !breener_text::is_invisible(**c)));
        }
        if l.hyphen {
            shown.push_str(self.layout.hyphen(b.id));
        }
        if l.dots {
            shown.push('\u{2026}');
        }
        let changed = b.level % 2 == 1 || l.hyphen || chars.iter().any(|c| breener_text::is_invisible(*c) || *c as u32 >= 0xfb50);
        let says = changed.then(|| {
            let forms = if chars.iter().any(|c| breener_text::Forms::is_form(*c)) { self.layout.fonts.forms(b.face) } else { None };
            let mut out = String::new();
            for &c in chars.iter().filter(|c| !breener_text::is_invisible(**c)) {
                match forms.as_ref().and_then(|f| f.says(c)) {
                    Some(s) => out.push_str(s),
                    None => out.push(c),
                }
            }
            out.into()
        });
        let spacing = self.layout.style(b.id).letter_spacing;
        let pinned = self.layout.fonts.pinned(b.face, b.size, spacing, &shown);
        Text { shown: shown.into(), says, face: b.face, size: b.size, spacing, pinned, blank: l.blank, sign: false }
    }
}
