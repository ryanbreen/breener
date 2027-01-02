//! From the list of a page to the screen. The window does this by itself for each frame, so that a page that works on
//! something else scrolls all the same. What a page asks for is counted in steps, and when a frame has used up its own,
//! it shows what it has: no list takes the window longer than that.

use crate::account::{Account, Hold};
use crate::px::{around, between, is_empty, Px};
pub use crate::px::meet;
use crate::shelf::{Shelf, Tile, Wake, SIDE};
use breener_page::scene::{Color, Item, Layer, Rect, Scene, Text};
use libfont::GlyphLayout;
use libgfx::blit::{blit_over, blit_over_parts, Source};
use libgfx::surface::{Rect as Area, Surface};
use libgfx::ttf_font::{draw_runs, CachedFont, Font, TextRun};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

type Ink4 = libgfx::color::Color;
/// A font by its number, and whether it leans by hand.
type Key = (u16, bool);

/// A font of a page. Its kerning was looked up where it came from, in the page's own process.
pub fn read_font(bytes: &[u8]) -> Option<Font> {
    Font::parse(bytes).ok()
}

/// How many steps a frame has. One is about what it takes to compare two places. The busiest of the pages that
/// docs/tests.md names takes less than a tenth of them.
pub const STEPS: u64 = 60_000_000;
/// How long a frame waits for shapes that are being made, and how long it draws letters that it has not drawn before.
/// What is late comes with the next frame.
const SOON: Duration = Duration::from_millis(24);
const LETTERS: Duration = Duration::from_millis(100);

/// What is left for a frame.
pub struct Budget {
    steps: u64,
    /// Until when it waits for a shape, and until when it goes on with new letters.
    shapes: Instant,
    letters: Instant,
    /// Whether it drew new letters already: each frame gets on.
    any: bool,
    /// Something was left for the next frame.
    late: bool,
    /// How many bytes of letters the device can still take.
    glyphs: usize,
}
impl Budget {
    fn new(patient: bool) -> Self {
        let now = Instant::now();
        let far = Duration::from_secs(120);
        let (a, b) = if patient { (far, far) } else { (SOON, LETTERS) };
        Self { steps: STEPS, shapes: now + a, letters: now + b, any: false, late: false, glyphs: ALL_GLYPHS }
    }
    /// Whether there are so many steps left, which are gone then. After the first thing that is too much, nothing more
    /// is drawn, as it would cover what is missing.
    fn spend(&mut self, steps: u64) -> bool {
        let left = self.steps.checked_sub(steps);
        self.steps = left.unwrap_or(0);
        left.is_some()
    }
    fn upload(&mut self, bytes: usize) -> bool {
        self.spend(bytes as u64 / 16)
    }
    pub fn used(&self) -> u64 {
        STEPS - self.steps
    }
}

