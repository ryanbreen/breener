//! Shapes with smooth edges in an array of pixels.

use crate::svg::Matrix;
use crate::Image;
use breener_css::Rgba;
use std::rc::Rc;

type Point = (f32, f32);
#[derive(Clone, Copy, Debug)]
enum Seg {
    Go(Point),
    To(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}
#[derive(Clone, Default, Debug)]
pub struct Path(Vec<Seg>);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rule {
    Winding,
    Even,
}
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub at: f32,
    pub color: Rgba,
}
pub enum Ink {
    Flat(Rgba),
    /// BACK goes from the pixels to the units of the gradient. SPREAD: 0 stays, 1 starts again, 2 goes back.
    Straight { back: Matrix, from: Point, to: Point, stops: Vec<Stop>, spread: u8 },
    Round { back: Matrix, center: Point, focus: Point, r: f32, stops: Vec<Stop>, spread: u8 },
    /// A part of a picture, which can come again along X and along Y. BACK goes to its pixels.
    Picture { back: Matrix, cut: [f32; 4], again: [bool; 2], smooth: bool, part: f32, image: Rc<Image> },
}
pub struct Stroke {
    pub width: f32,
    /// 0 is flat, 1 round, and 2 square.
    pub cap: u8,
    /// 0 is pointed, 1 round, and 2 cut off.
    pub join: u8,
    pub miter: f32,
    pub dashes: Rc<[f32]>,
    pub start: f32,
}

const MOST_POINTS: usize = 2_000_000;

impl Path {
    pub fn go(&mut self, p: Point) {
        self.0.push(Seg::Go(p));
    }
    pub fn to(&mut self, p: Point) {
        self.0.push(Seg::To(p));
    }
    pub fn quad(&mut self, _: Point, a: Point, b: Point) {
        self.0.push(Seg::Quad(a, b));
    }
    pub fn cubic(&mut self, _: Point, a: Point, b: Point, c: Point) {
        self.0.push(Seg::Cubic(a, b, c));
    }
    pub fn close(&mut self) {
        self.0.push(Seg::Close);
    }
    pub fn join(&mut self, other: &Self) {
        self.0.extend_from_slice(&other.0);
    }
    /// A rectangle with round corners, from the upper left one on.
    pub fn rect(&mut self, (x, y, w, h): (f32, f32, f32, f32), r: [(f32, f32); 4]) {
        const K: f32 = 0.447_715_2;
        // A corner that is round in one direction only is not round.
        let [r0, r1, r2, r3] = r.map(|r| if r.0 > 0.0 && r.1 > 0.0 { r } else { (0.0, 0.0) });
        let (x1, y1) = (x + w, y + h);
        self.go((x + r0.0, y));
        self.to((x1 - r1.0, y));
        self.corner((x1 - r1.0 * K, y), (x1, y + r1.1 * K), (x1, y + r1.1), r1);
        self.to((x1, y1 - r2.1));
        self.corner((x1, y1 - r2.1 * K), (x1 - r2.0 * K, y1), (x1 - r2.0, y1), r2);
        self.to((x + r3.0, y1));
        self.corner((x + r3.0 * K, y1), (x, y1 - r3.1 * K), (x, y1 - r3.1), r3);
        self.to((x, y + r0.1));
        self.corner((x, y + r0.1 * K), (x + r0.0 * K, y), (x + r0.0, y), r0);
        self.close();
    }
    fn corner(&mut self, a: Point, b: Point, c: Point, r: (f32, f32)) {
        if r.0 > 0.0 && r.1 > 0.0 {
            self.cubic(a, a, b, c);
        }
    }

    pub fn turned(&self, [a, b, c, d, e, f]: Matrix) -> Self {
        let t = |p: Point| (a * p.0 + c * p.1 + e, b * p.0 + d * p.1 + f);
        Self(self.0.iter().map(|s| match *s {
            Seg::Go(p) => Seg::Go(t(p)),
            Seg::To(p) => Seg::To(t(p)),
            Seg::Quad(p, q) => Seg::Quad(t(p), t(q)),
            Seg::Cubic(p, q, r) => Seg::Cubic(t(p), t(q), t(r)),
            Seg::Close => Seg::Close,
        }).collect())
    }

