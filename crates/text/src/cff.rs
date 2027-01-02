//! Outlines of the kind "CFF " into those of "glyf", which are the ones that libfont reads. Written after Adobe's
//! Technical Notes 5176, "The Compact Font Format Specification", and 5177, "The Type 2 Charstring Format".
//! A curve of the third degree becomes as many of the second as it takes to stay within half a unit of it.

use crate::woff::Table;

const MOST_POINTS: usize = 30_000;
const MOST_STEPS: usize = 400_000;
/// The most that the outlines of a font may come to.
const MOST: usize = 64 << 20;

/// The tables with new outlines in place of the old ones, for those glyphs that are WANTED.
pub fn convert(tables: Vec<Table>, wanted: impl Fn(usize) -> bool) -> Option<Vec<Table>> {
    let cff = &tables.iter().find(|t| &t.0 == b"CFF ")?.1;
    let (mut glyf, mut loca) = (Vec::new(), Vec::new());
    let font = Cff::open(cff)?;
    let count = font.glyphs.len();
    let (mut points, mut contours) = (0, 0);
    for n in 0..count {
        loca.extend((glyf.len() as u32).to_be_bytes());
        // One that is broken has no outline, and the others stay.
        if let Some(pen) = Some(n).filter(|n| wanted(*n)).and_then(|n| font.glyph(n)) {
            points = points.max(pen.points.len());
            contours = contours.max(pen.ends.len());
            pen.write(&mut glyf);
        }
        if glyf.len() > MOST {
            return None;
        }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    let mut maxp = vec![0, 1, 0, 0];
    for n in [count, points, contours, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
        maxp.extend(u16::try_from(n).ok()?.to_be_bytes());
    }
    let mut out: Vec<Table> = tables.into_iter().filter(|t| !matches!(&t.0, b"CFF " | b"maxp" | b"VORG")).collect();
    let head = &mut out.iter_mut().find(|t| &t.0 == b"head")?.1;
    *head.get_mut(50)? = 0;
    *head.get_mut(51)? = 1;
    out.extend([(*b"glyf", glyf), (*b"loca", loca), (*b"maxp", maxp)]);
    Some(out)
}

/// The parts of an INDEX, and where it ends.
fn index(b: &[u8], at: usize) -> Option<(Vec<&[u8]>, usize)> {
    let number = |at: usize, size: usize| Some(b.get(at..at.checked_add(size)?)?.iter().fold(0usize, |n, b| n << 8 | *b as usize));
    let count = number(at, 2)?;
    if count == 0 {
        return Some((Vec::new(), at + 2));
    }
    let size = number(at + 2, 1).filter(|n| (1..=4).contains(n))?;
    let data = at + 2 + (count + 1) * size;
    let place = |n: usize| number(at + 3 + n * size, size)?.checked_add(data);
    let mut out = Vec::with_capacity(count);
    let mut from = place(0)?;
    for n in 1..=count {
        let to = place(n)?;
        out.push(b.get(from..to)?);
        from = to;
    }
    Some((out, from))
}

/// The entries of a DICT: an operator, 1200 and more for those of two bytes, with its numbers.
fn dict(b: &[u8]) -> Option<Vec<(u16, Vec<f64>)>> {
    let (mut out, mut held) = (Vec::new(), Vec::new());
    let mut b = b.iter().copied();
    while let Some(first) = b.next() {
        let low = f64::from(first);
        match first {
            0..=21 => {
                let code = if first == 12 { 1200 + u16::from(b.next()?) } else { first.into() };
                out.push((code, std::mem::take(&mut held)));
            }
            28 => held.push(f64::from(i16::from_be_bytes([b.next()?, b.next()?]))),
            29 => held.push(f64::from(i32::from_be_bytes([b.next()?, b.next()?, b.next()?, b.next()?]))),
            30 => {
                let mut text = String::new();
                'number: loop {
                    let two = b.next()?;
                    for n in [two >> 4, two & 15] {
                        match n {
                            0..=9 => text.push((b'0' + n) as char),
                            10 => text.push('.'),
                            11 => text.push('e'),
                            12 => text.push_str("e-"),
                            14 => text.push('-'),
                            _ => break 'number,
                        }
                    }
                }
                held.push(text.parse().unwrap_or(0.0));
            }
            32..=246 => held.push(low - 139.0),
            247..=250 => held.push((low - 247.0) * 256.0 + f64::from(b.next()?) + 108.0),
            251..=254 => held.push(-(low - 251.0) * 256.0 - f64::from(b.next()?) - 108.0),
            _ => return None,
        }
    }
    Some(out)
}
fn entry(dict: &[(u16, Vec<f64>)], code: u16) -> Option<&[f64]> {
    dict.iter().find(|e| e.0 == code).map(|e| &*e.1)
}