/// A font as the graphics device has it, and which of its letters are there, by their sizes.
struct Face {
    font: CachedFont,
    there: HashMap<i32, Box<[u64; 1024]>>,
    /// Letters above the first 65,536, and letters that BreenGL refuses.
    high: std::collections::HashSet<(i32, char)>,
    bad: std::collections::HashSet<(i32, char)>,
    /// A font that a page brought, whose letters can be as hard to draw as it likes.
    strange: bool,
}
/// The letters of a font that the device has at once, in all their sizes, and their bytes.
const GLYPHS: usize = 8192;
const GLYPH_BYTES: usize = if cfg!(target_os = "breenix") { 32 << 20 } else { 160 << 20 };
/// The bytes of the letters of all fonts.
const ALL_GLYPHS: usize = 2 * GLYPH_BYTES;
/// The bytes of the system's fonts that the window has open.
const OPEN: usize = 256 << 20;
impl Face {
    fn new(font: &Font, slant: bool, strange: bool) -> Self {
        let font = CachedFont::new(if slant { font.slanted() } else { font.clone() }, GLYPHS);
        Self { font, there: HashMap::new(), high: Default::default(), bad: Default::default(), strange }
    }
    fn note(&mut self, size: i32, c: char) {
        match c as usize {
            n @ 0..=0xffff => self.there.entry(size).or_insert_with(|| Box::new([0; 1024]))[n / 64] |= 1 << (n % 64),
            _ => drop(self.high.insert((size, c))),
        }
    }
    /// Make room for other letters, if there are many.
    fn clean(&mut self) {
        let s = self.font.cache_stats();
        if s.entries > GLYPHS * 3 / 4 || s.bytes > GLYPH_BYTES / 2 || self.there.len() > 1000 {
            self.font.clear();
            self.there.clear();
            self.high.clear();
            self.bad.clear();
        }
    }
    /// The letters of a text that the device does not have yet.
    fn missing<'a>(&'a self, text: &'a str, size: i32) -> impl Iterator<Item = char> + 'a {
        let there = self.there.get(&size);
        text.chars().filter(move |c| match *c as usize {
            n @ 0..=0xffff => there.is_none_or(|t| t[n / 64] >> (n % 64) & 1 == 0),
            _ => !self.high.contains(&(size, *c)),
        })
    }
    /// Draw the letters of these texts where the device keeps them, and leave out the texts for which there is no time.
    /// All of one size go together, as the device takes long to begin and to end. They go in the order of the text:
    /// where a letter is kept can change the last bit of its edge.
    fn ready(&mut self, runs: &mut Vec<TextRun>, budget: &mut Budget) {
        fn text<'s>(r: &TextRun<'s>) -> &'s str {
            std::str::from_utf8(r.bytes).unwrap_or_default()
        }
        let (mut sizes, mut places) = (Vec::<(i32, f32, Vec<char>)>::new(), HashMap::new());
        for r in runs.iter() {
            let Ok(size) = Font::size26(r.size) else { continue };
            let mut missing = self.missing(text(r), size).peekable();
            if missing.peek().is_some() {
                let at = *places.entry(size).or_insert_with(|| {
                    sizes.push((size, r.size, Vec::new()));
                    sizes.len() - 1
                });
                sizes[at].2.extend(missing);
            }
        }
        for (size26, size, missing) in sizes {
            self.prepare(missing, size, size26, budget);
        }
        runs.retain(|r| Font::size26(r.size).is_ok_and(|size| {
            self.missing(text(r), size).next().is_none() && (self.bad.is_empty() || text(r).chars().filter(|c| self.bad.contains(&(size, *c))).all(|_| budget.spend(STEPS / 30)))
        }));
    }
    fn prepare(&mut self, mut missing: Vec<char>, size: f32, size26: i32, budget: &mut Budget) {
        let mut seen = HashSet::new();
        missing.retain(|c| seen.insert(*c));
        // Few at once if they are large, as the clock is read between them.
        let few = (if self.strange { 4.0 } else { 64.0 } * (32.0 / size).powi(2).min(1.0)).ceil() as usize;
        for some in missing.chunks(few.max(1)) {
            let before = self.font.cache_stats();
            if before.entries + some.len() > GLYPHS || before.bytes > GLYPH_BYTES || budget.glyphs == 0 {
                return;
            }
            if budget.any && Instant::now() > budget.letters {
                budget.late = true;
                return;
            }
            budget.any = true;
            let part: String = some.iter().collect();
            let _ = self.font.prepare(&[part.as_bytes()], size, false);
            let after = self.font.cache_stats();
            budget.glyphs = budget.glyphs.saturating_sub(after.bytes.saturating_sub(before.bytes));
            if (after.misses - before.misses) as usize > after.entries.saturating_sub(before.entries) {
                // BreenGL tries them again each time, which costs as much each time.
                for c in some {
                    let was = self.font.cache_stats().misses;
                    let _ = self.font.prepare(&[c.encode_utf8(&mut [0; 4]).as_bytes()], size, false);
                    if self.font.cache_stats().misses > was {
                        self.bad.insert((size26, *c));
                    }
                }
            }
            some.iter().for_each(|c| self.note(size26, *c));
        }
    }
}

/// What one page brought with it.
#[derive(Default)]
pub struct Brush {
    shelf: Shelf,
    fonts: HashMap<u16, (Font, Option<Hold>)>,
    faces: HashMap<Key, Face>,
    /// Where the last frame was: letters are thrown away only when another one comes.
    last: Option<(usize, (f32, f32))>,
}
impl Brush {
    /// A brush for a page whose things are counted in ACCOUNT, and what to do when something is ready that was late.
    pub fn of(account: Account, wake: Wake) -> Self {
        let mut new = Self::default();
        (new.shelf.account, new.shelf.wake) = (Some(account), Some(wake));
        new
    }
    pub fn own_font(&mut self, number: u16, bytes: Vec<u8>) {
        if let Some(f) = read_font(&bytes) {
            self.put_font(number, f, None);
        }
    }
    pub fn put_font(&mut self, number: u16, font: Font, hold: Option<Hold>) {
        self.faces.retain(|k, _| k.0 != number);
        self.fonts.insert(number, (font, hold));
    }
    /// Keep a picture, and give it to the graphics device at once if the page is SHOWN and there is room.
    pub fn picture(&mut self, id: u32, w: u32, h: u32, pixels: Vec<u8>, shown: bool) {
        if let Some(image) = crate::shelf::pack(w, h, pixels) {
            self.put_picture(id, image, None, shown);
        }
    }
    pub fn put_picture(&mut self, id: u32, image: libimg::Decoded<'static>, hold: Option<Hold>, shown: bool) {
        self.shelf.put(id, image, hold, shown);
    }
    pub fn has(&self, id: u32) -> bool {
        self.shelf.has(id)
    }
    pub fn forget(&mut self, id: u32) {
        self.shelf.forget(id);
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// Leave the graphics device, or start anew after it was lost: nothing of this page is there until it is drawn again.
    pub fn rest(&mut self) {
        self.shelf.rest();
        self.faces.clear();
    }
}

/// What all pages share: the fonts of the system, and shapes of the window's own.
pub struct Tools {
    fonts: HashMap<u16, Option<Font>>,
    /// How many bytes the files of these have.
    open: usize,
    faces: HashMap<Key, Face>,
    shelf: Shelf,
    losses: u64,
    /// Whether a frame waits for all that it needs, as a picture in a file has to. A window does not.
    pub patient: bool,
    /// The steps of the last frame.
    pub steps: u64,
}
impl Default for Tools {
    fn default() -> Self {
        let mut shelf = Shelf::default();
        shelf.at_once = true;
        Self { fonts: HashMap::new(), open: 0, faces: HashMap::new(), shelf, losses: 0, patient: true, steps: 0 }
    }
}
impl Tools {
    /// For a window, whose frames show what they have.
    pub fn in_haste() -> Self {
        Self { patient: false, ..Self::default() }
    }
    /// Start anew after the graphics device was lost. Whether it was.
    pub fn check(&mut self) -> bool {
        let losses = libgfx::surface::losses();
        if self.losses == losses {
            return false;
        }
        self.losses = losses;
        self.shelf.rest();
        self.faces.clear();
        true
    }
    fn face<'a>(&'a mut self, brush: &'a mut Brush, key: Key) -> Option<&'a mut Face> {
        if let Some((f, _)) = brush.fonts.get(&key.0) {
            return Some(brush.faces.entry(key).or_insert_with(|| Face::new(f, key.1, true)));
        }
        let f = self.fonts.entry(key.0).or_insert_with(|| {
            breener_page::paths(usize::from(key.0)).iter().filter(|_| key.0 != breener_text::COLOR).find_map(|p| std::fs::read(p).ok()).and_then(|b| {
                self.open += b.len();
                // With the same kerning as the page measured with.
                Font::parse(&breener_text::kerned(&b)).ok()
            })
        });
        let f = f.as_ref()?;
        Some(self.faces.entry(key).or_insert_with(|| Face::new(f, key.1, false)))
    }

