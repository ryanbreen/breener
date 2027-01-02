//! Other forms of letters that a font of a page offers in its table `GSUB` (OpenType, "Glyph Substitution"): one sign for
//! several letters, as for "fi", and the features that a page can ask for by name, such as digits of the same width.
//!
//! libfont knows glyphs by characters alone. So each such form gets a character of its own from the last private plane,
//! which the font's table of characters then has, and the layout puts that in the place of what it stands for.

use crate::kerning::{covered, u16_at, u32_at};
use std::collections::HashMap;

/// The first character that stands for a form, and how many there may be.
const FIRST: u32 = 0x10_0000;
const MOST: usize = 0xff00;
/// More letters than this are never one sign.
const LONGEST: usize = 32;

type Tag = [u8; 4];

#[derive(Default)]
pub struct Forms {
    /// By the first letter: the letters behind it, and the sign for all of them, in the order in which the font wants them
    /// tried.
    joined: HashMap<char, Vec<(Box<[char]>, char)>>,
    /// The form of a letter with a feature.
    single: HashMap<(Tag, char), char>,
    /// What each sign stands for.
    says: HashMap<char, Box<str>>,
}
impl Forms {
    /// The sign for the letters at the start of a text, and how many they are.
    pub fn joined(&self, text: &[char]) -> Option<(char, usize)> {
        let all = self.joined.get(text.first()?)?;
        all.iter().find(|(rest, _)| text[1..].starts_with(rest)).map(|(rest, sign)| (*sign, rest.len() + 1))
    }
    /// A letter as the features that are on have it.
    pub fn with(&self, c: char, features: &[(Tag, u16)]) -> Option<char> {
        features.iter().filter(|f| f.1 > 0).find_map(|f| self.single.get(&(f.0, c)).copied())
    }
    pub fn says(&self, c: char) -> Option<&str> {
        self.says.get(&c).map(|s| &**s)
    }
    pub fn is_form(c: char) -> bool {
        c as u32 >= FIRST
    }
}

