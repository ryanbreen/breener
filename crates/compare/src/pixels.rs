//! Two pictures of a page, point by point. Letters are smoothed in another way by each browser, and can stand a part of a
//! pixel to the side. So a point counts only if no point right beside it in the other picture comes near to its color.

use crate::Failed;
use libimg::png::Image;

/// A picture without what is behind it, three bytes for each point.
#[derive(Clone, Default)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub points: Vec<[u8; 3]>,
}

/// How far a color has to be from all those around it in the other picture to be another one: what can be seen at once.
const FAR: u8 = 48;

impl Picture {
    pub fn read(png: &[u8]) -> Result<Self, Failed> {
        let size = breener_picture::size(png).ok_or("the picture is broken")?;
        let i = breener_picture::decode(png, 1 << 28, size).map_err(|e| e.0)?;
        Ok(Self { w: i.w as usize, h: i.h as usize, points: i.pixels.iter().map(|p| [p[0], p[1], p[2]]).collect() })
    }
    /// Put another one in at a height, over what is there.
    pub fn put(&mut self, other: &Self, y: usize) {
        if self.w == 0 {
            self.w = other.w;
        }
        self.h = self.h.max(y + other.h);
        self.points.resize(self.w * self.h, [255; 3]);
        for (row, from) in other.points.chunks_exact(other.w.max(1)).enumerate() {
            let at = (y + row) * self.w;
            let wide = other.w.min(self.w);
            self.points[at..at + wide].copy_from_slice(&from[..wide]);
        }
    }
    /// The least and the most of each color beside each point.
    fn around(&self) -> Vec<([u8; 3], [u8; 3])> {
        let (w, h) = (self.w, self.h);
        let mut across = vec![([0u8; 3], [0u8; 3]); w * h];
        let join = |a: ([u8; 3], [u8; 3]), b: ([u8; 3], [u8; 3])| ([0, 1, 2].map(|n| a.0[n].min(b.0[n])), [0, 1, 2].map(|n| a.1[n].max(b.1[n])));
        for y in 0..h {
            let row = &self.points[y * w..(y + 1) * w];
            for x in 0..w {
                let mut own = (row[x], row[x]);
                if x > 0 {
                    own = join(own, (row[x - 1], row[x - 1]));
                }
                if x + 1 < w {
                    own = join(own, (row[x + 1], row[x + 1]));
                }
                across[y * w + x] = own;
            }
        }
        let mut out = across.clone();
        for y in 0..h {
            for x in 0..w {
                let at = y * w + x;
                if y > 0 {
                    out[at] = join(out[at], across[at - w]);
                }
                if y + 1 < h {
                    out[at] = join(out[at], across[at + w]);
                }
            }
        }
        out
    }
    /// Half as wide and half as high.
    pub fn half(&self) -> Self {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut points = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let of = |dx: usize, dy: usize| self.points[(2 * y + dy) * self.w + 2 * x + dx];
                let (a, b, c, d) = (of(0, 0), of(1, 0), of(0, 1), of(1, 1));
                points.push([0, 1, 2].map(|n| ((u16::from(a[n]) + u16::from(b[n]) + u16::from(c[n]) + u16::from(d[n]) + 2) / 4) as u8));
            }
        }
        Self { w, h, points }
    }
    pub fn png(&self) -> Result<Vec<u8>, Failed> {
        let pixels = self.points.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let image = Image { width: self.w as u32, height: self.h as u32, pixels };
        Ok(libimg_encode::encode(&image).map_err(|e| format!("{e:?}"))?)
    }
}

/// The share of points that differ clearly, in percent, and where they are, in a picture of A that is faded.
pub fn differ(a: &Picture, b: &Picture) -> (f64, Picture) {
    let (w, h) = (a.w.max(b.w), a.h.max(b.h));
    let mut marked = Picture { w, h, points: vec![[225; 3]; w * h] };
    let (near_a, near_b) = (a.around(), b.around());
    let out = |p: [u8; 3], near: ([u8; 3], [u8; 3])| (0..3).any(|n| p[n] > near.1[n].saturating_add(FAR) || p[n] < near.0[n].saturating_sub(FAR));
    let mut count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let at = y * w + x;
            let of = |p: &Picture| (x < p.w && y < p.h).then(|| y * p.w + x);
            let (i, j) = (of(a), of(b));
            if let Some(i) = i {
                let p = a.points[i];
                let gray = ((u16::from(p[0]) * 3 + u16::from(p[1]) * 6 + u16::from(p[2])) / 10) as u8;
                marked.points[at] = [170 + gray / 3; 3];
            }
            // What only one of them has is a difference unless it is empty.
            let differs = match (i, j) {
                (Some(i), Some(j)) => out(a.points[i], near_b[j]) || out(b.points[j], near_a[i]),
                (Some(i), None) => a.points[i].iter().any(|v| *v < 255 - FAR),
                (None, Some(j)) => b.points[j].iter().any(|v| *v < 255 - FAR),
                _ => false,
            };
            if differs {
                count += 1;
                marked.points[at] = [230, 20, 60];
            }
        }
    }
    (count as f64 * 100.0 / (w * h).max(1) as f64, marked)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn flat(c: u8) -> Picture {
        Picture { w: 20, h: 20, points: vec![[c; 3]; 400] }
    }
    #[test]
    fn only_what_is_clear_counts() {
        assert_eq!(differ(&flat(200), &flat(220)).0, 0.0);
        assert_eq!(differ(&flat(0), &flat(255)).0, 100.0);
        // A thin line that is one pixel to the side is the same line.
        let (mut a, mut b) = (flat(255), flat(255));
        for y in 0..20 {
            a.points[y * 20 + 7] = [0; 3];
            b.points[y * 20 + 8] = [0; 3];
        }
        assert_eq!(differ(&a, &b).0, 0.0);
        let mut c = flat(255);
        (0..20).for_each(|y| c.points[y * 20 + 11] = [0; 3]);
        assert!((differ(&a, &c).0 - 10.0).abs() < 0.01);
    }
}