    /// As numbers: what each part is, and then its points.
    pub fn spell(&self, out: &mut Vec<f64>) {
        for s in &self.0 {
            let (kind, points): (f64, &[Point]) = match s {
                Seg::Go(p) => (0.0, &[*p]),
                Seg::To(p) => (1.0, &[*p]),
                Seg::Quad(p, q) => (2.0, &[*p, *q]),
                Seg::Cubic(p, q, r) => (3.0, &[*p, *q, *r]),
                Seg::Close => (4.0, &[]),
            };
            out.push(kind);
            out.extend(points.iter().flat_map(|p| [f64::from(p.0), f64::from(p.1)]));
        }
    }
    /// The corners of a box around all its points.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut out: Option<(f32, f32, f32, f32)> = None;
        let mut add = |p: Point| out = Some(out.map_or((p.0, p.1, p.0, p.1), |o| (o.0.min(p.0), o.1.min(p.1), o.2.max(p.0), o.3.max(p.1))));
        for s in &self.0 {
            match *s {
                Seg::Go(p) | Seg::To(p) => add(p),
                Seg::Quad(p, q) => { add(p); add(q) }
                Seg::Cubic(p, q, r) => { add(p); add(q); add(r) }
                Seg::Close => {}
            }
        }
        out
    }

    /// Lines instead of curves, each part with whether it is closed. SCALE is how many pixels are in a unit.
    fn lines(&self, scale: f32) -> Vec<(Vec<Point>, bool)> {
        let mut out: Vec<(Vec<Point>, bool)> = Vec::new();
        let mut own: Vec<Point> = Vec::new();
        let mut start = (0.0, 0.0);
        let mut count = 0;
        let far = |a: Point, b: Point, c: Point| ((a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1) * scale).min(1e6);
        for s in &self.0 {
            if count > MOST_POINTS {
                break;
            }
            let at = own.last().copied().unwrap_or(start);
            if own.is_empty() && !matches!(s, Seg::Go(_) | Seg::Close) {
                own.push(start);
            }
            match *s {
                Seg::Go(p) => {
                    if own.len() > 1 {
                        out.push((std::mem::take(&mut own), false));
                    }
                    own.clear();
                    own.push(p);
                    start = p;
                }
                Seg::To(p) => own.push(p),
                Seg::Quad(a, b) => {
                    let n = (far(at, a, b) * 2.0).sqrt().ceil().clamp(1.0, 200.0) as usize;
                    for k in 1..=n {
                        let t = k as f32 / n as f32;
                        let u = 1.0 - t;
                        own.push((u * u * at.0 + 2.0 * u * t * a.0 + t * t * b.0, u * u * at.1 + 2.0 * u * t * a.1 + t * t * b.1));
                    }
                }
                Seg::Cubic(a, b, c) => {
                    let n = (far(at, a, b).max(far(a, b, c)) * 5.0).sqrt().ceil().clamp(1.0, 300.0) as usize;
                    for k in 1..=n {
                        let t = k as f32 / n as f32;
                        let u = 1.0 - t;
                        let (p, q, r, s) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        own.push((p * at.0 + q * a.0 + r * b.0 + s * c.0, p * at.1 + q * a.1 + r * b.1 + s * c.1));
                    }
                }
                Seg::Close => {
                    if !own.is_empty() {
                        out.push((std::mem::take(&mut own), true));
                    }
                }
            }
            count += own.len().min(300);
        }
        if own.len() > 1 {
            out.push((own, false));
        }
        out
    }

    /// The outline of a line along this path, in pixels.
    pub fn stroked(&self, s: &Stroke, m: Matrix) -> Self {
        let scale = (m[0] * m[3] - m[1] * m[2]).abs().sqrt().max(1e-6);
        let mut out = Self::default();
        let half = s.width / 2.0;
        // A line that turns round has corners of its own, as many as its size needs.
        let round = ((half * scale).sqrt() * 4.0).ceil().clamp(6.0, 64.0) as usize;
        for (points, closed) in self.lines(scale) {
            for (points, closed) in dashed(points, closed, s) {
                stroke_one(&points, closed, half, s, round, &mut out);
            }
            if out.0.len() > MOST_POINTS {
                break;
            }
        }
        out.turned(m)
    }

    /// A polygon that always goes the same way round, so that many of them together are one shape.
    fn polygon(&mut self, points: &[Point]) {
        let area: f32 = points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
        let mut add = |n: usize, p: Point| if n == 0 { self.0.push(Seg::Go(p)) } else { self.0.push(Seg::To(p)) };
        if area >= 0.0 {
            points.iter().enumerate().for_each(|(n, p)| add(n, *p));
        } else {
            points.iter().rev().enumerate().for_each(|(n, p)| add(n, *p));
        }
        self.0.push(Seg::Close);
    }
}

