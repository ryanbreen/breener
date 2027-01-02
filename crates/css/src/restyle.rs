//! Which elements have to be asked again after something changed, and the styles of those. docs/design.md says more in
//! "One change costs one change".

use crate::cascade::{adjust, Cascade, Computed, Filter, Measure, Styles};
use crate::hints;
use crate::selector::{Comb, Matcher, Part, Pseudo, Seen, Selector};
use crate::sheet::{parse_inline, Block, Resolve};
use crate::style::*;
use breener_dom::{a, Atom, Change, Document, Kind, NodeId, Ns};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// An element itself, all that is shown in it, and that something in it has a mark.
pub const OWN: u8 = 1;
pub const TREE: u8 = 2;
pub const PATH: u8 = 4;

/// What was marked, by the places of the nodes.
#[derive(Default, Debug)]
pub struct Marks {
    bits: Vec<u8>,
    pub all: bool,
    any: bool,
}
impl Marks {
    pub fn of(&self, n: NodeId) -> u8 {
        if self.all { TREE } else { self.bits.get(n.index()).copied().unwrap_or(0) }
    }
    pub fn is_empty(&self) -> bool {
        !self.all && !self.any
    }
    pub fn everything() -> Self {
        Self { all: true, ..Self::default() }
    }
    /// Mark a node, and the way to it.
    pub fn add(&mut self, doc: &Document, n: NodeId, bit: u8) {
        if self.bits.len() < doc.places() {
            self.bits.resize(doc.places(), 0);
        }
        self.any = true;
        // The root of a shadow tree has no box and no style.
        let n = doc.shadow(n).map_or(n, |s| s.host);
        self.bits[n.index()] |= bit;
        let mut at = n;
        // What a slot does not show is still read by some that are around it, such as a list with options.
        while let Some(up) = doc.shown_parent(at).or_else(|| doc.parent(at)) {
            let own = &mut self.bits[up.index()];
            if *own & PATH != 0 {
                return;
            }
            *own |= PATH;
            at = up;
        }
    }
}

/// From an element with a changed feature to the ones whose style can be another one for it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Reach {
    Own,
    Below,
    /// The siblings that follow, and what is in them.
    Beside,
    /// Every sibling, and what is in them.
    Around,
    /// Out of a shadow tree, or into one.
    Host,
}
#[derive(Clone, Debug)]
struct Hit {
    entry: u32,
    reach: Reach,
    /// The feature is asked for inside `:has`, and so the element is somewhere above, or before something above.
    has: Option<bool>,
    /// What else the element must be.
    tag: Option<(Atom, Atom)>,
    name: Option<(bool, Rc<str>)>,
}
struct Nth {
    hit: Hit,
    last: bool,
    /// The one place that is asked for, when it is one.
    only: Option<i32>,
}
/// What the selectors of a page ask for, and where.
#[derive(Default)]
pub(crate) struct Index {
    classes: HashMap<String, Vec<Hit>>,
    ids: HashMap<String, Vec<Hit>>,
    attrs: HashMap<Atom, Vec<Hit>>,
    hover: Vec<Hit>,
    active: Vec<Hit>,
    focus: Vec<Hit>,
    target: Vec<Hit>,
    states: Vec<Hit>,
    langs: Vec<Hit>,
    empty: Vec<Hit>,
    nth: Vec<Nth>,
    next: Vec<Hit>,
    later: Vec<Hit>,
    has: Vec<Hit>,
    /// Whether places of siblings hang on what those are.
    counted: bool,
    /// Whether any rule looks from inside a shadow tree at its host.
    pub host: bool,
}

/// How a changed element in the part K of a selector hangs together with the elements that the selector is for.
fn reach_from(s: &Selector, k: usize) -> Reach {
    if s.parts.iter().any(|p| p.1 == Comb::Slot) {
        return Reach::Host;
    }
    match k.checked_sub(1).map(|n| s.parts[n].1) {
        None => Reach::Own,
        Some(Comb::Below | Comb::Child | Comb::Slot) => Reach::Below,
        Some(Comb::Next | Comb::Later) => Reach::Beside,
    }
}

