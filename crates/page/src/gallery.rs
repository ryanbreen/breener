//! The pictures of a page: as files, and as the pixels that the window has of them. A file is asked for when the
//! page needs it, and pixels are made only for what is near to what somebody sees.

use crate::paint::{Art, Change, Gallery};
use breener_css::style::{Filter, Gradient, Reach, Spread};
use breener_css::{Color, Len, Rgba, Style};
use breener_dom::{Document, NodeId};
use breener_layout::{svg_size, Natural};
use breener_picture::paint::{pick, ramp, Stop};
use breener_picture::{decode, signs, size, svg, Image};
use breener_text::Fonts;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// How many bytes of pixels the window has of one page, and how many pictures. What is farthest from the seen part goes
/// first. They are on the graphics device, of which Breenix gives a program 192 MB in 256 parts.
pub const TOGETHER: usize = if cfg!(target_os = "breenix") { 80 << 20 } else { 192 << 20 };
pub const MANY: usize = if cfg!(target_os = "breenix") { 120 } else { 2000 };
/// No picture has more pixels than this, whatever its file says.
const MOST: u64 = 1 << 27;

enum File {
    Waiting,
    Broken,
    Pixels(Vec<u8>, Natural),
    Drawing(Box<(Document, NodeId)>, Natural),
}
#[derive(PartialEq, Eq, Hash, Clone)]
enum Key {
    Url(Rc<str>),
    Svg(NodeId),
    Sign(char, u32, [u8; 4]),
    Letter(char),
    /// A gradient by what it says.
    Gradient(String),
    Mask(Box<Key>, [u8; 4]),
    Cut(Box<Key>, [[u32; 4]; 2]),
    Turned(Box<Key>, (u32, u32), [u32; 6], [u32; 4], (u32, u32)),
    /// A filter or words by what they say.
    Filtered(Box<Key>, String),
    Words(String),
    Rows(Box<Key>, (u32, u32), u32),
}
struct Slot {
    id: u32,
    art: Art,
    size: (u32, u32),
    /// Where it is highest on the page, and whether it is drawn elsewhere too.
    y: f32,
    many: bool,
    used: bool,
    /// In how many places of the list.
    uses: u32,
    always: bool,
    sent: bool,
}

#[derive(Default)]
pub struct Pictures {
    files: HashMap<Rc<str>, File>,
    /// Addresses that somebody has to ask for.
    pub wanted: RefCell<Vec<Rc<str>>>,
    /// Those that can wait until they are near, and where the ones are that do.
    pub lazy: HashSet<Rc<str>>,
    later: Vec<(Rc<str>, f32)>,
    /// Those that have a box, which is larger or smaller once they are there.
    boxed: HashSet<Rc<str>>,
    slots: HashMap<(Key, (u32, u32)), Slot>,
    last: u32,
    pub styles: HashMap<NodeId, Rc<Style>>,
    /// The part of the page that is seen, and a bit around it.
    pub near: (f32, f32),
    /// The part that is seen alone.
    pub seen: (f32, f32),
    /// Some that are near had no room, so others have to go as soon as the page is scrolled.
    pub tight: bool,
    /// Nobody sees the page, so the window wants none.
    hidden: bool,
}

impl Pictures {
    pub fn arrived(&mut self, url: &str, bytes: Vec<u8>) {
        let file = if let Some((w, h)) = size(&bytes) {
            File::Pixels(bytes, Natural { width: Some(w as f32), height: Some(h as f32), ratio: None })
        } else {
            match svg::read(&bytes) {
                Some((doc, root)) => {
                    let natural = doc.el(root).map(svg_size).unwrap_or_default();
                    File::Drawing(Box::new((doc, root)), natural)
                }
                None => File::Broken,
            }
        };
        self.files.insert(url.into(), file);
    }
    pub fn failed(&mut self, url: &str) {
        self.files.insert(url.into(), File::Broken);
    }
    fn want(&mut self, url: &Rc<str>) {
        if !self.files.contains_key(url) {
            self.files.insert(url.clone(), File::Waiting);
            self.wanted.borrow_mut().push(url.clone());
        }
    }
    /// Ask for what the boxes wanted to know the size of.
    pub fn note(&mut self, seen: Vec<Rc<str>>) {
        for url in seen {
            self.boxed.insert(url.clone());
            if !self.lazy.contains(&url) {
                self.want(&url);
            }
        }
    }

