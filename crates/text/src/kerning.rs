//! Kerning of fonts that say it in the OpenType table `GPOS`, as nearly all do now, for libfont, which reads the old table
//! `kern`. The pairs of Latin, Greek, and Cyrillic letters are looked up once and written down as such a table.

use libfont::Font;
use std::borrow::Cow;

/// The bytes of a font with its kerning in the old table, or as they were when it has none to add.
pub fn kerned(bytes: &[u8]) -> Cow<'_, [u8]> {
    let more = || {
        let pairs = pairs(bytes, &Font::parse(bytes).ok()?).filter(|p| !p.is_empty())?;
        with_table(bytes, &table(&pairs)).filter(|b| Font::parse(b).is_ok())
    };
    more().map_or(Cow::Borrowed(bytes), Cow::Owned)
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at.checked_add(1)?)?]))
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some((u16_at(b, at)? as usize) << 16 | u16_at(b, at + 2)? as usize)
}

/// The tables of a font: name, and where they stand.
pub fn tables(b: &[u8]) -> Option<Vec<([u8; 4], usize, usize)>> {
    (0..u16_at(b, 4)? as usize)
        .map(|n| {
            let at = 12 + 16 * n;
            let name = b.get(at..at + 4)?.try_into().ok()?;
            Some((name, u32_at(b, at + 8)?, u32_at(b, at + 12)?))
        })
        .collect()
}

/// The letters whose pairs are looked up.
fn letters() -> impl Iterator<Item = u32> {
    [0x20..0x7f, 0xa0..0x180, 0x384..0x3cf, 0x400..0x460, 0x1e80..0x1e86, 0x2010..0x2027, 0x2039..0x203b].into_iter().flatten()
}

/// What a glyph is in a table of coverage.
fn covered(b: &[u8], at: usize, g: u16) -> Option<usize> {
    let count = u16_at(b, at + 2)? as usize;
    let wide = if u16_at(b, at)? == 1 { 2 } else { 6 };
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let here = at + 4 + wide * mid;
        let first = u16_at(b, here)?;
        let last = if wide == 2 { first } else { u16_at(b, here + 2)? };
        if g < first {
            hi = mid;
        } else if g > last {
            lo = mid + 1;
        } else if wide == 2 {
            return Some(mid);
        } else {
            return Some(u16_at(b, here + 4)? as usize + (g - first) as usize);
        }
    }
    None
}
/// The class of a glyph, which is 0 for one that is not named.
fn class(b: &[u8], at: usize, g: u16) -> usize {
    let find = || {
        if u16_at(b, at)? == 1 {
            let (first, count) = (u16_at(b, at + 2)?, u16_at(b, at + 4)?);
            let n = g.checked_sub(first).filter(|n| *n < count)?;
            return u16_at(b, at + 6 + 2 * n as usize);
        }
        let (mut lo, mut hi) = (0, u16_at(b, at + 2)? as usize);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let here = at + 4 + 6 * mid;
            if g < u16_at(b, here)? {
                hi = mid;
            } else if g > u16_at(b, here + 2)? {
                lo = mid + 1;
            } else {
                return u16_at(b, here + 4);
            }
        }
        None
    };
    find().unwrap_or(0) as usize
}

/// The lookups of the feature `kern` in the scripts that are wanted, in their order.
fn lookups(b: &[u8]) -> Option<Vec<usize>> {
    let (scripts, features, list) = (u16_at(b, 4)? as usize, u16_at(b, 6)? as usize, u16_at(b, 8)? as usize);
    let mut wanted = Vec::new();
    for n in 0..u16_at(b, scripts)? as usize {
        let at = scripts + 2 + 6 * n;
        if !matches!(b.get(at..at + 4)?, b"DFLT" | b"latn" | b"grek" | b"cyrl") {
            continue;
        }
        let script = scripts + u16_at(b, at + 4)? as usize;
        let language = match u16_at(b, script)? {
            0 => continue,
            l => script + l as usize,
        };
        for f in 0..u16_at(b, language + 4)? as usize {
            let feature = features + 2 + 6 * u16_at(b, language + 6 + 2 * f)? as usize;
            if b.get(feature..feature + 4)? != b"kern" {
                continue;
            }
            let feature = features + u16_at(b, feature + 4)? as usize;
            for l in 0..u16_at(b, feature + 2)? as usize {
                wanted.push(u16_at(b, feature + 4 + 2 * l)?);
            }
        }
    }
    wanted.sort_unstable();
    wanted.dedup();
    wanted.into_iter().map(|l| Some(list + u16_at(b, list + 2 + 2 * l as usize)? as usize)).collect()
}