impl Index {
    pub fn add(&mut self, entry: u32, s: &Selector) {
        self.host |= s.parts.iter().any(|p| p.1 == Comb::Slot);
        self.chain(entry, s, None, None, 0);
    }
    /// All features of a selector. OUTER is the reach of the one that this one stands in.
    fn chain(&mut self, entry: u32, s: &Selector, outer: Option<Reach>, has: Option<bool>, depth: u32) {
        let reach = |k: usize| match (outer, reach_from(s, k)) {
            (Some(o @ (Reach::Host | Reach::Around)), _) => o,
            (Some(o), Reach::Own) => o,
            (_, r) => r,
        };
        for (k, (parts, comb)) in s.parts.iter().enumerate() {
            let hit = |k: usize| {
                let parts = &s.parts[k].0;
                let tag = parts.iter().find_map(|p| if let Part::Tag(l, n) = p { Some((*l, *n)) } else { None });
                let name = parts.iter().find_map(|p| match p {
                    Part::Id(n) => Some((true, n.clone())),
                    Part::Class(n) => Some((false, n.clone())),
                    _ => None,
                });
                let (tag, name) = if has.is_some() || outer.is_some() { (None, None) } else { (tag, name) };
                Hit { entry, reach: reach(k), has, tag, name }
            };
            match comb {
                Comb::Next if k + 1 < s.parts.len() => self.next.push(hit(k)),
                Comb::Later if k + 1 < s.parts.len() => self.later.push(hit(k)),
                _ => {}
            }
            for p in parts {
                self.part(p, hit(k), depth);
            }
        }
    }
    fn part(&mut self, p: &Part, hit: Hit, depth: u32) {
        if depth > 20 {
            return;
        }
        match p {
            Part::Class(c) => self.classes.entry(c.to_ascii_lowercase()).or_default().push(hit),
            Part::Id(c) => self.ids.entry(c.to_ascii_lowercase()).or_default().push(hit),
            Part::Attr { lower, name, .. } => {
                if lower != name {
                    self.attrs.entry(*name).or_default().push(hit.clone());
                }
                self.attrs.entry(*lower).or_default().push(hit);
            }
            Part::Is(all, _) | Part::Not(all) => {
                for s in all.iter() {
                    self.chain(hit.entry, s, Some(hit.reach), hit.has, depth + 1);
                }
            }
            Part::Has(all) => {
                let beside = all.iter().any(|(c, s)| matches!(c, Comb::Next | Comb::Later) || s.parts.iter().any(|p| matches!(p.1, Comb::Next | Comb::Later)));
                let hit = Hit { has: Some(beside), ..hit };
                self.has.push(hit.clone());
                for (_, s) in all.iter() {
                    for (parts, _) in &s.parts {
                        parts.iter().for_each(|p| self.part(p, Hit { tag: None, name: None, ..hit.clone() }, depth + 1));
                    }
                }
            }
            Part::Nth { a, b, last, of_type, of } => {
                let only = (*a == 0 && !of_type && of.is_none()).then_some(*b);
                if let Some(of) = of {
                    self.counted = true;
                    for s in of.iter() {
                        self.chain(hit.entry, s, Some(Reach::Around), hit.has, depth + 1);
                    }
                }
                self.nth.push(Nth { hit, last: *last, only });
            }
            Part::Empty => self.empty.push(hit),
            Part::Hover => self.hover.push(hit),
            Part::Active => self.active.push(hit),
            Part::Focus | Part::FocusVisible | Part::FocusWithin => self.focus.push(hit),
            Part::Target | Part::TargetWithin => self.target.push(hit),
            Part::Lang(_) | Part::Dir(_) => self.langs.push(hit),
            Part::Host(..) => self.host = true,
            Part::Link | Part::Checked | Part::Disabled | Part::Enabled | Part::Required | Part::Optional | Part::ReadOnly | Part::ReadWrite
            | Part::PlaceholderShown | Part::Defined | Part::Open | Part::Modal | Part::PopoverOpen | Part::Indeterminate => self.states.push(hit),
            Part::Slotted(_) | Part::Space(_) | Part::Tag(..) | Part::Root | Part::Scope | Part::Heading(_) | Part::Never => {}
        }
    }
}

/// The attributes that states hang on.
const STATES: &[&str] = &[
    "disabled", "checked", "selected", "type", "value", "placeholder", "required", "readonly", "contenteditable", "open", "href", "name", "max", "min",
];

/// The sheets of a page, of each shadow tree in it, and of those that have none.
pub struct Rules {
    pub page: Cascade,
    pub shadows: HashMap<NodeId, Rc<Cascade>>,
    pub plain: Rc<Cascade>,
}
impl Rules {
    fn of(&self, scope: Option<NodeId>) -> &Cascade {
        match scope {
            None => &self.page,
            Some(s) => self.shadows.get(&s).unwrap_or(&self.plain),
        }
    }
    fn all(&self) -> impl Iterator<Item = &Cascade> {
        std::iter::once(&self.page).chain(self.shadows.values().map(|c| &**c))
    }
    /// Whether any sheet asks what the pointer is over, what is pressed, and what has the focus.
    pub fn uses(&self) -> [bool; 3] {
        let mut out = [false; 3];
        for c in self.all() {
            out[0] |= !c.index.hover.is_empty();
            out[1] |= !c.index.active.is_empty();
            out[2] |= !c.index.focus.is_empty();
        }
        out
    }
}

