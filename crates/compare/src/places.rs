//! Two lists of where the elements of a page stand, side by side: how much is in another place, and which element is the
//! reason for that.
//!
//! One wrong margin moves all that comes behind it. So an element is a *cause* only if nothing explains what is wrong with
//! it: not the box around it, not its neighbors, and not what is in it. Widths come from outside, but for boxes that are
//! as wide as what they hold. Heights come from inside, but for boxes that are as high as their neighbors. An element
//! that has moved exactly as far as an edge of the box around it or of a neighbor was merely moved.

pub type Rect = [f64; 4];

/// What is not seen: less than that is how somebody rounds.
pub const NEAR: f64 = 1.0;

#[derive(Clone, Debug, Default)]
pub struct Element {
    pub name: String,
    pub parent: usize,
    /// Which of its parent's elements it is.
    pub at: u32,
    pub kids: Vec<usize>,
    pub place: Option<Rect>,
    pub lines: Vec<Rect>,
    /// What only the others tell.
    pub display: String,
    pub position: String,
    pub float: String,
    /// Text that does not fit ends with dots here. The others say where all of it would be, and we where the rest is.
    pub cut: bool,
}

fn with(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
}
/// The pieces of one line become one. Each browser cuts a line in other places.
fn lines(mut all: Vec<Rect>) -> Vec<Rect> {
    all.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    let mut out: Vec<Rect> = Vec::new();
    for r in all {
        match out.last_mut() {
            Some(l) if (l[1] + l[3] - r[1]).min(r[3]) > r[3].min(l[3]) / 2.0 => *l = with(*l, r),
            _ => out.push(r),
        }
    }
    out
}

pub fn read(text: &str) -> Vec<Element> {
    let mut all: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for line in text.lines() {
        let (places, looks) = line.split_once(';').unwrap_or((line, ""));
        let mut words = places.split(' ');
        let (Some(depth), Some(name)) = (words.next().and_then(|d| d.parse::<usize>().ok()), words.next()) else { continue };
        open.truncate(depth);
        let n = all.len();
        let parent = open.last().copied().unwrap_or(n);
        let numbers: Vec<f64> = words.filter_map(|w| w.parse().ok()).collect();
        let mut rects = numbers.chunks_exact(4).map(|r| [r[0], r[1], r[2], r[3]]);
        // What is no pixel wide is not seen: the place where an empty element in a line would be.
        let place = rects.next().filter(|r| r[2] > 0.0);
        let mut looks = looks.split(',').map(str::to_owned);
        let mut look = || looks.next().unwrap_or_default();
        let at = if parent == n { 0 } else { all[parent].kids.len() as u32 };
        all.push(Element { name: name.to_owned(), parent, at, kids: Vec::new(), place, lines: lines(rects.collect()), display: look(), position: look(), float: look(), cut: look() == "cut" });
        if parent != n {
            all[parent].kids.push(n);
        }
        open.push(n);
    }
    all
}
/// Take the lines of text away that some of these lists have no honest places for.
pub fn uncut(lists: &mut [Vec<Element>]) {
    let Some((first, others)) = lists.split_first_mut() else { return };
    for o in others {
        for (n, at) in pairs(first, o).into_iter().enumerate() {
            if let Some(at) = at.filter(|at| o[*at].cut) {
                first[n].lines.clear();
                first[n].cut = true;
                o[at].lines.clear();
            }
        }
    }
}
/// The way to an element from the root.
pub fn path(all: &[Element], mut n: usize) -> Vec<u32> {
    let mut out = Vec::new();
    while all[n].parent != n {
        out.push(all[n].at);
        n = all[n].parent;
    }
    out.reverse();
    out
}

/// For each element of A the one of B that is the same.
pub fn pairs(a: &[Element], b: &[Element]) -> Vec<Option<usize>> {
    let mut out = vec![None; a.len()];
    let mut left = Vec::new();
    if !a.is_empty() && !b.is_empty() {
        left.push((0, 0));
    }
    while let Some((x, y)) = left.pop() {
        out[x] = Some(y);
        let mut next = 0;
        for &k in &a[x].kids {
            // One that only one of them has is stepped over.
            let found = b[y].kids.iter().enumerate().skip(next).take(8).find(|(_, o)| b[**o].name == a[k].name);
            if let Some((at, &o)) = found {
                left.push((k, o));
                next = at + 1;
            }
        }
    }
    out
}

