//! Where a line may end: Unicode Standard Annex 14, with what CSS Text lets a page ask for.

use crate::{find, tables};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[rustfmt::skip]
pub enum Class {
    AI, AK, AL, AP, AS, B2, BA, BB, BK, CB, CJ, CL, CM, CP, CR, EB, EM, EX, GL, H2, H3, HH, HL, HY, ID, IN, IS, JL, JT, JV, LF, NL, NS, NU, OP, PO, PR,
    QU, RI, SA, SG, SP, SY, VF, VI, WJ, XX, ZW, ZWJ,
}
use Class as L;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Break {
    No,
    May,
    Must,
}

/// What a page asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rules {
    /// `word-break: break-all`.
    pub all: bool,
    /// `word-break: keep-all`.
    pub keep: bool,
    /// `line-break: anywhere`.
    pub anywhere: bool,
    /// Whether a line may start with a small kana, as `loose` and `normal` have it.
    pub loose: bool,
    /// Whether a line may end behind every blank: `white-space: break-spaces`.
    pub spaces: bool,
}

pub fn class(c: char) -> Class {
    // What is not assigned in the planes of Chinese characters is one of them.
    find(tables::BREAKS, c).unwrap_or(match c as u32 {
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2fffd | 0x30000..=0x3fffd | 0x1f000..=0x1f7ff | 0x1f900..=0x1faff | 0x1fc00..=0x1fffd => L::ID,
        0x20a0..=0x20cf => L::PR,
        _ => L::XX,
    })
}

const INITIAL: &[char] = &['\u{ab}', '\u{2018}', '\u{201b}', '\u{201c}', '\u{201f}', '\u{2039}', '\u{2e02}', '\u{2e04}', '\u{2e09}', '\u{2e0c}', '\u{2e1c}', '\u{2e20}'];
const FINAL: &[char] = &['\u{bb}', '\u{2019}', '\u{201d}', '\u{203a}', '\u{2e03}', '\u{2e05}', '\u{2e0a}', '\u{2e0d}', '\u{2e1d}', '\u{2e21}'];

#[derive(Clone, Copy)]
struct Item {
    class: Class,
    c: char,
}

/// Whether a character is there to hold together what is beside it.
pub fn only_joins(c: char) -> bool {
    matches!(class(c), L::GL | L::WJ)
}

/// For each character, whether a line may end before it. RULES says for each what was asked for there.
pub fn breaks(text: &[char], rules: impl Fn(usize) -> Rules) -> Vec<Break> {
    let mut out = vec![Break::No; text.len()];
    // Characters with the marks on them taken together (LB9), and where each starts.
    let mut all: Vec<Item> = Vec::with_capacity(text.len());
    let mut starts: Vec<usize> = Vec::with_capacity(text.len());
    let mut joined = false;
    for (n, &c) in text.iter().enumerate() {
        let r = rules(n);
        let mut class = match class(c) {
            L::AI | L::SG | L::XX => L::AL,
            L::SA => if crate::is_mark(c) { L::CM } else { L::AL },
            L::CJ => if r.loose { L::ID } else { L::NS },
            own => own,
        };
        let mark = matches!(class, L::CM | L::ZWJ);
        if mark && all.last().is_some_and(|i| !matches!(i.class, L::BK | L::CR | L::LF | L::NL | L::SP | L::ZW)) {
            joined = class == L::ZWJ;
            continue;
        }
        if r.all && matches!(class, L::AL | L::HL | L::NU) {
            class = L::ID;
        }
        if r.keep && matches!(class, L::ID | L::NS | L::H2 | L::H3 | L::JL | L::JV | L::JT) && !matches!(c, '\u{3000}'..='\u{303f}') {
            class = L::AL;
        }
        let zwj = class == L::ZWJ;
        let item = Item { class: if mark { L::AL } else { class }, c: if mark { 'A' } else { c } };
        all.push(item);
        starts.push(n);
        let at = all.len() - 1;
        if at > 0 {
            // LB8a: nothing breaks behind a joiner.
            out[n] = match joined && !matches!(item.class, L::BK | L::CR | L::LF | L::NL) {
                true => Break::No,
                false => Break::May,
            };
        }
        joined = zwj;
    }
    for at in 1..all.len() {
        let n = starts[at];
        if out[n] == Break::May {
            out[n] = before(&all, at);
        } else if matches!(all[at - 1].class, L::BK | L::LF | L::NL) {
            out[n] = Break::Must;
        }
    }
    for n in 1..text.len() {
        let r = rules(n);
        if out[n] != Break::No || crate::is_mark(text[n]) || text[n] == '\n' {
            continue;
        }
        let blank = text[n] == ' ';
        if r.anywhere && !matches!(class(text[n]), L::SP | L::ZWJ) || r.anywhere && r.spaces && blank || text[n - 1] == ' ' && rules(n - 1).spaces && blank {
            out[n] = Break::May;
        }
    }
    out
}