    /// Whether boxes wait for the size of a picture.
    pub fn is_boxed(&self, url: &str) -> bool {
        self.boxed.contains(url)
    }
    /// Somebody looks at another part of the page: ask for those that waited for that.
    pub fn look(&mut self, seen: (f32, f32), near: (f32, f32)) {
        (self.seen, self.near) = (seen, near);
        let due: Vec<Rc<str>> = self.later.extract_if(.., |l| l.1 < near.1).map(|l| l.0).collect();
        due.iter().for_each(|u| self.want(u));
    }

    /// Whether somebody sees the page from now on. The window has no picture of it at that time.
    pub fn show(&mut self, now: bool) {
        self.hidden = !now;
        self.slots.values_mut().for_each(|s| s.sent = false);
    }
    /// Before the page is drawn again.
    pub fn start(&mut self) {
        self.later.clear();
        self.slots.values_mut().for_each(|s| (s.used, s.uses) = (false, 0));
    }
    /// Give the window what it needs now, and take back what is far away or gone.
    pub fn settle(&mut self, doc: &Document, fonts: &Fonts, mut send: impl FnMut(u32, Option<Image>)) {
        if self.hidden {
            return self.slots.retain(|_, s| s.used);
        }
        let ((top, bottom), seen) = (self.near, self.seen);
        let high = bottom - top;
        let files = (&self.files, &self.styles);
        let mut all: Vec<(f32, &mut Slot)> = Vec::new();
        for s in self.slots.values_mut() {
            let tall = s.size.1 as f32;
            // One that is drawn in several places is always near.
            let y = if s.many { s.y.max(top) } else { s.y };
            let is_near = s.used && (s.always || y < bottom && y + tall > top);
            let is_far = !s.used || !s.always && (y > bottom + high || y + tall < top - high);
            if is_near || s.sent && !is_far {
                let away = if s.always { 0.0 } else { (y - seen.1).max(seen.0 - y - tall).max(0.0) };
                all.push((away, s));
            } else if s.sent {
                send(s.id, None);
                s.sent = false;
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        let mut room = TOGETHER;
        self.tight = false;
        let mut new = Vec::new();
        for (_, s) in all {
            let bytes = (s.size.0 as usize * s.size.1 as usize * 4).max(TOGETHER / MANY);
            match room.checked_sub(bytes) {
                Some(rest) => {
                    room = rest;
                    if !s.sent {
                        new.push(s);
                    }
                }
                None => {
                    self.tight = true;
                    if std::mem::take(&mut s.sent) {
                        send(s.id, None);
                    }
                }
            }
        }
        // What is far went away before, so that there is room for these.
        let mut new = new.into_iter().peekable();
        while new.peek().is_some() {
            // Files are read on all processors, some at a time, and those that are seen come first.
            let mut some: Vec<(&mut Slot, Option<&[u8]>)> = Vec::new();
            while let Some(s) = new.next_if(|_| some.len() < TURNS) {
                let file = plain(files.0, &s.art);
                some.push((s, file));
            }
            let images: Vec<Option<Option<Image>>> = std::thread::scope(|t| {
                let all: Vec<_> = some.iter().map(|(s, file)| file.map(|bytes| (bytes, s.size))).map(|f| f.map(|(bytes, size)| t.spawn(move || decode(bytes, MOST, size).ok()))).collect();
                all.into_iter().map(|h| h.map(|h| h.join().ok().flatten())).collect()
            });
            for ((s, _), image) in some.into_iter().zip(images) {
                if let Some(image) = image.unwrap_or_else(|| make(files, &s.art, s.size, doc, fonts)) {
                    send(s.id, Some(image));
                }
                s.sent = true;
            }
        }
        self.slots.retain(|_, s| s.used);
    }
}

/// The files, and the styles of all elements of drawings in the page.
type Known<'a> = (&'a HashMap<Rc<str>, File>, &'a HashMap<NodeId, Rc<Style>>);

/// The file of a picture that is drawn as it is, and is no giant: several of those at once would take too much room.
fn plain<'a>(files: &'a HashMap<Rc<str>, File>, art: &Art) -> Option<&'a [u8]> {
    let Art::Url(u) = art else { return None };
    let File::Pixels(bytes, n) = files.get(u)? else { return None };
    (n.width? * n.height? < 4e6).then_some(bytes)
}
/// How many files are read at once.
const TURNS: usize = 8;