/// The names that an element must have for a style to be meant for it, of many selectors.
#[derive(Default)]
struct Sieve {
    all: bool,
    ids: HashSet<String>,
    classes: HashSet<String>,
    tags: HashSet<Atom>,
    any: bool,
}
impl Sieve {
    fn add(&mut self, parts: &[Part]) {
        self.any = true;
        for p in parts {
            match p {
                Part::Id(n) => { self.ids.insert(n.to_ascii_lowercase()); return }
                Part::Class(n) => { self.classes.insert(n.to_ascii_lowercase()); return }
                _ => {}
            }
        }
        if let Some(Part::Tag(l, n)) = parts.iter().find(|p| matches!(p, Part::Tag(..))) {
            self.tags.extend([*l, *n]);
            return;
        }
        self.all = true;
    }
    fn join(&mut self, other: Sieve) {
        self.all |= other.all;
        self.any |= other.any;
        self.ids.extend(other.ids);
        self.classes.extend(other.classes);
        self.tags.extend(other.tags);
    }
    fn takes(&self, doc: &Document, n: NodeId) -> bool {
        let Some(e) = doc.el(n) else { return false };
        self.all || self.tags.contains(&e.name)
            || !self.classes.is_empty() && e.classes().any(|c| self.classes.contains(&*c.to_ascii_lowercase()))
            || !self.ids.is_empty() && e.attr(a::ID).is_some_and(|i| self.ids.contains(&i.to_ascii_lowercase()))
    }
}