/// How much closer the second glyph comes, for each pair of known letters. None when the font has nothing to say.
fn pairs(bytes: &[u8], font: &Font) -> Option<Vec<(u16, u16, i16)>> {
    let (_, at, len) = tables(bytes)?.into_iter().find(|t| &t.0 == b"GPOS")?;
    let b = bytes.get(at..at.checked_add(len)?)?;
    let mut glyphs: Vec<u16> = letters().map(|c| font.glyph_for(c)).filter(|g| *g != 0).collect();
    glyphs.sort_unstable();
    glyphs.dedup();
    let mut all = vec![0i32; glyphs.len() * glyphs.len()];
    // A font that wants to be looked through for ever is heard only for a while.
    let mut left = 20_000_000usize;
    for lookup in lookups(b)?.into_iter().take(100) {
        // Where each first glyph stands in the parts of this lookup. The first part that knows a pair has the word.
        let mut parts = Vec::new();
        for n in 0..u16_at(b, lookup + 4)? as usize {
            let mut at = lookup + u16_at(b, lookup + 6 + 2 * n)? as usize;
            let mut kind = u16_at(b, lookup)?;
            if kind == 9 {
                kind = u16_at(b, at + 2)?;
                at += u32_at(b, at + 4)?;
            }
            // Only what moves the pen after the first glyph, and nothing else, is kerning that libfont can do.
            if kind == 2 && u16_at(b, at + 4)? & 4 != 0 && parts.len() < 1000 {
                parts.extend(Part::new(b, at, &glyphs));
            }
        }
        for (row, &first) in glyphs.iter().enumerate() {
            let row = row * glyphs.len();
            let mut known = vec![false; glyphs.len()];
            for p in &parts {
                left = left.saturating_sub(16);
                if left == 0 {
                    break;
                }
                if let Some(at) = covered(b, p.cover, first) {
                    left = left.saturating_sub(p.size(b, at));
                    p.values(b, first, at, &glyphs, |n, v| {
                        if !std::mem::replace(&mut known[n], true) {
                            all[row + n] += i32::from(v);
                        }
                    });
                }
            }
        }
    }
    let mut out = Vec::new();
    for (n, v) in all.into_iter().enumerate().filter(|a| a.1 != 0) {
        out.push((glyphs[n / glyphs.len()], glyphs[n % glyphs.len()], v.clamp(-32768, 32767) as i16));
    }
    Some(out)
}

/// One subtable of kerning by pairs.
struct Part {
    at: usize,
    cover: usize,
    by_class: bool,
    /// How many bytes one record takes, and where the number that is wanted stands in what is said of the first glyph.
    record: usize,
    skip: usize,
    /// The classes of the letters as second glyphs, for a part by classes.
    classes: Vec<usize>,
}
impl Part {
    fn new(b: &[u8], at: usize, glyphs: &[u16]) -> Option<Self> {
        let (one, two) = (u16_at(b, at + 4)?, u16_at(b, at + 6)?);
        let by_class = u16_at(b, at)? == 2;
        let classes = match by_class {
            true => {
                let table = at + u16_at(b, at + 10)? as usize;
                glyphs.iter().map(|g| class(b, table, *g)).collect()
            }
            false => Vec::new(),
        };
        let record = 2 * (one.count_ones() + two.count_ones()) as usize + if by_class { 0 } else { 2 };
        Some(Self { at, cover: at + u16_at(b, at + 2)? as usize, by_class, record, skip: 2 * (one & 3).count_ones() as usize, classes })
    }
    /// How many numbers `values` looks at.
    fn size(&self, b: &[u8], covered: usize) -> usize {
        if self.by_class {
            return self.classes.len();
        }
        u16_at(b, self.at + 10 + 2 * covered).and_then(|s| u16_at(b, self.at + s as usize)).unwrap_or(0) as usize
    }
    /// What it says of this glyph, which stands at this place of its coverage, with each of these after it, by their numbers.
    fn values(&self, b: &[u8], first: u16, covered: usize, glyphs: &[u16], mut each: impl FnMut(usize, i16)) -> Option<()> {
        let number = |at: usize| u16_at(b, at + self.skip).map(|v| v as i16);
        if self.by_class {
            let (ones, twos) = (u16_at(b, self.at + 12)? as usize, u16_at(b, self.at + 14)? as usize);
            let one = class(b, self.at + u16_at(b, self.at + 8)? as usize, first);
            let row = self.at + 16 + one * twos * self.record;
            for (n, two) in self.classes.iter().enumerate().filter(|c| one < ones && *c.1 < twos) {
                each(n, number(row + two * self.record)?);
            }
        } else {
            let set = self.at + u16_at(b, self.at + 10 + 2 * covered)? as usize;
            for n in 0..u16_at(b, set)? as usize {
                let here = set + 2 + n * self.record;
                if let Ok(n) = glyphs.binary_search(&u16_at(b, here)?) {
                    each(n, number(here + 2)?);
                }
            }
        }
        Some(())
    }
}