fn east_asian(i: Option<&Item>) -> bool {
    i.is_some_and(|i| find(tables::EAST_ASIAN, i.c).is_some())
}

/// Between two visible characters of ASCII, the annex has it that an address ends a line behind each of its slashes, and
/// that a line may end behind `!`. CSS Text leaves such places to each browser, and this is where those in use do it.
fn plain(x: char, y: char, prev: Option<char>) -> Option<bool> {
    if !x.is_ascii_graphic() || !y.is_ascii_graphic() {
        return None;
    }
    Some(match x {
        '?' => !matches!(y, '!' | '"' | '\'' | ')' | ',' | '.' | '/' | ':' | ';' | '?' | ']' | '}'),
        // A sign before a number belongs to it.
        '-' if y.is_ascii_digit() => prev.is_some_and(|p| p.is_ascii_alphanumeric()),
        '-' => !matches!(y, '!' | '$' | '\'' | ')' | ',' | '.' | '/' | ':' | ';' | '?' | ']' | '}'),
        '$' | '\'' | '(' | '/' | '<' | '@' | '[' | '^' | '_' | '`' | '{' => false,
        _ if x.is_ascii_alphanumeric() => false,
        _ => matches!(y, '(' | '<' | '[' | '{'),
    })
}

/// Whether a line may end before the item AT, which is not the first one.
fn before(all: &[Item], at: usize) -> Break {
    use Break::{May, Must, No};
    let (x, y) = (all[at - 1].class, all[at].class);
    let class = |n: usize| all.get(n).map(|i| i.class);
    let prev = |n: usize| at.checked_sub(n).and_then(class);
    let (cx, cy) = (all[at - 1].c, all[at].c);
    match (x, y) {
        (L::BK | L::LF | L::NL, _) => return Must,
        (L::CR, _) => return if y == L::LF { No } else { Must },
        (_, L::BK | L::CR | L::LF | L::NL | L::SP | L::ZW) => return No,
        _ => {}
    }
    if let (Some(may), false) = (plain(cx, cy, at.checked_sub(2).map(|n| all[n].c)), x == L::ID || y == L::ID) {
        return if may { May } else { No };
    }
    // The last one before this that is no blank.
    let solid = all[..at].iter().rposition(|i| i.class != L::SP);
    let base = solid.map(|n| all[n].class);
    if base == Some(L::ZW) {
        return May;
    }
    if x == L::WJ || y == L::WJ || x == L::GL || y == L::GL && !matches!(x, L::SP | L::HY | L::HH) {
        return No;
    }
    if matches!(y, L::CL | L::CP | L::EX | L::SY) || base == Some(L::OP) {
        return No;
    }
    if let Some(n) = solid {
        let free = |c: Option<Class>| matches!(c, None | Some(L::BK | L::CR | L::LF | L::NL | L::OP | L::QU | L::GL | L::SP | L::ZW));
        if all[n].class == L::QU && INITIAL.contains(&all[n].c) && free(n.checked_sub(1).and_then(class)) {
            return No;
        }
    }
    if y == L::QU && FINAL.contains(&cy) {
        let next = class(at + 1);
        if matches!(next, None | Some(L::SP | L::GL | L::WJ | L::CL | L::QU | L::CP | L::EX | L::IS | L::SY | L::BK | L::CR | L::LF | L::NL | L::ZW)) {
            return No;
        }
    }
    if y == L::IS {
        return if x == L::SP && class(at + 1) == Some(L::NU) { May } else { No };
    }
    if matches!(base, Some(L::CL | L::CP)) && y == L::NS || base == Some(L::B2) && y == L::B2 {
        return No;
    }
    if x == L::SP {
        return May;
    }
    if y == L::QU && !INITIAL.contains(&cy) || x == L::QU && !FINAL.contains(&cx) {
        return No;
    }
    if y == L::QU && (!east_asian(all.get(at - 1)) || !east_asian(all.get(at + 1))) {
        return No;
    }
    if x == L::QU && (!east_asian(all.get(at)) || at < 2 || !east_asian(all.get(at - 2))) {
        return No;
    }
    if x == L::CB || y == L::CB {
        return May;
    }
    if matches!(x, L::HY | L::HH) && matches!(y, L::AL | L::HL) && matches!(prev(2), None | Some(L::BK | L::CR | L::LF | L::NL | L::SP | L::ZW | L::CB | L::GL)) {
        return No;
    }
    if matches!(y, L::BA | L::HH | L::HY | L::NS) || x == L::BB {
        return No;
    }
    if prev(2) == Some(L::HL) && matches!(x, L::HY | L::HH) && y != L::HL || x == L::SY && y == L::HL || y == L::IN {
        return No;
    }
    let letter = |c: Class| matches!(c, L::AL | L::HL);
    let picture = |c: Class| matches!(c, L::ID | L::EB | L::EM);
    if letter(x) && y == L::NU || x == L::NU && letter(y) || x == L::PR && picture(y) || picture(x) && y == L::PO {
        return No;
    }
    if matches!(x, L::PR | L::PO) && letter(y) || letter(x) && matches!(y, L::PR | L::PO) {
        return No;
    }
    // LB25: a number with all that belongs to it.
    let number_before = |mut n: usize| {
        while matches!(class(n), Some(L::SY | L::IS)) && n > 0 {
            n -= 1;
        }
        class(n) == Some(L::NU)
    };
    if matches!(y, L::PO | L::PR) && (number_before(at - 1) || matches!(x, L::CL | L::CP) && at >= 2 && number_before(at - 2)) {
        return No;
    }
    if matches!(x, L::PO | L::PR) {
        let digit = if class(at + 1) == Some(L::IS) { at + 2 } else { at + 1 };
        if y == L::NU || y == L::OP && class(digit) == Some(L::NU) {
            return No;
        }
    }
    if y == L::NU && (matches!(x, L::HY | L::IS) || number_before(at - 1)) {
        return No;
    }
    let korean = |c: Class| matches!(c, L::JL | L::JV | L::JT | L::H2 | L::H3);
    if x == L::JL && matches!(y, L::JL | L::JV | L::H2 | L::H3) || matches!(x, L::JV | L::H2) && matches!(y, L::JV | L::JT) || matches!(x, L::JT | L::H3) && y == L::JT {
        return No;
    }
    if korean(x) && y == L::PO || x == L::PR && korean(y) || letter(x) && letter(y) {
        return No;
    }
    let aksara = |n: usize| all.get(n).is_some_and(|i| matches!(i.class, L::AK | L::AS) || i.c == '\u{25cc}');
    let strict = |n: usize| all.get(n).is_some_and(|i| i.class == L::AK || i.c == '\u{25cc}');
    if x == L::AP && aksara(at) || aksara(at - 1) && matches!(y, L::VF | L::VI) || x == L::VI && at >= 2 && aksara(at - 2) && strict(at)
        || aksara(at - 1) && aksara(at) && class(at + 1) == Some(L::VF)
    {
        return No;
    }
    if x == L::IS && letter(y) {
        return No;
    }
    if (letter(x) || x == L::NU) && y == L::OP && !east_asian(all.get(at)) || x == L::CP && !east_asian(all.get(at - 1)) && (letter(y) || y == L::NU) {
        return No;
    }
    if x == L::RI && y == L::RI {
        let run = all[..at].iter().rev().take_while(|i| i.class == L::RI).count();
        return if run % 2 == 1 { No } else { May };
    }
    if y == L::EM && (x == L::EB || find(tables::FUTURE_PICTURES, cx).is_some()) {
        return No;
    }
    May
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str, rules: Rules) -> String {
        let t: Vec<char> = text.chars().collect();
        let b = breaks(&t, |_| rules);
        t.iter().zip(b).flat_map(|(c, b)| (b != Break::No).then_some('|').into_iter().chain([*c])).collect()
    }

    #[test]
    fn by_the_rules_of_the_page() {
        let plain = Rules::default();
        assert_eq!(cut("a well-known (fact), $1.50 each", plain), "a |well-|known |(fact), |$1.50 |each");
        assert_eq!(cut("日本語。ab", plain), "日|本|語。|ab");
        assert_eq!(cut("日本 語", Rules { keep: true, ..plain }), "日本 |語");
        assert_eq!(cut("ab c", Rules { all: true, ..plain }), "a|b |c");
        assert_eq!(cut("a.b", Rules { anywhere: true, ..plain }), "a|.|b");
    }

    /// The tests of the standard: `BREENER_DATA` names the folder with LineBreakTest.txt.
    #[test]
    fn the_standards_own() {
        let Ok(folder) = std::env::var("BREENER_DATA") else { return };
        let text = std::fs::read_to_string(format!("{folder}/LineBreakTest.txt")).expect("the tests");
        let (mut good, mut bad) = (0, Vec::new());
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (mut t, mut want) = (Vec::new(), Vec::new());
            for part in line.split_whitespace() {
                match part {
                    "÷" => want.push(true),
                    "×" => want.push(false),
                    hex => t.push(char::from_u32(u32::from_str_radix(hex, 16).expect("a number")).unwrap_or('\u{fffd}')),
                }
            }
            want.pop();
            let mine: Vec<bool> = breaks(&t, |_| Rules::default()).into_iter().map(|b| b != Break::No).collect();
            if mine == want { good += 1 } else { bad.push(line.to_owned()) }
        }
        eprintln!("line breaks: {good} pass, {} fail", bad.len());
        assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(12)]);
    }
}