fn make(files: Known, art: &Art, size: (u32, u32), doc: &Document, fonts: &Fonts) -> Option<Image> {
    match art {
        Art::Url(u) => match files.0.get(u)? {
            File::Pixels(bytes, _) => decode(bytes, MOST, size).ok(),
            File::Drawing(d, _) => Some(svg::draw(&d.0, d.1, size, &Rc::new(Style { fill: Color::Is(Rgba::BLACK), ..Style::initial(false) }), Some(fonts), None)),
            _ => None,
        },
        Art::Svg(n, style) => Some(svg::draw(doc, *n, size, style, Some(fonts), Some(&files.1))),
        Art::Sign(c, thick, color) => Some(signs::draw(*c, size, *thick, *color)),
        Art::Letter(c) => decode(&fonts.picture(*c)?, MOST, size).ok(),
        Art::Gradient(g, text, scale) => Some(gradient(g, *text, size, *scale)),
        Art::Mask(of, color) => {
            let mut image = make(files, of, size, doc, fonts)?;
            let [r, g, b, a] = color.0;
            for p in &mut image.pixels {
                *p = [r, g, b, (u32::from(p[3]) * u32::from(a) / 255) as u8];
            }
            image.opaque = false;
            Some(image)
        }
        Art::Cut(of, at, r) => {
            let mut image = make(files, of, size, doc, fonts)?;
            round_off(&mut image, *at, *r);
            Some(image)
        }
        Art::Turned(of, own, m, cut, step) => Some(turned(&make(files, of, *own, doc, fonts)?, m, cut, *step, size)),
        Art::Filtered(of, filters) => {
            let mut image = make(files, of, size, doc, fonts)?;
            // Most pictures have few colors beside each other.
            let mut last = ([0; 4], Filter::of(filters, [0; 4]));
            for p in &mut image.pixels {
                if last.0 != *p {
                    last = (*p, Filter::of(filters, *p));
                }
                *p = last.1;
            }
            Some(image)
        }
        Art::Rows(of, own, from) => {
            let mut image = make(files, of, *own, doc, fonts)?;
            let (from, count) = (*from as usize * own.0 as usize, size.0 as usize * size.1 as usize);
            image.pixels.truncate(from + count);
            image.pixels.drain(..from.min(image.pixels.len()));
            (image.w, image.h) = size;
            (image.pixels.len() == count).then_some(image)
        }
        Art::Words(w) => match &**w {
            Change::Words { shown, font, slant, bold, size: own, spacing, color, m } => Some(svg::words(fonts, *font, shown, (*own, *spacing), (*slant, *bold), Rgba(*color), *m, size)),
            _ => None,
        },
    }
}