    /// Where each character of a text begins, and where the last one ends, in pixels of the screen from its start.
    pub fn edges(&mut self, brush: &mut Brush, t: &Text, scale: f32) -> Vec<f32> {
        let mut out = vec![0.0];
        let Ok(size) = Font::size26(t.size * scale) else { return out };
        let Some(Face { font: f, .. }) = self.face(brush, (t.font, t.slant)) else {
            // Pictures in the place of letters, which are all of one width.
            let count = t.shown.chars().count().max(1);
            out.extend((1..=count).map(|n| t.w * scale * n as f32 / count as f32));
            return out;
        };
        let (mut pen, mut before) = (0.0, None);
        let mut pinned = t.pinned.iter().peekable();
        for (n, c) in t.shown.chars().enumerate() {
            if pinned.next_if(|p| p.0 as usize == n).is_some() {
                out.push(pen);
                continue;
            }
            let g = f.font().glyph_for(c as u32);
            if let Some(b) = before {
                // The letter itself comes nearer to the one before it.
                pen += f.font().kern26(b, g, size) as f32 / 64.0;
                if let Some(start) = out.last_mut() {
                    *start = pen;
                }
            }
            pen += f.font().advance26(g, size) as f32 / 64.0 + t.spacing * scale;
            before = Some(g);
            out.push(pen);
        }
        out
    }
}

/// Where the content of a layer lies on the screen.
#[derive(Clone, Copy)]
pub struct Place {
    pub scale: f32,
    /// What is added to a place on the page, in pixels of the screen.
    off: (Px, Px),
    /// The part that can be seen.
    pub clip: Area,
    /// The part that scrolls by itself around this.
    view: Area,
}
impl Place {
    fn px(&self, v: f32) -> Px {
        Px::of(v * self.scale)
    }
    pub fn x(&self, v: f32) -> i32 {
        (self.px(v) + self.off.0).get()
    }
    pub fn y(&self, v: f32) -> i32 {
        (self.px(v) + self.off.1).get()
    }
    /// Where a place on the screen is on the page.
    pub fn back(&self, x: i32, y: i32) -> (f32, f32) {
        ((x - self.off.0.get()) as f32 / self.scale, (y - self.off.1.get()) as f32 / self.scale)
    }
    pub fn area(&self, r: &Rect) -> Area {
        between(self.x(r[0]).into(), self.y(r[1]).into(), self.x(r[0] + r[2]).into(), self.y(r[1] + r[3]).into())
    }
}
fn whole(v: f32) -> i32 {
    Px::of(v).get()
}

/// Go through a list with the place of each thing in it. PORT is where the page is on the screen, and SCROLL how far
/// it is scrolled.
pub fn walk<'s>(scene: &'s Scene, port: Area, scale: f32, scroll: (f32, f32), scrollers: &HashMap<u32, (f32, f32)>, mut each: impl FnMut(usize, &'s Item, &Place)) {
    let (left, top) = (Px::from(port.x), Px::from(port.y));
    let first = Place { scale, off: (left - Px::of(scroll.0 * scale), top - Px::of(scroll.1 * scale)), clip: port, view: port };
    let mut now = first;
    let mut stack = Vec::new();
    for (n, item) in scene.items.iter().enumerate() {
        match item {
            Item::Begin { layer } => {
                stack.push(now);
                match layer {
                    Layer::Clip { at, .. } => now.clip = meet(now.clip, now.area(at)),
                    Layer::Scroll { id, at, size } => {
                        let room = now.area(at);
                        let (x, y) = scrollers.get(id).copied().unwrap_or_default();
                        let (x, y) = (x.min(size.0 - at[2]).max(0.0), y.min(size.1 - at[3]).max(0.0));
                        now.clip = meet(now.clip, room);
                        now.view = room;
                        now.off = (now.off.0 - now.px(x), now.off.1 - now.px(y));
                    }
                    Layer::Fixed => (now.off, now.clip, now.view) = ((left, top), port, port),
                    Layer::Sticky { at, top, bottom, limit } => {
                        let (own, limit, zero) = (now.area(at), now.area(limit), Px::default());
                        let (y, h) = (Px::from(own.y), Px::from(own.h));
                        let (view, end) = (Px::from(now.view.y), Px::from(now.view.y) + now.view.h.into());
                        let mut by = zero;
                        if let Some(b) = bottom {
                            by = (end - now.px(*b) - h - y).min(zero).max((Px::from(limit.y) - y).min(zero));
                        }
                        if let Some(t) = top {
                            let down = (view + now.px(*t) - y).max(zero).min((Px::from(limit.y) + limit.h.into() - y - h).max(zero));
                            by = by.max(down);
                        }
                        now.off.1 = now.off.1 + by;
                    }
                }
            }
            Item::End => now = stack.pop().unwrap_or(first),
            _ => each(n, item, &now),
        }
        if matches!(item, Item::Begin { layer: Layer::Scroll { .. } }) {
            each(n, item, &now);
        }
    }
}

/// Some characters of a text of the list, which are found or chosen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mark {
    pub item: usize,
    pub from: usize,
    pub to: usize,
    pub color: Color,
}

