//! From the list of a page to the screen. The window does this by itself for each frame, so that a page that works on
//! something else scrolls all the same.

use breener_page::scene::{Color, Item, Layer, Rect, Scene, Text};
use breener_picture::paint::{Canvas, Ink, Path, Rule};
use breener_picture::Image;
use libgfx::blit::{blit_over, blit_over_parts, Texture};
use libgfx::surface::{Rect as Area, Surface};
use libgfx::ttf_font::{draw_runs, CachedFont, Font, TextRun};
use std::collections::HashMap;

type Ink4 = libgfx::color::Color;
/// A font by its number, and whether it leans by hand.
type Key = (u16, bool);

fn font(bytes: &[u8]) -> Option<Font> {
    // With the same kerning as the page measured with.
    Font::parse(&breener_text::kerned(bytes)).ok()
}
/// The bytes of a font of the system.
pub fn bytes(number: u16) -> Option<Vec<u8>> {
    breener_page::font(number.into(), |path| std::fs::read(path).ok())
}
fn cached(font: &Font, slant: bool) -> CachedFont {
    CachedFont::new(if slant { font.slanted() } else { font.clone() }, 8192)
}

/// How many pictures and shapes of a page may be on the graphics device at once, and how many bytes of pictures. Breenix
/// gives a program 256 things there and 192 MB, and letters need their part of it.
const PICTURES: usize = 80;
const SHAPES: usize = 80;
const BYTES: usize = 80 << 20;

struct Picture {
    w: u32,
    h: u32,
    pixels: Vec<u8>,
    texture: Option<Texture>,
    /// The device would not take it.
    refused: bool,
    /// When it was last drawn.
    used: u64,
}