impl Gallery for Pictures {
    fn natural(&self, url: &str) -> Option<Natural> {
        match self.files.get(url)? {
            File::Pixels(_, n) | File::Drawing(_, n) => Some(*n),
            _ => None,
        }
    }
    fn number(&mut self, art: &Art, size: (u32, u32), y: Option<f32>) -> Option<u32> {
        let always = y.is_none();
        let y = y.unwrap_or(self.near.0);
        let key = self.key(art, y)?;
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let last = &mut self.last;
        let slot = self.slots.entry((key, size)).or_insert_with(|| {
            *last += 1;
            Slot { id: *last, art: art.clone(), size, y, many: false, used: false, uses: 0, always: false, sent: false }
        });
        slot.many = slot.used && (slot.many || (slot.y - y).abs() > 1.0);
        slot.y = if slot.used { slot.y.min(y) } else { y };
        slot.always = always || slot.used && slot.always;
        slot.used = true;
        slot.uses += 1;
        Some(slot.id)
    }
    fn changed(&mut self, id: u32, change: Change, size: (u32, u32), y: Option<f32>) -> Option<u32> {
        if let Change::Words { .. } = change {
            return self.number(&Art::Words(Box::new(change)), size, y);
        }
        let old = self.slots.values_mut().find(|s| s.id == id)?;
        let (art, own, always) = (old.art.clone(), old.size, old.always);
        // It is not seen as it was, unless it stands elsewhere too.
        old.uses = old.uses.saturating_sub(1);
        old.used = old.uses > 0;
        let art = match change {
            Change::Turned(m, cut, step) => Art::Turned(Box::new(art), own, m, cut, step),
            Change::Filtered(f) => Art::Filtered(Box::new(art), f),
            Change::Size | Change::Words { .. } => art,
        };
        self.number(&art, size, y.filter(|_| !always))
    }
}

impl Pictures {
    fn key(&mut self, art: &Art, y: f32) -> Option<Key> {
        Some(match art {
            Art::Url(u) => {
                if self.natural(u).is_none() {
                    if !self.lazy.contains(u) || y < self.near.1 {
                        self.want(u);
                    } else if !self.files.contains_key(u) {
                        self.later.push((u.clone(), y));
                    }
                    return None;
                }
                Key::Url(u.clone())
            }
            Art::Svg(n, _) => Key::Svg(*n),
            Art::Sign(c, thick, color) => Key::Sign(*c, thick.to_bits(), color.0),
            Art::Letter(c) => Key::Letter(*c),
            Art::Gradient(g, c, scale) => Key::Gradient(format!("{g:?}{c:?}{scale}")),
            Art::Mask(of, c) => Key::Mask(Box::new(self.key(of, y)?), c.0),
            Art::Cut(of, at, r) => Key::Cut(Box::new(self.key(of, y)?), [at, r].map(|n| n.map(f32::to_bits))),
            Art::Turned(of, own, m, cut, step) => Key::Turned(Box::new(self.key(of, y)?), *own, m.map(f32::to_bits), cut.map(f32::to_bits), *step),
            Art::Filtered(of, f) => Key::Filtered(Box::new(self.key(of, y)?), format!("{f:?}")),
            Art::Words(w) => Key::Words(format!("{w:?}")),
            Art::Rows(of, own, from) => Key::Rows(Box::new(self.key(of, y)?), *own, *from),
        })
    }
}

