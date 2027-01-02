//! The pictures and the shapes of a page, and which of them are on the graphics device. What takes long to make is made
//! by a thread of the page's own, which the window waits for only a moment and can leave behind.

use crate::account::{Account, Gate, Hold};
use breener_page::scene::Color;
use breener_picture::paint::{Canvas, Ink, Path, Rule};
use breener_picture::{Image, Rgba};
use libgfx::blit::Texture;
use libimg::Decoded;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

/// How many shapes of a page may be on the graphics device at once, and how many bytes of them. Breenix gives a program
/// 256 things there and 192 MB, and letters need their part of it.
const THINGS: usize = if cfg!(target_os = "breenix") { 60 } else { 1000 };
const BYTES: usize = if cfg!(target_os = "breenix") { 24 << 20 } else { 160 << 20 };
/// The same for its pictures, which are nowhere else. A page sends no more than that by itself.
pub const PICTURES: usize = breener_page::TOGETHER;
/// What a small one counts for, so that there are not too many.
pub const LEAST: usize = PICTURES / breener_page::MANY;
/// How many shapes a page may have that are ready to be drawn, and their bytes.
const SHAPES: usize = 2000;
const SHAPE_BYTES: usize = 160 << 20;
/// A shape of fewer steps than this is made in far less than a millisecond.
const SMALL: usize = 1 << 17;
/// How many shapes may wait to be made.
const WAITING: usize = 64;