/// What one page brought with it.
#[derive(Default)]
pub struct Brush {
    pictures: HashMap<u32, Picture>,
    clock: u64,
    fonts: HashMap<u16, Font>,
    cached: HashMap<Key, CachedFont>,
}
impl Brush {
    pub fn own_font(&mut self, number: u16, bytes: Vec<u8>) {
        if let Some(f) = font(&bytes) {
            self.cached.retain(|k, _| k.0 != number);
            self.fonts.insert(number, f);
        }
    }
    /// Keep a picture, and give it to the graphics device at once if the page is SHOWN and there is room.
    pub fn picture(&mut self, id: u32, w: u32, h: u32, pixels: Vec<u8>, shown: bool) {
        if u64::from(w) * u64::from(h) * 4 != pixels.len() as u64 {
            return;
        }
        self.pictures.insert(id, Picture { w, h, pixels, texture: None, refused: false, used: 0 });
        let (count, bytes) = self.held();
        if shown && count <= PICTURES / 2 && bytes <= BYTES / 2 {
            self.ready(id);
        }
    }
    pub fn has(&self, id: u32) -> bool {
        self.pictures.contains_key(&id)
    }
    /// How many pictures are on the device, and their bytes.
    fn held(&self) -> (usize, usize) {
        self.pictures.values().filter(|p| p.texture.is_some()).fold((0, 0), |a, p| (a.0 + 1, a.1 + p.pixels.len()))
    }
    /// A picture on the device. Those that were not drawn for the longest time go when there is no room for it.
    fn ready(&mut self, id: u32) -> Option<(&Texture, (i32, i32))> {
        self.clock += 1;
        let p = self.pictures.get_mut(&id)?;
        p.used = self.clock;
        if p.texture.is_none() && !p.refused {
            let more = p.pixels.len();
            let (mut count, mut bytes) = self.held();
            while count >= PICTURES || count > 0 && bytes + more > BYTES {
                let Some(old) = self.pictures.values_mut().filter(|p| p.texture.is_some()).min_by_key(|p| p.used) else { break };
                old.texture = None;
                (count, bytes) = (count - 1, bytes - old.pixels.len());
            }
            let p = self.pictures.get_mut(&id)?;
            p.texture = texture(p.w, p.h, &p.pixels);
            p.refused = p.texture.is_none();
        }
        let p = self.pictures.get(&id)?;
        p.texture.as_ref().map(|t| (t, (p.w as i32, p.h as i32)))
    }
    pub fn forget(&mut self, id: u32) {
        self.pictures.remove(&id);
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// Leave the graphics device, or start anew after it was lost: nothing of this page is there until it is drawn again.
    pub fn rest(&mut self) {
        for p in self.pictures.values_mut() {
            p.texture = None;
            p.refused = false;
        }
        self.cached.clear();
    }
}

/// Pixels as a picture of the graphics device. It takes pictures only as files, so this is one that nothing is
/// pressed together in.
fn texture(w: u32, h: u32, pixels: &[u8]) -> Option<Texture> {
    if w == 0 || h == 0 {
        return None;
    }
    let row = w as usize * 4;
    let mut raw = Vec::with_capacity(pixels.len() + h as usize);
    for line in pixels.chunks_exact(row) {
        raw.push(0);
        raw.extend_from_slice(line);
    }
    let mut data = vec![0x78, 1];
    let mut parts = raw.chunks(65535).peekable();
    while let Some(p) = parts.next() {
        data.push(u8::from(parts.peek().is_none()));
        data.extend_from_slice(&(p.len() as u16).to_le_bytes());
        data.extend_from_slice(&(!(p.len() as u16)).to_le_bytes());
        data.extend_from_slice(p);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for part in raw.chunks(5552) {
        for v in part {
            a += u32::from(*v);
            b += a;
        }
        (a, b) = (a % 65521, b % 65521);
    }
    data.extend_from_slice(&(b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(body);
        out.extend_from_slice(&libimg::crc::crc32_parts(name, body).to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend_from_slice(&w.to_be_bytes());
    head.extend_from_slice(&h.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    libimg::Decoded::png(&out).ok().and_then(|d| Texture::from_decoded(d).ok())
}

#[derive(PartialEq, Eq, Hash, Clone)]
enum Tile {
    Flat(Color),
    /// A shape with round corners: its size if it is small, its corners, its line if it has one, and how soft it is.
    Round { size: Option<(i32, i32)>, radius: [i32; 4], width: Option<[i32; 4]>, blur: i32, color: Color },
    Shape(Vec<(i32, i32)>, Color),
}
/// What all pages share: the fonts of the system, and shapes that were drawn before.
#[derive(Default)]
pub struct Tools {
    fonts: HashMap<u16, Option<Font>>,
    cached: HashMap<Key, CachedFont>,
    /// The shapes, and in which frame each was last drawn.
    tiles: HashMap<Tile, (Option<Texture>, u64)>,
    frame: u64,
    losses: u64,
}
impl Tools {
    /// Start anew after the graphics device was lost. Whether it was.
    pub fn check(&mut self) -> bool {
        let losses = libgfx::surface::losses();
        if self.losses == losses {
            return false;
        }
        self.losses = losses;
        self.tiles.clear();
        self.cached.clear();
        true
    }
    fn face<'a>(&'a mut self, brush: &'a mut Brush, key: Key) -> Option<&'a mut CachedFont> {
        if let Some(f) = brush.fonts.get(&key.0) {
            return Some(brush.cached.entry(key).or_insert_with(|| cached(f, key.1)));
        }
        let f = self.fonts.entry(key.0).or_insert_with(|| {
            bytes(key.0).and_then(|b| font(&b))
        });
        let f = f.as_ref()?;
        Some(self.cached.entry(key).or_insert_with(|| cached(f, key.1)))
    }

    /// Where each character of a text begins, and where the last one ends, in pixels of the screen from its start.
    pub fn edges(&mut self, brush: &mut Brush, t: &Text, scale: f32) -> Vec<f32> {
        let mut out = vec![0.0];
        let Ok(size) = Font::size26(t.size * scale) else { return out };
        let Some(f) = self.face(brush, (t.font, t.slant)) else {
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
    fn tile(&mut self, key: Tile, make: impl FnOnce() -> Option<Image>) -> Option<&Texture> {
        if self.tiles.len() >= SHAPES && !self.tiles.contains_key(&key) {
            let now = self.frame;
            self.tiles.retain(|_, t| t.1 == now);
            if self.tiles.len() >= SHAPES {
                self.tiles.clear();
            }
        }
        let tile = self.tiles.entry(key).or_insert_with(|| (make().and_then(|i| texture(i.w, i.h, i.pixels.as_flattened())), 0));
        tile.1 = self.frame;
        tile.0.as_ref()
    }
}

/// Where the content of a layer lies on the screen.
#[derive(Clone, Copy)]
pub struct Place {
    pub scale: f32,
    /// What is added to a place on the page, in pixels of the screen.
    pub off: (i32, i32),
    /// The part that can be seen.
    pub clip: Area,
    /// The part that scrolls by itself around this.
    view: Area,
}
impl Place {
    pub fn x(&self, v: f32) -> i32 {
        whole(v * self.scale).saturating_add(self.off.0)
    }
    pub fn y(&self, v: f32) -> i32 {
        whole(v * self.scale).saturating_add(self.off.1)
    }
    pub fn area(&self, r: &Rect) -> Area {
        let (x, y) = (self.x(r[0]), self.y(r[1]));
        Area::new(x, y, self.x(r[0] + r[2]) - x, self.y(r[1] + r[3]) - y)
    }
}
/// A whole number that later sums cannot break.
fn whole(v: f32) -> i32 {
    v.round().clamp(-5e8, 5e8) as i32
}
pub fn meet(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Area::new(x, y, ((a.x + a.w).min(b.x + b.w) - x).max(0), ((a.y + a.h).min(b.y + b.h) - y).max(0))
}

/// Go through a list with the place of each thing in it. PORT is where the page is on the screen, and SCROLL how far
/// it is scrolled.
pub fn walk<'s>(scene: &'s Scene, port: Area, scale: f32, scroll: (f32, f32), scrollers: &HashMap<u32, (f32, f32)>, mut each: impl FnMut(usize, &'s Item, &Place)) {
    let first = Place { scale, off: (port.x - whole(scroll.0 * scale), port.y - whole(scroll.1 * scale)), clip: port, view: port };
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
                        now.off = (now.off.0 - whole(x * scale), now.off.1 - whole(y * scale));
                    }
                    Layer::Fixed => (now.off, now.clip, now.view) = ((port.x, port.y), port, port),
                    Layer::Sticky { at, top, bottom, limit } => {
                        let own = now.area(at);
                        let limit = now.area(limit);
                        let mut by = 0;
                        if let Some(b) = bottom {
                            let most = now.view.y + now.view.h - whole(b * scale) - own.h;
                            by = (most - own.y).min(0).max((limit.y - own.y).min(0));
                        }
                        if let Some(t) = top {
                            let least = now.view.y + whole(t * scale);
                            let down = (least - own.y).max(0).min((limit.y + limit.h - own.y - own.h).max(0));
                            by = by.max(down);
                        }
                        now.off.1 += by;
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

struct Waiting<'s> {
    key: Key,
    run: TextRun<'s>,
    room: Area,
}
/// Text waits until something would be drawn over it, as all text of one font goes in one go.
#[derive(Default)]
struct Texts<'s>(Vec<Waiting<'s>>);
impl<'s> Texts<'s> {
    fn flush(&mut self, fb: &mut Surface, tools: &mut Tools, brush: &mut Brush) {
        let mut all = std::mem::take(&mut self.0);
        all.sort_by_key(|w| w.key);
        while let Some(key) = all.last().map(|w| w.key) {
            let at = all.partition_point(|w| w.key < key);
            let mut runs: Vec<TextRun<'s>> = all.drain(at..).map(|w| w.run).collect();
            if let Some(f) = tools.face(brush, key) {
                // The pen is at the top of the line for the one who draws, and a list has the base.
                runs.iter_mut().for_each(|r| r.y -= (f.metrics(r.size).ascender + 0.5) as i32);
                draw_runs(fb, f, &runs);
            }
        }
    }
    /// Whether text of another color waits where this goes. What is drawn at once keeps no order between colors.
    fn meets(&self, a: Area, fg: Ink4, size: f32) -> bool {
        self.0.iter().any(|w| w.run.fg != fg && {
            let m = meet(w.room, a);
            m.w > 2 && m.h as f32 > size * 0.4
        })
    }
    fn is_under(&self, a: Area) -> bool {
        self.0.iter().any(|w| {
            let m = meet(w.room, a);
            m.w > 0 && m.h > 0
        })
    }
}

fn ink(c: Color) -> Ink4 {
    Ink4::rgb(c[0], c[1], c[2])
}

/// Draw a page into its place on the screen.
pub fn draw(fb: &mut Surface, tools: &mut Tools, brush: &mut Brush, scene: &Scene, port: Area, scale: f32, scroll: (f32, f32), scrollers: &HashMap<u32, (f32, f32)>, marks: &[Mark]) {
    tools.frame += 1;
    fb.push_clip(port);
    fb.clear(ink(scene.canvas));
    let mut texts = Texts::default();
    walk(scene, port, scale, scroll, scrollers, |n, item, place| {
        let clip = place.clip;
        if clip.w <= 0 || clip.h <= 0 {
            return;
        }
        let seen = |a: Area| {
            let m = meet(a, clip);
            m.w > 0 && m.h > 0
        };
        // Everything but text: its place first, as most of a long page is not seen.
        let room = match item {
            Item::Text { text } => {
                let (x, y) = (place.x(text.x), place.y(text.y));
                let size = text.size * scale;
                let (up, down) = (whole(size * 0.95), whole(size * 0.3));
                let room = Area::new(x, y - up, place.x(text.x + text.w) - x, up + down);
                let wide = Area::new(room.x - up, room.y - up / 2, room.w + 2 * up, room.h + up);
                if !seen(wide) || text.color[3] == 0 {
                    return;
                }
                let chosen = &marks[marks.partition_point(|m| m.item < n)..];
                for m in chosen.iter().take_while(|m| m.item == n) {
                    let edges = tools.edges(brush, text, scale);
                    let edge = |i: usize| x + whole(edges.get(i).or(edges.last()).copied().unwrap_or(0.0));
                    let from = edge(m.from);
                    let band = Area::new(from, y - whole(size * 0.95), edge(m.to) - from, whole(size * 1.25));
                    if texts.is_under(band) {
                        texts.flush(fb, tools, brush);
                    }
                    fb.push_clip(clip);
                    libgfx::shapes::fill_rect(fb, band.x, band.y, band.w, band.h, ink(m.color));
                    fb.pop_clip();
                }
                let key = (text.font, text.slant);
                let fg = ink(text.color);
                if texts.meets(room, fg, size) {
                    texts.flush(fb, tools, brush);
                }
                let mut add = |bytes: &'_ [u8], x: i32, y: i32| {
                    for by in 0..=i32::from(text.bold) {
                        // The lifetime is that of the list.
                        texts.0.push(Waiting { key, run: TextRun { bytes: shorten(text, bytes), x: x + by, y, size, fg, clip }, room });
                    }
                };
                if text.spacing == 0.0 && text.pinned.is_empty() {
                    add(text.shown.as_bytes(), x, y);
                } else {
                    let edges = tools.edges(brush, text, scale);
                    let mut pinned = text.pinned.iter().peekable();
                    // Letters without room between them go together as far as the next mark.
                    let mut open: Option<(usize, usize, f32)> = None;
                    for (n, ((at, c), e)) in text.shown.char_indices().zip(edges).enumerate() {
                        let end = at + c.len_utf8();
                        let pin = pinned.next_if(|p| p.0 as usize == n);
                        if let Some(o) = open.as_mut().filter(|_| pin.is_none() && text.spacing == 0.0) {
                            o.1 = end;
                            continue;
                        }
                        if let Some((a, b, e)) = open.take() {
                            add(&text.shown.as_bytes()[a..b], x + whole(e), y);
                        }
                        match pin {
                            Some(p) => add(&text.shown.as_bytes()[at..end], x + whole(p.1.0 * scale), y + whole(p.1.1 * scale)),
                            None => open = Some((at, end, e)),
                        }
                    }
                    if let Some((a, b, e)) = open {
                        add(&text.shown.as_bytes()[a..b], x + whole(e), y);
                    }
                }
                return;
            }
            Item::Rect { at, .. } | Item::Round { at, .. } | Item::Ring { at, .. } => place.area(at),
            Item::Picture { area, .. } => place.area(area),
            Item::Shadow { at, blur, .. } => {
                let (a, b) = (place.area(at), whole(blur * scale) + 1);
                Area::new(a.x - b, a.y - b, a.w + 2 * b, a.h + 2 * b)
            }
            Item::Shape { points, .. } => {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for p in points {
                    (x0, y0, x1, y1) = (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1));
                }
                if x0 > x1 {
                    return;
                }
                place.area(&[x0, y0, x1 - x0, y1 - y0])
            }
            Item::Link { .. } | Item::Press { .. } | Item::Begin { .. } | Item::End => return,
        };
        if !seen(room) {
            return;
        }
        if texts.is_under(room) {
            texts.flush(fb, tools, brush);
        }
        fb.push_clip(clip);
        match item {
            Item::Rect { color, .. } => fill(fb, tools, room, *color),
            Item::Round { radius, color, .. } => round(fb, tools, room, radius.map(|r| whole(r * scale)), None, 0, *color),
            Item::Ring { radius, width, color, .. } => round(fb, tools, room, radius.map(|r| whole(r * scale)), Some(width.map(|w| whole(w * scale))), 0, *color),
            Item::Shadow { at, radius, blur, color } => {
                let r = whole(radius * scale);
                let b = whole(blur * scale).clamp(0, 120);
                round(fb, tools, place.area(at), [r; 4], None, b, *color);
            }
            Item::Shape { points, color } => {
                let own: Vec<(i32, i32)> = points.iter().map(|p| (whole((p.0 * scale + place.off.0 as f32 - room.x as f32) * 8.0), whole((p.1 * scale + place.off.1 as f32 - room.y as f32) * 8.0))).collect();
                let size = (room.w.clamp(1, 4000), room.h.clamp(1, 4000));
                let tile = tools.tile(Tile::Shape(own.clone(), *color), || {
                    let mut c = Canvas::new(size.0 as usize, size.1 as usize);
                    let mut path = Path::default();
                    for (n, p) in own.iter().enumerate() {
                        let p = (p.0 as f32 / 8.0, p.1 as f32 / 8.0);
                        if n == 0 { path.go(p) } else { path.to(p) }
                    }
                    path.close();
                    c.fill(&path, Rule::Winding, &Ink::Flat(breener_picture::Rgba(*color)));
                    Some(c.image())
                });
                if let Some(t) = tile {
                    blit_over(fb, t, room.x, room.y);
                }
            }
            Item::Picture { id, first, step, .. } => {
                if let Some((t, size)) = brush.ready(*id) {
                    let origin = (place.x(first[0]), place.y(first[1]));
                    fb.push_clip(room);
                    let one = step.0 <= 0.0 && step.1 <= 0.0;
                    if one {
                        blit_over(fb, t, origin.0, origin.1);
                    } else {
                        let over = meet(room, clip);
                        // Steps are whole pixels of the screen, or the seams would show.
                        let (sx, sy) = (whole(step.0 * scale).max(1), whole(step.1 * scale).max(1));
                        let start = |from: i32, origin: i32, step: i32| origin + (from - origin).div_euclid(step) * step;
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
                        blit_over_parts(fb, t, &parts);
                    }
                    fb.pop_clip();
                }
            }
            _ => {}
        }
        fb.pop_clip();
    });
    texts.flush(fb, tools, brush);
    fb.pop_clip();
}
/// The bytes of a text again, for as long as the text itself is there.
fn shorten<'s>(text: &'s Text, part: &[u8]) -> &'s [u8] {
    let all = text.shown.as_bytes();
    let at = (part.as_ptr() as usize).saturating_sub(all.as_ptr() as usize);
    all.get(at..at + part.len()).unwrap_or_default()
}

const SIDE: i32 = 128;
/// A rectangle in a color that things can shine through.
pub fn fill(fb: &mut Surface, tools: &mut Tools, a: Area, color: Color) {
    match color[3] {
        0 => {}
        255 => libgfx::shapes::fill_rect(fb, a.x, a.y, a.w, a.h, ink(color)),
        _ => {
            let tile = tools.tile(Tile::Flat(color), || Some(Image { w: SIDE as u32, h: SIDE as u32, pixels: vec![color; (SIDE * SIDE) as usize], opaque: false }));
            if let Some(t) = tile {
                let clip = fb.clip();
                let mut parts = Vec::new();
                spread(&mut parts, meet(a, clip), (0, 0), (SIDE, SIDE));
                blit_over_parts(fb, t, &parts);
            }
        }
    }
}
/// Fill an area with copies of a part of a tile.
fn spread(parts: &mut Vec<(Area, (i32, i32))>, a: Area, from: (i32, i32), size: (i32, i32)) {
    if size.0 <= 0 || size.1 <= 0 {
        return;
    }
    let mut y = 0;
    while y < a.h {
        let mut x = 0;
        while x < a.w {
            parts.push((Area::new(a.x + x, a.y + y, size.0.min(a.w - x), size.1.min(a.h - y)), from));
            x += size.0;
        }
        y += size.1;
    }
}

/// A shape with round corners, its line alone, or its shadow. A tile has the corners and a bit of each side between
/// them, and the sides are as many copies of that bit as it takes.
pub fn round(fb: &mut Surface, tools: &mut Tools, a: Area, mut radius: [i32; 4], width: Option<[i32; 4]>, blur: i32, color: Color) {
    if a.w <= 0 || a.h <= 0 || color[3] == 0 {
        return;
    }
    let most = a.w.min(a.h) / 2;
    radius = radius.map(|r| r.clamp(0, most));
    const MIDDLE: i32 = 64;
    let line = width.map_or(0, |w| w.into_iter().max().unwrap_or(0));
    let corner = radius.into_iter().max().unwrap_or(0).max(line) + blur + 1;
    let small = a.w < 2 * corner + MIDDLE || a.h < 2 * corner + MIDDLE;
    let (w, h) = if small { (a.w, a.h) } else { (2 * corner + MIDDLE, 2 * corner + MIDDLE) };
    if w > 4000 || h > 4000 {
        return fill(fb, tools, a, color);
    }
    let key = Tile::Round { size: small.then_some((w, h)), radius, width, blur, color };
    let tile = tools.tile(key, || {
        let (tw, th) = ((w + 2 * blur) as usize, (h + 2 * blur) as usize);
        let mut c = Canvas::new(tw, th);
        let b = blur as f32;
        let r = |n: usize, x: i32, y: i32| ((radius[n] - x).max(0) as f32, (radius[n] - y).max(0) as f32);
        let mut path = Path::default();
        path.rect((b, b, w as f32, h as f32), [r(0, 0, 0), r(1, 0, 0), r(2, 0, 0), r(3, 0, 0)]);
        if let Some([top, right, bottom, left]) = width {
            let inner = (b + left as f32, b + top as f32, (w - left - right) as f32, (h - top - bottom) as f32);
            if inner.2 > 0.0 && inner.3 > 0.0 {
                path.rect(inner, [r(0, left, top), r(1, right, top), r(2, right, bottom), r(3, left, bottom)]);
            }
        }
        c.fill(&path, Rule::Even, &Ink::Flat(breener_picture::Rgba(color)));
        let mut image = c.image();
        if blur > 0 {
            soften(&mut image, blur, color);
        }
        Some(image)
    });
    let Some(t) = tile else { return };
    if small {
        return blit_over(fb, t, a.x - blur, a.y - blur);
    }
    let c = corner + blur;
    let (x0, y0) = (a.x - blur, a.y - blur);
    let (x1, y1) = (x0 + c, y0 + c);
    let (x2, y2) = (a.x + a.w + blur - c, a.y + a.h + blur - c);
    let far = c + MIDDLE;
    let mut parts = vec![
        (Area::new(x0, y0, c, c), (0, 0)),
        (Area::new(x2, y0, c, c), (far, 0)),
        (Area::new(x0, y2, c, c), (0, far)),
        (Area::new(x2, y2, c, c), (far, far)),
    ];
    spread(&mut parts, Area::new(x1, y0, x2 - x1, c), (c, 0), (MIDDLE, c));
    spread(&mut parts, Area::new(x1, y2, x2 - x1, c), (c, far), (MIDDLE, c));
    spread(&mut parts, Area::new(x0, y1, c, y2 - y1), (0, c), (c, MIDDLE));
    spread(&mut parts, Area::new(x2, y1, c, y2 - y1), (far, c), (c, MIDDLE));
    if width.is_none() && color[3] < 255 {
        spread(&mut parts, Area::new(x1, y1, x2 - x1, y2 - y1), (c, c), (MIDDLE, MIDDLE));
    }
    // Only what is seen: the middle of a large shadow has very many parts.
    let clip = fb.clip();
    parts.retain(|p| {
        let m = meet(p.0, clip);
        m.w > 0 && m.h > 0
    });
    blit_over_parts(fb, t, &parts);
    if width.is_none() && color[3] == 255 {
        libgfx::shapes::fill_rect(fb, x1, y1, x2 - x1, y2 - y1, ink(color));
    }
}
/// Spread how much is hidden as a normal distribution does. Half of BLUR is its deviation, as CSS has it.
fn soften(image: &mut Image, blur: i32, color: Color) {
    let sigma = blur as f32 / 2.0;
    let weights: Vec<f32> = (-blur..=blur).map(|d| (-(d * d) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = weights.iter().sum();
    let (w, h) = (image.w as usize, image.h as usize);
    let mut a: Vec<f32> = image.pixels.iter().map(|p| f32::from(p[3])).collect();
    for (count, length, step, next) in [(h, w, 1, w), (w, h, w, 1)] {
        let mut row = vec![0.0; length];
        for n in 0..count {
            for (i, v) in row.iter_mut().enumerate() {
                *v = a[n * next + i * step];
            }
            for i in 0..length {
                let mut total = 0.0;
                for (k, weight) in weights.iter().enumerate() {
                    if let Some(v) = (i + k).checked_sub(blur as usize).and_then(|j| row.get(j)) {
                        total += v * weight;
                    }
                }
                a[n * next + i * step] = total / sum;
            }
        }
    }
    for (p, v) in image.pixels.iter_mut().zip(a) {
        *p = [color[0], color[1], color[2], v.round().clamp(0.0, 255.0) as u8];
    }
}