fn dashed(points: Vec<Point>, closed: bool, s: &Stroke) -> Vec<(Vec<Point>, bool)> {
    if s.dashes.is_empty() {
        return vec![(points, closed)];
    }
    let mut points = points;
    if closed {
        points.push(points[0]);
    }
    let count = s.dashes.len();
    let whole: f32 = s.dashes.iter().sum::<f32>() * if count % 2 == 1 { 2.0 } else { 1.0 };
    let mut left = s.start.rem_euclid(whole);
    let mut n = 0;
    while left >= s.dashes[n % count] && n < 2 * count {
        left -= s.dashes[n % count];
        n += 1;
    }
    let mut rest = s.dashes[n % count] - left;
    let mut out = Vec::new();
    let mut own: Vec<Point> = if n % 2 == 0 { vec![points[0]] } else { Vec::new() };
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        let mut at = 0.0;
        while long - at > rest {
            at += rest;
            let p = (a.0 + (b.0 - a.0) * at / long, a.1 + (b.1 - a.1) * at / long);
            if n % 2 == 0 {
                own.push(p);
                out.push((std::mem::take(&mut own), false));
            } else {
                own = vec![p];
            }
            n += 1;
            rest = s.dashes[n % count].max(1e-3);
            if out.len() > 50_000 {
                return out;
            }
        }
        rest -= long - at;
        if n % 2 == 0 {
            own.push(b);
        }
    }
    if own.len() > 1 {
        out.push((own, false));
    }
    out
}