/// A part of a picture, moved by M, in a picture of this size.
fn turned(from: &Image, m: &[f32; 6], cut: &[f32; 4], step: (u32, u32), (w, h): (u32, u32)) -> Image {
    let mut out = Image { w, h, pixels: vec![[0; 4]; w as usize * h as usize], opaque: false };
    let Some(back) = svg::invert(*m) else { return out };
    // What a pixel that is not in the middle of another one gets from the four around it.
    let at = |x: i64, y: i64| -> [f32; 4] {
        let inside = x as f32 + 0.5 >= cut[0] && y as f32 + 0.5 >= cut[1] && (x as f32 + 0.5) < cut[0] + cut[2] && (y as f32 + 0.5) < cut[1] + cut[3];
        let (x, y) = (x.rem_euclid(i64::from(step.0.max(1))), y.rem_euclid(i64::from(step.1.max(1))));
        if !inside || x >= i64::from(from.w) || y >= i64::from(from.h) {
            return [0.0; 4];
        }
        let p = from.pixels[(y * i64::from(from.w) + x) as usize].map(f32::from);
        let a = p[3] / 255.0;
        [p[0] * a, p[1] * a, p[2] * a, p[3]]
    };
    for (n, pixel) in out.pixels.iter_mut().enumerate() {
        let (x, y) = ((n as u32 % w) as f32 + 0.5, (n as u32 / w) as f32 + 0.5);
        let (sx, sy) = (back[0] * x + back[2] * y + back[4] - 0.5, back[1] * x + back[3] * y + back[5] - 0.5);
        if !(cut[0] - 1.0..=cut[0] + cut[2]).contains(&sx) || !(cut[1] - 1.0..=cut[1] + cut[3]).contains(&sy) {
            continue;
        }
        // A turn by a right angle takes each pixel as it is.
        let (sx, sy) = [sx, sy].map(|n| if (n - n.round()).abs() < 0.01 { n.round() } else { n }).into();
        let (fx, fy) = (sx - sx.floor(), sy - sy.floor());
        let (x0, y0) = (sx.floor() as i64, sy.floor() as i64);
        let mut sum = [0.0f32; 4];
        for (px, py, part) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x0 + 1, y0, fx * (1.0 - fy)), (x0, y0 + 1, (1.0 - fx) * fy), (x0 + 1, y0 + 1, fx * fy)] {
            if part > 0.0 {
                let c = at(px, py);
                (0..4).for_each(|k| sum[k] += c[k] * part);
            }
        }
        if sum[3] > 0.5 {
            let c = |k: usize| (sum[k] / sum[3] * 255.0 + 0.5) as u8;
            *pixel = [c(0), c(1), c(2), (sum[3] + 0.5) as u8];
        }
    }
    out
}

/// Take away what is outside the round corners of a box.
fn round_off(image: &mut Image, [x, y, w, h]: [f32; 4], radius: [f32; 4]) {
    let most = (w.min(h) / 2.0).max(0.0);
    for (n, r) in radius.iter().map(|r| r.min(most)).enumerate().filter(|(_, r)| *r > 0.0) {
        let (right, low) = (n == 1 || n == 2, n >= 2);
        let (cx, cy) = (if right { x + w - r } else { x + r }, if low { y + h - r } else { y + r });
        let range = |from: f32, to: f32, most: u32| from.floor().clamp(0.0, most as f32) as u32..to.ceil().clamp(0.0, most as f32) as u32;
        for py in if low { range(cy, cy + r, image.h) } else { range(cy - r, cy, image.h) } {
            for px in if right { range(cx, cx + r, image.w) } else { range(cx - r, cx, image.w) } {
                let far = (px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy) - r;
                if far > -0.5 {
                    let p = &mut image.pixels[(py * image.w + px) as usize];
                    p[3] = (f32::from(p[3]) * (0.5 - far).max(0.0)) as u8;
                    image.opaque = false;
                }
            }
        }
    }
}

/// How far a round gradient goes to the right and down (CSS Images 3, section 3.2.1).
fn round_reach(circle: bool, reach: &Reach, (x, y): (f32, f32), (w, h): (f32, f32), len: &dyn Fn(&Len, f32) -> f32) -> (f32, f32) {
    let (left, right, up, down) = (x.abs(), (w - x).abs(), y.abs(), (h - y).abs());
    let least = |r: (f32, f32)| (r.0.max(1e-3), r.1.max(1e-3));
    least(match reach {
        Reach::Is(rx, ry) => (len(rx, w), len(ry, h)),
        Reach::To { far, corner } => {
            let (sx, sy) = if *far { (left.max(right), up.max(down)) } else { (left.min(right), up.min(down)) };
            match (circle, corner) {
                (true, false) => { let r = if *far { sx.max(sy) } else { sx.min(sy) }; (r, r) }
                (true, true) => (sx.hypot(sy), sx.hypot(sy)),
                (false, false) => (sx, sy),
                // Through the corner, in the shape that it would have to the sides.
                (false, true) => (sx * std::f32::consts::SQRT_2, sy * std::f32::consts::SQRT_2),
            }
        }
    })
}

