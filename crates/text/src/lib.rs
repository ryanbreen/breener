//! Text before it stands anywhere: where lines may end, which way it runs, which characters stand for it in a
//! font, and how wide it is. Fonts are read by BreenGL's libfont; this crate opens no file.

pub mod arabic;
pub mod bidi;
pub mod breaks;
mod forms;
mod formula;
mod cff;
mod color;
mod fonts;
mod kerning;
mod made;
#[rustfmt::skip]
mod tables;
mod system;
mod vary;
mod woff;

pub use forms::Forms;
pub use formula::{At, Formula};
pub use fonts::{Ask, Face, COLOR, Fonts, Metrics, Pinned, Ready, Spec};
pub use libfont::Font;
pub use kerning::kerned;
pub use made::{font, Letters, Much};
pub use system::{COUNT, PICTURES};
pub use woff::unpack;

/// What stands in the place of a character that went into the one before it. It is never drawn.
pub const NOTHING: char = '\u{feff}';

fn find<T: Copy>(table: &[(u32, u32, T)], c: char) -> Option<T> {
    let c = c as u32;
    let at = table.partition_point(|r| r.1 < c);
    table.get(at).filter(|r| r.0 <= c).map(|r| r.2)
}

/// Whether a character is a mark on the one before it.
pub fn is_mark(c: char) -> bool {
    c as u32 >= 0x300 && find(tables::MARKS, c).is_some()
}
/// Whether a character is a mark that has to be put over, under, or through any letter, as in the signs of phonetics.
pub fn is_loose(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{34e}' | '\u{350}'..='\u{35b}' | '\u{363}'..='\u{36f}' | '\u{483}'..='\u{487}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20f0}')
}
/// Whether a character is a letter or a number.
pub fn is_word(c: char) -> bool {
    find(tables::WORDS, c).is_some()
}
/// Characters that say something about the text and have no look.
pub fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180b}'..='\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{fe00}'..='\u{fe0f}' | NOTHING | '\u{e0000}'..='\u{e0fff}' | '\t' | '\n' | '\r' | '\x0c')
}

/// Put one character for a letter and its mark where a font has it.
pub fn compose(text: &mut [char], has: impl Fn(char) -> bool) {
    let mut base = None;
    for n in 0..text.len() {
        if !is_mark(text[n]) {
            base = Some(n);
            continue;
        }
        let Some(at) = base else { continue };
        let key = (text[at] as u32, text[n] as u32);
        if let Ok(found) = tables::COMPOSED.binary_search_by_key(&key, |c| (c.0, c.1)) {
            if let Some(both) = char::from_u32(tables::COMPOSED[found].2).filter(|&c| has(c)) {
                text[at] = both;
                text[n] = NOTHING;
            }
        }
    }
}
/// Brackets, quotes, and other signs that stand with the first letter of a text.
pub fn is_point(c: char) -> bool {
    find(tables::POINTS, c).is_some()
}
