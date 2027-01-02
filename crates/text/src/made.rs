//! One plain font of the system out of its file, with no more of it than somebody needs: a page measures texts, for which
//! it takes the widths of all letters and the lines of none, and the window draws those letters that the page shows. A
//! font of Chinese has 30 MB, and hardly a page shows a tenth of its signs.

use crate::system::{alone, kept, lines, of_tables, place, Place};
use crate::vary::{cmap, letters, used, vary, Want};
use crate::woff::{build, Table};
use std::collections::BTreeMap;

/// Gives so many bytes of a file from a place on, or None if there is no such file or it is shorter.
pub type Read<'a> = &'a dyn Fn(&str, u64, usize) -> Option<Vec<u8>>;

/// Some characters.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Letters(BTreeMap<u32, u64>);
impl Letters {
    pub fn add(&mut self, c: char) {
        *self.0.entry(c as u32 / 64).or_default() |= 1 << (c as u32 % 64);
    }
    pub fn has(&self, c: u32) -> bool {
        self.0.get(&(c / 64)).is_some_and(|some| some >> (c % 64) & 1 == 1)
    }
    /// Take those of another one as well. Whether any of them was new.
    pub fn join(&mut self, other: &Self) -> bool {
        let mut grew = false;
        for (at, some) in &other.0 {
            let own = self.0.entry(*at).or_default();
            grew |= some & !*own != 0;
            *own |= some;
        }
        grew
    }
    pub fn iter(&self) -> impl Iterator<Item = char> + '_ {
        self.0.iter().flat_map(|(at, some)| (0..64).filter(move |n| some >> n & 1 == 1).filter_map(move |n| char::from_u32(at * 64 + n)))
    }
    /// The letters of a text with those around them: whoever needs one sign of a formula needs others soon.
    pub fn around(text: &str) -> Self {
        let mut own = Self::default();
        for c in text.chars().map(u32::from) {
            let all = match c {
                0x2000..=0x2bff => 0x2000..=0x2bff,
                0x1d400..=0x1d7ff => 0x1d400..=0x1d7ff,
                _ => c & !255..=c | 255,
            };
            if !own.has(c) {
                all.filter_map(char::from_u32).for_each(|c| own.add(c));
            }
        }
        own
    }
    /// The letters of most of Europe with the signs that go with them. Whoever needs one needs others soon.
    pub fn usual() -> Self {
        (0x20..0x180).chain(0x300..0x400).chain(0x2010..0x2040).filter_map(char::from_u32).collect()
    }
}
impl FromIterator<char> for Letters {
    fn from_iter<T: IntoIterator<Item = char>>(all: T) -> Self {
        let mut own = Self::default();
        all.into_iter().for_each(|c| own.add(c));
        own
    }
}

/// How much of a font is wanted.
#[derive(Clone, Copy)]
pub enum Much<'a> {
    /// What it takes to measure a text: everything but the lines of the letters. Only an x has its height.
    Measure,
    /// The same with the lines of these letters.
    Letters(&'a Letters),
    All,
}

/// One font in a file.
struct File<'a> {
    read: Read<'a>,
    path: String,
    tables: Vec<([u8; 4], usize, usize)>,
}
impl<'a> File<'a> {
    fn open(file: &str, which: u32, read: Read<'a>) -> Option<Self> {
        let word = |b: &[u8]| Some(u32::from_be_bytes(b.try_into().ok()?));
        let (path, head) = crate::system::FOLDERS.iter().find_map(|d| {
            let path = format!("{d}{file}");
            read(&path, 0, 12).map(|b| (path, b))
        })?;
        let start = if head.starts_with(b"ttcf") { u64::from(word(&read(&path, 12 + 4 * u64::from(which), 4)?)?) } else { 0 };
        let count = read(&path, start, 12)?;
        let count = usize::from(u16::from_be_bytes([count[4], count[5]]));
        let tables = crate::kerning::tables(&read(&path, start, 12 + 16 * count)?)?;
        Some(Self { read, path, tables })
    }
    fn part(&self, name: &[u8; 4], from: usize, len: usize) -> Option<Vec<u8>> {
        let t = self.tables.iter().find(|t| &t.0 == name)?;
        from.checked_add(len).filter(|end| *end <= t.2)?;
        (self.read)(&self.path, t.1.checked_add(from)? as u64, len)
    }
    fn table(&self, name: &[u8; 4]) -> Option<Vec<u8>> {
        self.part(name, 0, self.tables.iter().find(|t| &t.0 == name)?.2)
    }
    fn all(&self, kept: impl Fn(&[u8; 4]) -> bool) -> Option<Vec<Table>> {
        self.tables.iter().filter(|t| kept(&t.0)).map(|t| Some((t.0, self.table(&t.0)?))).collect()
    }
    /// The records of these glyphs and of those that they are made of, with empty ones between them. Only the boxes, if
    /// nobody draws them.
    fn glyphs(&self, tables: &mut Vec<Table>, wanted: &[(u32, u16)], boxes: bool) -> Option<()> {
        let of = |name: &[u8; 4]| tables.iter().find(|t| &t.0 == name).map(|t| &t.1[..]);
        let count = number(of(b"maxp")?, 4)?;
        let long = number(of(b"head")?, 50)? != 0;
        let loca = self.table(b"loca")?;
        let place = |n: usize| if long { Some(number(&loca, 4 * n)? << 16 | number(&loca, 4 * n + 2)?) } else { Some(number(&loca, 2 * n)? * 2) };
        let (mut glyf, mut places) = (Vec::new(), Vec::with_capacity(4 * count + 4));
        // Each by itself, if there are so few.
        let data = if boxes { Vec::new() } else { self.table(b"glyf")? };
        let own = if boxes {
            let mut own = vec![false; count];
            wanted.iter().map(|l| usize::from(l.1)).chain([0]).for_each(|n| if let Some(o) = own.get_mut(n) { *o = true });
            own
        } else {
            used(count, |n| Some((place(n)?, place(n + 1)?)), &data, wanted)
        };
        for (n, own) in own.into_iter().enumerate() {
            places.extend((glyf.len() as u32).to_be_bytes());
            if let (true, Some(from), Some(to)) = (own, place(n), place(n + 1)) {
                if boxes && to > from {
                    glyf.extend(self.part(b"glyf", from, (to - from).min(10)).unwrap_or_default());
                } else {
                    glyf.extend(data.get(from..to).unwrap_or_default());
                }
                glyf.resize(glyf.len().next_multiple_of(4), 0);
            }
        }
        places.extend((glyf.len() as u32).to_be_bytes());
        tables.iter_mut().find(|t| &t.0 == b"head")?.1.get_mut(50..52)?.copy_from_slice(&[0, 1]);
        tables.extend([(*b"glyf", glyf), (*b"loca", places)]);
        Some(())
    }
}
fn number(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?])))
}