struct Finder<'a> {
    doc: &'a Document,
    rules: &'a Rules,
    marks: Marks,
    /// The names that elements had before, in the changes that are looked at.
    were: HashMap<NodeId, Vec<&'a str>>,
    /// What is asked for below a node, and behind a child of a node. Many changes ask the same, so all are looked for
    /// together at the end.
    below: HashMap<NodeId, Sieve>,
    beside: HashMap<NodeId, HashMap<NodeId, Sieve>>,
    /// From where the way up was gone already, for which hit with `:has`.
    climbed: HashSet<(NodeId, *const Hit)>,
}
impl<'a> Finder<'a> {
    fn scope(&self, n: NodeId) -> &'a Cascade {
        let scope = if self.doc.has_shadows() { Some(self.doc.top(n)).filter(|t| self.doc.shadow(*t).is_some()) } else { None };
        self.rules.of(scope)
    }
    fn mark(&mut self, n: NodeId, bit: u8) {
        self.marks.add(self.doc, n, bit);
    }
    fn fits(&self, h: &Hit, n: NodeId) -> bool {
        let Some(e) = self.doc.el(n) else { return false };
        if h.tag.is_some_and(|(l, n)| e.name != l && e.name != n) {
            return false;
        }
        let Some((id, name)) = &h.name else { return true };
        let same = |v: &str| v.split(breener_dom::is_space).any(|c| c.eq_ignore_ascii_case(name));
        e.attr(if *id { a::ID } else { a::CLASS }).is_some_and(same) || self.were.get(&n).is_some_and(|w| w.iter().any(|w| same(w)))
    }
    fn hit<'h>(&mut self, n: NodeId, hits: impl Iterator<Item = &'h Hit>) {
        let rules = self.scope(n);
        let (mut below, mut beside) = (Sieve::default(), Sieve::default());
        let mut up: Vec<&Hit> = vec![];
        for h in hits {
            let subject = || &rules.entry(h.entry).parts[0].0[..];
            if h.has.is_some() {
                up.push(h);
            } else if self.fits(h, n) {
                match h.reach {
                    Reach::Own => self.mark(n, OWN),
                    Reach::Below => below.add(subject()),
                    Reach::Beside => beside.add(subject()),
                    Reach::Around => match self.doc.parent(n) {
                        Some(p) => self.mark(p, TREE),
                        None => self.mark(n, TREE),
                    },
                    Reach::Host => match self.doc.shadow(self.doc.top(n)).map(|s| s.host).or(Some(n)) {
                        Some(host) => self.mark(host, TREE),
                        None => self.marks.all = true,
                    },
                }
            }
        }
        if below.any {
            self.below.entry(n).or_default().join(below);
        }
        if let Some(p) = self.doc.parent(n).filter(|_| beside.any) {
            self.beside.entry(p).or_default().entry(n).or_default().join(beside);
        }
        let doc = self.doc;
        for top in std::iter::once(n).chain(doc.ancestors(n)) {
            up.retain(|h| self.climbed.insert((top, std::ptr::from_ref(*h))));
            if up.is_empty() {
                return;
            }
            let more = up.iter().any(|h| h.has == Some(true));
            let before = std::iter::successors(doc.prev(top).filter(|_| more), |n| doc.prev(*n));
            for at in std::iter::once(top).chain(before) {
                let hits: Vec<Hit> = up.iter().filter(|h| at == top || h.has == Some(true)).filter(|h| self.fits(h, at)).map(|h| Hit { has: None, ..(*h).clone() }).collect();
                if !hits.is_empty() {
                    self.hit(at, hits.iter());
                }
            }
        }
    }
    /// Mark what was asked for below some nodes and beside them.
    fn finish(mut self) -> Marks {
        let doc = self.doc;
        for (n, sieve) in std::mem::take(&mut self.below) {
            for d in doc.all(n).skip(1) {
                if sieve.takes(doc, d) {
                    self.mark(d, OWN);
                }
            }
        }
        for (p, mut all) in std::mem::take(&mut self.beside) {
            let mut now = Sieve::default();
            for c in doc.children(p) {
                if now.any {
                    for d in doc.all(c) {
                        if now.takes(doc, d) {
                            self.mark(d, OWN);
                        }
                    }
                }
                if let Some(s) = all.remove(&c) {
                    now.join(s);
                }
            }
        }
        self.marks
    }

    fn attr(&mut self, n: NodeId, name: Atom, old: Option<&str>) {
        let doc = self.doc;
        let Some(e) = doc.el(n) else { return };
        let index = &self.scope(n).index;
        self.mark(n, OWN);
        if let Some(root) = doc.shadow_of(n) {
            if self.rules.of(Some(root)).index.host {
                self.mark(n, TREE);
            }
        }
        if name == a::SLOT || name == a::NAME && e.is(a::SLOT) {
            // Another slot shows it, or none.
            let host = if name == a::SLOT { doc.parent(n) } else { doc.shadow(doc.top(n)).map(|s| s.host) };
            if let Some(h) = host.filter(|h| doc.shadow_of(*h).is_some()) {
                self.mark(h, TREE);
            }
        }
        let new = e.attr(name);
        if let Some(l) = index.attrs.get(&name) {
            self.hit(n, l.iter());
        }
        if name == a::CLASS {
            let (was, is): (HashSet<String>, HashSet<String>) = {
                let words = |t: Option<&str>| t.unwrap_or("").split(breener_dom::is_space).filter(|w| !w.is_empty()).map(str::to_owned).collect();
                (words(old), words(new))
            };
            let hits: Vec<&Hit> = was.symmetric_difference(&is).filter_map(|c| index.classes.get(&c.to_ascii_lowercase())).flatten().collect();
            self.hit(n, hits.into_iter());
        }
        if name == a::ID {
            let hits: Vec<&Hit> = [old, new].into_iter().flatten().filter_map(|c| index.ids.get(&c.to_ascii_lowercase())).flatten().collect();
            self.hit(n, hits.into_iter());
        }
        if STATES.contains(&name.as_str()) {
            self.hit(n, index.states.iter());
            let inside = name == a::DISABLED && matches!(e.name, a::FIELDSET | a::OPTGROUP) || name.as_str() == "contenteditable";
            if inside {
                for d in doc.all(n).skip(1).filter(|d| doc.el(*d).is_some()) {
                    self.hit(d, index.states.iter());
                }
            }
        }
        if name == a::LANG || name == a::DIR {
            self.mark(n, TREE);
            if !index.langs.is_empty() {
                for d in doc.all(n).filter(|d| doc.el(*d).is_some()) {
                    self.hit(d, index.langs.iter());
                }
            }
        }
        // What is inside a table, or in the whole page, looks as these say.
        if e.is(a::TABLE) && (name == a::CELLPADDING || name == a::BORDER) || e.is(a::BODY) && name == a::LINK {
            self.mark(n, TREE);
        }
    }

    /// Children came or went. AT is where, if that was one place: what follows it now.
    fn children(&mut self, parent: NodeId, at: Option<Option<NodeId>>) {
        let doc = self.doc;
        self.mark(parent, OWN);
        let index = &self.scope(parent).index;
        if doc.el(parent).is_some() {
            self.hit(parent, index.empty.iter());
        }
        if !index.has.is_empty() {
            // Those before the place can ask for what follows them.
            let before = match at {
                Some(Some(next)) => doc.prev(next),
                _ => doc.last(parent),
            };
            let first = std::iter::successors(before, |n| doc.prev(*n)).find(|n| doc.el(*n).is_some()).unwrap_or(parent);
            self.hit(first, index.has.iter());
        }
        if index.nth.is_empty() && index.next.is_empty() && index.later.is_empty() {
            return;
        }
        let all: Vec<NodeId> = doc.children(parent).filter(|c| doc.el(*c).is_some()).collect();
        // The first of them that stands behind the place.
        let split = at.map(|next| {
            let next = std::iter::successors(next, |n| doc.next(*n)).find(|n| doc.el(*n).is_some());
            next.and_then(|n| all.iter().position(|c| *c == n)).unwrap_or(all.len())
        });
        let behind = &all[split.unwrap_or(0).min(all.len())..];
        for &c in behind.iter().take(if split.is_some() { 1 } else { usize::MAX }) {
            self.hit(c, index.next.iter());
        }
        if !index.later.is_empty() {
            for &c in behind {
                self.hit(c, index.later.iter());
            }
        }
        if index.counted {
            return self.mark(parent, TREE);
        }
        for last in [false, true] {
            let list: Vec<NodeId> = match (split, last) {
                (Some(s), true) => all[..(s + 1).min(all.len())].iter().rev().copied().collect(),
                (Some(s), false) => all[s.saturating_sub(1)..].to_vec(),
                (None, _) => all.clone(),
            };
            let first = if last { all.len() - split.map_or(all.len(), |s| (s + 1).min(all.len())) } else { split.map_or(0, |s| s.saturating_sub(1)) };
            let hits = |only: bool| index.nth.iter().filter(move |n| n.last == last && n.only.is_some() == only);
            let places: HashSet<i32> = hits(true).filter_map(|n| n.only).collect();
            for &b in &places {
                let order = |n: i32| if split.is_none() && last { all.len() as i32 - n } else { n - 1 };
                for near in b - 1..=b + 1 {
                    let Ok(at) = usize::try_from(order(near)) else { continue };
                    let at = if split.is_none() { Some(at) } else { at.checked_sub(first) };
                    if let Some(&c) = at.and_then(|n| list.get(n)) {
                        self.hit(c, hits(true).filter(|n| n.only == Some(b)).map(|n| &n.hit));
                    }
                }
            }
            // With many changes at once, an element can come from anywhere to such a place, or leave it.
            if split.is_none() && !places.is_empty() {
                for &c in &list {
                    self.hit(c, hits(true).map(|n| &n.hit));
                }
            }
            if hits(false).next().is_some() {
                for &c in &list {
                    self.hit(c, hits(false).map(|n| &n.hit));
                }
            }
        }
    }

    /// What came into a shadow tree, or left it, can have slots, and then the host shows others of its children.
    fn slots(&mut self, parent: NodeId, n: NodeId) {
        let doc = self.doc;
        if let Some(s) = doc.shadow(doc.top(parent)).filter(|_| doc.has_shadows()) {
            if doc.alive(n).is_none() || doc.all(n).any(|n| doc.is(n, a::SLOT)) {
                self.mark(s.host, TREE);
            }
        }
    }
    /// Whether the text in an element says which way it runs.
    fn direction(&mut self, n: NodeId) {
        let doc = self.doc;
        let auto = |n: NodeId| doc.el(n).is_some_and(|e| e.attr(a::DIR).is_some_and(|d| d.eq_ignore_ascii_case("auto")) || e.is(a::BDI));
        if let Some(top) = std::iter::once(n).chain(doc.ancestors(n)).find(|n| auto(*n)) {
            self.mark(top, TREE);
            let index = &self.scope(top).index;
            for d in doc.all(top).filter(|d| doc.el(*d).is_some()) {
                self.hit(d, index.langs.iter());
            }
        }
    }
}

