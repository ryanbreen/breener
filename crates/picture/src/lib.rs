//! Pictures of a page. JPEG is that of ITU-T T.81, PNG that of the W3C, GIF the version 89a of CompuServe, and WebP
//! that of RFC 9649 with the lossy pictures of RFC 6386. Their decoders are those of Wonderland's `bu-picture`,
//! which has no call that gives the pixels alone; docs/origin.md says so. `svg` is of this browser.
//!
//! Pictures come from strangers. The number of pixels is checked against a limit before anything is made for them,
//! and the time goes with that number and with the length of the file.

pub use breener_css::Rgba;

pub mod board;
mod gif;
#[allow(clippy::all)]
mod jpeg;
pub mod paint;
pub mod signs;
mod png;
mod reduce;
pub mod svg;
#[allow(clippy::all)]
mod webp;

/// Red, green, blue, and how much of what is behind it a pixel hides.
pub type Pixel = [u8; 4];

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<Pixel>,
    pub opaque: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Png,
    Gif,
    Webp,
}
impl Kind {
    /// What the first bytes of a file say.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [0xff, 0xd8, ..] => Some(Self::Jpeg),
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(Self::Gif),
            [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some(Self::Png),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(Self::Webp),
            _ => None,
        }
    }
}

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(pub &'static str);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Error {}
type Result<T, E = Error> = std::result::Result<T, E>;
const ENDS: Error = Error("the picture ends too early");
const TOO_LARGE: Error = Error("the picture has too many pixels");

/// Have room for MORE behind what is there, of WHOLE in the end.
fn grow<T>(own: &mut Vec<T>, more: usize, whole: usize) {
    if own.capacity() - own.len() < more {
        let most = whole.saturating_sub(own.len()).max(more);
        own.reserve_exact(own.len().max(1 << 16).clamp(more, most));
    }
}

/// What colors the pixels of a picture can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Colors {
    /// Any, and nothing shines through.
    Full,
    /// Any, and each pixel hides what it says.
    Alpha,
    /// Those of a palette of 256 or fewer.
    Palette,
}
#[derive(Clone, Copy, Debug)]
struct Shape {
    width: usize,
    height: usize,
    colors: Colors,
}
impl Shape {
    /// Nothing is made for a picture before this said that it is not too large.
    fn check(self, most: u64) -> Result<Self> {
        match self.width as u64 * self.height as u64 {
            0 => Err(Error("the picture has no pixels")),
            count if count > most => Err(TOO_LARGE),
            _ => Ok(self),
        }
    }
}

/// What takes the rows of a picture, from the first to the last.
trait Rows {
    /// The answer is how many pixels, in both directions, shall come as their mean: 1, 2, 4, or 8,
    /// but not more than MOST. Some kinds have a quick way to do that.
    fn start(&mut self, shape: Shape, most: usize) -> Result<usize>;
    fn row(&mut self, pixels: &[Pixel]);
}

/// A picture as a whole.
#[derive(Clone)]
struct Picture {
    width: usize,
    height: usize,
    colors: Colors,
    pixels: Vec<Pixel>,
}
impl Picture {
    fn empty() -> Self {
        Self { width: 0, height: 0, colors: Colors::Full, pixels: Vec::new() }
    }
}
impl Rows for Picture {
    fn start(&mut self, shape: Shape, _most: usize) -> Result<usize> {
        (self.width, self.height, self.colors) = (shape.width, shape.height, shape.colors);
        Ok(1)
    }
    fn row(&mut self, pixels: &[Pixel]) {
        grow(&mut self.pixels, pixels.len(), self.width * self.height);
        self.pixels.extend_from_slice(pixels);
    }
}

/// The width and the height of a picture as it is shown.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let kind = Kind::of(bytes)?;
    let (w, h) = match kind {
        Kind::Jpeg => jpeg::size(bytes),
        Kind::Png => png::size(bytes),
        Kind::Gif => gif::size(bytes),
        Kind::Webp => webp::size(bytes),
    }?;
    let (w, h) = (u32::try_from(w).ok()?, u32::try_from(h).ok()?);
    Some(if kind == Kind::Jpeg && jpeg::orientation(bytes) >= 5 { (h, w) } else { (w, h) })
}

fn read(bytes: &[u8], kind: Kind, most: u64, rows: &mut dyn Rows) -> Result<()> {
    match kind {
        Kind::Jpeg => jpeg::read(bytes, most, rows),
        Kind::Png => png::read(bytes, most, rows),
        Kind::Gif => gif::read(bytes, most, rows),
        Kind::Webp => webp::read(bytes, most, rows),
    }
}

