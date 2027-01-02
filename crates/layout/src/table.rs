//! Tables: section 17 of CSS 2.1, with how widths are shared out from CSS Tables 3.

use crate::tree::{BoxId, Child};
use crate::{Edge, Frag, Inside, Layout, Out, Piece, Placed, Space};
use breener_css::style::*;
use breener_css::{Len, Rgba, Style};
use std::rc::Rc;

pub(crate) struct Cell {
    id: BoxId,
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
    edges: Option<Box<[Edge; 4]>>,
}
struct Row {
    id: BoxId,
    /// The group that it is in, if it is in one.
    group: Option<BoxId>,
    cells: std::ops::Range<usize>,
}
#[derive(Clone, Copy, Default)]
struct Column {
    /// What a width in percent is of the content alone, in a table whose first row decides.
    more: f32,
    min: f32,
    max: f32,
    /// A part of the whole table, from 0 to 1.
    part: f32,
    fixed: bool,
}
pub(crate) struct Table {
    rows: Vec<Row>,
    cells: Vec<Cell>,
    columns: Vec<Column>,
    /// The boxes of columns: the box, the first column, and how many.
    cols: Vec<(BoxId, usize, usize)>,
    captions: Vec<BoxId>,
    placed: Vec<BoxId>,
    gap: (f32, f32),
}

const MOST_COLUMNS: usize = 2000;