/// How many things there are, which are boxes and lines of text, and how many of them are not where they should be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Off {
    pub all: usize,
    pub off: usize,
    /// Those of them that are wrong by themselves: of another size, or in another place beside what is around them. One
    /// margin at the top of a page moves all of it, and the page is still the same but for this margin.
    pub own: usize,
}
impl Off {
    fn part(self, of: usize) -> f64 {
        if self.all == 0 { 0.0 } else { of as f64 * 100.0 / self.all as f64 }
    }
    pub fn share(self) -> f64 {
        self.part(self.off)
    }
    pub fn own_share(self) -> f64 {
        self.part(self.own)
    }
}
fn same(a: Rect, b: Rect) -> bool {
    (a[0] - b[0]).abs() <= NEAR && (a[1] - b[1]).abs() <= NEAR && (a[0] + a[2] - b[0] - b[2]).abs() <= NEAR && (a[1] + a[3] - b[1] - b[3]).abs() <= NEAR
}
/// For each element of A, how many of its things there are, and how many are off.
pub fn off(a: &[Element], b: &[Element], pairs: &[Option<usize>]) -> Vec<Off> {
    let moved: Vec<Option<Moved>> = a.iter().zip(pairs).map(|(e, p)| {
        let (x, y) = (e.place?, b[(*p)?].place?);
        Some([x[0] - y[0], x[1] - y[1], x[0] + x[2] - y[0] - y[2], x[1] + x[3] - y[1] - y[3]])
    }).collect();
    let as_far = |m: f64, by: Moved, edge: usize| (m - by[edge]).abs() <= NEAR || (m - by[edge + 2]).abs() <= NEAR;
    a.iter().zip(pairs).enumerate().map(|(n, (e, p))| {
        let none = Element::default();
        let o = p.map_or(&none, |p| &b[p]);
        let mut sum = Off::default();
        match (e.place, o.place) {
            (None, None) => {}
            (Some(x), Some(y)) => {
                let m = moved[n].unwrap_or_default();
                let size = (x[2] - y[2]).abs() > NEAR || (x[3] - y[3]).abs() > NEAR;
                // Beside the box around it, and the last two before it.
                let before = a[e.parent].kids.iter().take(e.at as usize).rev().filter_map(|k| moved[*k]).take(2);
                let mut by: Vec<Moved> = moved[e.parent].into_iter().chain(before).collect();
                if by.is_empty() {
                    by.push([0.0; 4]);
                }
                let up = p.map_or("", |p| &*b[b[p].parent].display);
                let beside = ["flex", "grid", "table"].iter().any(|d| up.contains(d)) || matches!(&*o.position, "absolute" | "fixed");
                // What is in a box begins at its top. Only some boxes put it at their bottom.
                let moved_by = |edge: usize| by.iter().enumerate().any(|(n, b)| if n == 0 && edge == 1 && !beside { (m[1] - b[1]).abs() <= NEAR } else { as_far(m[edge], *b, edge) });
                sum = Off { all: 1, off: usize::from(!same(x, y)), own: usize::from(size || !moved_by(0) || !moved_by(1)) };
            }
            _ => sum = Off { all: 1, off: 1, own: 1 },
        }
        let most = e.lines.len().max(o.lines.len());
        sum.all += most;
        sum.off += most - e.lines.iter().zip(&o.lines).filter(|(x, y)| same(**x, **y)).count();
        let m = moved[n].unwrap_or_default();
        let here = |r: Rect| [r[0] - m[0], r[1] - m[1], r[2], r[3]];
        sum.own += most - e.lines.iter().zip(&o.lines).filter(|(x, y)| same(here(**x), **y)).count();
        sum
    }).collect()
}
pub fn sum(all: &[Off]) -> Off {
    all.iter().fold(Off::default(), |s, o| Off { all: s.all + o.all, off: s.off + o.off, own: s.own + o.own })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Kind {
    /// It has a box in one of them only.
    Box,
    Width,
    Height,
    /// Where it stands from the left, or from the top.
    Across,
    Down,
    /// Another number of lines.
    Lines,
    TextWidth,
    TextHeight,
    /// How far the lines are from each other, or from the edge of their box.
    Pitch,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Width => "width",
            Self::Height => "height",
            Self::Across => "place across",
            Self::Down => "place down",
            Self::Lines => "number of lines",
            Self::TextWidth => "width of text",
            Self::TextHeight => "height of text",
            Self::Pitch => "place of lines",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cause {
    /// Its place in the list of A.
    pub element: usize,
    pub kind: Kind,
    /// What A has, and what B has.
    pub is: f64,
    pub should: f64,
}

/// How far the four edges of an element are from where they should be: left, top, right, and bottom.
type Moved = [f64; 4];

struct Search<'a> {
    a: &'a [Element],
    b: &'a [Element],
    pairs: &'a [Option<usize>],
    out: Vec<Cause>,
}
impl Search<'_> {
    fn moved(&self, n: usize) -> Option<Moved> {
        let (x, y) = (self.a[n].place?, self.b[self.pairs[n]?].place?);
        Some([x[0] - y[0], x[1] - y[1], x[0] + x[2] - y[0] - y[2], x[1] + x[3] - y[1] - y[3]])
    }
    fn say(&mut self, element: usize, kind: Kind, is: f64, should: f64) -> bool {
        self.out.push(Cause { element, kind, is, should });
        true
    }
    fn of(&self, n: usize) -> Option<&Element> {
        self.pairs[n].map(|p| &self.b[p])
    }
    /// Whether a box is as wide as what is in it.
    fn shrinks(&self, n: usize) -> bool {
        let Some(e) = self.of(n) else { return false };
        let around = self.of(self.a[n].parent).map_or("", |p| &p.display);
        e.float != "none" || e.position == "absolute" || e.position == "fixed" || e.display.contains("inline") || e.display.contains("table") || around.contains("flex") || around.contains("grid")
    }

    /// Look for causes in an element. Whether there is one in it or it is one.
    fn visit(&mut self, n: usize) -> bool {
        let Some(o) = self.pairs[n].map(|p| &self.b[p]) else { return false };
        let e = &self.a[n];
        let (Some(own), Some(other)) = (e.place, o.place) else {
            if e.place.is_some() != o.place.is_some() {
                let has = |p: Option<Rect>| f64::from(u8::from(p.is_some()));
                return self.say(n, Kind::Box, has(e.place), has(o.place));
            }
            return self.inside(n, [0.0; 4]);
        };
        let moved = self.moved(n).unwrap_or_default();
        if (own[2] - other[2]).abs() > NEAR {
            // It may hold something that is too wide. What the width does to the lines is no news.
            if self.shrinks(n) && self.wide(n) {
                return true;
            }
            return self.say(n, Kind::Width, own[2], other[2]);
        }
        let mut found = self.inside(n, moved);
        found |= self.text(n, found);
        found
    }

    /// Something in an element that is as wide as its content has a width of its own that is wrong.
    fn wide(&mut self, n: usize) -> bool {
        let (e, o) = (&self.a[n], &self.b[self.pairs[n].unwrap_or(0)]);
        if e.lines.len() == o.lines.len() {
            if let Some((x, y)) = e.lines.iter().zip(&o.lines).find(|(x, y)| (x[2] - y[2]).abs() > NEAR) {
                // A line with something between its words is as wide as that is.
                let (x, y) = (x[2], y[2]);
                if !e.kids.iter().any(|&k| self.wrong_width(k)) {
                    return self.say(n, Kind::TextWidth, x, y);
                }
            }
        }
        for k in e.kids.clone() {
            if self.pairs[k].is_some() && self.a[k].place.is_some() != self.of(k).is_some_and(|o| o.place.is_some()) || self.wrong_width(k) {
                return self.visit(k);
            }
        }
        false
    }
    fn wrong_width(&self, n: usize) -> bool {
        matches!((self.a[n].place, self.of(n).and_then(|o| o.place)), (Some(x), Some(y)) if (x[2] - y[2]).abs() > NEAR)
    }

    /// The lines of its own text, in a box of the right width.
    fn text(&mut self, n: usize, found: bool) -> bool {
        let (e, o) = (&self.a[n], &self.b[self.pairs[n].unwrap_or(0)]);
        let (Some(own), Some(other)) = (e.place, o.place) else { return false };
        if e.lines.len() != o.lines.len() {
            return !found && self.say(n, Kind::Lines, e.lines.len() as f64, o.lines.len() as f64);
        }
        for (x, y) in e.lines.iter().zip(&o.lines) {
            if (x[3] - y[3]).abs() > NEAR {
                return self.say(n, Kind::TextHeight, x[3], y[3]);
            }
            if found {
                continue;
            }
            if (x[2] - y[2]).abs() > NEAR {
                return self.say(n, Kind::TextWidth, x[2], y[2]);
            }
            if (x[0] - own[0] - y[0] + other[0]).abs() > NEAR {
                return self.say(n, Kind::Across, x[0] - own[0], y[0] - other[0]);
            }
            if (x[1] - own[1] - y[1] + other[1]).abs() > NEAR {
                return self.say(n, Kind::Pitch, x[1] - own[1], y[1] - other[1]);
            }
        }
        false
    }

    /// The elements in an element, which has moved so far itself.
    fn inside(&mut self, n: usize, around: Moved) -> bool {
        let kids = self.a[n].kids.clone();
        let around_display = self.of(n).map_or(String::new(), |o| o.display.clone());
        let beside = ["flex", "grid", "table"].iter().any(|d| around_display.contains(d));
        let mut found = vec![false; kids.len()];
        // By what those before have moved, with the last ones at the end.
        let mut before: Vec<Moved> = Vec::new();
        let mut first_wide: Option<usize> = None;
        for (at, &k) in kids.iter().enumerate() {
            let wrong = self.wrong_width(k);
            if wrong && (first_wide.is_some() && (beside || self.shrinks(k)) || (around[2] - around[0]).abs() > NEAR) {
                // It got its width from a neighbor that has another one, or from the box around both.
            } else {
                found[at] = self.visit(k);
                if wrong {
                    first_wide = Some(at);
                }
            }
            let Some(m) = self.moved(k) else { continue };
            let o = self.of(k).cloned().unwrap_or_default();
            let placed = matches!(&*o.position, "absolute" | "fixed");
            let mut known: Vec<Moved> = before.iter().rev().take(8).copied().collect();
            known.push(around);
            if placed {
                let mut up = self.a[n].parent;
                for _ in 0..40 {
                    known.extend(self.moved(up));
                    if self.a[up].parent == up {
                        break;
                    }
                    up = self.a[up].parent;
                }
                known.push([0.0; 4]);
            }
            let middle = |low: f64, high: f64| (low + high) / 2.0;
            let explained = |edge: usize| {
                let own = [m[edge], middle(m[edge], m[edge + 2]), m[edge + 2]];
                // What is in a box begins at its top. Only some boxes put it at their bottom.
                if edge == 1 && !beside && !placed && (around[3] - around[1]).abs() > NEAR {
                    return own.iter().any(|v| (v - around[1]).abs() <= NEAR || before.iter().rev().take(8).any(|k| [k[1], k[3]].iter().any(|w| (v - w).abs() <= NEAR)));
                }
                own.iter().any(|v| known.iter().any(|k| [k[edge], k[edge + 2], middle(k[edge], k[edge + 2])].iter().any(|w| (v - w).abs() <= NEAR)))
            };
            let here = self.a[k].place.unwrap_or_default();
            let there = o.place.unwrap_or_default();
            // Words before it in the line, or boxes in it, have brought it here.
            let pushed = o.display.contains("inline") && self.out.last().is_some_and(|c| c.element == n || self.a[c.element].parent == n);
            if !found[at] && !wrong && !explained(0) && !pushed {
                found[at] = self.say(k, Kind::Across, here[0], there[0]);
            }
            if !found[at] && !explained(1) {
                found[at] = self.say(k, Kind::Down, here[1], there[1]);
            }
            before.push(m);
        }
        // Heights last: a box can be as high as a neighbor that comes later.
        let any = found.iter().any(|f| *f);
        for (at, &k) in kids.iter().enumerate() {
            let Some(m) = self.moved(k) else { continue };
            if found[at] || (m[3] - m[1]).abs() <= NEAR || any && beside || self.wrong_width(k) {
                continue;
            }
            if self.a[k].lines.len() == self.of(k).map_or(0, |o| o.lines.len()) || self.a[k].lines.is_empty() {
                let k = self.deepest(k);
                let (x, y) = (self.a[k].place.unwrap_or_default(), self.of(k).and_then(|o| o.place).unwrap_or_default());
                found[at] = self.say(k, Kind::Height, x[3], y[3]);
            }
        }
        found.iter().any(|f| *f)
    }
    /// The first of many small differences that only together make a large one.
    fn deepest(&self, mut n: usize) -> usize {
        loop {
            let next = self.a[n].kids.iter().copied().find(|&k| self.moved(k).is_some_and(|m| (m[3] - m[1]).abs() > 0.2));
            match next {
                Some(k) => n = k,
                None => return n,
            }
        }
    }
}