/// A shape that is drawn once and used in many places.
#[derive(PartialEq, Eq, Hash, Clone, Debug)]
pub enum Tile {
    Flat(Color),
    /// A shape with round corners: its size, its corners, its line if it has one, and how soft it is.
    Round { size: (i32, i32), radius: [i32; 4], width: Option<[i32; 4]>, blur: i32, color: Color },
    /// The corners in eighths of a pixel, and the size.
    Shape(Vec<(i32, i32)>, (i32, i32), Color),
    /// A letter: its lines in parts of 64 of a pixel, from where each begins to where it ends, and the size.
    Letter(Vec<[i32; 4]>, (i32, i32), Color),
}
pub const SIDE: i32 = 128;
impl Tile {
    /// About how much there is to do for it.
    pub fn steps(&self) -> usize {
        let (w, h) = self.size();
        let each = match self {
            Self::Flat(_) => 1,
            Self::Round { blur, .. } => 2 + 4 * (*blur).max(0) as usize,
            Self::Shape(points, ..) => 2 + points.len() / 8,
            Self::Letter(lines, ..) => 2 + lines.len() / 8,
        };
        w.saturating_mul(h).saturating_mul(each)
    }
    fn size(&self) -> (usize, usize) {
        let (w, h) = match self {
            Self::Flat(_) => (SIDE, SIDE),
            Self::Round { size, blur, .. } => (size.0 + 2 * blur, size.1 + 2 * blur),
            Self::Shape(_, size, _) | Self::Letter(_, size, _) => *size,
        };
        (w.max(0) as usize, h.max(0) as usize)
    }
    /// Draw it, and have it ready for the device.
    pub fn made(&self, gone: &AtomicBool) -> Option<Decoded<'static>> {
        self.make(gone).filter(|_| !gone.load(Ordering::Relaxed)).and_then(|i| pack(i.w, i.h, i.pixels.into_flattened()))
    }
    /// None if nobody wants it any more.
    fn make(&self, gone: &AtomicBool) -> Option<Image> {
        let (w, h) = self.size();
        match self {
            Self::Flat(color) => Some(Image { w: w as u32, h: h as u32, pixels: vec![*color; w * h], opaque: false }),
            Self::Round { size, radius, width, blur, color } => {
                let mut c = Canvas::new(w, h);
                let b = *blur as f32;
                let r = |n: usize, x: i32, y: i32| ((radius[n].saturating_sub(x)).max(0) as f32, (radius[n].saturating_sub(y)).max(0) as f32);
                let mut path = Path::default();
                path.rect((b, b, size.0 as f32, size.1 as f32), [r(0, 0, 0), r(1, 0, 0), r(2, 0, 0), r(3, 0, 0)]);
                if let Some([top, right, bottom, left]) = *width {
                    let (wide, high) = (size.0.saturating_sub(left).saturating_sub(right), size.1.saturating_sub(top).saturating_sub(bottom));
                    if wide > 0 && high > 0 {
                        path.rect((b + left as f32, b + top as f32, wide as f32, high as f32), [r(0, left, top), r(1, right, top), r(2, right, bottom), r(3, left, bottom)]);
                    }
                }
                c.fill(&path, Rule::Even, &Ink::Flat(Rgba(*color)));
                let mut image = c.image();
                if *blur > 0 {
                    soften(&mut image, *blur, *color, gone)?;
                }
                Some(image)
            }
            Self::Shape(points, _, color) => {
                let mut c = Canvas::new(w, h);
                let mut path = Path::default();
                for (n, p) in points.iter().enumerate() {
                    let p = (p.0 as f32 / 8.0, p.1 as f32 / 8.0);
                    if n == 0 { path.go(p) } else { path.to(p) }
                }
                path.close();
                c.fill(&path, Rule::Winding, &Ink::Flat(Rgba(*color)));
                Some(c.image())
            }
            Self::Letter(lines, _, color) => {
                let mut c = Canvas::new(w, h);
                let mut path = Path::default();
                let mut at = None;
                for [x0, y0, x1, y1] in lines.iter().map(|l| l.map(|v| v as f32 / 64.0)) {
                    if at != Some((x0, y0)) {
                        path.go((x0, y0));
                    }
                    path.to((x1, y1));
                    at = Some((x1, y1));
                }
                c.fill(&path, Rule::Winding, &Ink::Flat(Rgba(*color)));
                Some(c.image())
            }
        }
    }
}
/// Spread how much is hidden as a normal distribution does. Half of BLUR is its deviation, as CSS has it.
fn soften(image: &mut Image, blur: i32, color: Color, gone: &AtomicBool) -> Option<()> {
    let sigma = blur as f32 / 2.0;
    let weights: Vec<f32> = (-blur..=blur).map(|d| (-(d * d) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = weights.iter().sum();
    let (w, h) = (image.w as usize, image.h as usize);
    let mut a: Vec<f32> = image.pixels.iter().map(|p| f32::from(p[3])).collect();
    for (count, length, step, next) in [(h, w, 1, w), (w, h, w, 1)] {
        let mut row = vec![0.0; length];
        for n in 0..count {
            if gone.load(Ordering::Relaxed) {
                return None;
            }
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
    Some(())
}

/// Pixels as the graphics device takes them. It takes pictures only as files, so this goes through one that nothing is
/// pressed together in. It takes three times the memory of the pixels for as long as it lasts.
pub fn pack(w: u32, h: u32, pixels: Vec<u8>) -> Option<Decoded<'static>> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) * 4 != pixels.len() as u64 {
        return None;
    }
    const PART: usize = 65535;
    let row = w as usize * 4;
    let total = (row + 1) * h as usize;
    let length = 2 + total.div_ceil(PART) * 5 + total + 4;
    let mut out = Vec::with_capacity(length + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut head = Vec::new();
    head.extend_from_slice(&w.to_be_bytes());
    head.extend_from_slice(&h.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    let end = |out: &mut Vec<u8>, at: usize| {
        let sum = libimg::crc::crc32_parts(&[], &out[at..]);
        out.extend_from_slice(&sum.to_be_bytes());
    };
    let begin = |out: &mut Vec<u8>, name: &[u8; 4], length: u32| {
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(name);
        out.len() - 4
    };
    let at = begin(&mut out, b"IHDR", 13);
    out.extend_from_slice(&head);
    end(&mut out, at);
    let at = begin(&mut out, b"IDAT", u32::try_from(length).ok()?);
    out.extend_from_slice(&[0x78, 1]);
    let (mut a, mut b) = (1u32, 0u32);
    let (mut left, mut room) = (total, 0);
    for line in pixels.chunks_exact(row) {
        for mut bytes in [&[0][..], line] {
            for part in bytes.chunks(5552) {
                for v in part {
                    a += u32::from(*v);
                    b += a;
                }
                (a, b) = (a % 65521, b % 65521);
            }
            while !bytes.is_empty() {
                if room == 0 {
                    room = left.min(PART);
                    left -= room;
                    out.push(u8::from(left == 0));
                    out.extend_from_slice(&(room as u16).to_le_bytes());
                    out.extend_from_slice(&(!(room as u16)).to_le_bytes());
                }
                let (now, rest) = bytes.split_at(bytes.len().min(room));
                out.extend_from_slice(now);
                (bytes, room) = (rest, room - now.len());
            }
        }
    }
    drop(pixels);
    out.extend_from_slice(&(b << 16 | a).to_be_bytes());
    end(&mut out, at);
    let at = begin(&mut out, b"IEND", 0);
    end(&mut out, at);
    Decoded::png(&out).ok()
}

struct Thing {
    /// None for a shape that is still being made, or that nothing came of.
    image: Option<Decoded<'static>>,
    bytes: usize,
    texture: Option<Texture>,
    /// The device would not take it.
    refused: bool,
    /// When it was last drawn: the turn of the clock, and the frame.
    used: u64,
    frame: u64,
    _hold: Option<Hold>,
}

/// The thread that makes the shapes of a page.
struct Worker {
    jobs: Sender<(u64, Tile)>,
    done: Receiver<(u64, Option<Decoded<'static>>)>,
    /// Nobody wants anything of it any more.
    gone: Arc<AtomicBool>,
    /// Somebody looks for it only when called.
    late: Arc<AtomicBool>,
    waiting: usize,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Relaxed);
    }
}
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A picture on the device, and what it counts for.
pub type Picture = (Texture, Vec<Hold>);

#[derive(Default)]
pub struct Shelf {
    pictures: HashMap<u32, Picture>,
    things: HashMap<u64, Thing>,
    /// What is on the device, the one that was not drawn for the longest time first.
    order: BTreeMap<u64, u64>,
    bytes: usize,
    clock: u64,
    frame: u64,
    shapes: HashMap<Tile, u64>,
    shape_bytes: usize,
    last: u64,
    swept: u64,
    /// There was no room for a shape, as others have it that the last frame drew.
    full: bool,
    worker: Option<Worker>,
    /// Make shapes here and now, as for the window's own few.
    pub at_once: bool,
    pub account: Option<Account>,
    /// What to do when a shape is ready after a frame went without it.
    pub wake: Option<Wake>,
}

impl Shelf {
    /// A new frame begins.
    pub fn begin(&mut self) {
        self.frame += 1;
    }
    /// What of a frame comes later: whether there is anything, for which the page is then drawn again.
    pub fn end(&mut self) -> bool {
        // Those that this one did not draw make room in the next.
        let now = self.frame;
        if std::mem::take(&mut self.full) && self.shapes.values().any(|id| self.things.get(id).is_some_and(|t| t.frame < now)) {
            if let Some(wake) = &self.wake {
                wake();
            }
            return true;
        }
        let Some(w) = self.worker.as_mut().filter(|w| w.waiting > 0) else { return false };
        w.late.store(true, Ordering::SeqCst);
        // What came just now called nobody.
        self.collect(None, 0) && self.wake.as_ref().is_some_and(|wake| {
            wake();
            true
        })
    }

    pub fn put(&mut self, id: u32, picture: Picture) {
        self.pictures.insert(id, picture);
    }
    pub fn forget(&mut self, id: u32) {
        self.pictures.remove(&id);
    }
    fn remove(&mut self, id: u64) {
        self.unload(id);
        self.things.remove(&id);
    }
    fn unload(&mut self, id: u64) {
        let Some(t) = self.things.get_mut(&id) else { return };
        if t.texture.take().is_some() {
            self.order.remove(&t.used);
            self.bytes -= t.bytes;
        }
    }
    pub fn has(&self, id: u32) -> bool {
        self.pictures.contains_key(&id)
    }
    /// Leave the graphics device, or start anew after it was lost. The page sends its pictures again when it is asked.
    pub fn rest(&mut self) {
        self.pictures.clear();
        for t in self.things.values_mut() {
            (t.texture, t.refused) = (None, false);
        }
        self.order.clear();
        self.bytes = 0;
    }

    /// A shape on the device. Those that were not drawn for the longest time go when there is no room for it. MAY says
    /// whether so many bytes can still go there in this frame.
    fn ready(&mut self, id: u64, may: &mut dyn FnMut(usize) -> bool) -> Option<&Texture> {
        self.clock += 1;
        let t = self.things.get_mut(&id)?;
        t.frame = self.frame;
        if t.texture.is_some() {
            self.order.remove(&t.used);
        } else {
            let bytes = t.bytes;
            if t.refused || t.image.is_none() || !may(bytes) {
                return None;
            }
            while let Some((_, old)) = self.order.first_key_value().filter(|_| self.order.len() >= THINGS || self.bytes + bytes > BYTES) {
                self.unload(*old);
            }
            let t = self.things.get_mut(&id)?;
            t.texture = t.image.clone().and_then(|i| Texture::from_decoded(i).ok());
            if t.texture.is_none() {
                t.refused = true;
                return None;
            }
            self.bytes += bytes;
        }
        let t = self.things.get_mut(&id)?;
        t.used = self.clock;
        self.order.insert(self.clock, id);
        t.texture.as_ref()
    }
    pub fn picture(&self, id: u32) -> Option<&Texture> {
        self.pictures.get(&id).map(|p| &p.0)
    }

    /// A shape on the device. None if it is not ready by UNTIL, or if there is no room for it beside all others of this
    /// frame.
    pub fn shape(&mut self, tile: Tile, until: Instant, may: &mut dyn FnMut(usize) -> bool) -> Option<&Texture> {
        let id = match self.shapes.get(&tile) {
            Some(id) => *id,
            None => self.ask(tile, until)?,
        };
        if self.things.get(&id)?.image.is_none() {
            self.collect(Some(until), id);
        }
        self.ready(id, may)
    }
    /// Take a shape that was made before anybody asked for it.
    pub fn stock(&mut self, tile: Tile, image: Decoded<'static>) {
        if !self.shapes.contains_key(&tile) {
            self.put_shape(tile, Some(image));
        }
    }
    fn ask(&mut self, tile: Tile, until: Instant) -> Option<u64> {
        if self.worker.as_ref().is_some_and(|w| w.waiting >= WAITING) {
            return None;
        }
        // A small one is made here in less time than it takes to wake somebody else, as long as there is time.
        if self.at_once || tile.steps() <= SMALL && Instant::now() < until {
            let image = tile.made(&AtomicBool::new(false));
            return self.put_shape(tile, image);
        }
        let id = self.put_shape(tile.clone(), None)?;
        let w = self.worker.get_or_insert_with(|| worker(self.wake.clone()));
        w.jobs.send((id, tile)).ok()?;
        w.waiting += 1;
        Some(id)
    }
    /// A place for a shape. None if there is none.
    fn put_shape(&mut self, tile: Tile, image: Option<Decoded<'static>>) -> Option<u64> {
        let (w, h) = tile.size();
        let bytes = w * h * 4;
        if w == 0 || h == 0 {
            return None;
        }
        let full = |s: &Self| s.shapes.len() >= SHAPES || s.shape_bytes + bytes > SHAPE_BYTES;
        if full(self) && self.swept != self.frame {
            self.swept = self.frame;
            let now = self.frame;
            let old: Vec<u64> = self.shapes.values().copied().filter(|id| self.things.get(id).is_some_and(|t| t.frame + 1 < now)).collect();
            for id in old {
                self.shape_bytes -= self.things.get(&id).map_or(0, |t| t.bytes);
                self.remove(id);
            }
            self.shapes.retain(|_, id| self.things.contains_key(id));
        }
        if full(self) {
            self.full = true;
            return None;
        }
        let hold = match &self.account {
            Some(a) => Some(a.take(bytes)?),
            None => None,
        };
        self.last += 1;
        let id = self.last;
        self.shapes.insert(tile, id);
        self.shape_bytes += bytes;
        self.things.insert(id, Thing { image, bytes, texture: None, refused: false, used: 0, frame: self.frame, _hold: hold });
        Some(id)
    }
    /// Take what the worker made, and wait for one of them UNTIL then. Whether anything came.
    fn collect(&mut self, until: Option<Instant>, id: u64) -> bool {
        let mut any = false;
        let Some(w) = &mut self.worker else { return false };
        loop {
            let wanted = until.filter(|_| self.things.get(&id).is_some_and(|t| t.image.is_none() && !t.refused));
            let came = match wanted {
                Some(until) => w.done.recv_timeout(until.saturating_duration_since(Instant::now())).ok(),
                None => w.done.try_recv().ok(),
            };
            let Some((id, image)) = came else { return any };
            any = true;
            w.waiting = w.waiting.saturating_sub(1);
            if let Some(t) = self.things.get_mut(&id) {
                t.refused = image.is_none();
                t.image = image;
            }
        }
    }
}

/// How many shapes are made at once for all pages. The largest takes some 200 MB while it is made, and the thread of a
/// page that is closed goes on for a moment.
static MAKING: LazyLock<Gate> = LazyLock::new(|| Gate::new(2));

fn worker(wake: Option<Wake>) -> Worker {
    let ((jobs, get), (give, done)) = (channel::<(u64, Tile)>(), channel());
    let (gone, late) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (own_gone, own_late) = (gone.clone(), late.clone());
    std::thread::spawn(move || {
        for (id, tile) in get {
            let _turn = MAKING.enter(1);
            if own_gone.load(Ordering::Relaxed) {
                return;
            }
            let image = tile.made(&own_gone);
            if give.send((id, image)).is_err() {
                return;
            }
            if own_late.swap(false, Ordering::SeqCst) {
                if let Some(wake) = &wake {
                    wake();
                }
            }
        }
    });
    Worker { jobs, done, gone, late, waiting: 0 }
}