impl Layout<'_> {
    fn blocks(&self, id: BoxId) -> impl Iterator<Item = BoxId> + '_ {
        self.tree[id].children.iter().filter_map(|c| match c {
            Child::Block(b) => Some(*b),
            Child::Run(_) => None,
        })
    }

    pub(crate) fn captions(&self, id: BoxId) -> Vec<BoxId> {
        self.blocks(id).filter(|b| self.style(*b).display == Display::Caption).collect()
    }

    /// The cells of a table with their places, and what each column asks for.
    pub(crate) fn table_of(&self, id: BoxId) -> Rc<Table> {
        if let Some(t) = self.tables.borrow().get(&id) {
            return t.clone();
        }
        let s = self.style(id);
        let collapses = s.border_collapse == BorderCollapse::Collapse;
        let gap = if collapses { (0.0, 0.0) } else { s.border_spacing };
        let mut t = Table { rows: Vec::new(), cells: Vec::new(), columns: Vec::new(), cols: Vec::new(), captions: Vec::new(), placed: Vec::new(), gap };
        // The head first and the foot last, wherever they are in the text.
        let (mut heads, mut bodies, mut feet) = (Vec::new(), Vec::new(), Vec::new());
        let mut column = 0;
        for b in self.blocks(id) {
            let bs = self.style(b);
            if bs.is_placed() {
                t.placed.push(b);
                continue;
            }
            match bs.display {
                Display::HeaderGroup if heads.is_empty() => heads.push((b, true)),
                Display::FooterGroup if feet.is_empty() => feet.push((b, true)),
                Display::Row => bodies.push((b, false)),
                Display::Column => {
                    let n = self.tree[b].span.0 as usize;
                    t.cols.push((b, column, n));
                    column += n;
                }
                Display::ColumnGroup => {
                    let first = column;
                    let own = t.cols.len();
                    t.cols.push((b, first, 0));
                    for c in self.blocks(b) {
                        let n = self.tree[c].span.0 as usize;
                        t.cols.push((c, column, n));
                        column += n;
                    }
                    if column == first {
                        column += self.tree[b].span.0 as usize;
                    }
                    t.cols[own].2 = column - first;
                }
                Display::Caption => t.captions.push(b),
                _ => bodies.push((b, true)),
            }
        }
        // The row up to which each column is taken by a cell from above.
        let mut taken: Vec<usize> = Vec::new();
        for (b, is_group) in heads.into_iter().chain(bodies).chain(feet) {
            let rows: Vec<BoxId> = if is_group { self.blocks(b).collect() } else { vec![b] };
            let (placed, rows): (Vec<BoxId>, Vec<BoxId>) = rows.into_iter().partition(|r| self.style(*r).is_placed());
            t.placed.extend(placed);
            let end = t.rows.len() + rows.len();
            if is_group {
                taken.iter_mut().for_each(|n| *n = 0);
            }
            for r in rows {
                let row = t.rows.len();
                let first = t.cells.len();
                let mut col = 0;
                for c in self.blocks(r) {
                    if self.style(c).is_placed() {
                        t.placed.push(c);
                        continue;
                    }
                    while taken.get(col).is_some_and(|n| *n > row) {
                        col += 1;
                    }
                    let (cols, span) = self.tree[c].span;
                    let cols = (cols as usize).min(MOST_COLUMNS.saturating_sub(col)).max(1);
                    let limit = if is_group { end } else { usize::MAX };
                    let rows = if span == 0 { limit - row } else { (span as usize).min(limit - row) };
                    if taken.len() < col + cols {
                        taken.resize(col + cols, 0);
                    }
                    taken[col..col + cols].iter_mut().for_each(|n| *n = (*n).max(row + rows));
                    t.cells.push(Cell { id: c, row, col, rows, cols, edges: None });
                    col += cols;
                }
                t.rows.push(Row { id: r, group: is_group.then_some(b), cells: first..t.cells.len() });
            }
        }
        let rows = t.rows.len();
        for c in &mut t.cells {
            c.rows = c.rows.min(rows - c.row);
        }
        t.columns = vec![Column::default(); taken.len().max(column.min(MOST_COLUMNS))];
        for c in &mut t.cols {
            c.1 = c.1.min(t.columns.len());
            c.2 = c.2.min(t.columns.len() - c.1);
        }
        if collapses {
            self.collapse(id, &mut t);
        }
        self.column_widths(id, &mut t);
        let t = Rc::new(t);
        self.tables.borrow_mut().insert(id, t.clone());
        t
    }

    /// Which border wins on each side of each cell (section 17.6.2.1).
    fn collapse(&self, id: BoxId, t: &mut Table) {
        let (rows, cols) = (t.rows.len(), t.columns.len());
        // The cell in each place. A table too large for that keeps the borders of its cells.
        let mut map = vec![u32::MAX; if rows.saturating_mul(cols) <= 4_000_000 { rows * cols } else { 0 }];
        if !map.is_empty() {
            for (n, c) in t.cells.iter().enumerate() {
                for r in c.row..c.row + c.rows {
                    map[r * cols + c.col..r * cols + c.col + c.cols].fill(n as u32);
                }
            }
        }
        let side = |b: BoxId, n: usize, rank: u8| {
            let s = self.style(b);
            (Edge { width: s.border_width[n], style: s.border_style[n], color: s.border_color[n].with(s.color) }, rank)
        };
        let order = |s: BorderStyle| match s {
            BorderStyle::None => 0,
            BorderStyle::Inset => 1,
            BorderStyle::Groove => 2,
            BorderStyle::Outset => 3,
            BorderStyle::Ridge => 4,
            BorderStyle::Dotted => 5,
            BorderStyle::Dashed => 6,
            BorderStyle::Solid => 7,
            BorderStyle::Double => 8,
            BorderStyle::Hidden => 9,
        };
        // Of two that are alike the one further up or further left wins, which is B if it is BEFORE.
        let wins = |a: (Edge, u8), b: (Edge, u8), before: bool| {
            let key = |(e, rank): &(Edge, u8)| (e.style == BorderStyle::Hidden, if e.style == BorderStyle::None { 0.0 } else { e.width }, order(e.style), *rank);
            match key(&b).partial_cmp(&key(&a)) {
                Some(std::cmp::Ordering::Greater) => b,
                Some(std::cmp::Ordering::Equal) if before => b,
                _ => a,
            }
        };
        let better = |a, b| wins(a, b, false);
        let nothing = (Edge { width: 0.0, style: BorderStyle::None, color: Rgba::CLEAR }, 0);
        let column = |col: usize, n: usize| {
            t.cols.iter().filter(|c| if n == 3 { c.1 == col } else { c.1 + c.2 == col + 1 } && c.2 > 0).fold(nothing, |e, c| better(e, side(c.0, n, 2)))
        };
        let mut outer = [0.0f32; 4];
        let mut all: Vec<Box<[Edge; 4]>> = Vec::with_capacity(t.cells.len());
        for c in &t.cells {
            let own = [0, 1, 2, 3].map(|n: usize| {
                let won = std::cell::Cell::new(side(c.id, n, 5));
                let judge = |o: (Edge, u8), before: bool| won.set(wins(won.get(), o, before));
                let with = |o: (Edge, u8)| judge(o, false);
                let before = n == 0 || n == 3;
                let opposite = (n + 2) % 4;
                let (row, col) = match n {
                    0 => (c.row.checked_sub(1), Some(c.col)),
                    1 => (Some(c.row), Some(c.col + c.cols).filter(|n| *n < cols)),
                    2 => (Some(c.row + c.rows).filter(|n| *n < rows), Some(c.col)),
                    _ => (Some(c.row), c.col.checked_sub(1)),
                };
                if let (Some(r), Some(k), false) = (row, col, map.is_empty()) {
                    let count = if n % 2 == 0 { c.cols } else { c.rows };
                    let mut last = u32::MAX;
                    for i in 0..count {
                        let at = if n % 2 == 0 { map[r * cols + k + i] } else { map[(r + i) * cols + k] };
                        if at != u32::MAX && at != last {
                            judge(side(t.cells[at as usize].id, opposite, 5), before);
                        }
                        last = at;
                    }
                }
                if n % 2 == 0 {
                    let edge = if n == 0 { c.row } else { c.row + c.rows - 1 };
                    with(side(t.rows[edge].id, n, 4));
                    if let Some(r) = row {
                        judge(side(t.rows[r].id, opposite, 4), before);
                    }
                    let group = t.rows[edge].group;
                    let other = row.and_then(|r| t.rows[r].group);
                    if group != other || row.is_none() {
                        group.into_iter().for_each(|g| with(side(g, n, 3)));
                        other.into_iter().for_each(|g| with(side(g, opposite, 3)));
                    }
                    // Columns end where the table does.
                    if row.is_none() {
                        t.cols.iter().filter(|k| k.1 <= c.col && c.col < k.1 + k.2).for_each(|k| with(side(k.0, n, 2)));
                    }
                } else {
                    let edge = if n == 3 { c.col } else { c.col + c.cols - 1 };
                    with(column(edge, n));
                    if let Some(k) = col {
                        with(column(k, opposite));
                    } else {
                        with(side(t.rows[c.row].id, n, 4));
                        t.rows[c.row].group.into_iter().for_each(|g| with(side(g, n, 3)));
                    }
                }
                let at_edge = if n % 2 == 0 { row.is_none() } else { col.is_none() };
                if at_edge {
                    with(side(id, n, 1));
                }
                let mut e = won.get().0;
                if matches!(e.style, BorderStyle::None | BorderStyle::Hidden) {
                    e.width = 0.0;
                }
                if at_edge {
                    outer[n] = outer[n].max(e.width / 2.0);
                }
                e
            });
            self.borders.borrow_mut().insert(c.id, own.map(|e| e.width / 2.0));
            all.push(Box::new(own));
        }
        for (c, e) in t.cells.iter_mut().zip(all) {
            c.edges = Some(e);
        }
        self.borders.borrow_mut().insert(id, outer);
    }

    fn column_widths(&self, id: BoxId, t: &mut Table) {
        let fixed = self.is_fixed(id);
        let ask = |s: &Style, around: f32| -> (Option<f32>, f32) {
            match &s.width {
                Len::Part(p) => (None, p.max(0.0)),
                len => (Self::outer(s, len.of(None), around), 0.0),
            }
        };
        for &(b, first, count) in &t.cols {
            let (own, part) = ask(self.style(b), 0.0);
            // A group's own width goes only to columns without one.
            for c in &mut t.columns[first..first + count] {
                if let Some(w) = own {
                    (c.max, c.fixed) = (w, true);
                    c.min = if fixed { w } else { c.min };
                }
                c.part = if part > 0.0 { part } else { c.part };
                let least = self.style(b).min_width.of(None).unwrap_or(0.0);
                (c.min, c.max) = (c.min.max(least), c.max.max(least));
            }
        }
        let mut order: Vec<usize> = (0..t.cells.len()).filter(|n| !fixed || t.cells[*n].row == 0).collect();
        order.sort_by_key(|n| t.cells[*n].cols);
        let gap = t.gap.0;
        for n in order {
            let c = &t.cells[n];
            let s = self.style(c.id);
            let (border, padding) = self.edges(c.id, 0.0);
            let around = border[1] + border[3] + padding[1] + padding[3];
            let (own, part) = ask(s, around);
            let least = Self::outer(s, s.min_width.of(None), around).unwrap_or(0.0);
            let (min, max) = if fixed {
                (own.unwrap_or(0.0), own.unwrap_or(0.0))
            } else {
                let (low, high) = self.inner_widths(c.id);
                let min = (low + around).max(least);
                let most = Self::outer(s, s.max_width.of(None), around).unwrap_or(f32::INFINITY);
                (min, own.unwrap_or(high + around).min(most).max(min))
            };
            let columns = &mut t.columns[c.col..c.col + c.cols];
            if let [one] = columns {
                if own.is_some() && !one.fixed && !fixed {
                    // A column with a width of its own does not grow with what the other cells would like.
                    one.max = if one.part > 0.0 { one.max.max(max) } else { max.max(one.min) };
                    one.fixed = true;
                } else if own.is_some() || !one.fixed {
                    one.max = one.max.max(max);
                    one.fixed |= own.is_some();
                }
                one.min = one.min.max(min);
                one.max = one.max.max(one.min);
                one.part = one.part.max(part);
                if fixed && part > 0.0 && s.box_sizing == BoxSizing::Content {
                    one.more = around;
                }
                continue;
            }
            let between = gap * (columns.len() - 1) as f32;
            let parts: f32 = columns.iter().map(|c| c.part).sum();
            if part > parts {
                let free = columns.iter().filter(|c| c.part == 0.0).count();
                let sum: f32 = columns.iter().filter(|c| c.part == 0.0).map(|c| c.max).sum();
                for c in columns.iter_mut().filter(|c| c.part == 0.0) {
                    c.part = (part - parts) * if sum > 0.0 { c.max / sum } else { 1.0 / free as f32 };
                }
            }
            grow(columns, min - between, |c| c.min, |c, n| c.min = n);
            columns.iter_mut().for_each(|c| c.max = c.max.max(c.min));
            grow(columns, max - between, |c| c.max, |c, n| c.max = n);
        }
        let mut left = 1.0f32;
        for c in &mut t.columns {
            c.part = c.part.min(left);
            left -= c.part;
        }
    }

    fn is_fixed(&self, id: BoxId) -> bool {
        let s = self.style(id);
        s.table_layout == TableLayout::Fixed && !matches!(s.width, Len::Auto | Len::MaxContent | Len::MinContent | Len::FitContent(_))
    }

    pub(crate) fn table_widths(&self, id: BoxId) -> (f32, f32) {
        let t = self.table_of(id);
        let gaps = if t.columns.is_empty() { 0.0 } else { t.gap.0 * (t.columns.len() + 1) as f32 };
        let min: f32 = t.columns.iter().map(|c| c.min).sum();
        let mut max: f32 = t.columns.iter().map(|c| c.max).sum();
        // One with a fixed layout that is a part of its box takes all the room that it can get.
        let s = self.style(id);
        if s.table_layout == TableLayout::Fixed && s.width.has_part() {
            max = 1e5;
        }
        let (parts, rest) = t.columns.iter().fold((0.0, 0.0), |(p, r), c| if c.part > 0.0 { (p + c.part, r) } else { (p, r + c.max) });
        if parts > 0.0 {
            for c in t.columns.iter().filter(|c| c.part > 0.0) {
                max = max.max((c.max / c.part).min(1e5));
            }
            if rest > 0.0 {
                max = max.max(if parts < 0.999 { (rest / (1.0 - parts)).min(1e5) } else { 1e5 });
            }
        }
        let (border, padding) = self.edges(id, 0.0);
        let around = border[1] + border[3] + padding[1] + padding[3];
        let caption = t.captions.iter().map(|c| self.widths_with_margins(*c).0 - around).fold(0.0, f32::max);
        ((min + gaps).max(caption), (max + gaps).max(caption))
    }

    pub(crate) fn table(&self, id: BoxId, w: f32, h: Option<f32>, out: &mut Out) -> Inside {
        let t = self.table_of(id);
        let s = self.style(id);
        let count = t.columns.len();
        let gaps = if count == 0 { 0.0 } else { t.gap.0 * (count + 1) as f32 };
        let mut widths = if self.is_fixed(id) { share_fixed(&t.columns, w - gaps) } else { share(&t.columns, w - gaps) };
        let mut whole = (widths.iter().sum::<f32>() + gaps).max(w);
        // The left edge of each column.
        let mut lefts = Vec::with_capacity(count);
        let mut x = t.gap.0;
        for w in &widths {
            lefts.push(x);
            x += w + t.gap.0;
        }
        let wide = |c: &Cell| widths[c.col..c.col + c.cols].iter().sum::<f32>() + t.gap.0 * (c.cols - 1) as f32;
        let mut inside = Inside::default();
        let mut cells: Vec<(Frag, Out)> = Vec::with_capacity(t.cells.len());
        for c in &t.cells {
            let mut own = Out::new();
            let mut f = self.alone(c.id, &Space { fixed: (Some(wide(c)), None), ..Space::new(wide(c), None) }, &mut own);
            f.edges = c.edges.clone();
            cells.push((f, own));
        }
        // The height and the base of each row.
        let mut heights: Vec<f32> = Vec::with_capacity(t.rows.len());
        let mut bases: Vec<f32> = Vec::with_capacity(t.rows.len());
        let on_base = |c: &Cell| !matches!(self.style(c.id).vertical_align, VerticalAlign::Top | VerticalAlign::Bottom | VerticalAlign::Middle);
        let base_of = |f: &Frag| f.base.unwrap_or(f.h - f.border[2] - f.padding[2]);
        for r in &t.rows {
            let own = self.style(r.id);
            let mut high = own.height.of(h).unwrap_or(0.0);
            let base = r.cells.clone().filter(|n| on_base(&t.cells[*n])).map(|n| base_of(&cells[n].0)).fold(0.0, f32::max);
            for n in r.cells.clone().filter(|n| t.cells[*n].rows == 1) {
                let f = &cells[n].0;
                high = high.max(if on_base(&t.cells[n]) { base - base_of(f) + f.h } else { f.h });
            }
            heights.push(high);
            bases.push(base);
        }
        let mut long: Vec<usize> = (0..t.cells.len()).filter(|n| t.cells[*n].rows > 1).collect();
        long.sort_by_key(|n| t.cells[*n].rows);
        for n in long {
            let c = &t.cells[n];
            let rows = c.row..c.row + c.rows;
            let have: f32 = heights[rows.clone()].iter().sum::<f32>() + t.gap.1 * (c.rows - 1) as f32;
            let add = cells[n].0.h - have;
            if add > 0.0 {
                // To the rows that have no height of their own, by how high they are.
                let open: Vec<usize> = rows.clone().filter(|r| self.style(t.rows[*r].id).height.of(h).is_none() && heights[*r] > 0.0).collect();
                let sum: f32 = open.iter().map(|r| heights[*r]).sum();
                if sum > 0.0 {
                    open.iter().for_each(|r| heights[*r] += add * heights[*r] / sum);
                } else {
                    heights[rows.end - 1] += add;
                }
            }
        }
        let gaps = if t.rows.is_empty() { 0.0 } else { t.gap.1 * (t.rows.len() + 1) as f32 };
        let sum: f32 = heights.iter().sum();
        if let Some(add) = h.map(|h| h - sum - gaps).filter(|a| *a > 0.0 && !heights.is_empty()) {
            // First to the rows that neither have a height nor hold a cell with one.
            let free = |r: &usize| self.style(t.rows[*r].id).height.is_auto() && heights[*r] > 0.0 && t.rows[*r].cells.clone().all(|n| t.cells[n].rows > 1 || self.style(t.cells[n].id).height.is_auto());
            let mut open: Vec<usize> = (0..heights.len()).filter(free).collect();
            if open.is_empty() {
                open = (0..heights.len()).collect();
            }
            let (n, sum) = (open.len() as f32, open.iter().map(|r| heights[*r]).sum::<f32>());
            open.into_iter().for_each(|r| heights[r] += add * if sum > 0.0 { heights[r] / sum } else { 1.0 / n });
        }

        // A column that is folded away takes no room, and no gap. Its cells are not seen.
        let mut folded = vec![false; count];
        for c in t.cols.iter().filter(|c| self.style(c.0).visibility == Visibility::Collapse) {
            folded[c.1..c.1 + c.2].fill(true);
        }
        let folds = folded.contains(&true);
        if folds {
            let mut x = t.gap.0;
            for n in 0..count {
                lefts[n] = x;
                if folded[n] {
                    whole -= widths[n] + t.gap.0;
                    widths[n] = 0.0;
                } else {
                    x += widths[n] + t.gap.0;
                }
            }
            for (c, f) in t.cells.iter().zip(&mut cells) {
                let seen = (c.col..c.col + c.cols).filter(|n| !folded[*n]).count();
                f.0.w = widths[c.col..c.col + c.cols].iter().sum::<f32>() + t.gap.0 * seen.saturating_sub(1) as f32;
            }
        }
        // A row that is folded away takes no room, and no gap.
        let gone = |r: &crate::table::Row| self.style(r.id).visibility == Visibility::Collapse;
        let mut tops = Vec::with_capacity(heights.len());
        let mut y = t.gap.1;
        for (h, r) in heights.iter_mut().zip(&t.rows) {
            tops.push(y);
            if gone(r) {
                *h = 0.0;
            } else {
                y += *h + t.gap.1;
            }
        }
        let bottom = if t.rows.is_empty() { h.unwrap_or(0.0) } else { y };
        let rtl = s.is_rtl();
        let place = |x: f32, w: f32| if rtl { whole - x - w } else { x };
        for &(b, first, n) in t.cols.iter().filter(|c| c.2 > 0) {
            let mut f = Frag::new(b, Piece::Box);
            f.w = widths[first..first + n].iter().sum::<f32>() + t.gap.0 * (n - 1) as f32;
            (f.x, f.y, f.h) = (place(lefts[first], f.w), t.gap.1, (bottom - 2.0 * t.gap.1).max(0.0));
            inside.children.push(f);
        }
        let line = (t.gap.0, (whole - 2.0 * t.gap.0).max(0.0));
        let mut group: Option<Frag> = None;
        for (n, r) in t.rows.iter().enumerate() {
            if group.as_ref().map(|g| g.id) != r.group {
                inside.children.extend(group.take());
                if let Some(g) = r.group {
                    let mut f = Frag::new(g, Piece::Box);
                    (f.x, f.y, f.w) = (line.0, tops[n], line.1);
                    self.relative(&mut f, &Space::new(w, h));
                    group = Some(f);
                }
            }
            let (gx, gy) = group.as_ref().map_or((0.0, 0.0), |g| (g.x, g.y));
            let mut row = Frag::new(r.id, Piece::Box);
            (row.x, row.y, row.w, row.h) = (line.0 - gx, tops[n] - gy, line.1, heights[n]);
            row.base = Some(bases[n]).filter(|b| *b > 0.0);
            for k in r.cells.clone() {
                let c = &t.cells[k];
                if folds && folded[c.col..c.col + c.cols].iter().all(|f| *f) {
                    continue;
                }
                let (mut f, mut own) = std::mem::replace(&mut cells[k], (Frag::new(c.id, Piece::Line), Out::new()));
                let high: f32 = heights[c.row..c.row + c.rows].iter().sum::<f32>() + t.gap.1 * (c.rows - 1) as f32;
                let free = high - f.h;
                let down = match self.style(c.id).vertical_align {
                    VerticalAlign::Top => 0.0,
                    VerticalAlign::Middle => free / 2.0,
                    VerticalAlign::Bottom => free,
                    _ => bases[n] - base_of(&f),
                };
                let down = down.max(0.0);
                f.children.iter_mut().filter(|c| !self.style(c.id).is_placed()).for_each(|c| c.y += down);
                f.base = f.base.map(|b| b + down);
                f.h = high;
                f.x = place(lefts[c.col], f.w) - line.0;
                crate::shift(&mut own, 0, line.0 + f.x, tops[n] + down);
                out.extend(own);
                row.children.push(f);
            }
            self.relative(&mut row, &Space::new(w, h));
            if n == 0 {
                inside.base = row.children.iter().filter_map(|f| f.base).reduce(f32::min).map(|b| b.max(bases[0]) + tops[0]);
            }
            match &mut group {
                Some(g) => {
                    g.h = tops[n] + heights[n] - g.y;
                    g.children.push(row);
                }
                None => inside.children.push(row),
            }
        }
        inside.children.extend(group);
        out.extend(t.placed.iter().map(|b| Placed::new(*b, 0.0, 0.0, w)));
        inside.h = bottom;
        inside.last = inside.base;
        inside.w = (whole > w + 0.01 || folds).then_some(whole);
        inside
    }
}