/// The old table, in parts of at most 10,000 pairs, as its lengths have 16 bits.
fn table(pairs: &[(u16, u16, i16)]) -> Vec<u8> {
    let parts: Vec<_> = pairs.chunks(10_000).collect();
    let mut out = Vec::with_capacity(4 + pairs.len() * 6 + parts.len() * 14);
    let mut put = |n: u16| out.extend(n.to_be_bytes());
    put(0);
    put(parts.len() as u16);
    for p in parts {
        // No search numbers, which nobody reads: libfont looks by the count alone.
        [0, (14 + 6 * p.len()) as u16, 1, p.len() as u16, 0, 0, 0].into_iter().for_each(&mut put);
        for &(l, r, v) in p {
            [l, r, v as u16].into_iter().for_each(&mut put);
        }
    }
    out
}

/// The font with this table as its `kern`, and without what nothing here reads.
fn with_table(b: &[u8], kern: &[u8]) -> Option<Vec<u8>> {
    let kept: Vec<_> = tables(b)?.into_iter().filter(|t| !matches!(&t.0, b"kern" | b"GPOS" | b"GSUB" | b"GDEF" | b"kerx" | b"morx")).collect();
    let mut all: Vec<([u8; 4], &[u8])> = Vec::new();
    for (name, at, len) in kept {
        all.push((name, b.get(at..at.checked_add(len)?)?));
    }
    all.push((*b"kern", kern));
    all.sort_by_key(|t| t.0);
    let mut out = b.get(..4)?.to_vec();
    out.extend((all.len() as u16).to_be_bytes());
    out.extend([0; 6]);
    let mut at = 12 + 16 * all.len();
    for (name, data) in &all {
        out.extend(name);
        out.extend([0; 4]);
        out.extend((at as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        at += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &all {
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(all: &[u16]) -> Vec<u8> {
        all.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    #[test]
    fn pairs_by_glyph_and_by_class() {
        // By glyph: 5 and 9 are 40 closer.
        let b = words(&[1, 12, 4, 0, 1, 18, 1, 1, 5, 1, 9, (-40i16) as u16]);
        let p = Part::new(&b, 0, &[5, 9]).unwrap();
        // The coverage stands at byte 12, and the set at 18.
        assert_eq!((covered(&b, p.cover, 5), covered(&b, p.cover, 9)), (Some(0), None));
        let all = |b: &[u8], p: &Part| {
            let mut out = Vec::new();
            p.values(b, 5, 0, &[5, 9], |n, v| out.push((n, v)));
            out
        };
        assert_eq!(all(&b, &p), [(1, -40)]);
        // By class: 5 is of class 1, and 9 of class 1 among those that come second.
        let b = words(&[2, 24, 4, 0, 30, 38, 2, 2, 0, 0, 0, (-7i16) as u16, 1, 1, 5, 1, 5, 1, 1, 1, 9, 1, 1]);
        let p = Part::new(&b, 0, &[5, 9]).unwrap();
        assert_eq!(all(&b, &p), [(0, 0), (1, -7)]);
    }

    #[test]
    fn a_font_with_a_table_reads_it() {
        let t = table(&[(1, 2, -30), (1, 3, 5)]);
        assert_eq!(t, words(&[0, 1, 0, 26, 1, 2, 0, 0, 0, 1, 2, (-30i16) as u16, 1, 3, 5]));
    }
}