/// The pixels of a picture that has no more than MOST of them, in the size that it is drawn in.
pub fn decode(bytes: &[u8], most: u64, (w, h): (u32, u32)) -> Result<Image> {
    let kind = Kind::of(bytes).ok_or(Error("the picture is of no known kind"))?;
    let (w, h) = (w.max(1) as usize, h.max(1) as usize);
    let turn = if kind == Kind::Jpeg { jpeg::orientation(bytes) } else { 1 };
    let (w, h) = if turn >= 5 { (h, w) } else { (w, h) };
    let (own_w, own_h) = size(bytes).map_or((0, 0), |(a, b)| if turn >= 5 { (b as usize, a as usize) } else { (a as usize, b as usize) });
    let p = if w < own_w && h <= own_h || w <= own_w && h < own_h {
        let mut r = reduce::Reducer::new(|_, _| (w, h));
        let done = read(bytes, kind, most, &mut r);
        // A file that ends too early is shown as far as it goes.
        let mut p = r.picture;
        if p.pixels.is_empty() {
            done?;
        }
        p.pixels.resize(w * h, [0; 4]);
        p
    } else {
        let mut p = Picture::empty();
        let done = read(bytes, kind, most, &mut p);
        if p.pixels.is_empty() {
            done?;
        }
        p.pixels.resize(p.width * p.height, [0; 4]);
        enlarge(p, w, h)
    };
    let p = turned(p, turn);
    let opaque = p.colors == Colors::Full || p.pixels.iter().all(|p| p[3] == 255);
    Ok(Image { w: p.width as u32, h: p.height as u32, pixels: p.pixels, opaque })
}

/// A picture made larger, each pixel between the four that are nearest to it.
fn enlarge(p: Picture, w: usize, h: usize) -> Picture {
    if (p.width, p.height) == (w, h) || p.width == 0 || p.height == 0 {
        return p;
    }
    let places = |count: usize, size: usize| -> Vec<(usize, usize, f32)> {
        (0..size).map(|n| {
            let at = ((n as f32 + 0.5) * count as f32 / size as f32 - 0.5).clamp(0.0, (count - 1) as f32);
            let low = at as usize;
            (low, (low + 1).min(count - 1), at - low as f32)
        }).collect()
    };
    let (across, down) = (places(p.width, w), places(p.height, h));
    let mut pixels = Vec::with_capacity(w * h);
    for (y0, y1, ty) in down {
        let (one, two) = (&p.pixels[y0 * p.width..][..p.width], &p.pixels[y1 * p.width..][..p.width]);
        for &(x0, x1, tx) in &across {
            let parts = [(one[x0], (1.0 - tx) * (1.0 - ty)), (one[x1], tx * (1.0 - ty)), (two[x0], (1.0 - tx) * ty), (two[x1], tx * ty)];
            let a: f32 = parts.iter().map(|(p, s)| f32::from(p[3]) * s).sum();
            let c = |n: usize| if a > 0.0 { (parts.iter().map(|(p, s)| f32::from(p[n]) * f32::from(p[3]) * s).sum::<f32>() / a + 0.5) as u8 } else { 0 };
            pixels.push([c(0), c(1), c(2), (a + 0.5) as u8]);
        }
    }
    Picture { width: w, height: h, colors: p.colors, pixels }
}

/// Turn a photo the way that its camera says it was held.
fn turned(p: Picture, how: u8) -> Picture {
    let (w, h) = (p.width, p.height);
    if !(2..=8).contains(&how) {
        return p;
    }
    let (nw, nh) = if how >= 5 { (h, w) } else { (w, h) };
    let mut pixels = Vec::with_capacity(p.pixels.len());
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match how {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            pixels.push(p.pixels[sy * w + sx]);
        }
    }
    Picture { width: nw, height: nh, colors: p.colors, pixels }
}

fn two(bytes: &[u8], at: usize) -> Option<usize> {
    let bytes = bytes.get(at..at + 2)?;
    Some(usize::from(bytes[0]) << 8 | usize::from(bytes[1]))
}
fn two_little(bytes: &[u8], at: usize) -> Option<usize> {
    let bytes = bytes.get(at..at + 2)?;
    Some(usize::from(bytes[1]) << 8 | usize::from(bytes[0]))
}

#[cfg(test)]
mod tests;