fn stroke_one(points: &[Point], closed: bool, half: f32, s: &Stroke, round: usize, out: &mut Path) {
    let mut p: Vec<Point> = Vec::with_capacity(points.len());
    for q in points {
        if p.last().is_none_or(|l| (l.0 - q.0).abs() > 1e-5 || (l.1 - q.1).abs() > 1e-5) {
            p.push(*q);
        }
    }
    if closed && p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    let circle = |out: &mut Path, c: Point| {
        let all: Vec<Point> = (0..round).map(|n| (n as f32 / round as f32 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| (c.0 + x * half, c.1 + y * half)).collect();
        out.polygon(&all);
    };
    if p.len() == 1 {
        match s.cap {
            1 => circle(out, p[0]),
            2 => out.polygon(&[(p[0].0 - half, p[0].1 - half), (p[0].0 + half, p[0].1 - half), (p[0].0 + half, p[0].1 + half), (p[0].0 - half, p[0].1 + half)]),
            _ => {}
        }
        return;
    }
    let count = if closed { p.len() } else { p.len() - 1 };
    let way = |n: usize| {
        let (a, b) = (p[n % p.len()], p[(n + 1) % p.len()]);
        let long = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
        ((b.0 - a.0) / long, (b.1 - a.1) / long)
    };
    for n in 0..count {
        let (mut a, mut b) = (p[n], p[(n + 1) % p.len()]);
        let d = way(n);
        if !closed && s.cap == 2 {
            if n == 0 {
                a = (a.0 - d.0 * half, a.1 - d.1 * half);
            }
            if n + 1 == count {
                b = (b.0 + d.0 * half, b.1 + d.1 * half);
            }
        }
        let (ox, oy) = (-d.1 * half, d.0 * half);
        out.polygon(&[(a.0 + ox, a.1 + oy), (b.0 + ox, b.1 + oy), (b.0 - ox, b.1 - oy), (a.0 - ox, a.1 - oy)]);
    }
    let joins = if closed { 0..count } else { 1..count };
    for n in joins {
        let (d, e) = (way((n + p.len() - 1) % p.len()), way(n));
        let c = p[n];
        let cross = d.0 * e.1 - d.1 * e.0;
        let dot = d.0 * e.0 + d.1 * e.1;
        if cross.abs() < 1e-4 && dot > 0.0 {
            continue;
        }
        if s.join == 1 {
            circle(out, c);
            continue;
        }
        // The corner is on the side that the line turns away from.
        let side = if cross > 0.0 { -half } else { half };
        let (a, b) = ((c.0 - d.1 * side, c.1 + d.0 * side), (c.0 - e.1 * side, c.1 + e.0 * side));
        let sine = ((1.0 - dot) / 2.0).max(0.0).sqrt();
        let inner = ((1.0 + dot) / 2.0).max(0.0).sqrt();
        let _ = sine;
        if s.join == 0 && inner > 1e-4 && 1.0 / inner <= s.miter {
            let (mx, my) = ((a.0 + b.0) / 2.0 - c.0, (a.1 + b.1) / 2.0 - c.1);
            let long = mx.hypot(my).max(1e-9);
            let far = half / inner;
            out.polygon(&[c, a, (c.0 + mx / long * far, c.1 + my / long * far), b]);
        } else {
            out.polygon(&[c, a, b]);
        }
    }
    if !closed && s.cap == 1 {
        circle(out, p[0]);
        circle(out, p[p.len() - 1]);
    }
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// Each color is already as strong as its pixel hides what is behind it.
    pixels: Vec<[f32; 4]>,
    clip: Option<Rc<Vec<f32>>>,
}
impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, pixels: vec![[0.0; 4]; w * h], clip: None }
    }

    /// Draw only inside a path from now on. What was before comes back, for `set_clip`.
    pub fn clip(&mut self, path: &Path, rule: Rule) -> Option<Rc<Vec<f32>>> {
        let mut own = vec![0.0f32; self.w * self.h];
        let w = self.w;
        cover(path, rule, self.w, self.h, |y, from, row| own[y * w + from..y * w + from + row.len()].copy_from_slice(row));
        if let Some(c) = &self.clip {
            own.iter_mut().zip(c.iter()).for_each(|(a, b)| *a *= b);
        }
        self.clip.replace(Rc::new(own))
    }
    pub fn set_clip(&mut self, clip: Option<Rc<Vec<f32>>>) {
        self.clip = clip;
    }

    /// What is open now.
    pub fn open(&self) -> Option<Rc<Vec<f32>>> {
        self.clip.clone()
    }
    pub fn fill(&mut self, path: &Path, rule: Rule, ink: &Ink) {
        self.fill_as(path, rule, ink, 0);
    }
    /// Fill a path in one of the ways of `over`.
    pub fn fill_as(&mut self, path: &Path, rule: Rule, ink: &Ink, mode: u8) {
        let table = match ink {
            Ink::Flat(_) | Ink::Picture { .. } => Vec::new(),
            Ink::Straight { stops, .. } | Ink::Round { stops, .. } => ramp(stops),
        };
        let (w, h) = (self.w, self.h);
        let (pixels, clip) = (&mut self.pixels, &self.clip);
        cover(path, rule, w, h, |y, from, row| {
            for (n, part) in row.iter().enumerate().filter(|(_, p)| **p > 0.0) {
                let x = from + n;
                let at = y * w + x;
                let part = part * clip.as_ref().map_or(1.0, |c| c[at]);
                let c = match ink {
                    Ink::Flat(c) => premultiplied(*c),
                    Ink::Straight { back, from, to, spread, .. } => {
                        let p = apply(back, x, y);
                        let d = (to.0 - from.0, to.1 - from.1);
                        let long = d.0 * d.0 + d.1 * d.1;
                        pick(&table, if long > 0.0 { ((p.0 - from.0) * d.0 + (p.1 - from.1) * d.1) / long } else { 1.0 }, *spread)
                    }
                    Ink::Round { back, center, focus, r, spread, .. } => {
                        let p = apply(back, x, y);
                        pick(&table, round_place(p, *center, *focus, *r), *spread)
                    }
                    Ink::Picture { back, cut, again, smooth, part, image } => look_up(image, apply(back, x, y), *cut, *again, *smooth).map(|n| n * part),
                };
                let own = &mut pixels[at];
                if mode == 0 {
                    let keep = 1.0 - c[3] * part;
                    for k in 0..4 {
                        own[k] = own[k] * keep + c[k] * part;
                    }
                } else {
                    *own = over(mode, *own, c, part);
                }
            }
        });
    }

    pub fn image(self) -> Image {
        self.copy()
    }
    pub fn copy(&self) -> Image {
        let pixels: Vec<[u8; 4]> = (0..self.pixels.len()).map(|n| self.point(n)).collect();
        let opaque = pixels.iter().all(|p| p[3] == 255);
        Image { w: self.w as u32, h: self.h as u32, pixels, opaque }
    }
    pub fn point(&self, at: usize) -> [u8; 4] {
        let p = &self.pixels[at];
        let a = p[3].clamp(0.0, 1.0);
        let c = |n: usize| if a > 0.0 { (p[n] / a * 255.0 + 0.5).clamp(0.0, 255.0) as u8 } else { 0 };
        [c(0), c(1), c(2), (a * 255.0 + 0.5) as u8]
    }
    pub fn set_point(&mut self, at: usize, p: [u8; 4]) {
        self.pixels[at] = premultiplied(Rgba(p));
    }
}

