//! Text that runs both ways: Unicode Standard Annex 9.

use crate::{find, tables};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[rustfmt::skip]
pub enum Class { L, R, AL, EN, ES, ET, AN, CS, NSM, BN, B, S, WS, ON, LRE, LRO, RLE, RLO, PDF, LRI, RLI, FSI, PDI }
use Class as C;

pub fn class(c: char) -> Class {
    find(tables::BIDI, c).unwrap_or(C::L)
}
/// Whether a text has anything that runs from the right, or that says so.
pub fn needed(text: &[char]) -> bool {
    text.iter().any(|&c| c as u32 >= 0x590 && matches!(class(c), C::R | C::AL | C::AN | C::RLE | C::RLO | C::RLI | C::LRE | C::LRO | C::LRI | C::FSI))
}

const DEEPEST: u8 = 125;
/// The level of a character that takes no part, such as the marks of an embedding.
pub const NO_LEVEL: u8 = 255;

/// The level that a paragraph has by its first letter with a direction (P2 and P3), or None if it has none.
pub fn first_level(text: &[char]) -> Option<u8> {
    first(text, &text.iter().map(|&c| class(c)).collect::<Vec<_>>(), 0)
}
fn first(_: &[char], classes: &[Class], from: usize) -> Option<u8> {
    let mut depth = 0;
    for c in &classes[from..] {
        match c {
            C::LRI | C::RLI | C::FSI => depth += 1,
            C::PDI if depth == 0 => return None,
            C::PDI => depth -= 1,
            C::L if depth == 0 => return Some(0),
            C::R | C::AL if depth == 0 => return Some(1),
            C::B if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// The level of each character of a paragraph: even ones run from the left, and odd ones from the right.
pub fn levels(text: &[char], base: u8) -> Vec<u8> {
    let original: Vec<Class> = text.iter().map(|&c| class(c)).collect();
    let mut classes = original.clone();
    let mut levels = vec![base; text.len()];

    // X1 to X8: embeddings, overrides, and isolates.
    struct Entry {
        level: u8,
        force: Option<Class>,
        isolate: bool,
    }
    let mut stack = vec![Entry { level: base, force: None, isolate: false }];
    let (mut lost_isolates, mut lost_embeddings, mut isolates) = (0u32, 0u32, 0u32);
    let next_odd = |l: u8| (l + 1) | 1;
    let next_even = |l: u8| (l + 2) & !1;
    for n in 0..text.len() {
        let top = stack.last().map_or((base, None), |e| (e.level, e.force));
        match classes[n] {
            kind @ (C::RLE | C::LRE | C::RLO | C::LRO) => {
                levels[n] = NO_LEVEL;
                let level = if matches!(kind, C::RLE | C::RLO) { next_odd(top.0) } else { next_even(top.0) };
                if level <= DEEPEST && lost_isolates == 0 && lost_embeddings == 0 {
                    let force = match kind {
                        C::RLO => Some(C::R),
                        C::LRO => Some(C::L),
                        _ => None,
                    };
                    stack.push(Entry { level, force, isolate: false });
                } else if lost_isolates == 0 {
                    lost_embeddings += 1;
                }
            }
            kind @ (C::RLI | C::LRI | C::FSI) => {
                levels[n] = top.0;
                if let Some(force) = top.1 {
                    classes[n] = force;
                }
                let right = kind == C::RLI || kind == C::FSI && first(text, &original, n + 1) == Some(1);
                let level = if right { next_odd(top.0) } else { next_even(top.0) };
                if level <= DEEPEST && lost_isolates == 0 && lost_embeddings == 0 {
                    isolates += 1;
                    stack.push(Entry { level, force: None, isolate: true });
                } else {
                    lost_isolates += 1;
                }
            }
            C::PDI => {
                if lost_isolates > 0 {
                    lost_isolates -= 1;
                } else if isolates > 0 {
                    lost_embeddings = 0;
                    while stack.last().is_some_and(|e| !e.isolate) {
                        stack.pop();
                    }
                    stack.pop();
                    isolates -= 1;
                }
                let top = stack.last().map_or((base, None), |e| (e.level, e.force));
                levels[n] = top.0;
                if let Some(force) = top.1 {
                    classes[n] = force;
                }
            }
            C::PDF => {
                levels[n] = NO_LEVEL;
                if lost_isolates == 0 {
                    if lost_embeddings > 0 {
                        lost_embeddings -= 1;
                    } else if stack.len() > 1 && stack.last().is_some_and(|e| !e.isolate) {
                        stack.pop();
                    }
                }
            }
            C::BN => levels[n] = NO_LEVEL,
            C::B => levels[n] = base,
            _ => {
                levels[n] = top.0;
                if let Some(force) = top.1 {
                    classes[n] = force;
                }
            }
        }
    }

    // X10: runs of one level, joined over the isolates between them.
    let live: Vec<usize> = (0..text.len()).filter(|&n| levels[n] != NO_LEVEL).collect();
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for &n in &live {
        match runs.last_mut() {
            Some(r) if r.last().is_some_and(|&l| levels[l] == levels[n]) => r.push(n),
            _ => runs.push(vec![n]),
        }
    }
    // The isolate that each PDI ends.
    let mut ends: Vec<Option<usize>> = vec![None; text.len()];
    let mut open = Vec::new();
    for &n in &live {
        match original[n] {
            C::LRI | C::RLI | C::FSI => open.push(n),
            C::PDI => ends[n] = open.pop(),
            C::B => open.clear(),
            _ => {}
        }
    }
    let mut started: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut sequences: Vec<Vec<usize>> = Vec::new();
    for run in runs {
        let at = ends[run[0]].and_then(|i| started.remove(&i));
        let last = *run.last().expect("a run has a character");
        let at = match at {
            Some(at) => {
                sequences[at].extend(run);
                at
            }
            None => {
                sequences.push(run);
                sequences.len() - 1
            }
        };
        if matches!(original[last], C::LRI | C::RLI | C::FSI) {
            started.insert(last, at);
        }
    }

    let given = levels.clone();
    for seq in &sequences {
        resolve(text, &original, &mut classes, &given, &mut levels, seq, base);
    }

    // L1: blanks at the end, and before a tab, stand as the paragraph does.
    let mut trailing = true;
    for n in (0..text.len()).rev() {
        match original[n] {
            C::B | C::S => {
                levels[n] = base;
                trailing = true;
            }
            C::WS | C::LRI | C::RLI | C::FSI | C::PDI => {
                if trailing {
                    levels[n] = base;
                }
            }
            _ if levels[n] == NO_LEVEL => {}
            _ => trailing = false,
        }
    }
    levels
}

fn resolve(text: &[char], original: &[Class], classes: &mut [Class], given: &[u8], levels: &mut [u8], seq: &[usize], base: u8) {
    let level = given[seq[0]];
    let toward = |l: u8| if l % 2 == 1 { C::R } else { C::L };
    // The levels right before and right behind the sequence.
    let before = given[..seq[0]].iter().rev().find(|l| **l != NO_LEVEL).copied().unwrap_or(base);
    let last = seq[seq.len() - 1];
    let open = matches!(original[last], C::LRI | C::RLI | C::FSI);
    let behind = if open { base } else { given[last + 1..].iter().find(|l| **l != NO_LEVEL).copied().unwrap_or(base) };
    let (sos, eos) = (toward(level.max(before)), toward(level.max(behind)));

    let mut c: Vec<Class> = seq.iter().map(|&n| classes[n]).collect();
    // W1 to W7.
    let mut prev = sos;
    for c in &mut c {
        if *c == C::NSM {
            *c = if matches!(prev, C::LRI | C::RLI | C::FSI | C::PDI) { C::ON } else { prev };
        }
        prev = *c;
    }
    let mut strong = sos;
    for c in &mut c {
        match *c {
            C::L | C::R | C::AL => strong = *c,
            C::EN if strong == C::AL => *c = C::AN,
            _ => {}
        }
    }
    for c in &mut c {
        if *c == C::AL {
            *c = C::R;
        }
    }
    for n in 1..c.len().saturating_sub(1) {
        let (x, y) = (c[n - 1], c[n + 1]);
        if x == y && (c[n] == C::ES && x == C::EN || c[n] == C::CS && matches!(x, C::EN | C::AN)) {
            c[n] = x;
        }
    }
    let mut n = 0;
    while n < c.len() {
        if c[n] == C::ET {
            let end = (n..c.len()).find(|&m| c[m] != C::ET).unwrap_or(c.len());
            if n > 0 && c[n - 1] == C::EN || end < c.len() && c[end] == C::EN {
                c[n..end].fill(C::EN);
            }
            n = end;
        } else {
            n += 1;
        }
    }
    for c in &mut c {
        if matches!(c, C::ET | C::ES | C::CS) {
            *c = C::ON;
        }
    }
    let mut strong = sos;
    for c in &mut c {
        match *c {
            C::L | C::R => strong = *c,
            C::EN if strong == C::L => *c = C::L,
            _ => {}
        }
    }

    // N0: brackets that belong together look the same way.
    let side = |c: Class| match c {
        C::L => Some(C::L),
        C::R | C::EN | C::AN => Some(C::R),
        _ => None,
    };
    let own = toward(level);
    let mut stack: Vec<(u32, usize)> = Vec::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    // Two pairs of angle brackets are the same in all but their numbers.
    let same = |c: u32| match c {
        0x2329 => 0x3008,
        0x232a => 0x3009,
        c => c,
    };
    for (n, &i) in seq.iter().enumerate() {
        if c[n] != C::ON {
            continue;
        }
        let ch = text[i] as u32;
        let Ok(at) = tables::BRACKETS.binary_search_by_key(&ch, |b| b.0) else { continue };
        let (_, other, opens) = tables::BRACKETS[at];
        if opens {
            if stack.len() == 63 {
                break;
            }
            stack.push((same(other), n));
        } else if let Some(at) = stack.iter().rposition(|(o, _)| *o == same(ch)) {
            pairs.push((stack[at].1, n));
            stack.truncate(at);
        }
    }
    pairs.sort_unstable();
    for (from, to) in pairs {
        let mut found = None;
        for s in c[from + 1..to].iter().filter_map(|c| side(*c)) {
            if s == own {
                found = Some(own);
                break;
            }
            found = Some(s);
        }
        let set = match found {
            None => continue,
            Some(s) if s == own => own,
            Some(other) => {
                let context = c[..from].iter().rev().find_map(|c| side(*c)).unwrap_or(sos);
                if context == other { other } else { own }
            }
        };
        for at in [from, to] {
            c[at] = set;
            // Marks on a bracket go with it.
            for n in at + 1..c.len() {
                if original[seq[n]] != C::NSM {
                    break;
                }
                c[n] = set;
            }
        }
    }

    // N1 and N2.
    let neutral = |c: Class| matches!(c, C::B | C::S | C::WS | C::ON | C::LRI | C::RLI | C::FSI | C::PDI);
    let mut n = 0;
    while n < c.len() {
        if !neutral(c[n]) {
            n += 1;
            continue;
        }
        let end = (n..c.len()).find(|&m| !neutral(c[m])).unwrap_or(c.len());
        let left = if n == 0 { Some(sos) } else { side(c[n - 1]) };
        let right = if end == c.len() { Some(eos) } else { side(c[end]) };
        let set = match (left, right) {
            (Some(x), Some(y)) if x == y => x,
            _ => own,
        };
        c[n..end].fill(set);
        n = end;
    }
    // I1 and I2.
    for (n, &i) in seq.iter().enumerate() {
        classes[i] = c[n];
        levels[i] = match (level % 2, c[n]) {
            (0, C::R) => level + 1,
            (0, C::AN | C::EN) => level + 2,
            (1, C::L | C::EN | C::AN) => level + 1,
            _ => level,
        };
    }
}

/// The order in which pieces with these levels stand from the left (L2). One without a level stands nowhere.
pub fn order(levels: &[u8]) -> Vec<usize> {
    let mut out: Vec<usize> = (0..levels.len()).filter(|&n| levels[n] != NO_LEVEL).collect();
    let high = out.iter().map(|&n| levels[n]).max().unwrap_or(0);
    for level in (1..=high).rev() {
        let mut n = 0;
        while n < out.len() {
            let own = |n: usize| levels[n] >= level;
            if own(out[n]) {
                let end = (n..out.len()).find(|&m| !own(out[m])).unwrap_or(out.len());
                out[n..end].reverse();
                n = end;
            } else {
                n += 1;
            }
        }
    }
    out
}

/// The character that stands for this one in text from the right, such as the other bracket.
pub fn mirrored(c: char) -> char {
    tables::MIRRORED.binary_search_by_key(&(c as u32), |m| m.0).ok().and_then(|n| char::from_u32(tables::MIRRORED[n].1)).unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests of the standard: `BREENER_DATA` names the folder with BidiCharacterTest.txt.
    #[test]
    fn the_standards_own() {
        let Ok(folder) = std::env::var("BREENER_DATA") else { return };
        let text = std::fs::read_to_string(format!("{folder}/BidiCharacterTest.txt")).expect("the tests");
        let (mut good, mut bad) = (0, Vec::new());
        for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let f: Vec<&str> = line.split(';').collect();
            let t: Vec<char> = f[0].split(' ').map(|h| char::from_u32(u32::from_str_radix(h, 16).expect("a number")).expect("a character")).collect();
            let base = match f[1] {
                "0" => 0,
                "1" => 1,
                _ => first_level(&t).unwrap_or(0),
            };
            let mine = levels(&t, base);
            let want: Vec<u8> = f[3].split(' ').map(|l| l.parse().unwrap_or(NO_LEVEL)).collect();
            let order: Vec<String> = order(&mine).into_iter().map(|n| n.to_string()).collect();
            if base.to_string() == f[2] && mine == want && order.join(" ") == f[4] { good += 1 } else { bad.push(line.to_owned()) }
        }
        eprintln!("both ways: {good} pass, {} fail", bad.len());
        assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(12)]);
    }
}
