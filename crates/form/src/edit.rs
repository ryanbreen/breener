//! Writing in a field: where the next letter and the next word are, and what is taken back. Places are counted in
//! characters, as in `breener_dom::State::chosen`.

fn joins(c: char) -> bool {
    matches!(c, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}' | '\u{20e3}') || stands_on(c)
}
/// Marks that stand on the letter before them, by the blocks that hold nothing else, and those of the scripts of India
/// and its neighbors.
fn stands_on(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5bd}' | '\u{5bf}' | '\u{5c1}' | '\u{5c2}' | '\u{610}'..='\u{61a}'
        | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6dc}' | '\u{901}'..='\u{903}' | '\u{93a}'..='\u{93c}' | '\u{93e}'..='\u{94f}'
        | '\u{981}'..='\u{983}' | '\u{9bc}' | '\u{9be}'..='\u{9cd}' | '\u{a01}'..='\u{a03}' | '\u{a3c}'..='\u{a4d}' | '\u{b3c}' | '\u{b3e}'..='\u{b4d}'
        | '\u{bbe}'..='\u{bcd}' | '\u{c3e}'..='\u{c4d}' | '\u{cbe}'..='\u{ccd}' | '\u{d3e}'..='\u{d4d}' | '\u{e31}' | '\u{e34}'..='\u{e3a}'
        | '\u{e47}'..='\u{e4e}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{3099}' | '\u{309a}' | '\u{fe20}'..='\u{fe2f}')
}
fn is_flag(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}
/// The place behind the letter at AT, with all that stands on it.
pub fn next(text: &[char], at: usize) -> usize {
    let Some(&first) = text.get(at) else { return text.len() };
    let mut n = at + 1;
    if is_flag(first) && text.get(n).is_some_and(|c| is_flag(*c)) {
        n += 1;
    }
    while let Some(&c) = text.get(n) {
        if joins(c) || text[n - 1] == '\u{200d}' && !c.is_ascii() {
            n += 1;
        } else {
            break;
        }
    }
    n
}
/// The place before the letter that ends at AT.
pub fn prev(text: &[char], at: usize) -> usize {
    let at = at.min(text.len());
    // From a place that is surely between two letters, the steps go forward.
    let mut from = at.saturating_sub(1);
    while from > 0 && at - from < 64 && (joins(text[from]) || text[from - 1] == '\u{200d}' || is_flag(text[from]) && is_flag(text[from - 1])) {
        from -= 1;
    }
    let mut here = from;
    loop {
        let to = next(text, here);
        if to >= at {
            return here;
        }
        here = to;
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Class {
    Blank,
    Word,
    /// One that is a word with its like, as the signs of China and Japan are.
    Wide(u8),
    Point,
}
fn class(c: char) -> Class {
    match c {
        '\u{3041}'..='\u{309f}' => Class::Wide(1),
        '\u{30a0}'..='\u{30ff}' => Class::Wide(2),
        '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}' => Class::Wide(3),
        c if c.is_whitespace() => Class::Blank,
        c if c.is_alphanumeric() || c == '_' || joins(c) => Class::Word,
        _ => Class::Point,
    }
}
/// The end of the next word, where a step to the right goes.
pub fn word_end(text: &[char], at: usize) -> usize {
    let mut n = at.min(text.len());
    while n < text.len() && matches!(class(text[n]), Class::Blank | Class::Point) {
        n += 1;
    }
    let Some(&first) = text.get(n) else { return n };
    let own = class(first);
    while n < text.len() && (class(text[n]) == own || inside(text, n, own)) {
        n += 1;
    }
    n
}
pub fn word_start(text: &[char], at: usize) -> usize {
    let mut n = at.min(text.len());
    while n > 0 && matches!(class(text[n - 1]), Class::Blank | Class::Point) {
        n -= 1;
    }
    if n == 0 {
        return 0;
    }
    let own = class(text[n - 1]);
    while n > 0 && (class(text[n - 1]) == own || inside(text, n - 1, own)) {
        n -= 1;
    }
    n
}
/// The apostrophe of `don't` and the point of `3.5` are in the middle of a word.
fn inside(text: &[char], n: usize, own: Class) -> bool {
    own == Class::Word && n > 0 && matches!(text[n], '\'' | '\u{2019}' | '.') && class(text[n - 1]) == Class::Word && text.get(n + 1).is_some_and(|c| class(*c) == Class::Word)
}
/// What a double click takes: the word, or the blanks, or the sign that is there.
pub fn around(text: &[char], at: usize) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let at = at.min(text.len() - 1);
    let own = class(text[at]);
    if own == Class::Point {
        return (at, next(text, at));
    }
    let (mut a, mut z) = (at, at + 1);
    while a > 0 && (class(text[a - 1]) == own || inside(text, a - 1, own)) && text[a - 1] != '\n' {
        a -= 1;
    }
    while z < text.len() && (class(text[z]) == own || inside(text, z, own)) && text[z] != '\n' {
        z += 1;
    }
    (a, z)
}

/// What somebody did last in a field, so that it can be taken back.
#[derive(Clone, PartialEq, Debug)]
struct Step {
    at: usize,
    old: String,
    new: String,
    chosen: (u32, u32),
    /// More letters can still join it.
    open: bool,
}
#[derive(Default, Debug)]
pub struct Past {
    done: Vec<Step>,
    undone: Vec<Step>,
    bytes: usize,
}
/// How many steps are kept, and how many bytes they have.
const STEPS: usize = 500;
const BYTES: usize = 4 << 20;

impl Past {
    /// NEW comes into the place of the characters from A to Z. Given back is the whole text and where the caret is.
    pub fn write(&mut self, text: &[char], (a, z): (usize, usize), new: &str, typed: bool) -> (String, u32) {
        let (a, z) = (a.min(text.len()), z.min(text.len()));
        let old: String = text[a..z].iter().collect();
        let count = new.chars().count();
        let out: String = text[..a].iter().copied().chain(new.chars()).chain(text[z..].iter().copied()).collect();
        self.undone.clear();
        // Letters that are written one after the other are one step, until a word begins.
        let joins = typed && old.is_empty() && !new.contains('\n') && self.done.last().is_some_and(|l| {
            l.open && l.old.is_empty() && l.at + l.new.chars().count() == a && !(l.new.ends_with(char::is_whitespace) && !new.starts_with(char::is_whitespace))
        });
        self.bytes += old.len() + new.len();
        match self.done.last_mut().filter(|_| joins) {
            Some(last) => last.new.push_str(new),
            None => self.done.push(Step { at: a, old, new: new.into(), chosen: (a as u32, z as u32), open: typed }),
        }
        while self.done.len() > STEPS || self.bytes > BYTES && self.done.len() > 1 {
            let gone = self.done.remove(0);
            self.bytes = self.bytes.saturating_sub(gone.old.len() + gone.new.len());
        }
        (out, (a + count) as u32)
    }
    /// The caret went somewhere else, so the next letter is a step of its own.
    pub fn pause(&mut self) {
        if let Some(l) = self.done.last_mut() {
            l.open = false;
        }
    }
    pub fn undo(&mut self, text: &[char]) -> Option<(String, (u32, u32))> {
        let s = self.done.pop()?;
        let out = replaced(text, s.at, &s.new, &s.old)?;
        let chosen = s.chosen;
        self.undone.push(s);
        Some((out, chosen))
    }
    pub fn redo(&mut self, text: &[char]) -> Option<(String, (u32, u32))> {
        let s = self.undone.pop()?;
        let out = replaced(text, s.at, &s.old, &s.new)?;
        let end = (s.at + s.new.chars().count()) as u32;
        self.done.push(s);
        Some((out, (end, end)))
    }
}
/// None if the text is not the one that the step was made in.
fn replaced(text: &[char], at: usize, from: &str, to: &str) -> Option<String> {
    let count = from.chars().count();
    let own = text.get(at..at + count)?;
    own.iter().copied().eq(from.chars()).then(|| text[..at].iter().copied().chain(to.chars()).chain(text[at + count..].iter().copied()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(t: &str) -> Vec<char> {
        t.chars().collect()
    }

    #[test]
    fn letters_with_what_stands_on_them() {
        let t = chars("ae\u{301}\u{1f468}\u{200d}\u{1f469}\u{1f1fa}\u{1f1f8}\u{1f1eb}\u{1f1f7}\u{1f44d}\u{1f3fd}x");
        let mut steps = vec![0];
        while *steps.last().unwrap() < t.len() {
            steps.push(next(&t, *steps.last().unwrap()));
        }
        assert_eq!(steps, [0, 1, 3, 6, 8, 10, 12, 13]);
        for w in steps.windows(2) {
            assert_eq!(prev(&t, w[1]), w[0]);
        }
        assert_eq!((prev(&t, 0), next(&[], 0)), (0, 0));
    }

    #[test]
    fn words() {
        let t = chars("don't stop, 3.5 at \u{6f22}\u{5b57}\u{304b}");
        let (mut at, mut ends) = (0, vec![]);
        while at < t.len() {
            at = word_end(&t, at);
            ends.push(at);
        }
        assert_eq!(ends, [5, 10, 15, 18, 21, 22]);
        assert_eq!((word_start(&t, 10), word_start(&t, 11), word_start(&t, 15), word_start(&t, 22)), (6, 6, 12, 21));
        assert_eq!((around(&t, 2), around(&t, 5), around(&t, 10), around(&t, 99)), ((0, 5), (5, 6), (10, 11), (21, 22)));
    }

    #[test]
    fn steps_back_and_forth() {
        let mut p = Past::default();
        let mut text = String::new();
        let mut at = 0;
        for c in "one two".chars() {
            (text, at) = p.write(&chars(&text), (at as usize, at as usize), &c.to_string(), true);
        }
        (text, _) = p.write(&chars(&text), (0, 3), "1", false);
        assert_eq!(text, "1 two");
        let mut back = vec![];
        while let Some((t, _)) = p.undo(&chars(&text)) {
            text = t;
            back.push(text.clone());
        }
        assert_eq!(back, ["one two", "one ", ""]);
        while let Some((t, c)) = p.redo(&chars(&text)) {
            (text, at) = (t, c.0);
        }
        assert_eq!((&*text, at), ("1 two", 1));
        // Somebody else changed the text, so there is nothing to take back.
        assert_eq!(p.undo(&chars("x")), None);
    }

    /// Random writing, against a list of all texts that there were.
    #[test]
    fn nothing_is_lost_in_any_order() {
        let mut seed = 42u64;
        let mut roll = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut p = Past::default();
        let mut texts = vec![String::new()];
        for _ in 0..400 {
            let text = chars(texts.last().unwrap());
            let a = roll(text.len() + 1);
            let z = a + roll(text.len() - a + 1).min(3);
            let (new, _) = p.write(&text, (a, z), ["", "x", "ab ", "\n"][roll(4)], false);
            texts.push(new);
        }
        let mut here = texts.pop().unwrap();
        while let Some(before) = texts.pop() {
            here = p.undo(&chars(&here)).unwrap().0;
            assert_eq!(here, before);
        }
    }
}
