//! Little pictures as characters, from a font that holds them as PNG in its table `sbix`. Such a font is far too large to
//! be read at once, so only the parts are asked for that are needed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Gives so many bytes of the font, from this place on.
type Part<'a> = &'a dyn Fn(u32, u32) -> Option<Vec<u8>>;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at.checked_add(1)?)?]))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16_at(b, at)?) << 16 | u32::from(u16_at(b, at + 2)?))
}

pub(crate) struct Color {
    /// The characters from the first to the second, and the glyph of the first.
    map: Vec<(u32, u32, u32)>,
    /// Where the picture of each glyph is, from the start of the file.
    places: Vec<u32>,
    /// How far the pen goes for each, in sizes of the font.
    pub advance: f32,
    /// How far it goes up and down from the base.
    pub tall: (f32, f32),
    known: RefCell<HashMap<char, Option<Rc<[u8]>>>>,
}
impl Color {
    pub fn open(part: Part) -> Option<Self> {
        let head = part(0, 16)?;
        let base = if head.starts_with(b"ttcf") { u32_at(&head, 12)? } else { 0 };
        let count = u32::from(u16_at(&part(base, 12)?, 4)?);
        let list = part(base.checked_add(12)?, count * 16)?;
        let table = |name: &[u8; 4]| {
            let r = list.chunks_exact(16).find(|r| r.starts_with(name))?;
            Some((u32_at(r, 8)?, u32_at(r, 12)?))
        };
        let read = |name: &[u8; 4], most: u32| table(name).and_then(|(at, len)| part(at, len.min(most)));
        let cmap = read(b"cmap", 1 << 20)?;
        let wide = (0..usize::from(u16_at(&cmap, 2)?)).find_map(|n| {
            let at = u32_at(&cmap, 8 + 8 * n)? as usize;
            (u16_at(&cmap, at)? == 12).then_some(at)
        })?;
        let map = (0..(u32_at(&cmap, wide + 12)? as usize).min(1 << 16)).map(|n| {
            let at = wide + 16 + 12 * n;
            Some((u32_at(&cmap, at)?, u32_at(&cmap, at + 4)?, u32_at(&cmap, at + 8)?))
        }).collect::<Option<Vec<_>>>()?;
        let glyphs = u32::from(u16_at(&read(b"maxp", 32)?, 4)?);
        let em = f32::from(u16_at(&read(b"head", 54)?, 18)?.max(1));
        let advance = f32::from(u16_at(&read(b"hmtx", 4)?, 0)?) / em;
        let lines = read(b"hhea", 8)?;
        let part_of = |at: usize| Some(f32::from(u16_at(&lines, at)? as i16).abs() / em);
        let tall = (part_of(4)?, part_of(6)?);
        // The smallest pictures that are large enough for a screen with small pixels.
        let (sbix, _) = table(b"sbix")?;
        let strikes = u32_at(&part(sbix, 8)?, 4)?.min(64);
        let list = part(sbix.checked_add(8)?, strikes * 4)?;
        let mut best: Option<(u16, u32)> = None;
        for n in 0..strikes as usize {
            let at = sbix.checked_add(u32_at(&list, 4 * n)?)?;
            let size = u16_at(&part(at, 4)?, 0)?;
            let better = best.is_none_or(|(b, _)| if b < 64 { size > b } else { size >= 64 && size < b });
            if better {
                best = Some((size, at));
            }
        }
        let (_, strike) = best?;
        let raw = part(strike.checked_add(4)?, (glyphs + 1) * 4)?;
        let places = raw.chunks_exact(4).map(|c| strike.checked_add(u32_at(c, 0)?)).collect::<Option<Vec<_>>>()?;
        Some(Self { map, places, advance: if advance > 0.0 { advance } else { 1.0 }, tall, known: RefCell::default() })
    }
    /// How large these are in a text: small ones are larger than its letters.
    pub fn drawn(size: f32) -> f32 {
        if size <= 16.0 { size * 1.25 } else { size.max((size + 24.0) / 2.0) }
    }
    fn place(&self, c: char) -> Option<(u32, u32)> {
        let c = c as u32;
        let r = self.map.get(self.map.partition_point(|r| r.1 < c)).filter(|r| r.0 <= c)?;
        let g = r.2.checked_add(c - r.0)? as usize;
        let (from, to) = (*self.places.get(g)?, *self.places.get(g + 1)?);
        (to > from.checked_add(8)? && to - from < 1 << 20).then(|| (from, to - from))
    }
    pub fn has(&self, c: char) -> bool {
        self.place(c).is_some()
    }
    /// The picture of a character as a file.
    pub fn picture(&self, c: char, part: Part) -> Option<Rc<[u8]>> {
        self.known.borrow_mut().entry(c).or_insert_with(|| {
            let (at, len) = self.place(c)?;
            let bytes = part(at, len)?;
            (bytes.get(4..8)? == b"png ").then(|| bytes[8..].into())
        }).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font with one picture, for U+1F600.
    fn font() -> Vec<u8> {
        let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
        tables.push((*b"cmap", words(&[1, 3 << 16 | 10, 12, 12 << 16, 28, 0, 1, 0x1f600, 0x1f600, 1])));
        let mut head = vec![0; 54];
        head[18..20].copy_from_slice(&800u16.to_be_bytes());
        tables.push((*b"head", head));
        tables.push((*b"hhea", words(&[1 << 16, 800 << 16 | (1 << 16) - 200, 0])));
        tables.push((*b"hmtx", words(&[1000 << 16, 1000 << 16])));
        tables.push((*b"maxp", words(&[0x10000, 2 << 16])));
        let mut strike = words(&[1 << 16 | 1, 1, 12, 160 << 16 | 72, 16, 16, 28, 0]);
        strike.extend(b"png four");
        tables.push((*b"sbix", strike));
        let mut out = words(&[0x10000, (tables.len() as u32) << 16, 0]);
        let mut at = 12 + 16 * tables.len() as u32;
        for (name, t) in &tables {
            out.extend(name);
            out.extend(words(&[0, at, t.len() as u32]));
            at += t.len() as u32;
        }
        tables.iter().for_each(|t| out.extend(&t.1));
        out
    }

    #[test]
    fn a_picture_is_found_and_damage_is_survived() {
        let whole = font();
        let read = |b: &[u8], at: u32, len: u32| b.get(at as usize..(at as usize).checked_add(len as usize)?).map(<[u8]>::to_vec);
        let part = |at, len| read(&whole, at, len);
        let f = Color::open(&part).unwrap();
        assert!(f.has('\u{1f600}') && !f.has('a') && f.advance == 1.25 && f.tall == (1.0, 0.25));
        assert_eq!(f.picture('\u{1f600}', &part).as_deref(), Some(&b"four"[..]));
        for n in 0..whole.len() {
            for bad in [0, 255, whole[n] ^ 1] {
                let mut b = whole.clone();
                b[n] = bad;
                let part = |at, len| read(&b, at, len);
                if let Some(f) = Color::open(&part) {
                    f.picture('\u{1f600}', &part);
                }
            }
        }
    }
}
