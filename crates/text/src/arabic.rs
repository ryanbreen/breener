//! The forms of Arabic letters. A font's own tables know more; until those are read, the characters that Unicode
//! has for each form stand for them.

use crate::{find, tables};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Joining {
    /// To neither side.
    U,
    /// To both sides.
    D,
    /// To the letter before it alone.
    R,
    L,
    /// To both, and looks the same.
    C,
    /// Is not there for its neighbors.
    T,
}

fn joining(c: char) -> Joining {
    find(tables::JOINING, c).unwrap_or(if crate::is_mark(c) { Joining::T } else { Joining::U })
}
pub fn needed(text: &[char]) -> bool {
    text.iter().any(|c| matches!(*c as u32, 0x620..=0x6ff | 0x750..=0x77f | 0x8a0..=0x8ff))
}

/// Put in place of each letter the form that it has beside its neighbors. Lam with alef becomes one character, and
/// the alef's place is then empty. HAS says whether the font has a character.
pub fn shape(text: &mut [char], has: impl Fn(char) -> bool) {
    let kinds: Vec<Joining> = text.iter().map(|c| joining(*c)).collect();
    let near = |mut at: Box<dyn Iterator<Item = usize>>| at.find(|&n| kinds[n] != Joining::T);
    let source = text.to_vec();
    let mut n = 0;
    while n < source.len() {
        let c = source[n];
        let prev = near(Box::new((0..n).rev()));
        let next = near(Box::new(n + 1..source.len()));
        let to_prev = matches!(kinds[n], Joining::D | Joining::R | Joining::C) && prev.is_some_and(|p| matches!(kinds[p], Joining::D | Joining::L | Joining::C));
        let to_next = matches!(kinds[n], Joining::D | Joining::L | Joining::C) && next.is_some_and(|p| matches!(kinds[p], Joining::D | Joining::R | Joining::C));
        if let (0x644, Some(next)) = (c as u32, next) {
            if let Ok(at) = tables::LAM_ALEF.binary_search_by_key(&(source[next] as u32), |l| l.0) {
                let both = char::from_u32(tables::LAM_ALEF[at].1[usize::from(to_prev)]).filter(|&c| has(c));
                if let Some(both) = both {
                    text[n] = both;
                    text[next] = crate::NOTHING;
                    n = next + 1;
                    continue;
                }
            }
        }
        if let Ok(at) = tables::FORMS.binary_search_by_key(&(c as u32), |f| f.0) {
            let forms = tables::FORMS[at].1;
            let which = match (to_prev, to_next) {
                (false, false) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (true, true) => 3,
            };
            if let Some(form) = char::from_u32(forms[which]).filter(|&f| f != '\0' && has(f)) {
                text[n] = form;
            }
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_join() {
        let mut t: Vec<char> = "سلام".chars().collect();
        shape(&mut t, |_| true);
        assert_eq!(t, ['\u{feb3}', '\u{fefc}', crate::NOTHING, '\u{fee1}']);
    }
}