/// Text waits until something would be drawn over it, as all text of one font goes in one go. Where it waits is known
/// by fields of the screen, so that what comes looks only at what is near to it.
struct Texts<'s> {
    runs: Vec<(Key, TextRun<'s>)>,
    /// A place for each text of the list that waits, and its color.
    rooms: Vec<(Area, Ink4)>,
    colors: Vec<Ink4>,
    port: Area,
    wide: i32,
    fields: Vec<Vec<u32>>,
    touched: Vec<usize>,
    /// A field has all that it may have.
    full: bool,
}
const FIELD: i32 = 64;
const IN_FIELD: usize = 96;
const RUNS: usize = 8192;
const COLORS: usize = 64;
impl<'s> Texts<'s> {
    fn new(port: Area) -> Self {
        let many = |size: i32| (size.max(0) / FIELD + 1) as usize;
        let fields = vec![Vec::new(); many(port.w) * many(port.h)];
        Self { runs: Vec::new(), rooms: Vec::new(), colors: Vec::new(), port, wide: many(port.w) as i32, fields, touched: Vec::new(), full: false }
    }
    fn of(&self, a: Area) -> impl Iterator<Item = usize> + use<> {
        let m = meet(a, self.port);
        let part = |at: i32, from: i32| (at - from) / FIELD;
        let (x0, x1) = (part(m.x, self.port.x), part(m.x + m.w - 1, self.port.x));
        let (y0, y1) = (part(m.y, self.port.y), part(m.y + m.h - 1, self.port.y));
        let (wide, empty) = (self.wide, is_empty(m));
        (y0..=y1).filter(move |_| !empty).flat_map(move |y| (x0..=x1).map(move |x| (y * wide + x) as usize))
    }
    fn room(&mut self, a: Area, fg: Ink4) {
        let n = self.rooms.len() as u32;
        self.rooms.push((a, fg));
        if !self.colors.contains(&fg) {
            self.colors.push(fg);
        }
        for f in self.of(a) {
            if self.fields[f].is_empty() {
                self.touched.push(f);
            }
            self.fields[f].push(n);
            self.full |= self.fields[f].len() >= IN_FIELD;
        }
        self.full |= self.colors.len() >= COLORS;
    }
    /// Whether something that waits where this is, is such a one.
    fn any(&self, a: Area, budget: &mut Budget, is: impl Fn(Area, Ink4) -> bool) -> bool {
        let test = |n: &u32| self.rooms.get(*n as usize).is_some_and(|r| is(meet(r.0, a), r.1));
        let many = (i64::from(meet(a, self.port).w / FIELD + 2) * i64::from(meet(a, self.port).h / FIELD + 2)) as usize;
        if self.rooms.len() <= many {
            budget.spend(self.rooms.len() as u64);
            return (0..self.rooms.len() as u32).any(|n| test(&n));
        }
        budget.spend(many as u64);
        self.of(a).any(|f| {
            budget.spend(self.fields[f].len() as u64);
            self.fields[f].iter().any(test)
        })
    }
    /// Whether text of another color waits where this goes. What is drawn at once keeps no order between colors.
    fn meets(&self, a: Area, fg: Ink4, size: f32, budget: &mut Budget) -> bool {
        self.any(a, budget, |m, own| own != fg && m.w > 2 && m.h as f32 > size * 0.4)
    }
    fn is_under(&self, a: Area, budget: &mut Budget) -> bool {
        self.any(a, budget, |m, _| !is_empty(m))
    }