/// What comes of a pixel OWN and a color C of which PART is inside (Compositing and Blending, section 9.1). Outside of the path everything stays.
fn over(mode: u8, own: [f32; 4], c: [f32; 4], part: f32) -> [f32; 4] {
    let (new, old) = (c[3], own[3]);
    // How much of the new color counts, and of the old one.
    let (a, b) = match mode {
        1 => (0.0, 1.0 - new),
        2 => (1.0 - old, 1.0),
        3 => (old, 1.0 - new),
        4 => (1.0, 1.0),
        5 => (1.0, 0.0),
        6 => (old, 0.0),
        7 => (1.0 - old, 0.0),
        8 => (0.0, new),
        9 => (1.0 - old, new),
        10 => (1.0 - old, 1.0 - new),
        _ => (1.0, 1.0 - new),
    };
    [0, 1, 2, 3].map(|k| {
        let whole = match mode {
            // Multiply, and screen.
            11 => c[k] * own[k] + c[k] * (1.0 - old) + own[k] * (1.0 - new),
            12 => c[k] + own[k] - c[k] * own[k],
            _ => c[k] * a + own[k] * b,
        };
        (own[k] + (whole - own[k]) * part).min(1.0)
    })
}

/// The color of a picture at a place in its own pixels.
fn look_up(image: &Image, p: Point, [x, y, w, h]: [f32; 4], again: [bool; 2], smooth: bool) -> [f32; 4] {
    let near = |n: f32, from: f32, long: f32, again: bool| -> Option<f32> {
        let n = n - from;
        if again { Some(from + n.rem_euclid(long.max(1e-3))) } else { (n >= -0.01 && n <= long + 0.01).then_some(from + n) }
    };
    let (Some(px), Some(py)) = (near(p.0, x, w, again[0]), near(p.1, y, h, again[1])) else { return [0.0; 4] };
    let at = |x0: f32, y0: f32| {
        let side = |n: f32, from: f32, long: f32, most: u32| n.clamp(from.floor(), (from + long - 0.01).floor().max(from.floor())).clamp(0.0, (most.max(1) - 1) as f32) as usize;
        image.pixels.get(side(y0, y, h, image.h) * image.w as usize + side(x0, x, w, image.w)).map_or([0.0; 4], |c| premultiplied(Rgba(*c)))
    };
    if !smooth {
        return at(px.floor(), py.floor());
    }
    let (fx, fy) = (px - 0.5, py - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (kx, ky) = (fx - x0, fy - y0);
    let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
    [0, 1, 2, 3].map(|k| (a[k] * (1.0 - kx) + b[k] * kx) * (1.0 - ky) + (c[k] * (1.0 - kx) + d[k] * kx) * ky)
}

fn apply(m: &Matrix, x: usize, y: usize) -> Point {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}
/// How far out a point is between the focus and the edge of a round gradient.
fn round_place(p: Point, c: Point, f: Point, r: f32) -> f32 {
    if r <= 0.0 {
        return 1.0;
    }
    // A focus outside of the circle goes to its edge.
    let (mut fx, mut fy) = (f.0 - c.0, f.1 - c.1);
    let far = fx.hypot(fy);
    if far > r * 0.999 {
        (fx, fy) = (fx * r * 0.999 / far, fy * r * 0.999 / far);
    }
    let (dx, dy) = (p.0 - c.0 - fx, p.1 - c.1 - fy);
    let (a, b, c) = (r * r - fx * fx - fy * fy, dx * fx + dy * fy, dx * dx + dy * dy);
    (b + (b * b + a * c).max(0.0).sqrt()) / a
}
fn premultiplied(c: Rgba) -> [f32; 4] {
    let [r, g, b, a] = c.0.map(|n| f32::from(n) / 255.0);
    [r * a, g * a, b * a, a]
}
const STEPS: usize = 512;
/// The colors of a gradient from its start to its end.
pub fn ramp(stops: &[Stop]) -> Vec<[f32; 4]> {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return vec![[0.0; 4]; STEPS + 1] };
    (0..=STEPS).map(|n| {
        let t = n as f32 / STEPS as f32;
        match stops.windows(2).find(|w| t >= w[0].at && t < w[1].at) {
            Some(w) => {
                let k = (t - w[0].at) / (w[1].at - w[0].at);
                let (a, b) = (premultiplied(w[0].color), premultiplied(w[1].color));
                [0, 1, 2, 3].map(|n| a[n] + (b[n] - a[n]) * k)
            }
            None => premultiplied(if t < first.at { first.color } else { last.color }),
        }
    }).collect()
}
pub fn pick(table: &[[f32; 4]], t: f32, spread: u8) -> [f32; 4] {
    let t = if t.is_finite() { t } else { 1.0 };
    let t = match spread {
        1 => t.rem_euclid(1.0),
        2 => { let t = t.rem_euclid(2.0); if t > 1.0 { 2.0 - t } else { t } }
        _ => t.clamp(0.0, 1.0),
    };
    table[(t * STEPS as f32 + 0.5) as usize]
}

