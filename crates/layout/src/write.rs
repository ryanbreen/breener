//! The text of a field where somebody writes: its lines, and where each character stands in them. It is no part of the
//! boxes of a page, so that a letter more moves nothing but the letters behind it.

use crate::inline::{Bit, What};
use crate::tree::{Item, Kind, LBox, Run, Tree};
use crate::{Layout, Text};
use breener_css::style::*;
use breener_css::Style;
use breener_dom::Quirks;
use breener_text::breaks::Break;
use breener_text::{bidi, Fonts};
use std::rc::Rc;

#[derive(Debug)]
pub struct Row {
    /// The characters of it, from one place in the text to another.
    pub from: usize,
    pub to: usize,
    pub w: f32,
    /// How much of that are spaces at its end that do not count when it is put to a side.
    pub hangs: f32,
    /// The texts with their left edges and their widths.
    pub texts: Vec<(f32, f32, Text)>,
    /// Where each character begins and ends. In a text from the right the end is the smaller one.
    pub edges: Vec<(f32, f32)>,
}
#[derive(Debug)]
pub struct Written {
    pub rows: Vec<Row>,
    /// How high a row is, and how far down in it the letters stand.
    pub line: f32,
    pub up: f32,
    /// Whether it runs from the right.
    pub rtl: bool,
}

/// One paragraph without any new line in it, in rows no wider than ROOM.
pub fn write(fonts: &Fonts, style: &Rc<Style>, text: &[char], room: Option<f32>) -> Written {
    let own = LBox { node: None, style: style.clone(), kind: Kind::Box, children: Vec::new(), marker: None, hint: None, parent: 0, span: (1, 1), group: false, legend: None };
    let tree = Tree { boxes: vec![own] };
    let layout = Layout::new(&tree, fonts, (0.0, 0.0), Quirks::No);
    let rise = layout.rise(style);
    let rtl = match style.unicode_bidi {
        UnicodeBidi::Plaintext => bidi::first_level(text).map_or(style.is_rtl(), |l| l == 1),
        _ => style.is_rtl(),
    };
    let mut out = Written { rows: Vec::new(), line: rise.above + rise.below, up: rise.above, rtl };
    if text.is_empty() {
        out.rows.push(Row { from: 0, to: 0, w: 0.0, hangs: 0.0, texts: Vec::new(), edges: Vec::new() });
        return out;
    }
    let run = Run { items: vec![Item::Text(0, text.len() as u32, 0)], text: text.to_vec() };
    let shaped = layout.shape_now(0, &run);
    let stop = layout.tab(0, 0).max(1.0);
    let is_space = |n: usize| matches!(text[n], ' ' | '\t');
    let (joins, solid) = (matches!(style.collapse, Collapse::Collapse | Collapse::PreserveBreaks), style.collapse == Collapse::BreakSpaces);
    let mut may = vec![false; text.len()];
    for b in shaped.bits.iter().filter(|b| b.ends != Break::No) {
        may[b.from as usize] = true;
    }
    let mut wide = shaped.adv.clone();
    let mut bits = shaped.bits.clone();
    if solid {
        (1..text.len()).filter(|n| is_space(n - 1)).for_each(|n| may[n] = true);
    } else if joins {
        // Of several spaces only the first one is seen.
        let gone = |n: usize| is_space(n) && (n == 0 || is_space(n - 1));
        (0..text.len()).filter(|n| gone(*n)).for_each(|n| wide[n] = 0.0);
        bits = bits.iter().flat_map(|b| {
            let mut parts: Vec<Bit> = Vec::new();
            for n in b.from..b.to {
                let what = if gone(n as usize) { What::Tab } else { b.what };
                match parts.last_mut() {
                    Some(l) if l.what == what => l.to = n + 1,
                    _ => parts.push(Bit { from: n, to: n + 1, what, ..*b }),
                }
            }
            parts
        }).collect();
    }
    let bits = joined(&bits);
    let (mut start, mut n, mut x, mut last) = (0, 0, 0.0f32, None);
    let mut rows = Vec::new();
    while n < text.len() {
        if may[n] && n > start {
            last = Some(n);
        }
        if text[n] == '\t' && !joins {
            wide[n] = ((x / stop).floor() + 1.0) * stop - x;
        }
        let hangs = !solid && matches!(text[n], ' ' | '\t' | '\u{3000}');
        if room.is_some_and(|r| x + wide[n] > r + 0.02) && !hangs && n > start && !breener_text::is_mark(text[n]) {
            // A space has to follow its word, even beyond the room.
            if solid && last.is_none() && is_space(n) && !may[n] {
                x += wide[n];
                n += 1;
                continue;
            }
            let cut = last.take().unwrap_or(n);
            rows.push((start, cut));
            (start, n, x) = (cut, cut, 0.0);
            continue;
        }
        x += wide[n];
        n += 1;
    }
    rows.push((start, text.len()));

    for (from, to) in rows {
        let of = |from: usize, to: usize| bits.iter().filter(move |b| (b.from as usize) < to && b.to as usize > from).map(move |b| Bit { from: b.from.max(from as u32), to: b.to.min(to as u32), ..*b });
        // Spaces at the end of a line run as the paragraph does (UAX 9, rule L1).
        let tail = (from..to).rev().take_while(|n| is_space(*n)).last().unwrap_or(to);
        let own: Vec<Bit> = of(from, tail).chain(of(tail, to).map(|b| Bit { level: u8::from(rtl), ..b })).collect();
        let order: Vec<usize> = if shaped.bidi { bidi::order(&own.iter().map(|b| b.level).collect::<Vec<_>>()) } else { (0..own.len()).collect() };
        // Before the end of a line they do not count at all, and at the end of the text only as far as they have no room.
        let spaces: f32 = if solid { 0.0 } else { wide[tail..to].iter().sum() };
        let over = wide[from..to].iter().sum::<f32>() - room.unwrap_or(f32::MAX);
        let hangs = if joins || to < text.len() { spaces } else { spaces.min(over.max(0.0)) };
        let mut row = Row { from, to, w: 0.0, hangs, texts: Vec::new(), edges: vec![(0.0, 0.0); to - from] };
        for b in order.into_iter().map(|n| own[n]) {
            let all = b.from as usize..b.to as usize;
            let w: f32 = wide[all.clone()].iter().sum();
            let (left, right) = (row.w, row.w + w);
            let mut pen = if b.level % 2 == 1 { right } else { left };
            for n in all {
                let next = if b.level % 2 == 1 { pen - wide[n] } else { pen + wide[n] };
                row.edges[n - from] = (pen, next);
                pen = next;
            }
            if b.what != What::Tab {
                row.texts.push((left, w, layout.spelled(&shaped.chars, &b)));
            }
            row.w = right;
        }
        out.rows.push(row);
    }
    out
}

/// The same text in as few parts as its fonts and directions allow.
fn joined(bits: &[Bit]) -> Vec<Bit> {
    let mut out: Vec<Bit> = Vec::new();
    for b in bits {
        match out.last_mut() {
            Some(l) if b.what != What::Tab && l.what != What::Tab && l.to == b.from && (l.face, l.size, l.level) == (b.face, b.size, b.level) => {
                l.to = b.to;
                l.w += b.w;
            }
            _ => out.push(*b),
        }
    }
    out
}