    fn flush(&mut self, fb: &mut Surface, tools: &mut Tools, brush: &mut Brush, budget: &mut Budget) {
        let mut all = std::mem::take(&mut self.runs);
        for f in self.touched.drain(..) {
            self.fields[f].clear();
        }
        self.rooms.clear();
        let colors = self.colors.len() as u64;
        let screen = fb.width() as u64 * fb.height() as u64;
        self.colors.clear();
        self.full = false;
        all.sort_by_key(|w| w.0);
        while let Some(key) = all.last().map(|w| w.0) {
            let at = all.partition_point(|w| w.0 < key);
            let mut runs: Vec<TextRun<'s>> = all.drain(at..).map(|w| w.1).collect();
            // To open one of the system's fonts takes as long as many letters.
            if !tools.fonts.contains_key(&key.0) && !brush.fonts.contains_key(&key.0) {
                if budget.any && Instant::now() > budget.letters {
                    budget.late = true;
                    continue;
                }
                budget.any = true;
            }
            let Some(f) = tools.face(brush, key) else { continue };
            let (known, own) = (f.font.cache_stats().entries as u64, f.font.font().clone());
            runs.retain_mut(|r| {
                // The pen is at the top of the line for the one who draws, and a list has the base.
                r.y = (Px::from(r.y) - Px::from((f.font.metrics(r.size).ascender + 0.5) as i32)).get();
                let n = r.bytes.len() as u64;
                // Each letter is looked for among all, may meet each other one of its text, and has pixels.
                // A text by itself takes as long as some thirty letters.
                let area = (f64::from(r.size).powi(2).max(0.0) as u64).min(screen);
                let one = 16 + known / 4 + colors + area / 2;
                std::str::from_utf8(r.bytes).is_ok() && budget.spend(n.saturating_mul(one).saturating_add(n * n / 4 + 512))
            });
            let large: Vec<TextRun<'s>> = runs.extract_if(.., |r| r.size > LARGE).collect();
            for r in &large {
                draw_large(fb, &mut Shapes { shelf: &mut brush.shelf, budget }, &own, key.1, r);
            }
            let Some(f) = tools.face(brush, key).filter(|_| !runs.is_empty()) else { continue };
            f.ready(&mut runs, budget);
            draw_runs(fb, &mut f.font, &runs);
        }
    }
}

/// From this size on, letters are shapes. The device goes over each pixel of a letter once for each line that crosses
/// its row, in many parts that the window waits for, so the largest would hold it for a second.
const LARGE: f32 = 300.0;
/// Draw a text of such letters, each of which is a shape of its own.
fn draw_large(fb: &mut Surface, shapes: &mut Shapes, font: &Font, slant: bool, r: &TextRun) {
    let (Ok(size), Ok(text)) = (Font::size26(r.size), std::str::from_utf8(r.bytes)) else { return };
    let color = [r.fg.r, r.fg.g, r.fg.b, 255];
    fb.push_clip(r.clip);
    let clip = fb.clip();
    let (mut pen, mut before) = (0i64, None);
    for c in text.chars() {
        let glyph = font.glyph_for(c as u32);
        pen += before.map_or(0, |b| i64::from(font.kern26(b, glyph, size)));
        let x = Px::from(r.x) + Px::from(((pen + 32).div_euclid(64)).clamp(-(1 << 30), 1 << 30) as i32);
        pen += i64::from(font.advance26(glyph, size));
        before = Some(glyph);
        let Ok(Some(b)) = font.glyph_box(glyph, size) else { continue };
        // A letter that leans goes beyond its box, by less than its height.
        let lean = if slant { b.height as i32 } else { 0 };
        let all = Area::new((x + Px::from(b.x_offset) - Px::from(lean)).get(), (Px::from(r.y) + Px::from(b.y_offset)).get(), b.width as i32 + 2 * lean, b.height as i32);
        if is_empty(meet(all, clip)) {
            continue;
        }
        if !shapes.budget.spend(1 << 14) {
            break;
        }
        let Ok(mut outline) = font.glyph_outline(glyph) else { continue };
        if slant {
            outline.slant(font.units_per_em());
        }
        let Ok(GlyphLayout::Outline { segments, width, height, x_offset, y_offset }) = font.layout_glyph(&outline, glyph, size) else { continue };
        let lines: Vec<[i32; 4]> = segments.iter().map(|s| [s.x0, s.y0, s.x1, s.y1].map(|v| whole(v * 64.0))).collect();
        let steps = 8 * lines.len();
        if let Some(t) = shapes.get(Tile::Letter(lines, (width as i32, height as i32), color), steps) {
            blit_over(fb, t, (x + Px::from(x_offset)).get(), (Px::from(r.y) + Px::from(y_offset)).get());
        }
    }
    fb.pop_clip();
}

fn ink(c: Color) -> Ink4 {
    Ink4::rgb(c[0], c[1], c[2])
}