/// How much of each pixel is inside a path. EACH gets a row, from its first pixel that is not empty to its last.
pub fn cover(path: &Path, rule: Rule, w: usize, h: usize, mut each: impl FnMut(usize, usize, &[f32])) {
    struct Edge {
        x0: f32,
        y0: f32,
        y1: f32,
        step: f32,
        up: i32,
    }
    if w == 0 || h == 0 {
        return;
    }
    let mut edges: Vec<Edge> = Vec::new();
    for (points, _) in path.lines(1.0) {
        for n in 0..points.len() {
            let (a, b) = (points[n], points[(n + 1) % points.len()]);
            if !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) || a.1 == b.1 {
                continue;
            }
            let (a, b, up) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
            if b.1 <= 0.0 || a.1 >= h as f32 {
                continue;
            }
            edges.push(Edge { x0: a.0, y0: a.1, y1: b.1, step: (b.0 - a.0) / (b.1 - a.1), up });
        }
    }
    edges.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    // Each row of pixels is measured along this many lines, exactly across.
    let lines = if h <= 64 { 16 } else if h <= 400 { 8 } else { 5 };
    let share = 1.0 / lines as f32;
    let mut live: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut row = vec![0.0f32; w + 1];
    let mut hits: Vec<(f32, i32)> = Vec::new();
    for y in 0..h {
        let (top, bottom) = (y as f32, y as f32 + 1.0);
        while next < edges.len() && edges[next].y0 < bottom {
            live.push(next);
            next += 1;
        }
        live.retain(|n| edges[*n].y1 > top);
        if live.is_empty() {
            continue;
        }
        let (mut first, mut last) = (w, 0usize);
        for k in 0..lines {
            let at = top + (k as f32 + 0.5) * share;
            hits.clear();
            hits.extend(live.iter().map(|n| &edges[*n]).filter(|e| e.y0 <= at && at < e.y1).map(|e| (e.x0 + (at - e.y0) * e.step, e.up)));
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            for p in hits.windows(2).map(|p| (p[0], p[1])) {
                wind += match rule { Rule::Winding => p.0 .1, Rule::Even => 1 };
                let inside = match rule { Rule::Winding => wind != 0, Rule::Even => wind % 2 == 1 };
                let (x0, x1) = (p.0 .0.clamp(0.0, w as f32), p.1 .0.clamp(0.0, w as f32));
                if !inside || x1 <= x0 {
                    continue;
                }
                let (a, b) = (x0 as usize, x1 as usize);
                first = first.min(a);
                last = last.max(b.min(w - 1));
                if a == b {
                    row[a] += (x1 - x0) * share;
                } else {
                    row[a] += (a as f32 + 1.0 - x0) * share;
                    row[a + 1..b].iter_mut().for_each(|r| *r += share);
                    row[b] += (x1 - b as f32) * share;
                }
            }
        }
        if first <= last {
            row[first..=last].iter_mut().for_each(|r| *r = r.min(1.0));
            each(y, first, &row[first..=last]);
        }
        row.fill(0.0);
    }
}