/// The elements that the pointer is over, those that are pressed, those around the focus, those around the target, and
/// those around a focus that is to be seen: from the inner one on.
pub type Lines = [Vec<NodeId>; 5];
pub fn lines(doc: &Document, seen: &Seen) -> Lines {
    [seen.hover, seen.active, seen.focus, seen.target, seen.visible].map(|n| {
        let first = n.filter(|n| doc.alive(*n).is_some() && doc.is_shown(*n));
        std::iter::successors(first, |n| doc.parent(*n).map(|p| doc.shadow(p).map_or(p, |s| s.host))).filter(|n| doc.el(*n).is_some()).collect()
    })
}

/// What has to be asked again after these changes, and because the page looks at other elements than before.
pub fn find(doc: &Document, rules: &Rules, changes: &[Change], was: &Lines, is: &Lines) -> Marks {
    let mut f = Finder { doc, rules, marks: Marks::default(), were: HashMap::new(), below: HashMap::new(), beside: HashMap::new(), climbed: HashSet::new() };
    for c in changes {
        if let Change::Attr { node, name, old: Some(old) } = c {
            if *name == a::CLASS || *name == a::ID {
                f.were.entry(*node).or_default().push(old);
            }
        }
    }
    let shown = |n: NodeId| doc.alive(n).is_some() && doc.is_shown(n);
    // Where children came and went, and how often.
    let mut places: Vec<(NodeId, Option<NodeId>)> = vec![];
    let mut count: HashMap<NodeId, usize> = HashMap::new();
    for c in changes {
        match c {
            Change::All => return Marks::everything(),
            Change::Sheets(_) => {}
            Change::Attr { node, name, old } => if shown(*node) { f.attr(*node, *name, old.as_deref()) },
            Change::State(n) => if shown(*n) {
                f.mark(*n, OWN);
                let index = &f.scope(*n).index;
                f.hit(*n, index.states.iter());
            },
            Change::Text(n) => if shown(*n) {
                if let Some(p) = doc.parent(*n) {
                    f.mark(doc.shown_parent(*n).unwrap_or(p), OWN);
                    f.mark(p, OWN);
                    let index = &f.scope(p).index;
                    if doc.el(p).is_some() {
                        f.hit(p, index.empty.iter().chain(if doc.is(p, a::TEXTAREA) { &index.states[..] } else { &[] }));
                    }
                    f.direction(p);
                }
            },
            Change::Inserted { parent, node } => if shown(*parent) {
                f.slots(*parent, *node);
                if *parent == doc.root() {
                    return Marks::everything();
                }
                if doc.alive(*node).is_some() && doc.parent(*node) == Some(*parent) {
                    f.mark(*node, TREE);
                    places.push((*parent, doc.next(*node)));
                } else if doc.shadow_of(*parent) == Some(*node) {
                    f.mark(*parent, TREE);
                    continue;
                } else {
                    places.push((*parent, None));
                    *count.entry(*parent).or_default() += 1;
                }
                *count.entry(*parent).or_default() += 1;
            },
            Change::Removed { parent, next, node } => if shown(*parent) {
                f.slots(*parent, *node);
                if *parent == doc.root() {
                    return Marks::everything();
                }
                let good = next.is_none_or(|n| doc.alive(n).is_some() && doc.parent(n) == Some(*parent));
                places.push((*parent, next.filter(|_| good)));
                *count.entry(*parent).or_default() += if good { 1 } else { 2 };
            },
        }
    }
    for (parent, next) in places {
        match count.get(&parent) {
            Some(1) => f.children(parent, Some(next)),
            // All at once, the first time.
            Some(n) if *n > 1 => { count.insert(parent, 0); f.children(parent, None) }
            _ => continue,
        }
        if doc.shadow_of(parent).is_some() {
            f.mark(parent, TREE);
        }
        f.direction(parent);
    }
    let all: [fn(&Index) -> &Vec<Hit>; 5] = [|i| &i.hover, |i| &i.active, |i| &i.focus, |i| &i.target, |i| &i.focus];
    for ((was, is), hits) in was.iter().zip(is).zip(all) {
        if was == is || rules.all().all(|c| hits(&c.index).is_empty()) {
            continue;
        }
        // The elements themselves are asked too: one can be what it was only inside before.
        for n in was.iter().filter(|n| shown(**n) && (!is.contains(n) || was.first() == Some(n))).chain(is.iter().filter(|n| !was.contains(n) || is.first() == Some(n))) {
            let index = &f.scope(*n).index;
            f.hit(*n, hits(index).iter());
            if doc.shadow_of(*n).is_some_and(|s| !hits(&rules.of(Some(s)).index).is_empty()) {
                f.mark(*n, TREE);
            }
        }
    }
    f.finish()
}

