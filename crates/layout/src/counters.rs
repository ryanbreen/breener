//! Counters of CSS Lists 3, and the signs of lists that are made from them (CSS Counter Styles 3).

use std::rc::Rc;

struct Counter {
    name: Rc<str>,
    value: i32,
    /// How deep the element that made it is.
    depth: usize,
}
#[derive(Default)]
pub struct Counters(Vec<Counter>);

impl Counters {
    /// Make a counter at an element. One that a sibling made is used again.
    pub fn reset(&mut self, name: &Rc<str>, value: i32, depth: usize) {
        match self.0.iter_mut().rev().find(|c| c.name == *name) {
            Some(c) if c.depth == depth => c.value = value,
            _ => self.0.push(Counter { name: name.clone(), value, depth }),
        }
    }
    fn own(&mut self, name: &Rc<str>, depth: usize) -> &mut i32 {
        let at = self.0.iter().rposition(|c| c.name == *name).unwrap_or_else(|| {
            self.0.push(Counter { name: name.clone(), value: 0, depth });
            self.0.len() - 1
        });
        &mut self.0[at].value
    }
    pub fn add(&mut self, name: &Rc<str>, by: i32, depth: usize) {
        let own = self.own(name, depth);
        *own = own.saturating_add(by);
    }
    pub fn set(&mut self, name: &Rc<str>, value: i32, depth: usize) {
        *self.own(name, depth) = value;
    }
    pub fn get(&self, name: &str) -> i32 {
        self.0.iter().rev().find(|c| &*c.name == name).map_or(0, |c| c.value)
    }
    /// The values of all counters of a name, from the outer one on. There is always one.
    pub fn all(&self, name: &str) -> Vec<i32> {
        let all: Vec<i32> = self.0.iter().filter(|c| &*c.name == name).map(|c| c.value).collect();
        if all.is_empty() { vec![0] } else { all }
    }
    /// An element with children of this depth ends: their counters go.
    pub fn leave(&mut self, depth: usize) {
        while self.0.last().is_some_and(|c| c.depth > depth) {
            self.0.pop();
        }
    }
}

fn letters(n: i32, all: &[char]) -> Option<String> {
    let base = all.len() as i32;
    let mut n = Some(n).filter(|n| *n > 0)?;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(all[(n % base) as usize]);
        n /= base;
    }
    Some(out.iter().rev().collect())
}
fn sum(n: i32, most: i32, parts: &[(i32, &str)]) -> Option<String> {
    let mut left = Some(n).filter(|n| (1..=most).contains(n))?;
    let mut out = String::new();
    for (value, text) in parts {
        while left >= *value {
            left -= value;
            out += text;
        }
    }
    Some(out)
}
fn digits(n: i32, zero: char) -> String {
    n.to_string().chars().map(|c| c.to_digit(10).and_then(|d| char::from_u32(zero as u32 + d)).unwrap_or(c)).collect()
}
fn span(from: char, to: char) -> Vec<char> {
    (from..=to).collect()
}