/// Draw a page into its place on the screen.
pub fn draw(fb: &mut Surface, tools: &mut Tools, brush: &mut Brush, scene: &Scene, port: Area, scale: f32, scroll: (f32, f32), scrollers: &HashMap<u32, (f32, f32)>, marks: &[Mark], caret: bool) {
    let mut budget = Budget::new(tools.patient);
    brush.shelf.begin();
    let now = (scene.items.as_ptr() as usize, scroll);
    if brush.last.replace(now) != Some(now) {
        brush.faces.values_mut().chain(tools.faces.values_mut()).for_each(Face::clean);
        if tools.open > OPEN {
            tools.fonts.clear();
            tools.faces.clear();
            tools.open = 0;
        }
        if letters(brush, tools) > ALL_GLYPHS / 4 * 3 {
            brush.faces.clear();
            tools.faces.clear();
        }
    }
    budget.glyphs = ALL_GLYPHS.saturating_sub(letters(brush, tools));
    fb.push_clip(port);
    fb.clear(ink(scene.canvas));
    let mut texts = Texts::new(port);
    walk(scene, port, scale, scroll, scrollers, |n, item, place| {
        let clip = place.clip;
        if is_empty(clip) || budget.steps == 0 {
            return;
        }
        let seen = |a: Area| !is_empty(meet(a, clip));
        // Everything but text: its place first, as most of a long page is not seen.
        let room = match item {
            Item::Text { text } => {
                let (x, y) = (place.x(text.x), place.y(text.y));
                let size = text.size * scale;
                let (up, down) = (whole(size * 0.95), whole(size * 0.3));
                let at = |v: i32| Px::from(v);
                let room = between(at(x), at(y) - at(up), at(place.x(text.x + text.w)), at(y) + at(down));
                let wide = between(at(room.x) - at(up), at(room.y) - at(up / 2), at(room.x) + at(room.w) + at(up), at(room.y) + at(room.h) + at(up / 2));
                // The sizes that BreenGL draws. Nothing is seen of a smaller one.
                if !seen(wide) || text.color[3] == 0 || !(1.0..=1024.0).contains(&size) {
                    return;
                }
                let chosen = &marks[marks.partition_point(|m| m.item < n)..];
                for m in chosen.iter().take_while(|m| m.item == n) {
                    if !budget.spend(64 * text.shown.len() as u64) {
                        return;
                    }
                    let edges = tools.edges(brush, text, scale);
                    let edge = |i: usize| at(x) + Px::of(edges.get(i).or(edges.last()).copied().unwrap_or(0.0));
                    let top = at(y) - Px::of(size * 0.95);
                    let band = between(edge(m.from), top, edge(m.to), top + Px::of(size * 1.25));
                    if texts.is_under(band, &mut budget) {
                        texts.flush(fb, tools, brush, &mut budget);
                    }
                    fb.push_clip(clip);
                    libgfx::shapes::fill_rect(fb, band.x, band.y, band.w, band.h, ink(m.color));
                    fb.pop_clip();
                }
                let key = (text.font, text.slant);
                let fg = ink(text.color);
                if texts.full || texts.runs.len() > RUNS || texts.meets(room, fg, size, &mut budget) {
                    texts.flush(fb, tools, brush, &mut budget);
                }
                if !budget.spend(64 * (1 + text.pinned.len() as u64)) {
                    return;
                }
                texts.room(room, fg);
                let mut add = |bytes: &'_ [u8], x: Px, y: Px| {
                    for by in 0..=i32::from(text.bold) {
                        // The lifetime is that of the list.
                        texts.runs.push((key, TextRun { bytes: shorten(text, bytes), x: (x + by.into()).get(), y: y.get(), size, fg, clip }));
                    }
                };
                if text.spacing == 0.0 && text.pinned.is_empty() {
                    add(text.shown.as_bytes(), at(x), at(y));
                } else {
                    if !budget.spend(128 * text.shown.len() as u64) {
                        return;
                    }
                    let edges = tools.edges(brush, text, scale);
                    let mut pinned = text.pinned.iter().peekable();
                    // Letters without room between them go together as far as the next mark.
                    let mut open: Option<(usize, usize, f32)> = None;
                    for (n, ((from, c), e)) in text.shown.char_indices().zip(edges).enumerate() {
                        let end = from + c.len_utf8();
                        let pin = pinned.next_if(|p| p.0 as usize == n);
                        if let Some(o) = open.as_mut().filter(|_| pin.is_none() && text.spacing == 0.0) {
                            o.1 = end;
                            continue;
                        }
                        if let Some((a, b, e)) = open.take() {
                            add(&text.shown.as_bytes()[a..b], at(x) + Px::of(e), at(y));
                        }
                        match pin {
                            Some(p) => add(&text.shown.as_bytes()[from..end], at(x) + place.px(p.1.0), at(y) + place.px(p.1.1)),
                            None => open = Some((from, end, e)),
                        }
                    }
                    if let Some((a, b, e)) = open {
                        add(&text.shown.as_bytes()[a..b], at(x) + Px::of(e), at(y));
                    }
                }
                return;
            }
            Item::Rect { at, .. } | Item::Round { at, .. } | Item::Ring { at, .. } => place.area(at),
            Item::Caret { at, .. } if caret => {
                let a = place.area(at);
                Area::new(a.x, a.y, (scale.round() as i32).max(1), a.h)
            }
            Item::Picture { area, .. } => place.area(area),
            Item::Shadow { at, blur, .. } => {
                let b = Px::from(soft(*blur, scale) + 1);
                around(place.area(at), b, b)
            }
            Item::Shape { points, .. } => {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                if !budget.spend(points.len() as u64) {
                    return;
                }
                for p in points {
                    (x0, y0, x1, y1) = (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1));
                }
                if x0 > x1 {
                    return;
                }
                place.area(&[x0, y0, x1 - x0, y1 - y0])
            }
            Item::Link { .. } | Item::Press { .. } | Item::Caret { .. } | Item::Begin { .. } | Item::End => return,
        };
        let over = meet(room, clip);
        if is_empty(over) {
            return;
        }
        // The device has to go over each pixel of it.
        if !budget.spend(64 + over.w as u64 * over.h as u64 / 8) {
            return;
        }
        if texts.is_under(room, &mut budget) {
            texts.flush(fb, tools, brush, &mut budget);
        }
        fb.push_clip(clip);
        let mut shapes = Shapes { shelf: &mut brush.shelf, budget: &mut budget };
        let corners = |radius: &[f32; 4]| radius.map(|r| whole(r * scale));
        match item {
            Item::Rect { color, .. } | Item::Caret { color, .. } => fill(fb, &mut shapes, room, *color),
            Item::Round { radius, color, .. } => rounded(fb, &mut shapes, room, corners(radius), None, 0, *color),
            Item::Ring { radius, width, color, .. } => rounded(fb, &mut shapes, room, corners(radius), Some(corners(width)), 0, *color),
            Item::Shadow { at, radius, blur, color } => rounded(fb, &mut shapes, place.area(at), [whole(radius * scale); 4], None, soft(*blur, scale), *color),
            Item::Shape { points, color } => {
                let eighths = |v: f32, off: Px, from: i32| whole((v * scale + off.get() as f32 - from as f32) * 8.0);
                let own: Vec<(i32, i32)> = points.iter().map(|p| (eighths(p.0, place.off.0, room.x), eighths(p.1, place.off.1, room.y))).collect();
                let size = (room.w.clamp(1, 4000), room.h.clamp(1, 4000));
                if let Some(t) = shapes.get(Tile::Shape(own, size, *color), 8 * points.len()) {
                    blit_over(fb, t, room.x, room.y);
                }
            }
            Item::Picture { id, first, step, .. } => {
                let origin = (place.x(first[0]), place.y(first[1]));
                let one = step.0 <= 0.0 && step.1 <= 0.0;
                let Shapes { shelf, budget } = shapes;
                if let Some(t) = shelf.picture(*id, &mut |bytes| budget.upload(bytes)) {
                    fb.push_clip(room);
                    if one {
                        blit_over(fb, t, origin.0, origin.1);
                    } else {
                        let size = (t.width() as i32, t.height() as i32);
                        // Steps are whole pixels of the screen, or the seams would show.
                        let (sx, sy) = (whole(step.0 * scale).max(1), whole(step.1 * scale).max(1));
                        let start = |from: i32, origin: i32, step: i32| (Px::from(origin) + Px::from((Px::from(from) - origin.into()).get().div_euclid(step) * step)).get();
                        let mut parts = Vec::new();
                        let mut y = if step.1 > 0.0 { start(over.y, origin.1, sy) } else { origin.1 };
                        while y < over.y + over.h && parts.len() < 20_000 {
                            let mut x = if step.0 > 0.0 { start(over.x, origin.0, sx) } else { origin.0 };
                            while x < over.x + over.w && parts.len() < 20_000 {
                                parts.push((Area::new(x, y, size.0, size.1), (0, 0)));
                                if step.0 <= 0.0 {
                                    break;
                                }
                                x += sx;
                            }
                            if step.1 <= 0.0 {
                                break;
                            }
                            y += sy;
                        }
                        if budget.spend(64 * parts.len() as u64) {
                            blit_over_parts(fb, t, &parts);
                        }
                    }
                    fb.pop_clip();
                }
            }
            _ => {}
        }
        fb.pop_clip();
    });
    texts.flush(fb, tools, brush, &mut budget);
    fb.pop_clip();
    tools.steps = budget.used();
    if !brush.shelf.end() && budget.late {
        if let Some(wake) = &brush.shelf.wake {
            wake();
        }
    }
}
/// The bytes of all letters that the device has.
fn letters(brush: &Brush, tools: &Tools) -> usize {
    brush.faces.values().chain(tools.faces.values()).map(|f| f.font.cache_stats().bytes).sum()
}
/// How far a shadow goes beyond its box.
fn soft(blur: f32, scale: f32) -> i32 {
    whole(blur * scale).clamp(0, 120)
}
/// The bytes of a text again, for as long as the text itself is there.
fn shorten<'s>(text: &'s Text, part: &[u8]) -> &'s [u8] {
    let all = text.shown.as_bytes();
    let at = (part.as_ptr() as usize).saturating_sub(all.as_ptr() as usize);
    all.get(at..at + part.len()).unwrap_or_default()
}