/// The bytes of a font by its number, as one plain font with its kerning in the old table.
pub fn font(number: usize, much: Much, read: Read) -> Option<Vec<u8>> {
    let place = place(number)?;
    let own;
    let some = match much {
        Much::Measure => {
            own = ['x'].into_iter().collect::<Letters>();
            Some(&own)
        }
        Much::Letters(l) => Some(l),
        Much::All => None,
    };
    let boxes = matches!(much, Much::Measure);
    let tables = match place {
        Place::Made(file, weight, size) => {
            let all = File::open(file, 0, read)?.all(|t| kept(t) || matches!(t, b"fvar" | b"avar" | b"gvar" | b"trak"))?;
            // These fonts have thousands of signs beside their letters.
            let usual = (0x20..0x0700).chain(0x10a0..0x1100).chain(0x1c90..0x1cc0).chain(0x1e00..0x2c00).chain(0x2d00..0x2d30).chain(0xfb00..0xfb50);
            let letters = letters(&all, usual)?;
            vary(all, Want { weight, size }, &letters, some)?.into_iter().filter(|t| kept(&t.0)).collect()
        }
        Place::Plain(file, which, own) => plain(&File::open(file, which, read)?, own, some, boxes)?,
    };
    let only = if boxes { None } else { some };
    Some(crate::kerning::kerned_for(&build(tables)?, only).into_owned())
}
fn plain(file: &File, own: [Option<f32>; 3], some: Option<&Letters>, boxes: bool) -> Option<Vec<Table>> {
    let mut tables = file.all(|t| kept(t) && (some.is_none() || !matches!(t, b"glyf" | b"loca")))?;
    lines(&mut tables, own)?;
    let has = |name: &[u8; 4]| tables.iter().any(|t| &t.0 == name);
    let (outlines, formulas) = (has(b"CFF "), has(b"MATH"));
    let mut wanted = match some {
        Some(l) => letters(&tables, l.iter().map(|c| c as u32))?,
        None => Vec::new(),
    };
    if formulas {
        // The larger signs of a font for formulas have characters of their own.
        let signs = of_tables(&tables)?.signs();
        let mut all = letters(&tables, 0x20..0x3_0000)?;
        wanted.extend(signs.iter().filter(|s| some.is_some_and(|l| l.has(s.0))));
        all.extend(signs);
        tables.iter_mut().filter(|t| &t.0 == b"cmap").for_each(|t| t.1 = cmap(&all));
    }
    if outlines {
        let only = some.map(|_| wanted.iter().map(|l| l.1).chain([0]).collect::<std::collections::HashSet<u16>>());
        tables = crate::cff::convert(tables, |n| only.as_ref().is_none_or(|o| u16::try_from(n).is_ok_and(|n| o.contains(&n))))?;
    } else if some.is_some() {
        file.glyphs(&mut tables, &wanted, boxes)?;
    }
    Some(tables)
}

/// What a font says of formulas.
pub(crate) fn formula(bytes: &[u8]) -> Option<crate::Formula> {
    of_tables(&alone(bytes, 0, |t| matches!(t, b"MATH" | b"head" | b"maxp"))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_joined() {
        let mut one: Letters = "abc".chars().collect();
        assert!(!one.join(&"cab".chars().collect()) && one.join(&"a\u{4e00}".chars().collect()));
        assert_eq!(one.iter().collect::<String>(), "abc\u{4e00}");
        assert!(one.has(0x4e00) && !one.has(0x4e01));
    }
}