/// Why A is not as B, in the order of the document.
pub fn causes(a: &[Element], b: &[Element], pairs: &[Option<usize>]) -> Vec<Cause> {
    let mut s = Search { a, b, pairs, out: Vec::new() };
    if !a.is_empty() && !b.is_empty() {
        s.visit(0);
    }
    let mut out = s.out;
    out.sort_by_key(|c| c.element);
    out.dedup_by_key(|c| (c.element, c.kind));
    out
}

/// How many things are off from each cause to the next.
pub fn weigh(causes: &[Cause], off: &[Off]) -> Vec<usize> {
    let mut out = vec![0; causes.len()];
    for (n, o) in off.iter().enumerate() {
        let at = causes.partition_point(|c| c.element <= n);
        if let Some(w) = out.get_mut(at.saturating_sub(1)) {
            *w += o.off;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "0 html 0 0 800 300;block,static,none\n1 head\n1 body 8 8 784 260;block,static,none\n2 h1 8 8 784 40 8 10 200 36;block,static,none\n\
        2 div 8 60 784 80;block,static,none\n3 p 8 60 784 20 8 60 300 18;block,static,none\n3 p 8 90 784 50 8 90 780 18 8 110 200 18;block,static,none\n\
        2 p 8 150 784 20 8 150 100 18;block,static,none\n";

    fn found(a: &str) -> Vec<(String, Kind)> {
        let (a, b) = (read(a), read(PAGE));
        let p = pairs(&a, &b);
        causes(&a, &b, &p).iter().map(|c| (a[c.element].name.clone() + &format!("{:?}", path(&a, c.element)), c.kind)).collect()
    }

    #[test]
    fn a_page_beside_itself_has_no_cause() {
        assert_eq!(found(PAGE), []);
        let a = read(PAGE);
        assert_eq!(sum(&off(&a, &a, &pairs(&a, &a))), Off { all: 12, off: 0, own: 0 });
    }
    #[test]
    fn what_was_moved_is_no_cause() {
        // The second paragraph in the box has another margin, and all behind it goes down.
        let a = PAGE.replace("3 p 8 90 784 50 8 90 780 18 8 110 200 18", "3 p 8 93 784 50 8 93 780 18 8 113 200 18")
            .replace("2 div 8 60 784 80", "2 div 8 60 784 83").replace("2 p 8 150 784 20 8 150", "2 p 8 153 784 20 8 153")
            .replace("body 8 8 784 260", "body 8 8 784 263").replace("800 300", "800 303");
        assert_eq!(found(&a), [("p[1, 1, 1]".into(), Kind::Down)]);
        // Its box, all around that, and what comes behind are off: the paragraph, and what became higher by it, by themselves.
        let (a, b) = (read(&a), read(PAGE));
        assert_eq!(sum(&off(&a, &b, &pairs(&a, &b))), Off { all: 12, off: 8, own: 4 });
    }
    #[test]
    fn a_wider_text_is_the_cause() {
        let a = PAGE.replace("8 10 200 36", "8 10 210 36");
        assert_eq!(found(&a), [("h1[1, 0]".into(), Kind::TextWidth)]);
    }
}
