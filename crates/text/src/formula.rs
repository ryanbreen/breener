//! What a font says of formulas: how far things in them are apart, and the larger forms of its signs. From the chapter on
//! the table `MATH` of the OpenType specification.

use crate::kerning::{covered, u16_at};
use std::collections::HashMap;

/// The place of each number in the table, as the specification orders them, after the first four.
#[derive(Clone, Copy, Debug)]
pub enum At {
    Axis = 1,
    AccentBase = 2,
    SubDown = 4,
    SubTopMost = 5,
    SubDrop = 6,
    SupUp = 7,
    SupUpCramped = 8,
    SupBottomLeast = 9,
    SupDrop = 10,
    SubSupGap = 11,
    SupBottomMost = 12,
    AfterScript = 13,
    UpperGap = 14,
    UpperRise = 15,
    LowerGap = 16,
    LowerDrop = 17,
    StackTop = 18,
    StackTopTall = 19,
    StackBottom = 20,
    StackBottomTall = 21,
    StackGap = 22,
    StackGapTall = 23,
    StretchTop = 24,
    StretchBottom = 25,
    StretchGapAbove = 26,
    StretchGapBelow = 27,
    TopUp = 28,
    TopUpTall = 29,
    LowDown = 30,
    LowDownTall = 31,
    TopGap = 32,
    TopGapTall = 33,
    Rule = 34,
    LowGap = 35,
    LowGapTall = 36,
    OverGap = 39,
    OverExtra = 41,
    UnderGap = 42,
    UnderExtra = 44,
    RootGap = 45,
    RootGapTall = 46,
    RootRule = 47,
    RootExtra = 48,
    BeforeDegree = 49,
    AfterDegree = 50,
}
const COUNT: usize = 51;
/// For a font that says nothing of them, in thousandths of its size: what is usual.
const USUAL: [i16; COUNT] = [
    150, 258, 480, 656, 210, 368, 160, 360, 252, 120, 230, 150, 380, 40, 135, 300, 135, 670, 470, 780, 385, 690, 150, 300, 800, 590, 68, 68, 585, 640, 585, 640, 68,
    150, 68, 68, 150, 350, 68, 175, 68, 68, 175, 68, 68, 85, 170, 68, 78, 65, -335,
];
/// Where the characters begin that stand for the glyphs of a font for formulas.
const GLYPHS: u32 = 0x10_0000;

pub struct Formula {
    at: [f32; COUNT],
    /// How high the index of a root stands on it.
    pub degree: f32,
    /// How high a large sign is at least.
    pub tall: f32,
    /// For a glyph, the larger ones of the same sign, the smallest first, with their heights, and whether one of parts can
    /// be made.
    up: HashMap<u16, (Vec<(u16, f32)>, bool)>,
    /// How far a glyph leans over its right side.
    leans: HashMap<u16, f32>,
}
impl Default for Formula {
    fn default() -> Self {
        Self { at: USUAL.map(|v| f32::from(v) / 1000.0), degree: 0.55, tall: 1.8, up: HashMap::new(), leans: HashMap::new() }
    }
}
impl Formula {
    /// One of the distances, in sizes of the font.
    pub fn at(&self, what: At) -> f32 {
        self.at[what as usize]
    }
    /// The glyph of a sign that is at least as high as this, in sizes of the font. None if only one made of parts is.
    pub fn taller(&self, glyph: u16, least: f32) -> Option<u16> {
        let (all, parts) = self.up.get(&glyph)?;
        all.iter().find(|v| v.1 >= least - 0.001).or(if *parts { None } else { all.last() }).map(|v| v.0)
    }
    pub fn lean(&self, glyph: u16) -> Option<f32> {
        self.leans.get(&glyph).copied()
    }
    /// The character that stands for a glyph of a font for formulas.
    pub fn sign(glyph: u16) -> char {
        char::from_u32(GLYPHS + u32::from(glyph)).unwrap_or(crate::NOTHING)
    }
    /// The glyphs that are only found by such a character.
    pub(crate) fn signs(&self) -> Vec<(u32, u16)> {
        let mut all: Vec<u16> = self.up.values().flat_map(|v| v.0.iter().map(|g| g.0)).collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().map(|g| (GLYPHS + u32::from(g), g)).collect()
    }

    /// What a table says, in a font with so many units and glyphs.
    pub(crate) fn read(b: &[u8], units: u16, glyphs: u16) -> Option<Self> {
        let em = f32::from(units.max(1));
        let number = |at: usize| Some(f32::from(u16_at(b, at)? as i16) / em);
        let places = |from: usize, n: usize| Some(u16_at(b, from + n)? as usize).filter(|p| *p != 0).map(|p| from + p);
        let first = places(0, 4)?;
        let mut own = Self { tall: f32::from(u16_at(b, first + 6)?) / em, degree: f32::from(u16_at(b, first + 8 + 4 * COUNT)?) / 100.0, ..Self::default() };
        for (n, v) in own.at.iter_mut().enumerate() {
            *v = number(first + 8 + 4 * n)?;
        }
        let info = places(0, 6).and_then(|i| places(i, 0));
        let variants = places(0, 8);
        for g in 0..glyphs {
            if let Some(v) = info.and_then(|i| number(i + 4 + 4 * covered(b, places(i, 0)?, g)?)) {
                own.leans.insert(g, v);
            }
            let sizes = || {
                let v = variants?;
                let n = covered(b, places(v, 2)?, g)?;
                let one = places(v, 10 + 2 * n)?;
                let all = (0..u16_at(b, one + 2)? as usize).map(|n| Some((u16_at(b, one + 4 + 4 * n)?, f32::from(u16_at(b, one + 6 + 4 * n)?) / em))).collect::<Option<Vec<_>>>()?;
                Some((all, u16_at(b, one)? != 0))
            };
            if let Some(v) = sizes() {
                own.up.insert(g, v);
            }
        }
        Some(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn larger_signs_are_found_and_damage_is_survived() {
        let mut words = vec![1u16, 0, 10, 0, 10 + 8 + 4 * COUNT as u16 + 2];
        words.extend([70, 55, 1300, 1800]);
        (0..COUNT as u16).for_each(|n| words.extend([n * 10, 0]));
        words.push(55);
        // One sign, the glyph 3, with two sizes and no parts.
        words.extend([0, 12, 0, 1, 0, 18, 1, 1, 3, 0, 2, 3, 900, 7, 2000]);
        let b: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        let f = Formula::read(&b, 1000, 9).unwrap();
        assert_eq!((f.at(At::Axis), f.tall), (0.01, 1.8));
        assert_eq!([0.5, 1.0, 9.0].map(|h| f.taller(3, h)), [Some(3), Some(7), Some(7)]);
        assert_eq!(f.signs(), [(0x10_0003, 3), (0x10_0007, 7)]);
        for n in 0..b.len() {
            Formula::read(&b[..n], 1000, 9);
            let mut bad = b.clone();
            bad[n] ^= 0xff;
            Formula::read(&bad, 1000, 9);
        }
    }
}
