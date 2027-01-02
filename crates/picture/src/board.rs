//! What a script draws on a `canvas` (HTML, section 4.12.5.1). The script's side keeps the state, and turns each path into pixels
//! of the canvas; here are the pixels, what of them is open, and the lines of letters. An order has a name and a list of numbers.

use crate::paint::{Canvas, Ink, Path, Rule, Stop, Stroke};
use crate::svg::{glyph, Matrix};
use crate::Image;
use breener_css::syntax::tokens;
use breener_css::values::Context;
use breener_css::{set_property as set, Prop, Rgba, Style};
use breener_text::{Fonts, Spec};
use std::rc::Rc;

pub struct Board {
    canvas: Canvas,
    /// What was open at each `save`.
    kept: Vec<Option<Rc<Vec<f32>>>>,
    /// It has something of another origin, so that no script may read it.
    pub tainted: bool,
    /// It is another picture than the one that was shown.
    pub changed: bool,
}

/// No list of states is longer. A script that saves more often gets back what it had at this depth.
const DEPTH: usize = 4096;

/// Numbers one after the other.
struct Reader<'a>(&'a [f64]);
impl Reader<'_> {
    fn next(&mut self) -> f32 {
        let Some((first, rest)) = self.0.split_first() else { return 0.0 };
        self.0 = rest;
        let n = *first as f32;
        if n.is_finite() { n.clamp(-1e7, 1e7) } else { 0.0 }
    }
    fn two(&mut self) -> (f32, f32) {
        (self.next(), self.next())
    }
    fn matrix(&mut self) -> Matrix {
        [(); 6].map(|()| self.next())
    }
    fn stops(&mut self) -> Vec<Stop> {
        let count = self.next() as usize;
        (0..count.min(self.0.len() / 5)).map(|_| Stop { at: self.next(), color: self.color() }).collect()
    }
    fn color(&mut self) -> Rgba {
        Rgba([(); 4].map(|()| self.next().round().clamp(0.0, 255.0) as u8))
    }
    /// What a path is filled with. A picture is the one that came with the order.
    fn ink(&mut self, picture: Option<Rc<Image>>) -> Option<Ink> {
        Some(match self.next() as u8 {
            0 => Ink::Flat(self.color()),
            1 => Ink::Straight { back: self.matrix(), from: self.two(), to: self.two(), stops: self.stops(), spread: 0 },
            2 => {
                let (back, focus, small, center, r) = (self.matrix(), self.two(), self.next(), self.two(), self.next());
                let mut stops = self.stops();
                // Inside the small circle there is the first color.
                if r > small && small > 0.0 {
                    stops.iter_mut().for_each(|s| s.at = (small + s.at * (r - small)) / r);
                }
                Ink::Round { back, center, focus, r, stops, spread: 0 }
            }
            _ => Ink::Picture { back: self.matrix(), cut: [(); 4].map(|()| self.next()), again: [self.next() > 0.0, self.next() > 0.0], smooth: self.next() > 0.0, part: self.next().clamp(0.0, 1.0), image: picture? },
        })
    }
    fn path(&mut self) -> Path {
        let mut out = Path::default();
        while !self.0.is_empty() {
            match self.next() as u8 {
                0 => out.go(self.two()),
                1 => out.to(self.two()),
                2 => { let (a, b) = (self.two(), self.two()); out.quad(a, a, b) }
                3 => { let (a, b, c) = (self.two(), self.two(), self.two()); out.cubic(a, a, b, c) }
                _ => out.close(),
            }
        }
        out
    }
}

fn rule(n: f32) -> Rule {
    if n > 0.0 { Rule::Even } else { Rule::Winding }
}

impl Board {
    pub fn new(w: usize, h: usize) -> Self {
        Self { canvas: Canvas::new(w, h), kept: vec![], tainted: false, changed: true }
    }
    pub fn size(&self) -> (usize, usize) {
        (self.canvas.w, self.canvas.h)
    }
    pub fn image(&self) -> Image {
        self.canvas.copy()
    }
    /// Do what an order says. False is for one that changes no pixel.
    pub fn order(&mut self, name: &str, numbers: &[f64], picture: Option<Rc<Image>>) -> bool {
        let mut r = Reader(numbers);
        match name {
            "fill" => {
                let (rule, mode) = (rule(r.next()), r.next() as u8);
                let Some(ink) = r.ink(picture) else { return false };
                self.canvas.fill_as(&r.path(), rule, &ink, mode);
            }
            "stroke" => {
                let mode = r.next() as u8;
                let Some(ink) = r.ink(picture) else { return false };
                let m = r.matrix();
                let (width, cap, join, miter, start) = (r.next(), r.next() as u8, r.next() as u8, r.next(), r.next());
                let count = r.next() as usize;
                let dashes: Vec<f32> = (0..count.min(r.0.len())).map(|_| r.next()).collect();
                // The path is in pixels, and how wide a line is counts in the units that hold now.
                let Some(back) = crate::svg::invert(m) else { return false };
                let path = r.path().turned(back).stroked(&Stroke { width, cap, join, miter, dashes: dashes.into(), start }, m);
                self.canvas.fill_as(&path, Rule::Winding, &ink, mode);
            }
            "clip" => {
                let rule = rule(r.next());
                self.canvas.clip(&r.path(), rule);
                return false;
            }
            "save" => {
                if self.kept.len() < DEPTH {
                    self.kept.push(self.canvas.open());
                }
                return false;
            }
            "restore" => {
                if let Some(c) = self.kept.pop() {
                    self.canvas.set_clip(c);
                }
                return false;
            }
            _ => return false,
        }
        true
    }
    /// The pixels of a part, which can reach over the edges.
    pub fn read(&self, (x, y, w, h): (i64, i64, usize, usize)) -> Vec<u8> {
        let mut out = vec![0; w * h * 4];
        for (n, p) in out.chunks_exact_mut(4).enumerate() {
            if let Some(own) = self.place(x + (n % w) as i64, y + (n / w) as i64) {
                p.copy_from_slice(&self.canvas.point(own));
            }
        }
        out
    }
    /// Put pixels of a picture that is W wide at X and Y, as they are.
    pub fn write(&mut self, bytes: &[u8], w: usize, (x, y): (i64, i64), part: [i64; 4]) {
        for (n, p) in bytes.chunks_exact(4).enumerate() {
            let (px, py) = ((n % w.max(1)) as i64, (n / w.max(1)) as i64);
            if px < part[0] || py < part[1] || px >= part[0] + part[2] || py >= part[1] + part[3] {
                continue;
            }
            if let Some(own) = self.place(x + px, y + py) {
                self.canvas.set_point(own, [p[0], p[1], p[2], p[3]]);
            }
        }
    }
    fn place(&self, x: i64, y: i64) -> Option<usize> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < self.canvas.w && y < self.canvas.h).then_some(y * self.canvas.w + x)
    }
}

