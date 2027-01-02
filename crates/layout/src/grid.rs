//! Boxes in rows and columns: CSS Grid Layout, sections 7, 8, and 11.

use crate::flex::spread;
use crate::tree::{BoxId, Kind};
use crate::{Frag, Inside, Layout, Out, Space};
use breener_css::style::*;
use breener_css::{Len, Style};
use std::collections::HashSet;
use std::rc::Rc;

/// The tracks of one axis that the page names, with its `repeat` written out.
struct Axis {
    tracks: Vec<Track>,
    names: Vec<Vec<Rc<str>>>,
    auto: Rc<[Track]>,
    /// The tracks that go away when nothing is in them.
    fits: std::ops::Range<usize>,
    /// How many tracks came before the first one that the page names.
    before: usize,
}
impl Axis {
    fn track(&self, n: usize) -> &Track {
        let len = self.auto.len();
        if n < self.before {
            return &self.auto[(len - (self.before - n) % len) % len];
        }
        let n = n - self.before;
        self.tracks.get(n).unwrap_or_else(|| &self.auto[(n - self.tracks.len()) % len])
    }
}

/// Where a box is asked to be: the first line, if it is known, and how many tracks it spans.
type Ask = (Option<i32>, i32);
struct Item {
    id: BoxId,
    row: usize,
    rows: usize,
    col: usize,
    cols: usize,
}
/// What a box asks of the tracks that it is in: at least, without a break too much, and at best.
struct Wish {
    first: usize,
    count: usize,
    auto: f32,
    min: f32,
    max: f32,
    /// What is left of it when its content has no size, if its least size is the automatic one. A box over more than one
    /// track of which one is flexible asks for no more than that.
    bare: Option<f32>,
}

/// Give so much to some tracks in equal parts, to each as much as MOST lets it have, and what is then left to those that
/// BEYOND lets have more. ALL has the most that any box gave to each.
fn share_out(mut add: f32, open: &[usize], most: &dyn Fn(usize) -> f32, beyond: &dyn Fn(usize) -> f32, all: &mut [f32]) {
    let mut own: Vec<(usize, f32)> = open.iter().map(|n| (*n, 0.0)).collect();
    for most in [most, beyond] {
        for _ in 0..open.len() + 1 {
            let free: Vec<usize> = (0..own.len()).filter(|k| own[*k].1 < most(own[*k].0) - 0.001).collect();
            if add <= 0.001 || free.is_empty() {
                break;
            }
            let each = add / free.len() as f32;
            for k in free {
                let (n, has) = own[k];
                let more = each.min(most(n) - has);
                own[k].1 += more;
                add -= more;
            }
        }
    }
    own.into_iter().for_each(|(n, v)| all[n] = all[n].max(v));
}

fn is_fixed(t: &TrackSize, w: Option<f32>) -> Option<f32> {
    match t {
        TrackSize::Len(l) => l.of(w).map(|n| n.max(0.0)),
        TrackSize::Fr(_) => None,
    }
}