/// Where the shapes of a frame come from, and what it can still do.
struct Shapes<'a> {
    shelf: &'a mut Shelf,
    budget: &'a mut Budget,
}
impl Shapes<'_> {
    /// A shape that is drawn, which takes so many steps more than others.
    fn get(&mut self, tile: Tile, steps: usize) -> Option<&libgfx::blit::Texture> {
        if !self.budget.spend(64 + steps as u64) {
            return None;
        }
        let (until, budget) = (self.budget.shapes, &mut *self.budget);
        self.shelf.shape(tile, until, &mut |bytes| budget.upload(bytes))
    }
}

/// A rectangle in a color that things can shine through.
fn fill(fb: &mut Surface, shapes: &mut Shapes, a: Area, color: Color) {
    match color[3] {
        0 => {}
        255 => libgfx::shapes::fill_rect(fb, a.x, a.y, a.w, a.h, ink(color)),
        _ => {
            let mut parts = Vec::new();
            let clip = fb.clip();
            spread(&mut parts, meet(a, clip), (0, 0), (SIDE, SIDE), clip);
            if let Some(t) = shapes.get(Tile::Flat(color), 64 * parts.len()) {
                blit_over_parts(fb, t, &parts);
            }
        }
    }
}
/// Fill an area with copies of a part of a tile, where CLIP shows it.
fn spread(parts: &mut Vec<(Area, (i32, i32))>, a: Area, from: (i32, i32), size: (i32, i32), clip: Area) {
    let over = meet(a, clip);
    if size.0 <= 0 || size.1 <= 0 || is_empty(over) {
        return;
    }
    let first = |at: i32, start: i32, size: i32| (at - start) / size * size;
    let mut y = first(over.y, a.y, size.1);
    while a.y + y < over.y + over.h {
        let mut x = first(over.x, a.x, size.0);
        while a.x + x < over.x + over.w {
            parts.push((Area::new(a.x + x, a.y + y, size.0.min(a.w - x), size.1.min(a.h - y)), from));
            x += size.0;
        }
        y += size.1;
    }
}