/// An element with another style than before, or with its first one.
pub struct Restyled {
    pub node: NodeId,
    pub old: Option<Computed>,
}

struct Level {
    node: NodeId,
    computed: Computed,
    /// What is above its children, and above those of its children that a slot shows.
    filter: Filter,
    light: Filter,
    /// How the nearest box around lays out what is in it.
    container: Display,
    /// Whether everything below is asked again, and whether that is because this style is another one.
    tree: bool,
    changed: bool,
    /// The shadow tree that the children are in.
    scope: Option<NodeId>,
    /// The children in the list, and the first one that is still to do.
    start: usize,
    next: usize,
    end: usize,
}

/// What styles are made from.
pub struct Asker<'a> {
    pub doc: &'a Document,
    pub seen: &'a Seen,
    pub measure: Measure<'a>,
    pub resolve: Resolve<'a>,
}

impl Rules {
    /// The styles of all elements of a document.
    pub fn styles(&self, ask: &Asker) -> Styles {
        let mut out = Styles::default();
        self.update(ask, &mut out, &Marks::everything());
        out
    }

    /// Bring the styles up to date where something is marked. What is different then comes back, from above to below.
    pub fn update(&self, ask: &Asker, styles: &mut Styles, marks: &Marks) -> Vec<Restyled> {
        type Key = (*const Style, Display, Option<NodeId>, Vec<(Option<NodeId>, u32)>, String);
        let doc = ask.doc;
        let mut out = vec![];
        styles.all.resize_with(doc.places(), || None);
        let Some(html) = doc.html() else {
            styles.all.iter_mut().for_each(|s| *s = None);
            return out;
        };
        let page = hints::Page::new(doc);
        let matchers = Matcher::with(doc, ask.seen);
        let mut cache: HashMap<Key, (Rc<Style>, Computed)> = HashMap::new();
        let mut inline: HashMap<Box<str>, Rc<Block>> = HashMap::new();
        let (mut found, mut matched) = (Vec::new(), Vec::new());
        let first = Rc::new(Style::initial(false));
        let mut list: Vec<NodeId> = vec![html];
        let mut stack: Vec<Level> = vec![Level {
            node: doc.root(), computed: Computed { style: first, pseudos: Rc::new([]) }, filter: Filter::default(), light: Filter::default(), container: Display::Block,
            tree: marks.of(doc.root()) & TREE != 0, changed: false, scope: None, start: 0, next: 0, end: 1,
        }];
        let shadows = doc.has_shadows();
        while let Some(level) = stack.last_mut() {
            if level.next == level.end {
                list.truncate(level.start);
                stack.pop();
                continue;
            }
            let id = list[level.next];
            level.next += 1;
            let bits = marks.of(id);
            let need = level.tree || level.changed || bits & (OWN | TREE) != 0 || styles.all[id.index()].is_none();
            if !need && bits & PATH == 0 {
                continue;
            }
            let Some(e) = doc.el(id) else { continue };
            let above = level.computed.style.clone();
            let (container, mut tree) = (level.container, level.tree || bits & TREE != 0);
            let level_changed = level.changed;
            let scope = level.scope;
            // What a slot shows belongs to the tree of the host, and is matched there.
            let (mut filter, mut scope_of_it, mut slotted) = (level.filter, scope, None);
            if shadows && doc.parent(id) != Some(level.node) && doc.parent(id).is_some_and(|p| doc.shadow(p).is_none()) {
                slotted = scope;
                let host = doc.parent(id);
                if let Some(l) = stack.iter().rev().find(|l| Some(l.node) == host) {
                    filter = l.light;
                }
                scope_of_it = host.map(|h| doc.top(h)).filter(|t| doc.shadow(*t).is_some());
            }
            let old_display = styles.all[id.index()].as_ref().map(|c| c.style.display);
            let root = id == html;
            let (computed, changed) = if need {
                matched.clear();
                let sources = [Some((1, scope_of_it)), doc.shadow_of(id).filter(|_| shadows).map(|s| (0, Some(s))), slotted.map(|s| (0, Some(s)))];
                for (tree, source) in sources.into_iter().flatten() {
                    let rules = self.of(source);
                    if tree == 0 && !rules.index.host {
                        continue;
                    }
                    let host = source.and_then(|s| doc.shadow(s)).map(|s| s.host);
                    rules.candidates(e, tree == 0, &mut found);
                    for &n in &found {
                        let entry = rules.entry_of(n);
                        if (tree == 0 || filter.has(&entry.above)) && matchers.matches_in(entry.selector(), id, host) {
                            matched.push((tree, source, n));
                        }
                    }
                }
                let rank = |m: &(u8, Option<NodeId>, u32)| {
                    let (origin, layer, weight, order) = self.of(m.1).rank(m.2);
                    (origin, m.0, layer, weight, order)
                };
                matched.sort_by_key(rank);
                let mut key = hints::key(doc, id, e, &page);
                let style_attr = e.attr(a::STYLE).filter(|s| !s.is_empty());
                if let Some(s) = style_attr {
                    key.push('\0');
                    key += s;
                }
                // What a form asks with is never cut by the end of a line.
                let asks = [a::INPUT, a::BUTTON, a::SELECT, a::TEXTAREA, a::METER, a::PROGRESS].iter().any(|n| e.is(*n));
                if asks {
                    key.push('\u{1}');
                }
                let entry = |m: &(u8, Option<NodeId>, u32)| self.of(m.1).entry_of(m.2);
                let has_parts = matched.iter().any(|m| entry(m).selector().pseudo.is_some());
                let key: Key = (Rc::as_ptr(&above), container, scope_of_it, matched.iter().map(|m| (m.1, m.2)).collect(), key);
                let same = if root || doc.parent(id) == Some(html) { None } else { cache.get(&key) };
                let computed = match same {
                    Some((_, c)) => c.clone(),
                    None => {
                        let hinted = if key.4.is_empty() { Block::new() } else { hints::hints(doc, id, e, &page, ask.resolve) };
                        let own = style_attr.map(|s| inline.entry(s.into()).or_insert_with(|| {
                            let block = parse_inline(s, ask.resolve);
                            styles.inherits.extend(block.iter().filter_map(crate::cascade::inherits));
                            Rc::new(block)
                        }).clone());
                        let plain: Vec<_> = matched.iter().filter(|m| entry(m).selector().pseudo.is_none()).map(|m| (m.0, entry(m))).collect();
                        let rules = self.of(scope_of_it);
                        let mut style = rules.compute(&above, &plain, &hinted, own.as_deref(), if root { None } else { Some(styles.rem) }, ask.measure);
                        adjust(&mut style, container, root);
                        if asks && style.display == Display::Inline {
                            style.display = Display::InlineBlock;
                        }
                        // The window has what the root says of its overflow, or else what the body says.
                        if root {
                            styles.open = style.overflow == [Overflow::Visible; 2];
                        }
                        if root {
                            styles.overflow[0] = style.overflow;
                            if doc.body().is_none() {
                                styles.overflow[1] = [Overflow::Visible; 2];
                            }
                        } else if doc.parent(id) == Some(html) && e.is(a::BODY) {
                            styles.overflow[1] = style.overflow;
                        }
                        if root || styles.open && doc.parent(id) == Some(html) && e.ns == Ns::Html && e.name == a::BODY {
                            style.overflow = [Overflow::Visible; 2];
                        }
                        if root {
                            styles.rem = style.font_size;
                        }
                        // The same names with the same values as before are kept, so that all below can tell at once.
                        if let Some(old) = styles.all[id.index()].as_ref().filter(|o| o.style.custom == style.custom) {
                            style.custom = old.style.custom.clone();
                        }
                        let mut style = Rc::new(style);
                        // What lies between a dialog above everything and the page is a part of its own look.
                        let state = e.state.as_ref().is_some_and(|s| s.modal || s.popover);
                        if state {
                            let list: Vec<_> = matched.iter().filter(|m| entry(m).selector().pseudo == Some(Pseudo::Backdrop)).map(|m| (m.0, entry(m))).collect();
                            let own = rules.compute(&style, &list, &Block::new(), None, Some(styles.rem), ask.measure);
                            Rc::make_mut(&mut style).backdrop = Some(own.bg_color.with(own.color)).filter(|c| c.alpha() > 0 && own.display != Display::None);
                        }
                        let mut pseudos: Vec<(Pseudo, Rc<Style>)> = Vec::new();
                        if has_parts {
                            for which in [Pseudo::Before, Pseudo::After, Pseudo::Marker, Pseudo::FirstLine, Pseudo::FirstLetter, Pseudo::Placeholder, Pseudo::Backdrop] {
                                let list: Vec<_> = matched.iter().filter(|m| entry(m).selector().pseudo == Some(which)).map(|m| (m.0, entry(m))).collect();
                                if !list.is_empty() {
                                    let mut own = rules.compute(&style, &list, &Block::new(), None, Some(styles.rem), ask.measure);
                                    let around = if matches!(which, Pseudo::FirstLine | Pseudo::FirstLetter) { Display::Block } else if style.display == Display::Contents { container } else { style.display };
                                    adjust(&mut own, around, false);
                                    pseudos.push((which, Rc::new(own)));
                                }
                            }
                        }
                        let computed = Computed { style, pseudos: pseudos.into() };
                        cache.insert(key, (above, computed.clone()));
                        computed
                    }
                };
                match styles.all[id.index()].take() {
                    // Nothing came of it, and whoever holds the old one still holds the right one.
                    Some(old) if old == computed => {
                        styles.all[id.index()] = Some(old.clone());
                        (old, root && styles.open != styles.was_open)
                    }
                    old => {
                        let changed = match &old {
                            None => true,
                            Some(old) => styles.open != styles.was_open || old.style.display != computed.style.display || !self.same_below(&styles.inherits, &old.style, &computed.style),
                        };
                        styles.all[id.index()] = Some(computed.clone());
                        out.push(Restyled { node: id, old });
                        (computed, changed)
                    }
                }
            } else {
                let Some(c) = styles.all[id.index()].clone() else { continue };
                (c, false)
            };
            if root {
                // Lengths in `rem` can be anywhere.
                tree |= styles.rem != styles.was_rem;
                (styles.was_open, styles.was_rem) = (styles.open, styles.rem);
            }
            let display = computed.style.display;
            // What is in one that is not there itself is in the one around it.
            let changed = changed || display == Display::Contents && level_changed;
            if display == Display::None {
                if bits != 0 || old_display.is_some_and(|d| d != Display::None) {
                    styles.forget_below(doc, id);
                }
                continue;
            }
            // What no slot shows, and what a slot says while it has something better.
            if shadows && (tree || bits != 0) && (doc.shadow_of(id).is_some() || e.is(a::SLOT)) {
                let shown = doc.shown_children(id);
                for c in doc.children(id).filter(|c| !shown.contains(c) && doc.slot_of(*c).is_none_or(|s| s == id)) {
                    styles.forget(doc, c);
                }
            }
            let start = list.len();
            let root_of_it = doc.shadow_of(id).filter(|_| shadows);
            if shadows {
                list.extend(doc.shown_children(id).into_iter().filter(|n| matches!(doc.kind(*n), Kind::Element(_))));
            } else {
                let mut at = doc.first(id);
                while let Some(n) = at {
                    if matches!(doc.kind(n), Kind::Element(_)) {
                        list.push(n);
                    }
                    at = doc.next(n);
                }
            }
            if list.len() == start {
                continue;
            }
            let shown_by = if slotted.is_some() { scope_of_it } else { scope };
            stack.push(Level {
                node: id,
                filter: if root_of_it.is_some() { Filter::default() } else { filter.element(e) },
                light: filter.element(e),
                container: if display == Display::Contents { container } else { display },
                computed,
                tree,
                changed,
                scope: root_of_it.or(shown_by),
                start,
                next: start,
                end: list.len(),
            });
        }
        out
    }

    /// Whether what is inside an element comes out the same with either of two styles.
    fn same_below(&self, inline: &HashSet<Prop>, old: &Style, new: &Style) -> bool {
        let (mut x, mut y) = (old.anonymous(Display::Inline), new.anonymous(Display::Inline));
        let mut all: HashSet<Prop> = inline.clone();
        self.all().for_each(|c| all.extend(&c.inherits));
        for p in all {
            p.copy(old, &mut x);
            p.copy(new, &mut y);
        }
        x == y
    }
}