/// Make the columns that a cell spans large enough for it.
fn grow(columns: &mut [Column], want: f32, get: impl Fn(&Column) -> f32, set: impl Fn(&mut Column, f32)) {
    let have: f32 = columns.iter().map(&get).sum();
    let add = want - have;
    if add <= 0.0 {
        return;
    }
    // A column that is a part of the table takes that part of the cell, and the others share the rest.
    let parts: f32 = columns.iter().map(|c| c.part).sum();
    if parts > 0.0 && columns.iter().any(|c| c.part == 0.0) {
        let rest: f32 = columns.iter().filter(|c| c.part == 0.0).map(&get).sum();
        let left = ((1.0 - parts).max(0.0) * want).max(rest);
        let scale = (want - left).max(0.0) / parts;
        let others = columns.iter().filter(|c| c.part == 0.0).count() as f32;
        for c in columns.iter_mut() {
            let own = if c.part > 0.0 { c.part * scale } else if rest > 0.0 { get(c) * left / rest } else { left / others };
            if own > get(c) {
                set(c, own);
            }
        }
        let have: f32 = columns.iter().map(&get).sum();
        if have + 0.01 >= want {
            return;
        }
        return grow_by(columns, want - have, get, set);
    }
    if parts > 0.0 {
        // Each takes its part, but for those that are wider already.
        let mut wide = vec![false; columns.len()];
        loop {
            let of = |is: bool, f: &dyn Fn(&Column) -> f32| columns.iter().zip(&wide).filter(|c| *c.1 == is).map(|c| f(c.0)).sum::<f32>();
            let scale = (want - of(true, &get)) / of(false, &|c| c.part);
            let more: Vec<usize> = (0..columns.len()).filter(|n| !wide[*n] && get(&columns[*n]) > columns[*n].part * scale).collect();
            if more.is_empty() {
                columns.iter_mut().zip(&wide).filter(|c| !*c.1).for_each(|(c, _)| set(c, c.part * scale));
                return;
            }
            more.into_iter().for_each(|n| wide[n] = true);
        }
    }
    grow_by(columns, add, get, set)
}