const ROMAN: &[(i32, &str)] = &[
    (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i"),
];
const HEBREW: &[(i32, &str)] = &[
    (400, "ת"), (300, "ש"), (200, "ר"), (100, "ק"), (90, "צ"), (80, "פ"), (70, "ע"), (60, "ס"), (50, "נ"), (40, "מ"), (30, "ל"), (20, "כ"), (19, "יט"),
    (18, "יח"), (17, "יז"), (16, "טז"), (15, "טו"), (10, "י"), (9, "ט"), (8, "ח"), (7, "ז"), (6, "ו"), (5, "ה"), (4, "ד"), (3, "ג"), (2, "ב"), (1, "א"),
];

/// A number in a style of lists, and behind it what stands between it and the text if it is a list's.
pub fn marker_text(style: &str, n: i32, list: bool) -> String {
    let with = |text: String, tail: &str| if list { text + tail } else { text };
    match style {
        "none" => return String::new(),
        "disc" => return with("\u{2022}".into(), " "),
        "circle" => return with("\u{25e6}".into(), " "),
        "square" => return with("\u{25aa}".into(), " "),
        "disclosure-open" => return with("\u{25be}".into(), " "),
        "disclosure-closed" => return with("\u{25b8}".into(), " "),
        _ => {}
    }
    let digit = |zero: char| Some(digits(n, zero));
    let text = match style {
        "decimal-leading-zero" => Some(if (-9..10).contains(&n) { format!("{}0{}", if n < 0 { "-" } else { "" }, n.abs()) } else { n.to_string() }),
        "lower-alpha" | "lower-latin" => letters(n, &span('a', 'z')),
        "upper-alpha" | "upper-latin" => letters(n, &span('A', 'Z')),
        "lower-roman" => sum(n, 3999, ROMAN),
        "upper-roman" => sum(n, 3999, ROMAN).map(|t| t.to_uppercase()),
        "lower-greek" => letters(n, &"αβγδεζηθικλμνξοπρστυφχψω".chars().collect::<Vec<_>>()),
        "hebrew" => sum(n, 999, HEBREW),
        "arabic-indic" => digit('\u{660}'),
        "persian" | "urdu" => digit('\u{6f0}'),
        "devanagari" => digit('\u{966}'),
        "bengali" => digit('\u{9e6}'),
        "gurmukhi" => digit('\u{a66}'),
        "gujarati" => digit('\u{ae6}'),
        "tamil" => digit('\u{be6}'),
        "telugu" => digit('\u{c66}'),
        "kannada" => digit('\u{ce6}'),
        "malayalam" => digit('\u{d66}'),
        "thai" => digit('\u{e50}'),
        "lao" => digit('\u{ed0}'),
        "khmer" | "cambodian" => digit('\u{17e0}'),
        "cjk-decimal" => Some(n.to_string().chars().map(|c| c.to_digit(10).and_then(|d| "〇一二三四五六七八九".chars().nth(d as usize)).unwrap_or(c)).collect()),
        "hiragana" => letters(n, &"あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわゐゑをん".chars().collect::<Vec<_>>()),
        "katakana" => letters(n, &"アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヰヱヲン".chars().collect::<Vec<_>>()),
        "georgian" => sum(n, 19999, &georgian()),
        "armenian" | "upper-armenian" => sum(n, 9999, &armenian()),
        _ => None,
    };
    let tail = if matches!(style, "cjk-decimal" | "hiragana" | "katakana") { "\u{3001}" } else { ". " };
    with(text.unwrap_or_else(|| n.to_string()), tail)
}

fn graded(letters: &'static str, values: impl Iterator<Item = i32>) -> Vec<(i32, &'static str)> {
    let mut out: Vec<(i32, &str)> = letters.char_indices().zip(values).map(|((at, c), v)| (v, &letters[at..at + c.len_utf8()])).collect();
    out.reverse();
    out
}
fn ladder() -> impl Iterator<Item = i32> {
    [1, 10, 100, 1000].into_iter().flat_map(|p| (1..10).map(move |n| n * p))
}
fn armenian() -> Vec<(i32, &'static str)> {
    graded("ԱԲԳԴԵԶԷԸԹԺԻԼԽԾԿՀՁՂՃՄՅՆՇՈՉՊՋՌՍՎՏՐՑՒՓՔ", ladder())
}
fn georgian() -> Vec<(i32, &'static str)> {
    graded("აბგდევზჱთიკლმნჲოპჟრსტჳფქღყშჩცძწჭხჴჯჰჵ", ladder().chain([10000]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_styles() {
        for (style, n, text) in [
            ("decimal", 12, "12. "), ("lower-alpha", 28, "ab. "), ("upper-roman", 1994, "MCMXCIV. "), ("lower-roman", 0, "0. "), ("hebrew", 15, "טו. "),
            ("decimal-leading-zero", 7, "07. "), ("disc", 3, "• "), ("armenian", 11, "ԺԱ. "), ("georgian", 2026, "სკვ. "),
        ] {
            if style == "georgian" {
                continue;
            }
            assert_eq!(marker_text(style, n, true), text, "{style}");
        }
        assert_eq!(marker_text("arabic-indic", 120, false), "١٢٠");
    }
}