/// A line of text: how wide it is, how far its font goes up and down, the box around what is drawn, and, if somebody wants to draw it,
/// the path of its letters, which begins at 0, 0. SAID has the family, the weight, the style, and the size, each on a line, and then the text.
pub fn line(fonts: &Fonts, said: &str, with_path: bool) -> Vec<f64> {
    let mut parts = said.splitn(5, '\n');
    let mut style = Style::initial(false);
    let parent = Style::initial(false);
    for prop in [Prop::FontFamily, Prop::FontWeight, Prop::FontStyle, Prop::FontSize] {
        set(&mut style, &parent, prop, &tokens(parts.next().unwrap_or("")), &Context::default());
    }
    let size = style.font_size.clamp(0.0, 4096.0);
    let spec = Spec::of(&style);
    let mut path = Path::default();
    let mut x = 0.0;
    for c in parts.next().unwrap_or("").chars().take(100_000) {
        if let Some(font) = fonts.face(&spec, c).and_then(|f| fonts.font(f.number)) {
            x = glyph(&font, c, size, (x, 0.0), &mut path);
        }
    }
    let m = fonts.face(&spec, ' ').map(|f| fonts.metrics(f, size));
    let b = path.bounds().unwrap_or((0.0, 0.0, 0.0, 0.0));
    let mut out: Vec<f64> = [x, m.as_ref().map_or(size * 0.8, |m| m.ascent), m.as_ref().map_or(size * 0.2, |m| m.descent), b.0, b.1, b.2, b.3].map(f64::from).to_vec();
    if with_path {
        path.spell(&mut out);
    }
    out
}

/// A picture as a PNG file, whose pixels are not packed.
pub fn png(image: &Image) -> Vec<u8> {
    let table: Vec<u32> = (0..256u32).map(|n| (0..8).fold(n, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 })).collect();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut add = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        let sum = !out[from..].iter().fold(!0u32, |c, b| table[((c ^ u32::from(*b)) & 255) as usize] ^ (c >> 8));
        out.extend(sum.to_be_bytes());
    };
    let mut head = image.w.to_be_bytes().to_vec();
    head.extend(image.h.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    add(b"IHDR", &head);
    let mut raw = Vec::with_capacity(image.pixels.len() * 4 + image.h as usize);
    for row in image.pixels.chunks_exact(image.w.max(1) as usize) {
        raw.push(0);
        raw.extend(row.iter().flatten());
    }
    let mut data = vec![0x78, 1];
    let count = raw.chunks(65535).count();
    for (n, part) in raw.chunks(65535).enumerate() {
        data.push(u8::from(n + 1 == count));
        data.extend((part.len() as u16).to_le_bytes());
        data.extend((!(part.len() as u16)).to_le_bytes());
        data.extend(part);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), n| { let a = (a + u32::from(*n)) % 65521; (a, (b + a) % 65521) });
    data.extend((b << 16 | a).to_be_bytes());
    add(b"IDAT", &data);
    add(b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A red square with a hole that is cleared, and the file of it read again.
    #[test]
    fn what_is_drawn_can_be_read() {
        let mut b = Board::new(8, 8);
        let square = |from: f64, to: f64| vec![0.0, from, from, 1.0, to, from, 1.0, to, to, 1.0, from, to, 4.0];
        let red = [0.0, 0.0, 0.0, 255.0, 0.0, 0.0, 255.0];
        assert!(b.order("fill", &[&red[..], &square(1.0, 7.0)].concat(), None));
        let clear = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 255.0];
        assert!(b.order("fill", &[&clear[..], &square(3.0, 5.0)].concat(), None));
        assert_eq!(b.read((0, 0, 1, 1)), [0; 4]);
        assert_eq!(b.read((1, 1, 1, 1)), [255, 0, 0, 255]);
        assert_eq!(b.read((3, 4, 1, 1)), [0; 4]);
        b.write(&[1, 2, 3, 255], 1, (7, 7), [0, 0, 1, 1]);
        let again = crate::decode(&png(&b.image()), 1 << 20, (8, 8)).expect("our own file");
        assert_eq!(again.pixels, b.image().pixels);
        // Only what is open is drawn.
        b.order("save", &[], None);
        b.order("clip", &[&[0.0][..], &square(0.0, 1.0)].concat(), None);
        b.order("fill", &[&red[..], &square(0.0, 8.0)].concat(), None);
        b.order("restore", &[], None);
        assert_eq!((b.read((0, 0, 1, 1)), b.read((4, 4, 1, 1))), (vec![255, 0, 0, 255], vec![0; 4]));
    }
}