impl Layout<'_> {
    fn axis(&self, s: &Style, columns: bool, room: Option<f32>, gap: f32) -> Axis {
        let t = if columns { &s.grid_columns } else { &s.grid_rows };
        let auto = if columns { s.grid_auto_columns.clone() } else { s.grid_auto_rows.clone() };
        let mut tracks = t.tracks.clone();
        let mut names = if t.names.is_empty() { vec![Vec::new()] } else { t.names.clone() };
        let mut fits = 0..0;
        if let Some((at, what, fit)) = &t.repeat {
            let size = |t: &Track| match t {
                Track::Size(min, max) => is_fixed(max, room).or(is_fixed(min, room)).unwrap_or(0.0).max(is_fixed(min, room).unwrap_or(0.0)),
                Track::Fit(l) => l.of(room).unwrap_or(0.0),
            };
            let others: f32 = tracks.iter().map(|t| size(t) + gap).sum();
            let one: f32 = what.tracks.iter().map(|t| size(t) + gap).sum();
            let times = room.map_or(1.0, |r| ((r + gap - others + 0.01) / one.max(1.0)).floor()).clamp(1.0, 500.0) as usize;
            let mut more = Vec::new();
            let mut more_names: Vec<Vec<Rc<str>>> = vec![std::mem::take(&mut names[*at])];
            for _ in 0..times {
                if let Some(last) = more_names.last_mut() {
                    last.extend(what.names[0].iter().cloned());
                }
                more.extend(what.tracks.iter().cloned());
                more_names.extend(what.names[1..].iter().cloned());
            }
            if *fit {
                fits = *at..*at + more.len();
            }
            if let (Some(last), Some(behind)) = (more_names.last_mut(), names.get_mut(*at + 1)) {
                last.append(behind);
            }
            tracks.splice(*at..*at, more);
            names.splice(*at..=*at + 1, more_names);
        }
        // The names of areas give names to the lines around them, and there are as many tracks as the picture has.
        let areas = &s.grid_areas;
        let count = if columns { areas.first().map_or(0, Vec::len) } else { areas.len() };
        names.resize(names.len().max(count + 1), Vec::new());
        let mut seen: HashSet<Rc<str>> = HashSet::new();
        for (r, row) in areas.iter().enumerate() {
            for (c, name) in row.iter().enumerate() {
                if &**name == "." || !seen.insert(name.clone()) {
                    continue;
                }
                let n = if columns { c } else { r };
                let end = if columns {
                    (c..row.len()).find(|k| row[*k] != *name).unwrap_or(row.len())
                } else {
                    (r..areas.len()).find(|k| areas[*k].get(c) != Some(name)).unwrap_or(areas.len())
                };
                names[n].push(format!("{name}-start").into());
                names[end].push(format!("{name}-end").into());
            }
        }
        for n in tracks.len()..count {
            let own = auto[(n - tracks.len()) % auto.len()].clone();
            tracks.push(own);
        }
        Axis { tracks, names, auto, fits, before: 0 }
    }

    fn ask(axis: &Axis, start: &GridLine, end: &GridLine) -> Ask {
        let count = axis.tracks.len() as i32;
        let line = |l: &GridLine, side: &str| match l {
            GridLine::At(n, None) => Some(if *n > 0 { n - 1 } else { count + 1 + n }),
            GridLine::At(n, Some(name)) => {
                let long = format!("{name}{side}");
                let has = |own: &str| axis.names.iter().enumerate().filter(|(_, l)| l.iter().any(|x| **x == *own)).map(|(n, _)| n as i32).collect::<Vec<i32>>();
                let mut found = has(&long);
                if found.is_empty() {
                    found = has(name);
                }
                let at = if *n > 0 { *n as usize - 1 } else { found.len().wrapping_sub(n.unsigned_abs() as usize) };
                Some(found.get(at).copied().unwrap_or(count))
            }
            _ => None,
        };
        let (a, b) = (line(start, "-start"), line(end, "-end"));
        let span = |l: &GridLine| if let GridLine::Span(n, _) = l { Some((*n).min(500)) } else { None };
        match (a, b) {
            (Some(a), Some(b)) if a == b => (Some(a), 1),
            (Some(a), Some(b)) => (Some(a.min(b)), (a - b).abs().min(1000)),
            (Some(a), None) => (Some(a), span(end).unwrap_or(1)),
            (None, Some(b)) => { let n = span(start).unwrap_or(1); (Some(b - n), n) }
            (None, None) => (None, span(start).or(span(end)).unwrap_or(1)),
        }
    }

    /// Give each box its tracks (section 8.5).
    fn place_items(&self, s: &Style, ids: &[BoxId], rows: &mut Axis, columns: &mut Axis) -> (Vec<Item>, usize, usize) {
        let by_column = s.grid_flow.columns;
        // From here on a line is a row, or a column if the boxes flow that way.
        let asks: Vec<(Ask, Ask)> = ids.iter().map(|id| {
            let l = &self.style(*id).grid_lines;
            let (r, c) = (Self::ask(rows, &l[0], &l[2]), Self::ask(columns, &l[1], &l[3]));
            if by_column { (c, r) } else { (r, c) }
        }).collect();
        let least = |f: fn(&(Ask, Ask)) -> Ask| asks.iter().filter_map(|a| f(a).0).min().unwrap_or(0).min(0);
        let (line_off, off) = (-least(|a| a.0), -least(|a| a.1));
        let named = (if by_column { rows.tracks.len() } else { columns.tracks.len() }) as i32;
        let across = asks.iter().map(|(_, c)| c.0.unwrap_or(0) + c.1).max().unwrap_or(1).max(named).max(1) + off;
        let mut taken: HashSet<(i32, i32)> = HashSet::new();
        let mut places: Vec<Option<(i32, i32)>> = vec![None; ids.len()];
        let free = |taken: &HashSet<(i32, i32)>, l: i32, c: i32, (ln, cn): (i32, i32)| (l..l + ln).all(|l| (c..c + cn).all(|c| !taken.contains(&(l, c))));
        let fill = |taken: &mut HashSet<(i32, i32)>, l: i32, c: i32, (ln, cn): (i32, i32)| (l..l + ln).for_each(|l| (c..c + cn).for_each(|c| { taken.insert((l, c)); }));
        for (n, (l, c)) in asks.iter().enumerate() {
            if let (Some(a), Some(b)) = (l.0, c.0) {
                places[n] = Some((a + line_off, b + off));
                fill(&mut taken, a + line_off, b + off, (l.1, c.1));
            }
        }
        for (n, (l, c)) in asks.iter().enumerate() {
            if let (Some(a), None) = (l.0, c.0) {
                let size = (l.1, c.1);
                let b = (0..).find(|b| free(&taken, a + line_off, *b, size)).unwrap_or(0);
                places[n] = Some((a + line_off, b));
                fill(&mut taken, a + line_off, b, size);
            }
        }
        let across = places.iter().zip(&asks).filter_map(|(p, a)| p.map(|p| p.1 + a.1.1)).max().unwrap_or(0).max(across);
        let (mut line, mut at) = (0i32, 0i32);
        for (n, (l, c)) in asks.iter().enumerate() {
            if l.0.is_some() {
                continue;
            }
            let size = (l.1, c.1);
            if s.grid_flow.dense {
                (line, at) = (0, 0);
            }
            match c.0 {
                Some(b) => {
                    let b = b + off;
                    if b < at {
                        line += 1;
                    }
                    at = b;
                    while !free(&taken, line, b, size) {
                        line += 1;
                    }
                }
                None => loop {
                    if at + size.1 > across {
                        (line, at) = (line + 1, 0);
                    }
                    if free(&taken, line, at, size) {
                        break;
                    }
                    at += 1;
                },
            }
            places[n] = Some((line, at));
            fill(&mut taken, line, at, size);
        }
        let items: Vec<Item> = ids.iter().zip(places).zip(&asks).map(|((id, p), (l, c))| {
            let (line, at) = p.unwrap_or((0, 0));
            let (a, b) = ((line.max(0) as usize, l.1.max(1) as usize), (at.max(0) as usize, c.1.max(1) as usize));
            let (r, c) = if by_column { (b, a) } else { (a, b) };
            Item { id: *id, row: r.0, rows: r.1, col: c.0, cols: c.1 }
        }).collect();
        (rows.before, columns.before) = if by_column { (off as usize, line_off as usize) } else { (line_off as usize, off as usize) };
        let count = |a: &Axis, most: usize| most.max(a.tracks.len() + a.before);
        let (r, c) = (count(rows, items.iter().map(|i| i.row + i.rows).max().unwrap_or(0)), count(columns, items.iter().map(|i| i.col + i.cols).max().unwrap_or(0)));
        (items, r, c)
    }

    /// How wide or high each track is (section 11). ROOM is None when that hangs on the tracks.
    fn sizes(axis: &Axis, count: usize, room: Option<f32>, gap: f32, wishes: &[Wish], stretches: bool, least: bool) -> Vec<f32> {
        let gone = |n: usize| n >= axis.before && axis.fits.contains(&(n - axis.before)) && !wishes.iter().any(|w| w.first <= n && n < w.first + w.count);
        let mut base = vec![0.0f32; count];
        let mut limit = vec![f32::INFINITY; count];
        let flex: Vec<f32> = (0..count).map(|n| match axis.track(n) {
            Track::Size(_, TrackSize::Fr(f)) if !gone(n) => *f,
            _ => 0.0,
        }).collect();
        for n in 0..count {
            if gone(n) {
                limit[n] = 0.0;
                continue;
            }
            if let Track::Size(min, max) = axis.track(n) {
                base[n] = is_fixed(min, room).unwrap_or(0.0);
                limit[n] = is_fixed(max, room).unwrap_or(f32::INFINITY).max(base[n]);
            }
        }
        // How a track takes what its boxes ask for, for its least size and for its largest.
        enum Takes { No, Auto, Min, Max }
        let takes_min = |n: usize| match axis.track(n) {
            Track::Size(min, _) if is_fixed(min, room).is_some() => Takes::No,
            Track::Size(TrackSize::Len(Len::MinContent), _) => Takes::Min,
            Track::Size(TrackSize::Len(Len::MaxContent), _) => Takes::Max,
            _ => Takes::Auto,
        };
        // Boxes that go over as many tracks have their say together, those over few before those over many, and those over
        // one that takes a part of the room at the end (section 11.5).
        let flexes = |w: &Wish| (w.first..w.first + w.count).any(|n| flex[n] > 0.0);
        let mut order: Vec<(usize, &Wish)> = wishes.iter().map(|w| (if flexes(w) { usize::MAX } else { w.count }, w)).collect();
        order.sort_by_key(|o| o.0);
        let grow = |add: &[f32], to: &mut [f32]| add.iter().zip(to).for_each(|(a, t)| *t += a);
        let cap = |n: usize| if let Track::Fit(l) = axis.track(n) { l.of(room).unwrap_or(f32::INFINITY) } else { f32::INFINITY };
        for group in order.chunk_by(|a, b| a.0 == b.0) {
            let flexes = group[0].0 == usize::MAX;
            let mut more = vec![0.0f32; count];
            for (_, w) in group {
                let own = w.first..w.first + w.count;
                let gaps = gap * (w.count - 1) as f32;
                let open: Vec<usize> = own.clone().filter(|n| !matches!(takes_min(*n), Takes::No) && (!flexes || flex[*n] > 0.0)).collect();
                if open.is_empty() {
                    continue;
                }
                let fixed_max = own.clone().all(|n| limit[n].is_finite());
                let want = open.iter().map(|n| match takes_min(*n) {
                    Takes::Max => w.max,
                    Takes::Min => w.min,
                    _ if flexes && w.count > 1 && room.is_some() && w.bare.is_some() => w.bare.unwrap_or(0.0),
                    _ if fixed_max => w.auto.min(own.clone().map(|n| if matches!(axis.track(n), Track::Size(_, m) if is_fixed(m, room).is_some()) { limit[n] } else { f32::INFINITY }).sum::<f32>() + gaps),
                    _ => w.auto,
                }).fold(0.0, f32::max);
                let add = want - gaps - own.clone().map(|n| base[n]).sum::<f32>();
                if add > 0.0 && flexes {
                    let sum: f32 = open.iter().map(|n| flex[*n]).sum();
                    open.iter().for_each(|n| more[*n] = more[*n].max(add * flex[*n] / sum));
                } else if add > 0.0 {
                    // Up to what each may have at most, and then to those that take from what is in them.
                    let takes: Vec<usize> = open.iter().copied().filter(|n| matches!(axis.track(*n), Track::Fit(_)) || matches!(axis.track(*n), Track::Size(_, max) if is_fixed(max, room).is_none())).collect();
                    share_out(add, &open, &|n| (limit[n].min(cap(n).max(base[n])) - base[n]).max(0.0), &|n| if takes.is_empty() || takes.contains(&n) { f32::INFINITY } else { 0.0 }, &mut more);
                }
            }
            grow(&more, &mut base);
            for n in 0..count {
                if limit[n].is_finite() {
                    limit[n] = limit[n].max(base[n]);
                }
            }
            if flexes {
                continue;
            }
            // The largest sizes: what is still open becomes as large as the content likes. First what cannot be cut, to all of
            // them, and then the rest to those that take it.
            let mut free = vec![false; count];
            for all in [false, true] {
                let now: Vec<f32> = (0..count).map(|n| if limit[n].is_finite() { limit[n] } else { base[n] }).collect();
                let mut more = vec![0.0f32; count];
                let mut met = vec![false; count];
                for (_, w) in group {
                    let own = w.first..w.first + w.count;
                    let gaps = gap * (w.count - 1) as f32;
                    let open: Vec<usize> = own.clone().filter(|n| match axis.track(*n) {
                        Track::Size(_, TrackSize::Len(Len::MinContent)) => !all,
                        Track::Size(_, max) => is_fixed(max, room).is_none(),
                        Track::Fit(_) => true,
                    }).collect();
                    open.iter().for_each(|n| met[*n] = true);
                    let add = if all { w.max } else { w.min } - gaps - own.clone().map(|n| now[n]).sum::<f32>();
                    if add <= 0.0 || open.is_empty() {
                        continue;
                    }
                    let most = |n: usize| {
                        let room = if limit[n].is_infinite() || free[n] { f32::INFINITY } else { 0.0 };
                        if all { room.min((cap(n) - now[n]).max(0.0)) } else { room }
                    };
                    share_out(add, &open, &most, &|n| if all { (cap(n) - now[n]).max(0.0) } else { f32::INFINITY }, &mut more);
                }
                for n in (0..count).filter(|n| met[*n]) {
                    free[n] = limit[n].is_infinite();
                    limit[n] = now[n] + more[n];
                }
            }
        }
        for n in 0..count {
            if limit[n].is_infinite() {
                limit[n] = if flex[n] > 0.0 { f32::INFINITY } else { base[n] };
            }
        }
        if least {
            return base;
        }
        let gaps = gap * (0..count).filter(|n| !gone(*n)).count().saturating_sub(1) as f32;
        // Up to the largest sizes, all at the same pace.
        match room {
            None => (0..count).filter(|n| limit[*n].is_finite()).for_each(|n| base[n] = base[n].max(limit[n])),
            Some(room) => {
                let mut free = room - gaps - base.iter().sum::<f32>();
                for _ in 0..count + 4 {
                    if free <= 0.01 {
                        break;
                    }
                    let open: Vec<usize> = (0..count).filter(|n| flex[*n] == 0.0 && limit[*n] > base[*n] + 0.001).collect();
                    if open.is_empty() {
                        break;
                    }
                    let each = open.iter().map(|n| limit[*n] - base[*n]).fold(free / open.len() as f32, f32::min);
                    open.iter().for_each(|n| base[*n] += each);
                    free -= each * open.len() as f32;
                }
            }
        }
        if flex.iter().any(|f| *f > 0.0) {
            let unit = match room {
                Some(room) => {
                    // A track that needs more than its part keeps it, and the others share the rest.
                    let mut rigid: Vec<bool> = flex.iter().map(|f| *f == 0.0).collect();
                    loop {
                        let left = room - gaps - (0..count).filter(|n| rigid[*n]).map(|n| base[n]).sum::<f32>();
                        let sum: f32 = (0..count).filter(|n| !rigid[*n]).map(|n| flex[n]).sum();
                        let unit = (left / sum.max(1.0)).max(0.0);
                        let more: Vec<usize> = (0..count).filter(|n| !rigid[*n] && flex[*n] * unit < base[*n] - 0.001).collect();
                        if more.is_empty() {
                            break unit;
                        }
                        more.into_iter().for_each(|n| rigid[n] = true);
                    }
                }
                None => {
                    let own = (0..count).filter(|n| flex[*n] > 0.0).map(|n| base[n] / flex[n].max(1.0)).fold(0.0, f32::max);
                    wishes.iter().map(|w| {
                        let own = w.first..w.first + w.count;
                        let sum: f32 = own.clone().map(|n| flex[n]).sum();
                        let fixed: f32 = own.filter(|n| flex[*n] == 0.0).map(|n| base[n]).sum();
                        if sum > 0.0 { (w.max - fixed - gap * (w.count - 1) as f32) / sum.max(1.0) } else { 0.0 }
                    }).fold(own, f32::max)
                }
            };
            (0..count).filter(|n| flex[*n] > 0.0).for_each(|n| base[n] = base[n].max(unit * flex[n]));
        } else if let Some(room) = room.filter(|_| stretches) {
            let open: Vec<usize> = (0..count).filter(|n| !gone(*n) && matches!(axis.track(*n), Track::Size(_, TrackSize::Len(Len::Auto)))).collect();
            let free = room - gaps - base.iter().sum::<f32>();
            if free > 0.0 {
                open.iter().for_each(|n| base[*n] += free / open.len() as f32);
            }
        }
        base
    }

    fn across_wishes(&self, items: &[Item], room: Option<f32>) -> Vec<Wish> {
        items.iter().map(|i| {
            let s = self.style(i.id);
            let (min, max) = self.widths_with_margins(i.id);
            let clips = !matches!(self.tree[i.id].kind, Kind::Replaced(_)) && s.overflow.iter().any(|o| !matches!(o, Overflow::Visible | Overflow::Clip));
            let part = s.width.has_part() && room.is_some();
            let (border, padding) = self.edges(i.id, room.unwrap_or(0.0));
            let bare = border[1] + border[3] + padding[1] + padding[3] + s.margin[1].or_zero(0.0) + s.margin[3].or_zero(0.0);
            let auto = if clips && s.width.is_auto() && s.min_width.is_auto() { 0.0 } else { min };
            Wish { first: i.col, count: i.cols, auto, min, max: if part { max.max(min) } else { max }, bare: (s.width.is_auto() && s.min_width.is_auto()).then_some(bare) }
        }).collect()
    }

    pub(crate) fn grid_widths(&self, id: BoxId) -> (f32, f32) {
        let s = self.style(id);
        let (ids, _) = self.items(id);
        let gap = s.column_gap.of(None).unwrap_or(0.0);
        let (mut rows, mut columns) = (self.axis(s, false, None, 0.0), self.axis(s, true, None, gap));
        let (items, _, count) = self.place_items(s, &ids, &mut rows, &mut columns);
        let wishes = self.across_wishes(&items, None);
        let gaps = gap * count.saturating_sub(1) as f32;
        let min = Self::sizes(&columns, count, None, gap, &wishes, false, true).iter().sum::<f32>() + gaps;
        let max = Self::sizes(&columns, count, None, gap, &wishes, false, false).iter().sum::<f32>() + gaps;
        (min, max.max(min))
    }

    pub(crate) fn grid(&self, id: BoxId, w: f32, h: Option<f32>, outer: &Space, out: &mut Out) -> Inside {
        let grid_id = id;
        let s = self.style(id);
        let (ids, placed) = self.items(id);
        let (gap_y, gap_x) = (s.row_gap.of(Some(h.unwrap_or(0.0))).unwrap_or(0.0), s.column_gap.of(Some(w)).unwrap_or(0.0));
        let (mut rows, mut columns) = (self.axis(s, false, h, gap_y), self.axis(s, true, Some(w), gap_x));
        let (items, row_count, count) = self.place_items(s, &ids, &mut rows, &mut columns);
        let fills = |p: Place| matches!(p, Place::Normal | Place::Stretch);
        let widths = Self::sizes(&columns, count, Some(w), gap_x, &self.across_wishes(&items, Some(w)), fills(s.justify_content), false);
        let (lefts, _) = starts(&columns, &widths, gap_x, w, s.justify_content, s.is_rtl());
        let span = |starts: &[f32], sizes: &[f32], first: usize, n: usize| {
            let last = first + n - 1;
            (starts[first].min(starts[last]), (starts[last] + sizes[last]).max(starts[first] + sizes[first]))
        };

        let mut frags: Vec<(Frag, Out, Space)> = Vec::new();
        let mut wishes = Vec::new();
        for i in &items {
            let own = self.style(i.id);
            let (x0, x1) = span(&lefts, &widths, i.col, i.cols);
            let room = x1 - x0;
            let space = Space::shrink(room, None);
            let place = Self::place_of(own, s, false);
            let replaced = matches!(self.tree[i.id].kind, Kind::Replaced(_));
            let autos = own.margin[1].is_auto() || own.margin[3].is_auto();
            let (border, padding) = self.edges(i.id, room);
            let ax = border[1] + border[3] + padding[1] + padding[3];
            let margins = own.margin[1].or_zero(room) + own.margin[3].or_zero(room);
            let fills = !replaced || Self::told_to_stretch(own, s, false);
            let space = if place == Place::Stretch && own.width.is_auto() && !autos && fills && !(own.aspect_ratio.is_some() && !own.height.is_auto()) {
                Space { fixed: (Some(self.clamp_width(i.id, room - margins, &space, ax)), None), ..space }
            } else {
                space
            };
            let (f, o) = self.again(i.id, &space);
            let ay = border[0] + border[2] + padding[0] + padding[2];
            let high = f.h + own.margin[0].or_zero(room) + own.margin[2].or_zero(room);
            wishes.push(Wish { first: i.row, count: i.rows, auto: high, min: high, max: high, bare: (own.height.is_auto() && own.min_height.is_auto()).then_some(ay + high - f.h) });
            frags.push((f, o, space));
        }
        let heights = Self::sizes(&rows, row_count, h, gap_y, &wishes, fills(s.align_content), false);
        let sum = heights.iter().sum::<f32>() + gap_y * row_count.saturating_sub(1) as f32;
        // Without a height the rows make it, and then share out what the least height adds.
        let (border, padding) = self.edges(id, outer.w);
        let around = border[0] + border[2] + padding[0] + padding[2];
        let least = Self::outer(s, s.min_height.of(outer.h), around).map_or(0.0, |n| n - around);
        let part = |t: &Track| match t {
            Track::Size(a, b) => [a, b].iter().any(|t| matches!(t, TrackSize::Len(l) if l.has_part())),
            Track::Fit(l) => l.has_part(),
        };
        let whole = h.unwrap_or(sum.max(least));
        let (heights, gap_y) = if h.is_none() && (least > sum || s.row_gap.has_part() || (0..row_count).any(|n| part(rows.track(n)))) {
            let gap_y = s.row_gap.of(Some(whole)).unwrap_or(0.0);
            (Self::sizes(&rows, row_count, Some(whole), gap_y, &wishes, fills(s.align_content), false), gap_y)
        } else {
            (heights, gap_y)
        };
        let (tops, _) = starts(&rows, &heights, gap_y, whole, s.align_content, false);
        let mut inside = Inside::default();
        for (i, (mut f, mut o, space)) in items.iter().zip(frags) {
            let own = self.style(i.id);
            let ((x0, x1), (y0, y1)) = (span(&lefts, &widths, i.col, i.cols), span(&tops, &heights, i.row, i.rows));
            let m = |n: usize| own.margin[n].or_zero(x1 - x0);
            let auto = |n: usize| own.margin[n].is_auto();
            let replaced = matches!(self.tree[i.id].kind, Kind::Replaced(_));
            let room = y1 - y0 - m(0) - m(2);
            let place = Self::place_of(own, s, true);
            let space = Space { h: Some(y1 - y0), ..space };
            let (border, padding) = self.edges(i.id, x1 - x0);
            let ay = border[0] + border[2] + padding[0] + padding[2];
            if place == Place::Stretch && own.height.is_auto() && !auto(0) && !auto(2) && !replaced && own.aspect_ratio.is_none() {
                let want = self.clamp_height(i.id, room, &space, ay);
                self.stretch(&mut f, &mut o, &space, want);
            } else if replaced && own.height.is_auto() && !auto(0) && !auto(2) && Self::told_to_stretch(own, s, true) {
                let want = self.clamp_height(i.id, room, &space, ay);
                (f, o) = self.again(i.id, &Space { fixed: (space.fixed.0, Some(want)), ..space });
            } else if own.height.has_part() || own.max_height.has_part() {
                (f, o) = self.again(i.id, &space);
            }
            let over = |place: Place, free: f32, before: bool, after: bool, rtl: bool| match (before, after) {
                (true, true) => (free / 2.0).max(0.0),
                (true, false) => free.max(0.0),
                (false, true) => 0.0,
                _ => match place.with(free) {
                    Place::Center => free / 2.0,
                    Place::Right => free,
                    Place::Left => 0.0,
                    Place::End | Place::FlexEnd | Place::SelfEnd | Place::LastBaseline => if rtl { 0.0 } else { free },
                    _ => if rtl { free } else { 0.0 },
                },
            };
            f.x = x0 + m(3) + over(Self::place_of(own, s, false), x1 - x0 - m(1) - m(3) - f.w, auto(3), auto(1), s.is_rtl());
            f.y = y0 + m(0) + over(place, room - f.h, auto(0), auto(2), false);
            crate::shift(&mut o, 0, f.x, f.y);
            out.extend(o);
            inside.base = inside.base.or(f.base.map(|b| b + f.y));
            inside.last = f.last.map(|b| b + f.y).or(inside.last);
            inside.children.push(f);
        }
        // A line counts from the first track that the page names, and one that does not exist is none.
        let edge = |axis: &Axis, starts: &[f32], sizes: &[f32], line: Option<i32>, end: bool| {
            let n = usize::try_from(line? + axis.before as i32).ok()?;
            let (before, after) = (n.checked_sub(1).filter(|n| *n < starts.len()), Some(n).filter(|n| *n < starts.len()));
            let n = if end { before.or(after)? } else { after.or(before)? };
            let low = (if end { before } else { after }).is_some() != end;
            Some((starts[n], sizes[n], low))
        };
        for id in placed {
            let l = &self.style(id).grid_lines;
            let of = |axis: &Axis, starts: &[f32], sizes: &[f32], a: &GridLine, b: &GridLine, rtl: bool| {
                let known = |l: &GridLine| matches!(l, GridLine::At(..));
                if !known(a) && !known(b) {
                    return (None, None);
                }
                let (first, n) = Self::ask(axis, a, b);
                let spans = |l: &GridLine| matches!(l, GridLine::Span(..));
                let first_line = first.filter(|_| known(a) || spans(a));
                let last_line = first.map(|f| f + n).filter(|_| known(b) || spans(b));
                let at = |e: Option<(f32, f32, bool)>| e.map(|(x, w, low)| if low != rtl { x } else { x + w });
                let (x, y) = (at(edge(axis, starts, sizes, first_line, false)), at(edge(axis, starts, sizes, last_line, true)));
                if rtl { (y, x) } else { (x, y) }
            };
            let (left, right) = of(&columns, &lefts, &widths, &l[1], &l[3], s.is_rtl());
            let (top, bottom) = of(&rows, &tops, &heights, &l[0], &l[2], false);
            out.push(self.placed_in(id, s, w, whole, Some((grid_id, [left, right, top, bottom]))));
        }
        inside.h = if h.is_some() { sum } else { whole };
        inside
    }
}

/// Where each track starts.
fn starts(axis: &Axis, sizes: &[f32], gap: f32, room: f32, place: Place, rtl: bool) -> (Vec<f32>, f32) {
    let gone = |n: usize| sizes[n] == 0.0 && n >= axis.before && axis.fits.contains(&(n - axis.before));
    let count = (0..sizes.len()).filter(|n| !gone(*n)).count();
    let used = sizes.iter().sum::<f32>() + gap * count.saturating_sub(1) as f32;
    let (first, between) = spread(place, room - used, count.max(1), false);
    let mut x = first;
    let mut out = Vec::with_capacity(sizes.len());
    for (n, size) in sizes.iter().enumerate() {
        out.push(if rtl { room - x - size } else { x });
        if !gone(n) {
            x += size + gap + between;
        }
    }
    (out, used)
}