/// A gradient in so many pixels (CSS Images 3, section 3).
fn gradient(g: &Gradient, text: Rgba, (w, h): (u32, u32), scale: f32) -> Image {
    let (fw, fh) = (w as f32, h as f32);
    // The line along which the colors change, and how long it is.
    let (dx, dy) = match g.corner {
        Some((x, y)) if x != 0.0 && y != 0.0 => {
            let long = fw.hypot(fh);
            (x * fh / long, y * fw / long)
        }
        Some((x, y)) => (x, y),
        None => { let (sin, cos) = g.angle.to_radians().sin_cos(); (sin, -cos) }
    };
    let straight = ((fw * dx).abs() + (fh * dy).abs()).max(1e-3);
    // A length is so many pixels of the page.
    let len = |l: &Len, whole: f32| l.exact(Some(whole / scale)).map_or(0.0, |n| n * scale);
    let place = |at: &(Len, Len)| (len(&at.0, fw), len(&at.1, fh));
    // Where the middle is, and how far it goes to the right and down.
    let (long, middle, (rx, ry)) = match &g.shape {
        Spread::Straight => (straight, (fw / 2.0, fh / 2.0), (1.0, 1.0)),
        Spread::Around { at } => (1.0, place(at), (1.0, 1.0)),
        Spread::Round { circle, reach, at } => {
            let (x, y) = place(at);
            let r = round_reach(*circle, reach, (x, y), (fw, fh), &len);
            (r.0, (x, y), r)
        }
    };
    let mut stops: Vec<(Option<f32>, Rgba)> = g.stops.iter().map(|(c, at)| (at.as_ref().and_then(|l: &Len| l.exact(Some(long / scale))).map(|n| n * scale / long), c.with(text))).collect();
    let count = stops.len();
    if count == 0 {
        return Image { w, h, pixels: vec![[0; 4]; (w * h) as usize], opaque: false };
    }
    stops[0].0.get_or_insert(0.0);
    stops[count - 1].0.get_or_insert(1.0);
    let mut low = 0.0f32;
    for s in &mut stops {
        if let Some(at) = &mut s.0 {
            *at = at.max(low);
            low = *at;
        }
    }
    let mut n = 1;
    while n < count {
        if stops[n].0.is_none() {
            let end = (n..count).find(|k| stops[*k].0.is_some()).unwrap_or(count - 1);
            let (a, b) = (stops[n - 1].0.unwrap_or(0.0), stops[end].0.unwrap_or(1.0));
            let parts = (end - n + 1) as f32;
            for k in n..end {
                stops[k].0 = Some(a + (b - a) * (k - n + 1) as f32 / parts);
            }
            n = end;
        }
        n += 1;
    }
    let (first, last) = (stops[0].0.unwrap_or(0.0), stops[count - 1].0.unwrap_or(1.0));
    // The table goes from 0 to 1, and one that repeats goes from its first stop to its last.
    let (start, room) = if g.repeats { (first, (last - first).max(1e-4)) } else { (first.min(0.0), last.max(1.0) - first.min(0.0)) };
    let table = ramp(&stops.iter().map(|(at, color)| Stop { at: (at.unwrap_or(0.0) - start) / room, color: *color }).collect::<Vec<_>>());
    let mut opaque = true;
    let mut pixels = Vec::with_capacity(w as usize * h as usize);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5 - middle.0, y as f32 + 0.5 - middle.1);
            let t = match g.shape {
                Spread::Straight => (px * dx + py * dy) / long + 0.5,
                Spread::Round { .. } => (px / rx).hypot(py / ry),
                Spread::Around { .. } => ((px.atan2(-py).to_degrees() - g.angle) / 360.0).rem_euclid(1.0),
            };
            let c = pick(&table, (t - start) / room, u8::from(g.repeats));
            opaque &= c[3] > 0.998;
            let own = |n: usize| if c[3] > 0.0 { (c[n] / c[3] * 255.0 + 0.5) as u8 } else { 0 };
            pixels.push([own(0), own(1), own(2), (c[3] * 255.0 + 0.5) as u8]);
        }
    }
    Image { w, h, pixels, opaque }
}