fn grow_by(columns: &mut [Column], add: f32, get: impl Fn(&Column) -> f32, set: impl Fn(&mut Column, f32)) {
    // Columns without a width of their own grow first.
    let open = columns.iter().any(|c| !c.fixed && c.part == 0.0);
    let takes = |c: &Column| !open || !c.fixed && c.part == 0.0;
    let (sum, count) = columns.iter().filter(|c| takes(c)).fold((0.0, 0), |(s, n), c| (s + c.max, n + 1));
    for c in columns.iter_mut().filter(|c| takes(c)) {
        let part = if sum > 0.0 { c.max / sum } else { 1.0 / count as f32 };
        let own = get(c) + add * part;
        set(c, own);
    }
}

/// Share the width of a table out among its columns.
fn share(columns: &[Column], w: f32) -> Vec<f32> {
    let part = |c: &Column| (c.part * w).max(c.min);
    // Each way is larger than the one before, and the width is between two of them.
    let ways: [Vec<f32>; 4] = [
        columns.iter().map(|c| c.min).collect(),
        columns.iter().map(|c| if c.part > 0.0 { part(c) } else { c.min }).collect(),
        columns.iter().map(|c| if c.part > 0.0 { part(c) } else if c.fixed { c.max } else { c.min }).collect(),
        columns.iter().map(|c| if c.part > 0.0 { part(c) } else { c.max }).collect(),
    ];
    let sums = ways.each_ref().map(|w| w.iter().sum::<f32>());
    if w <= sums[0] {
        return ways[0].clone();
    }
    for n in 1..4 {
        if w <= sums[n] {
            let t = (w - sums[n - 1]) / (sums[n] - sums[n - 1]).max(1e-6);
            return ways[n - 1].iter().zip(&ways[n]).map(|(a, b)| a + (b - a) * t).collect();
        }
    }
    let mut out = ways[3].clone();
    let add = w - sums[3];
    let open = |c: &Column| !c.fixed && c.part == 0.0;
    let weigh = |f: &dyn Fn(&Column) -> f32| columns.iter().map(f).sum::<f32>();
    let by: Box<dyn Fn(&Column) -> f32> = if weigh(&|c| if open(c) { c.max } else { 0.0 }) > 0.0 {
        Box::new(move |c| if open(c) { c.max } else { 0.0 })
    } else if columns.iter().any(open) && columns.iter().all(|c| open(c) || c.max == 0.0) {
        Box::new(move |c| f32::from(u8::from(open(c))))
    } else if weigh(&|c| if c.fixed && c.part == 0.0 { c.max } else { 0.0 }) > 0.0 {
        Box::new(|c| if c.fixed && c.part == 0.0 { c.max } else { 0.0 })
    } else if weigh(&|c| c.part) > 0.0 {
        Box::new(|c| c.part)
    } else {
        Box::new(|_| 1.0)
    };
    let sum = weigh(&*by);
    out.iter_mut().zip(columns).for_each(|(w, c)| *w += add * by(c) / sum);
    out
}
/// The same for a table whose first row alone decides.
fn share_fixed(columns: &[Column], w: f32) -> Vec<f32> {
    let mut out: Vec<f32> = columns.iter().map(|c| if c.part > 0.0 { c.part * w + c.more } else if c.fixed || c.max > 0.0 { c.max } else { 0.0 }).collect();
    let free = w - out.iter().sum::<f32>();
    let open: Vec<usize> = (0..out.len()).filter(|n| out[*n] == 0.0).collect();
    if free > 0.0 && !out.is_empty() {
        if open.is_empty() {
            let sum: f32 = out.iter().sum();
            out.iter_mut().for_each(|o| *o += free * *o / sum);
        } else {
            open.iter().for_each(|n| out[*n] = free / open.len() as f32);
        }
    }
    out
}