/// A shape with round corners of the window's own.
pub fn round(fb: &mut Surface, tools: &mut Tools, a: Area, radius: [i32; 4], width: Option<[i32; 4]>, blur: i32, color: Color) {
    rounded(fb, &mut Shapes { shelf: &mut tools.shelf, budget: &mut Budget::new(true) }, a, radius, width, blur, color);
}
/// A shape with round corners, its line alone, or its shadow. A tile has the corners and a bit of each side between
/// them, and the sides are as many copies of that bit as it takes.
fn rounded(fb: &mut Surface, shapes: &mut Shapes, a: Area, mut radius: [i32; 4], width: Option<[i32; 4]>, blur: i32, color: Color) {
    if is_empty(a) || color[3] == 0 {
        return;
    }
    let most = a.w.min(a.h) / 2;
    radius = radius.map(|r| r.clamp(0, most));
    const MIDDLE: i32 = 64;
    let line = width.map_or(0, |w| w.into_iter().max().unwrap_or(0).clamp(0, 1 << 20));
    let corner = radius.into_iter().max().unwrap_or(0).max(line) + blur + 1;
    let wide = (Px::from(corner) + Px::from(corner) + Px::from(MIDDLE)).get();
    let small = a.w < wide || a.h < wide;
    let (w, h) = if small { (a.w, a.h) } else { (wide, wide) };
    if w > 4000 || h > 4000 {
        return fill(fb, shapes, a, color);
    }
    let key = Tile::Round { size: (w, h), radius, width, blur, color };
    let out = around(a, blur.into(), blur.into());
    if small {
        if let Some(t) = shapes.get(key, 0) {
            blit_over(fb, t, out.x, out.y);
        }
        return;
    }
    let c = corner + blur;
    let (x0, y0) = (out.x, out.y);
    let (x1, y1) = (x0 + c, y0 + c);
    let (x2, y2) = (x0 + out.w - c, y0 + out.h - c);
    let far = c + MIDDLE;
    let mut parts = vec![
        (Area::new(x0, y0, c, c), (0, 0)),
        (Area::new(x2, y0, c, c), (far, 0)),
        (Area::new(x0, y2, c, c), (0, far)),
        (Area::new(x2, y2, c, c), (far, far)),
    ];
    // Only what is seen: the middle of a large shadow has very many parts.
    let clip = fb.clip();
    parts.retain(|p| !is_empty(meet(p.0, clip)));
    let mut add = |x, y, w, h, from, size| spread(&mut parts, Area::new(x, y, w, h), from, size, clip);
    add(x1, y0, x2 - x1, c, (c, 0), (MIDDLE, c));
    add(x1, y2, x2 - x1, c, (c, far), (MIDDLE, c));
    add(x0, y1, c, y2 - y1, (0, c), (c, MIDDLE));
    add(x2, y1, c, y2 - y1, (far, c), (c, MIDDLE));
    if width.is_none() && color[3] < 255 {
        add(x1, y1, x2 - x1, y2 - y1, (c, c), (MIDDLE, MIDDLE));
    }
    if let Some(t) = shapes.get(key, 64 * parts.len()) {
        blit_over_parts(fb, t, &parts);
    }
    if width.is_none() && color[3] == 255 {
        libgfx::shapes::fill_rect(fb, x1, y1, x2 - x1, y2 - y1, ink(color));
    }
}
