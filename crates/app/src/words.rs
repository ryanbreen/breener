//! What a page says, in one row of characters: for choosing text with the pointer, for copying it, and for finding
//! something in it.

use crate::draw::Mark;
use breener_page::scene::{Color, Item, Scene};
use std::ops::Range;

/// A text of the list, and its characters in the row.
struct Piece {
    item: usize,
    start: usize,
    /// How many characters it says, and how many are drawn for them.
    says: usize,
    shown: usize,
    /// Drawn from the right, so that the first character that it says is the last one that is drawn.
    back: bool,
}
impl Piece {
    fn end(&self) -> usize {
        self.start + self.says
    }
    /// A place in what it says as one in what is drawn.
    fn drawn(&self, n: usize) -> usize {
        let n = if self.says == self.shown { n } else { (n * self.shown + self.says / 2) / self.says.max(1) };
        if self.back { self.shown.saturating_sub(n) } else { n }
    }
    fn said(&self, n: usize) -> usize {
        let n = if self.back { self.shown.saturating_sub(n) } else { n };
        if self.says == self.shown { n } else { (n * self.says + self.shown / 2) / self.shown.max(1) }
    }
}

#[derive(Default)]
pub struct Words {
    all: Vec<char>,
    pieces: Vec<Piece>,
}

/// Whether a character is written from the right.
fn is_back(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}
/// A character as it is compared: small, and all blanks alike.
fn plain(c: char) -> char {
    if c.is_whitespace() { ' ' } else { c.to_lowercase().next().unwrap_or(c) }
}

impl Words {
    pub fn of(scene: &Scene) -> Self {
        let mut new = Self::default();
        // Where the text before ends, its base, its size, and whether a blank follows it.
        let mut last: Option<(f32, f32, f32, bool)> = None;
        for (item, i) in scene.items.iter().enumerate() {
            let Item::Text { text: t } = i else { continue };
            if let Some((x, y, size, blank)) = last {
                let same = (t.y - y).abs() < size.max(t.size) * 0.7;
                let far = !(-0.1..=0.3).contains(&((t.x - x) / size.max(1.0)));
                if blank {
                    new.all.push(' ');
                } else if !same {
                    new.all.push('\n');
                } else if far && !t.says.as_ref().unwrap_or(&t.shown).chars().next().is_some_and(is_back) {
                    new.all.push('\t');
                }
            }
            let start = new.all.len();
            new.all.extend(t.says.as_ref().unwrap_or(&t.shown).chars());
            let says = new.all.len() - start;
            let back = t.says.is_some() && new.all[start..].iter().any(|c| is_back(*c));
            new.pieces.push(Piece { item, start, says, shown: t.shown.chars().count(), back });
            last = Some((t.x + t.w, t.y, t.size, t.blank));
        }
        new
    }
    pub fn len(&self) -> usize {
        self.all.len()
    }
    /// The place in the row of a character that is drawn.
    pub fn place(&self, item: usize, drawn: usize) -> Option<usize> {
        let n = self.pieces.binary_search_by_key(&item, |p| p.item).ok()?;
        let p = &self.pieces[n];
        Some(p.start + p.said(drawn).min(p.says))
    }
    pub fn text(&self, part: Range<usize>) -> String {
        let end = part.end.min(self.all.len());
        self.all[part.start.min(end)..end].iter().filter(|c| **c != '\u{ad}').collect()
    }
    /// The word around a place.
    pub fn word(&self, at: usize) -> Range<usize> {
        let same = |c: &char, like: char| {
            let kind = |c: char| if c.is_alphanumeric() || matches!(c, '_' | '\'' | '\u{2019}' | '\u{ad}') { 0 } else if c.is_whitespace() { 1 } else { 2 };
            kind(*c) == kind(like)
        };
        let Some(like) = self.all.get(at).copied() else { return at..at };
        let from = self.all[..at].iter().rposition(|c| !same(c, like)).map_or(0, |n| n + 1);
        let to = self.all[at..].iter().position(|c| !same(c, like)).map_or(self.all.len(), |n| at + n);
        from..to
    }
    /// Everything between two new lines around a place.
    pub fn block(&self, at: usize) -> Range<usize> {
        let at = at.min(self.all.len());
        let from = self.all[..at].iter().rposition(|c| *c == '\n').map_or(0, |n| n + 1);
        let to = self.all[at..].iter().position(|c| *c == '\n').map_or(self.all.len(), |n| at + n);
        from..to
    }
    /// What is to be drawn behind the letters of a part.
    pub fn marks(&self, part: &Range<usize>, color: Color, out: &mut Vec<Mark>) {
        let first = self.pieces.partition_point(|p| p.end() <= part.start);
        for p in self.pieces[first..].iter().take_while(|p| p.start < part.end) {
            let (a, b) = (p.drawn(part.start.saturating_sub(p.start)), p.drawn(part.end.min(p.end()) - p.start));
            out.push(Mark { item: p.item, from: a.min(b), to: a.max(b), color });
        }
    }
    /// The text of the list that a place is in.
    pub fn item(&self, at: usize) -> Option<usize> {
        let n = self.pieces.partition_point(|p| p.end() <= at);
        self.pieces.get(n).map(|p| p.item)
    }
    /// Every place where something is said, whatever the size of its letters.
    pub fn find(&self, what: &str) -> Vec<Range<usize>> {
        let want: Vec<char> = what.chars().map(plain).collect();
        let Some(first) = want.first().copied() else { return Vec::new() };
        let mut out = Vec::new();
        let mut n = 0;
        while n + want.len() <= self.all.len() {
            if plain(self.all[n]) == first && self.all[n..].iter().zip(&want).all(|(c, w)| plain(*c) == *w) {
                out.push(n..n + want.len());
                n += want.len();
            } else {
                n += 1;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breener_page::scene::Text;

    fn text(x: f32, y: f32, shown: &str, says: Option<&str>, blank: bool) -> Item {
        let w = shown.chars().count() as f32 * 8.0;
        Item::Text { text: Text { x, y, w, size: 16.0, font: 0, bold: false, slant: false, color: [0; 4], spacing: 0.0, pinned: Vec::new(), shown: shown.into(), says: says.map(Into::into), blank } }
    }

    #[test]
    fn words_are_found_over_lines() {
        let items = vec![text(0.0, 20.0, "The Roman", None, true), text(0.0, 40.0, "Empire", None, false), text(0.0, 70.0, "cba", Some("\u{5d0}\u{5d1}\u{5d2}"), false)];
        let scene = Scene { w: 0.0, h: 0.0, canvas: [0; 4], items, links: Vec::new(), apart: Vec::new(), done: true, boxes: 0, nodes: 0 };
        let w = Words::of(&scene);
        assert_eq!(w.text(0..w.len()), "The Roman Empire\n\u{5d0}\u{5d1}\u{5d2}");
        let found = w.find("roman empire");
        assert_eq!(found, [4..16]);
        let mut marks = Vec::new();
        w.marks(&found[0], [0; 4], &mut marks);
        assert_eq!(marks.iter().map(|m| (m.item, m.from, m.to)).collect::<Vec<_>>(), [(0, 4, 9), (1, 0, 6)]);
        assert_eq!((w.word(5), w.block(5)), (4..9, 0..16));
        // The first letter that is said stands at the right.
        marks.clear();
        w.marks(&(17..18), [0; 4], &mut marks);
        assert_eq!((marks[0].from, marks[0].to), (2, 3));
        assert_eq!(w.place(2, 3), Some(17));
    }
}
