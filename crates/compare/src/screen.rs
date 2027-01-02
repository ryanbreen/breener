//! What a screen makes of colors. Safari and Chrome give pictures of what is on the screen, and every screen has colors of
//! its own; the picture that Breener gives is the one before that. So both others show a page with many colors first, and
//! what became of those is done to Breener's picture before it is laid beside theirs.

use crate::pixels::Picture;

/// How many shades of red, green, and blue there are on that page, how large a patch is, and how many stand side by side.
const SHADES: usize = 17;
const PATCH: usize = 8;
const ROW: usize = 100;

fn shade(n: usize) -> u8 {
    (n * 255 / (SHADES - 1)) as u8
}

/// The page with all colors.
pub fn page() -> String {
    let all: String = (0..SHADES * SHADES * SHADES).map(|n| format!("<i style=background:rgb({},{},{})></i>", shade(n / SHADES / SHADES), shade(n / SHADES % SHADES), shade(n % SHADES))).collect();
    format!("<!doctype html><meta charset=utf-8><title>Colors</title><style>body{{margin:0;width:{}px}}i{{float:left;width:{PATCH}px;height:{PATCH}px}}</style>{all}", ROW * PATCH)
}

/// What became of each of those colors.
#[derive(Clone)]
pub struct Screen(Vec<[u8; 3]>);
impl Screen {
    /// From the picture of the page in a window of this width. None if not all of it is there.
    pub fn read(p: &Picture, width: u32) -> Option<Self> {
        let scale = p.w / width.max(1) as usize;
        let all: Option<Vec<[u8; 3]>> = (0..SHADES * SHADES * SHADES).map(|n| {
            let (x, y) = ((n % ROW * PATCH + PATCH / 2) * scale, (n / ROW * PATCH + PATCH / 2) * scale);
            p.points.get(y * p.w + x).copied().filter(|_| x < p.w && y < p.h)
        }).collect();
        // White stays white. Where it does not, this is something else.
        all.filter(|a| scale > 0 && a.last().is_some_and(|w| w.iter().all(|v| *v > 240))).map(Self)
    }
    fn of(&self, c: [u8; 3]) -> [u8; 3] {
        let at = c.map(|v| f32::from(v) * (SHADES - 1) as f32 / 255.0);
        let low = at.map(|v| (v as usize).min(SHADES - 2));
        let mut out = [0.0f32; 3];
        for corner in 0..8usize {
            let (mut n, mut part) = (0, 1.0);
            for k in 0..3 {
                let up = corner >> k & 1;
                let over = at[k] - low[k] as f32;
                n = n * SHADES + low[k] + up;
                part *= if up == 1 { over } else { 1.0 - over };
            }
            for (o, v) in out.iter_mut().zip(self.0[n]) {
                *o += f32::from(v) * part;
            }
        }
        out.map(|v| (v + 0.5) as u8)
    }
    /// A picture as this screen shows it.
    pub fn show(&self, p: &Picture) -> Picture {
        let mut last = ([0; 3], self.of([0; 3]));
        let points = p.points.iter().map(|c| {
            if *c != last.0 {
                last = (*c, self.of(*c));
            }
            last.1
        }).collect();
        Picture { w: p.w, h: p.h, points }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_go_through_a_screen() {
        // A screen that makes all of them half as far from white.
        let mut p = Picture { w: 1000, h: 400, points: vec![[255; 3]; 400_000] };
        for n in 0..SHADES * SHADES * SHADES {
            let c = [n / SHADES / SHADES, n / SHADES % SHADES, n % SHADES].map(|n| 255 - (255 - shade(n)) / 2);
            for (x, y) in (0..PATCH * PATCH).map(|k| (n % ROW * PATCH + k % PATCH, n / ROW * PATCH + k / PATCH)) {
                p.points[y * 1000 + x] = c;
            }
        }
        let s = Screen::read(&p, 1000).unwrap();
        let out = s.show(&Picture { w: 3, h: 1, points: vec![[255; 3], [0; 3], [100, 200, 30]] });
        for (own, want) in out.points.iter().flatten().zip([255u8, 255, 255, 128, 128, 128, 177, 227, 142]) {
            assert!(own.abs_diff(want) <= 1, "{own} {want}");
        }
        assert!(Screen::read(&Picture { w: 1000, h: 10, points: vec![[255; 3]; 10_000] }, 1000).is_none());
    }
}