struct Cff<'a> {
    glyphs: Vec<&'a [u8]>,
    shared: Vec<&'a [u8]>,
    /// The routines of each part of the font, and which part a glyph is of.
    own: Vec<Vec<&'a [u8]>>,
    part: Vec<u8>,
}
impl<'a> Cff<'a> {
    fn open(b: &'a [u8]) -> Option<Self> {
        if *b.first()? != 1 {
            return None;
        }
        let (_, at) = index(b, *b.get(2)? as usize)?;
        let (tops, at) = index(b, at)?;
        let (_, at) = index(b, at)?;
        let (shared, _) = index(b, at)?;
        let top = dict(tops.first()?)?;
        let place = |d: &[(u16, Vec<f64>)], code| entry(d, code)?.last().map(|n| *n as usize);
        if entry(&top, 1206).is_some_and(|n| n != [2.0]) {
            return None;
        }
        let (glyphs, _) = index(b, place(&top, 17)?)?;
        let routines = |d: &[(u16, Vec<f64>)]| -> Option<Vec<&'a [u8]>> {
            let Some(&[size, from]) = entry(d, 18) else { return Some(Vec::new()) };
            let (size, from) = (size as usize, from as usize);
            let inside = dict(b.get(from..from.checked_add(size)?)?)?;
            match place(&inside, 19) {
                Some(n) => Some(index(b, from.checked_add(n)?)?.0),
                None => Some(Vec::new()),
            }
        };
        let (mut own, mut part) = (Vec::new(), Vec::new());
        if entry(&top, 1230).is_some() {
            for d in index(b, place(&top, 1236)?)?.0 {
                own.push(routines(&dict(d)?)?);
            }
            part = Self::parts(b.get(place(&top, 1237)?..)?, glyphs.len())?;
        } else {
            own.push(routines(&top)?);
        }
        Some(Self { glyphs, shared, own, part })
    }
    /// FDSelect.
    fn parts(b: &[u8], count: usize) -> Option<Vec<u8>> {
        let word = |at: usize| Some(usize::from(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?])));
        match *b.first()? {
            0 => Some(b.get(1..=count)?.to_vec()),
            3 => {
                let mut out = vec![0; count];
                for n in 0..word(1)? {
                    let at = 3 + n * 3;
                    out.get_mut(word(at)?..word(at + 3)?.min(count))?.fill(*b.get(at + 2)?);
                }
                Some(out)
            }
            _ => None,
        }
    }
    fn glyph(&self, n: usize) -> Option<Pen> {
        let own = self.own.get(usize::from(self.part.get(n).copied().unwrap_or(0))).map_or(&[][..], |v| v);
        let mut run = Run { shared: &self.shared, own, held: Vec::new(), hints: 0, steps: 0, pen: Pen::default() };
        run.go(self.glyphs.get(n)?, 0)?;
        run.pen.close();
        (run.pen.points.len() <= MOST_POINTS).then_some(run.pen)
    }
}