/// The forms in a table `GSUB` for the letters of a font. What they look like is added to those letters.
pub fn read(b: &[u8], letters: &mut Vec<(u32, u16)>) -> Option<Forms> {
    let mut out = Forms::default();
    let mut of: HashMap<u16, char> = HashMap::new();
    for (c, g) in letters.iter().filter(|l| l.0 < 0x250 || (0x2010..0x2030).contains(&l.0)) {
        // The plainest character of those with the same glyph: they are in their order.
        of.entry(*g).or_insert(char::from_u32(*c)?);
    }
    let (scripts, features, list) = (u16_at(b, 4)? as usize, u16_at(b, 6)? as usize, u16_at(b, 8)? as usize);
    // The lookups of each feature, in the scripts of the letters that are wanted.
    let mut wanted: Vec<(u16, Tag)> = Vec::new();
    for n in 0..u16_at(b, scripts)? as usize {
        let at = scripts + 2 + 6 * n;
        if !matches!(b.get(at..at + 4)?, b"DFLT" | b"latn") {
            continue;
        }
        let script = scripts + u16_at(b, at + 4)? as usize;
        let language = match u16_at(b, script)? {
            0 => continue,
            l => script + l as usize,
        };
        for f in 0..u16_at(b, language + 4)? as usize {
            let at = features + 2 + 6 * u16_at(b, language + 6 + 2 * f)? as usize;
            let tag: Tag = b.get(at..at + 4)?.try_into().ok()?;
            let feature = features + u16_at(b, at + 4)? as usize;
            for l in 0..u16_at(b, feature + 2)? as usize {
                wanted.push((u16_at(b, feature + 4 + 2 * l)?, tag));
            }
        }
    }
    wanted.sort_unstable();
    wanted.dedup();
    let mut next = FIRST;
    let mut add = |g: u16, says: String, out: &mut Forms| -> Option<char> {
        let c = char::from_u32(next).filter(|_| next - FIRST < MOST as u32)?;
        next += 1;
        letters.push((c as u32, g));
        out.says.insert(c, says.into());
        Some(c)
    };
    for (lookup, tag) in wanted {
        let lookup = list + u16_at(b, list + 2 + 2 * lookup as usize)? as usize;
        for n in 0..u16_at(b, lookup + 4)? as usize {
            let (mut at, mut kind) = (lookup + u16_at(b, lookup + 6 + 2 * n)? as usize, u16_at(b, lookup)?);
            if kind == 7 {
                kind = u16_at(b, at + 2)?;
                at += u32_at(b, at + 4)?;
            }
            let cover = at + u16_at(b, at + 2)? as usize;
            let on = matches!(&tag, b"liga" | b"clig" | b"rlig");
            let mut known: Vec<(u16, char)> = of.iter().map(|(g, c)| (*g, *c)).collect();
            known.sort_unstable_by_key(|k| k.1);
            for (g, c) in known {
                let Some(row) = covered(b, cover, g) else { continue };
                match kind {
                    // One for one, or the first of several.
                    1 | 3 if !on => {
                        let new = match (kind, u16_at(b, at)?) {
                            (1, 1) => g.wrapping_add(u16_at(b, at + 4)?),
                            (1, _) => u16_at(b, at + 6 + 2 * row)?,
                            _ => u16_at(b, at + u16_at(b, at + 6 + 2 * row)? as usize + 2)?,
                        };
                        if new != g && !out.single.contains_key(&(tag, c)) {
                            if let Some(sign) = add(new, c.to_string(), &mut out) {
                                out.single.insert((tag, c), sign);
                            }
                        }
                    }
                    4 if on => {
                        let set = at + u16_at(b, at + 6 + 2 * row)? as usize;
                        for l in 0..u16_at(b, set)? as usize {
                            let one = set + u16_at(b, set + 2 + 2 * l)? as usize;
                            let many = u16_at(b, one + 2)? as usize;
                            if !(2..=LONGEST).contains(&many) {
                                continue;
                            }
                            let rest: Option<Box<[char]>> = (0..many - 1).map(|k| of.get(&u16_at(b, one + 4 + 2 * k)?).copied()).collect();
                            let Some(rest) = rest else { continue };
                            let says = std::iter::once(c).chain(rest.iter().copied()).collect();
                            if let Some(sign) = add(u16_at(b, one)?, says, &mut out) {
                                out.joined.entry(c).or_default().push((rest, sign));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Some(out).filter(|o| !o.says.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table with one feature that has one lookup.
    fn table(tag: &[u8; 4], kind: u16, part: &[u16]) -> Vec<u8> {
        let words = |w: &[u16]| w.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let mut b = words(&[1, 0, 10, 30, 44]);
        // The script at 10, with its language at 18.
        b.extend(words(&[1]));
        b.extend(b"latn");
        b.extend(words(&[8, 4, 0, 0, 0xffff, 1, 0]));
        b.resize(30, 0);
        b.extend(words(&[1]));
        b.extend(tag);
        b.extend(words(&[8, 0, 1, 0]));
        b.resize(44, 0);
        b.extend(words(&[1, 4, kind, 0, 1, 8]));
        b.extend(words(part));
        b
    }

    #[test]
    fn letters_join() {
        // "f" and "i" are the glyphs 5 and 6, and 9 is the sign for both.
        let b = table(b"liga", 4, &[1, 8, 1, 14, 1, 1, 5, 1, 4, 9, 2, 6]);
        let mut letters = vec![('f' as u32, 5), ('i' as u32, 6)];
        let forms = read(&b, &mut letters).unwrap();
        let (sign, many) = forms.joined(&['f', 'i', 'n']).unwrap();
        assert_eq!((many, forms.says(sign), letters.last()), (2, Some("fi"), Some(&(sign as u32, 9))));
        assert_eq!(forms.joined(&['f', 'o']), None);
    }
    #[test]
    fn digits_of_the_same_width() {
        let b = table(b"tnum", 1, &[1, 6, 10, 1, 1, 5]);
        let mut letters = vec![('1' as u32, 5)];
        let forms = read(&b, &mut letters).unwrap();
        assert_eq!(forms.with('1', &[]), None);
        let other = forms.with('1', &[(*b"tnum", 1)]).unwrap();
        assert_eq!(letters[1], (other as u32, 15));
        assert_eq!(forms.with('1', &[(*b"tnum", 0)]), None);
    }
}