#[derive(Default)]
struct Pen {
    at: (f64, f64),
    /// Each with whether it is on the line.
    points: Vec<(i32, i32, bool)>,
    /// One after the last point of each contour.
    ends: Vec<usize>,
}
impl Pen {
    fn open(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }
    fn add(&mut self, p: (f64, f64), on: bool) {
        let whole = |n: f64| n.clamp(-16_000.0, 16_000.0).round() as i32;
        self.points.push((whole(p.0), whole(p.1), on));
    }
    fn close(&mut self) {
        let from = self.open();
        // The last point is the first one again.
        if self.points.len() > from + 1 && self.points[from] == self.points[self.points.len() - 1] {
            self.points.pop();
        }
        if self.points.len() > from + 2 {
            self.ends.push(self.points.len());
        } else {
            self.points.truncate(from);
        }
    }
    fn go(&mut self, dx: f64, dy: f64) {
        self.close();
        self.at = (self.at.0 + dx, self.at.1 + dy);
        self.add(self.at, true);
    }
    fn to(&mut self, dx: f64, dy: f64) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
        self.add(self.at, true);
    }
    fn curve(&mut self, [ax, ay, bx, by, cx, cy]: [f64; 6]) {
        let p = self.at;
        let a = (p.0 + ax, p.1 + ay);
        let b = (a.0 + bx, a.1 + by);
        let c = (b.0 + cx, b.1 + cy);
        // How far a curve of the second degree is from one of the third goes down with the third power of the parts.
        let far = (c.0 - 3.0 * b.0 + 3.0 * a.0 - p.0).hypot(c.1 - 3.0 * b.1 + 3.0 * a.1 - p.1) * 3f64.sqrt() / 36.0;
        let parts = (far / 0.5).cbrt().ceil().clamp(1.0, 16.0);
        let on = |t: f64, k: fn((f64, f64)) -> f64| {
            let u = 1.0 - t;
            u * u * u * k(p) + 3.0 * u * u * t * k(a) + 3.0 * u * t * t * k(b) + t * t * t * k(c)
        };
        let way = |t: f64, k: fn((f64, f64)) -> f64| {
            let u = 1.0 - t;
            3.0 * (u * u * (k(a) - k(p)) + 2.0 * u * t * (k(b) - k(a)) + t * t * (k(c) - k(b)))
        };
        for n in 0..parts as u32 {
            let (t0, t1) = (f64::from(n) / parts, f64::from(n + 1) / parts);
            // The middle of the two points that either end asks for.
            let bend = |k: fn((f64, f64)) -> f64| (on(t0, k) + on(t1, k)) / 2.0 + (way(t0, k) - way(t1, k)) * (t1 - t0) / 4.0;
            self.add((bend(|p| p.0), bend(|p| p.1)), false);
            self.add((on(t1, |p| p.0), on(t1, |p| p.1)), true);
        }
        self.at = c;
    }
    fn write(&self, out: &mut Vec<u8>) {
        if self.ends.is_empty() {
            return;
        }
        let over = |f: fn(i32, i32) -> i32, k: fn(&(i32, i32, bool)) -> i32| self.points.iter().map(k).reduce(f).unwrap_or(0);
        for n in [self.ends.len() as i32, over(i32::min, |p| p.0), over(i32::min, |p| p.1), over(i32::max, |p| p.0), over(i32::max, |p| p.1)] {
            out.extend((n as i16).to_be_bytes());
        }
        for e in &self.ends {
            out.extend((*e as u16 - 1).to_be_bytes());
        }
        out.extend([0, 0]);
        out.extend(self.points.iter().map(|p| u8::from(p.2)));
        for k in [|p: &(i32, i32, bool)| p.0, |p: &(i32, i32, bool)| p.1] {
            let mut last = 0;
            for p in &self.points {
                out.extend(((k(p) - last) as i16).to_be_bytes());
                last = k(p);
            }
        }
        out.resize(out.len().next_multiple_of(4), 0);
    }
}

struct Run<'a> {
    shared: &'a [&'a [u8]],
    own: &'a [&'a [u8]],
    held: Vec<f64>,
    hints: usize,
    steps: usize,
    pen: Pen,
}
impl Run<'_> {
    fn call(&mut self, list: &[&[u8]], depth: usize) -> Option<bool> {
        let skew = if list.len() < 1240 { 107 } else if list.len() < 33_900 { 1131 } else { 32_768 };
        let n = self.held.pop()? as i64 + skew;
        self.go(list.get(usize::try_from(n).ok()?)?, depth + 1)
    }
    /// Curves that start level and upright in turn.
    fn turns(&mut self, mut level: bool) {
        let all = std::mem::take(&mut self.held);
        let count = all.len() / 4;
        for (n, c) in all.chunks_exact(4).enumerate() {
            let last = if n + 1 == count && all.len() % 4 == 1 { all[all.len() - 1] } else { 0.0 };
            self.pen.curve(if level { [c[0], 0.0, c[1], c[2], last, c[3]] } else { [0.0, c[0], c[1], c[2], c[3], last] });
            level = !level;
        }
    }
    /// True at the end of the glyph.
    fn go(&mut self, code: &[u8], depth: usize) -> Option<bool> {
        if depth > 10 {
            return None;
        }
        let mut b = code.iter().copied();
        while let Some(first) = b.next() {
            self.steps += 1;
            if self.steps > MOST_STEPS || self.held.len() > 600 || self.pen.points.len() > MOST_POINTS {
                return None;
            }
            let low = f64::from(first);
            match first {
                28 => self.held.push(f64::from(i16::from_be_bytes([b.next()?, b.next()?]))),
                32..=246 => self.held.push(low - 139.0),
                247..=250 => self.held.push((low - 247.0) * 256.0 + f64::from(b.next()?) + 108.0),
                251..=254 => self.held.push(-(low - 251.0) * 256.0 - f64::from(b.next()?) - 108.0),
                255 => self.held.push(f64::from(i32::from_be_bytes([b.next()?, b.next()?, b.next()?, b.next()?])) / 65_536.0),
                10 => {
                    if self.call(self.own, depth)? {
                        return Some(true);
                    }
                }
                29 => {
                    if self.call(self.shared, depth)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                14 => return Some(true),
                // Hints. A width may stand before the first ones, so only the pairs count.
                1 | 3 | 18 | 23 => {
                    self.hints += self.held.len() / 2;
                    self.held.clear();
                }
                19 | 20 => {
                    self.hints += self.held.len() / 2;
                    self.held.clear();
                    for _ in 0..self.hints.div_ceil(8) {
                        b.next()?;
                    }
                }
                12 => {
                    let second = b.next()?;
                    self.twos(second)?;
                }
                _ => self.line(first)?,
            }
        }
        Some(false)
    }
    fn line(&mut self, code: u8) -> Option<()> {
        let all = std::mem::take(&mut self.held);
        let six = |c: &[f64]| -> Option<[f64; 6]> { c.try_into().ok() };
        match code {
            21 => self.pen.go(*all.get(all.len().checked_sub(2)?)?, *all.last()?),
            22 => self.pen.go(*all.last()?, 0.0),
            4 => self.pen.go(0.0, *all.last()?),
            5 => all.chunks_exact(2).for_each(|c| self.pen.to(c[0], c[1])),
            6 | 7 => {
                for (n, d) in all.iter().enumerate() {
                    if (n % 2 == 0) == (code == 6) { self.pen.to(*d, 0.0) } else { self.pen.to(0.0, *d) }
                }
            }
            8 => {
                for c in all.chunks_exact(6) {
                    self.pen.curve(six(c)?);
                }
            }
            24 => {
                let (curves, line) = all.split_at(all.len().checked_sub(2)?);
                for c in curves.chunks_exact(6) {
                    self.pen.curve(six(c)?);
                }
                self.pen.to(line[0], line[1]);
            }
            25 => {
                let (lines, curve) = all.split_at(all.len().checked_sub(6)?);
                lines.chunks_exact(2).for_each(|c| self.pen.to(c[0], c[1]));
                self.pen.curve(six(curve)?);
            }
            26 | 27 => {
                let odd = all.len() % 4 == 1;
                let mut first = if odd { all[0] } else { 0.0 };
                for c in all[usize::from(odd)..].chunks_exact(4) {
                    self.pen.curve(if code == 27 { [c[0], first, c[1], c[2], c[3], 0.0] } else { [first, c[0], c[1], c[2], 0.0, c[3]] });
                    first = 0.0;
                }
            }
            30 | 31 => {
                self.held = all;
                self.turns(code == 31);
            }
            _ => return None,
        }
        Some(())
    }
    fn twos(&mut self, code: u8) -> Option<()> {
        let all = std::mem::take(&mut self.held);
        let (one, two) = match (code, &*all) {
            (35, &[a, b, c, d, e, f, g, h, i, j, k, l, ..]) => ([a, b, c, d, e, f], [g, h, i, j, k, l]),
            (34, &[a, b, c, d, e, f, g]) => ([a, 0.0, b, c, d, 0.0], [e, 0.0, f, -c, g, 0.0]),
            (36, &[a, b, c, d, e, f, g, h, i]) => ([a, b, c, d, e, 0.0], [f, 0.0, g, h, i, -(b + d + h)]),
            (37, &[a, b, c, d, e, f, g, h, i, j, k]) => {
                let (dx, dy) = (a + c + e + g + i, b + d + f + h + j);
                ([a, b, c, d, e, f], if dx.abs() > dy.abs() { [g, h, i, j, k, -dy] } else { [g, h, i, j, -dx, k] })
            }
            // Arithmetic on the numbers that are held.
            (9 | 14 | 18, [rest @ .., a]) => {
                self.held = rest.to_vec();
                if code != 18 {
                    self.held.push(if code == 9 { a.abs() } else { -a });
                }
                return Some(());
            }
            (10 | 11 | 12 | 24 | 28, [rest @ .., a, b]) => {
                self.held = rest.to_vec();
                match code {
                    10 => self.held.push(a + b),
                    11 => self.held.push(a - b),
                    12 => self.held.push(if *b == 0.0 { 0.0 } else { a / b }),
                    24 => self.held.push(a * b),
                    _ => self.held.extend([*b, *a]),
                }
                return Some(());
            }
            _ => return None,
        };
        self.pen.curve(one);
        self.pen.curve(two);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(code: &[u8]) -> Option<Vec<(i32, i32, bool)>> {
        let mut run = Run { shared: &[], own: &[&[139, 149, 5, 11]], held: Vec::new(), hints: 0, steps: 0, pen: Pen::default() };
        run.go(code, 0)?;
        run.pen.close();
        Some(run.pen.points)
    }

    #[test]
    fn lines_curves_and_calls() {
        // A width, a move to 10, 10, a level line of 20, and a routine that goes up by 10.
        assert_eq!(drawn(&[140, 149, 149, 21, 159, 6, 32, 10, 14]), Some(vec![(10, 10, true), (30, 10, true), (30, 20, true)]));
        // A quarter of a circle stays a smooth curve with its ends in place.
        let q = drawn(&[139, 139, 21, 139, 194, 184, 184, 194, 139, 8, 139, 39, 5, 14]).expect("a shape");
        assert_eq!((q[0], q.last().copied()), ((0, 0, true), Some((100, 0, true))));
        assert!(q.contains(&(100, 100, true)), "{q:?}");
        // A hint mask takes one byte for up to eight hints.
        assert_eq!(drawn(&[139, 149, 139, 149, 18, 139, 149, 19, 0xff, 139, 139, 21, 149, 159, 149, 6, 14]).map(|p| p.len()), Some(4));
    }

    #[test]
    fn damaged_ones_end() {
        let mut seed = 11u64;
        let mut next = || { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1); (seed >> 56) as u8 };
        for _ in 0..50_000 {
            let b: Vec<u8> = (0..60).map(|_| if next() & 3 == 0 { next() % 32 } else { next() }).collect();
            drawn(&b);
            index(&b, 0);
            dict(&b);
            let mut file = vec![1, 0, 4, 1];
            file.extend(b.iter().map(|b| b & 3));
            Cff::open(&file);
        }
    }
}
