//! Which declarations an element gets, and its style from them (CSS Cascade 5).

use crate::media::Env;
use crate::properties::{expand, set};
use crate::restyle::Index;
use crate::selector::{Comb, Part, Pseudo, Selector};
use crate::sheet::{parse, Block, Decl, FontFace, Sheet, Value, What};
use crate::style::*;
use crate::syntax::{past_block, trim, Token};
use crate::values::Context;
use breener_dom::{a, Atom, Document, Element, NodeId, Ns, Quirks};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

/// A sheet with the sheets that it imports. None is one that did not come.
#[derive(Debug)]
pub struct Tree {
    pub sheet: Rc<Sheet>,
    pub imports: Vec<Option<Rc<Tree>>>,
}
impl Tree {
    pub fn new(sheet: Sheet) -> Self {
        Self { imports: sheet.imports.iter().map(|_| None).collect(), sheet: Rc::new(sheet) }
    }
}

/// Who says it: the browser, an old attribute, or the page. Later ones win.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Origin {
    Browser,
    Hint,
    Page,
}
/// The layer of all that is in none, which wins.
const NO_LAYER: u32 = u32::MAX;

pub(crate) struct Entry {
    selectors: Rc<[Selector]>,
    /// Which of the selectors.
    n: usize,
    block: Rc<Block>,
    origin: Origin,
    layer: u32,
    order: u32,
    /// What has to be somewhere above an element for the selector to match.
    pub above: Filter,
    important: bool,
}
impl Entry {
    pub fn selector(&self) -> &Selector {
        &self.selectors[self.n]
    }
}

/// Names that are somewhere above an element, as bits. A bit can be there by chance, and is never missing.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Filter([u64; 4]);
impl Filter {
    fn add(&mut self, kind: char, name: &str) {
        let mut h = DefaultHasher::new();
        kind.hash(&mut h);
        for b in name.bytes() {
            b.to_ascii_lowercase().hash(&mut h);
        }
        let h = h.finish();
        for n in [h as u8, (h >> 8) as u8] {
            self.0[usize::from(n >> 6)] |= 1 << (n & 63);
        }
    }
    pub fn has(&self, other: &Self) -> bool {
        self.0.iter().zip(other.0).all(|(own, other)| own & other == other)
    }
    pub fn element(mut self, e: &Element) -> Self {
        self.add('t', e.name.as_str());
        if let Some(id) = e.attr(a::ID) {
            self.add('#', id);
        }
        for c in e.classes() {
            self.add('.', c);
        }
        self
    }
    fn needed(s: &Selector) -> Self {
        let (mut out, mut above) = (Self::default(), false);
        for (n, (parts, _)) in s.parts.iter().enumerate() {
            if n > 0 {
                above = matches!(s.parts[n - 1].1, Comb::Below | Comb::Child);
                // What is above a slot is in another tree than what it shows.
                if s.parts[n - 1].1 == Comb::Slot {
                    break;
                }
            }
            if above && !parts.iter().any(|p| matches!(p, Part::Host(..))) {
                for part in parts {
                    match part {
                        Part::Tag(lower, _) => out.add('t', lower.as_str()),
                        Part::Id(id) => out.add('#', id),
                        Part::Class(c) => out.add('.', c),
                        _ => {}
                    }
                }
            }
        }
        out
    }
}

/// The styles of an element and of what its sheet puts into it.
#[derive(Clone, PartialEq, Debug)]
pub struct Computed {
    pub style: Rc<Style>,
    pub pseudos: Rc<[(Pseudo, Rc<Style>)]>,
}
impl Computed {
    pub fn pseudo(&self, which: Pseudo) -> Option<&Rc<Style>> {
        self.pseudos.iter().find(|(p, _)| *p == which).map(|(_, s)| s)
    }
}
/// The styles of a document. An element has none if it is inside one that is not displayed.
#[derive(Debug)]
pub struct Styles {
    pub(crate) all: Vec<Option<Computed>>,
    /// The size of the letters of the root, and whether what goes over its edge is seen; and the same before the last time.
    pub(crate) rem: f32,
    pub(crate) was_rem: f32,
    pub(crate) open: bool,
    pub(crate) was_open: bool,
    /// What the root and the body say of their overflow, which the window does for them.
    pub(crate) overflow: [[Overflow; 2]; 2],
    /// What elements take from above only because their own attributes say so.
    pub(crate) inherits: HashSet<Prop>,
}
impl Default for Styles {
    fn default() -> Self {
        Self { all: Vec::new(), rem: 16.0, was_rem: 16.0, open: true, was_open: true, overflow: [[Overflow::Visible; 2]; 2], inherits: HashSet::new() }
    }
}
/// The property that a declaration takes from above, if it is one that does not come from there by itself.
pub(crate) fn inherits(d: &Decl) -> Option<Prop> {
    match (&d.what, &d.value) {
        (What::Prop(p), Value::Inherit) if !p.inherited() => Some(*p),
        _ => None,
    }
}
impl Styles {
    /// Nothing inside an element has a style any more.
    /// What the window does with what is larger than it: what the root says, or else the body.
    pub fn window(&self) -> [Overflow; 2] {
        if self.open { self.overflow[1] } else { self.overflow[0] }
    }
    /// An element that is not shown any more.
    pub fn forget(&mut self, doc: &Document, id: NodeId) {
        if let Some(own) = self.all.get_mut(id.index()) {
            *own = None;
        }
        self.forget_below(doc, id);
    }
    pub(crate) fn forget_below(&mut self, doc: &Document, id: NodeId) {
        let mut all = vec![id];
        while let Some(n) = all.pop() {
            let own = doc.shown_children(n).into_iter().chain(if doc.has_shadows() { doc.children(n).collect() } else { vec![] });
            for c in own {
                // A slot without a style can show an element that has one.
                if self.all.get_mut(c.index()).and_then(Option::take).is_some() || doc.has_shadows() {
                    all.push(c);
                }
            }
        }
    }
    pub fn of(&self, id: NodeId) -> Option<&Computed> {
        self.all.get(id.index())?.as_ref()
    }
    /// How many different styles there are, for the figures.
    pub fn different(&self) -> usize {
        let mut all: Vec<*const Style> = self.all.iter().flatten().map(|c| Rc::as_ptr(&c.style)).collect();
        all.sort_unstable();
        all.dedup();
        all.len()
    }
}

/// How high an x is and how wide a zero, as parts of the font's size.
pub type Measure<'a> = &'a dyn Fn(&Style) -> (f32, f32);

#[derive(Default)]
struct Buckets {
    ids: HashMap<String, Vec<u32>>,
    classes: HashMap<String, Vec<u32>>,
    tags: HashMap<Atom, Vec<u32>>,
    rest: Vec<u32>,
    /// Those of a shadow tree for what it is in, and for what its slots show.
    outside: Vec<u32>,
}

/// The sheets of a page for one window, ready to be asked.
pub struct Cascade {
    entries: Vec<Entry>,
    buckets: Buckets,
    pub fonts: Vec<FontFace>,
    env: Env,
    /// What its selectors ask for.
    pub(crate) index: Index,
    /// What its declarations take from above, although that does not come from there by itself.
    pub(crate) inherits: HashSet<Prop>,
}

thread_local!(static BROWSER: [Rc<Sheet>; 4] = {
    let none = |u: &str| u.to_owned();
    [Rc::new(parse(include_str!("ua.css"), &none)), Rc::new(parse(include_str!("quirks.css"), &none)), Rc::new(parse(include_str!("hints.css"), &none)),
        Rc::new(parse("noscript { display: none !important }", &none))]
});

struct Flat {
    rules: Vec<(Rc<Sheet>, usize, Origin, Option<usize>)>,
    /// Names of layers as they come.
    layers: Vec<Vec<Rc<str>>>,
    fonts: Vec<FontFace>,
    sheets: usize,
}
impl Flat {
    fn add(&mut self, sheet: &Rc<Sheet>, imports: &[Option<Rc<Tree>>], origin: Origin, prefix: &[Rc<str>], env: &Env, depth: u32) {
        self.sheets += 1;
        let holds: Vec<bool> = sheet.media.iter().map(|(m, _)| m.holds(env)).collect();
        let holds = |mut at: Option<usize>| loop {
            let Some(n) = at else { return true };
            if !holds[n] {
                return false;
            }
            at = sheet.media[n].1;
        };
        // A layer without a name is another one in each sheet.
        let number = self.sheets;
        let whole = |name: &[Rc<str>]| -> Vec<Rc<str>> {
            prefix.iter().cloned().chain(name.iter().map(|p| if p.starts_with(' ') { format!("{p} {number}").into() } else { p.clone() })).collect()
        };
        let place = |flat: &mut Self, name: &[Rc<str>]| {
            let name = whole(name);
            flat.layers.iter().position(|l| *l == name).unwrap_or_else(|| {
                flat.layers.push(name);
                flat.layers.len() - 1
            })
        };
        if depth < 8 {
            for (import, tree) in sheet.imports.iter().zip(imports) {
                let name = import.layer.map(|l| sheet.layers[l].clone()).unwrap_or_default();
                if !name.is_empty() {
                    place(self, &name);
                }
                if let Some(tree) = tree.as_ref().filter(|_| holds(import.media)) {
                    self.add(&tree.sheet, &tree.imports, origin, &whole(&name), env, depth + 1);
                }
            }
        }
        let own: Vec<usize> = sheet.layers.iter().map(|l| place(self, l)).collect();
        let outer = (!prefix.is_empty()).then(|| place(self, &[]));
        for (n, rule) in sheet.rules.iter().enumerate() {
            if holds(rule.media) {
                self.rules.push((sheet.clone(), n, origin, rule.layer.map(|l| own[l]).or(outer)));
            }
        }
        self.fonts.extend(sheet.fonts.iter().filter(|f| holds(f.media)).cloned());
    }

    /// The rank of each layer: one inside another is below it, and an earlier one is below a later one.
    fn ranks(&self) -> Vec<u32> {
        fn walk(layers: &[Vec<Rc<str>>], at: &[Rc<str>], next: &mut u32, out: &mut [u32]) {
            for (n, l) in layers.iter().enumerate() {
                if l.len() == at.len() + 1 && l.starts_with(at) {
                    walk(layers, l, next, out);
                    out[n] = *next;
                    *next += 1;
                }
            }
        }
        let mut out = vec![0; self.layers.len()];
        walk(&self.layers, &[], &mut 0, &mut out);
        out
    }
}

impl Cascade {
    /// The sheets of a page in their order, for a document in this mode.
    pub fn new(sheets: &[Rc<Tree>], env: Env, quirks: Quirks) -> Self {
        let mut flat = Flat { rules: Vec::new(), layers: Vec::new(), fonts: Vec::new(), sheets: 0 };
        let [ua, old, hints, scripts] = BROWSER.with(Clone::clone);
        flat.add(&ua, &[], Origin::Browser, &[], &env, 0);
        if quirks == Quirks::Yes {
            flat.add(&old, &[], Origin::Browser, &[], &env, 0);
        }
        if env.scripts {
            flat.add(&scripts, &[], Origin::Browser, &[], &env, 0);
        }
        flat.add(&hints, &[], Origin::Hint, &[], &env, 0);
        for tree in sheets {
            flat.add(&tree.sheet, &tree.imports, Origin::Page, &[], &env, 0);
        }
        let ranks = flat.ranks();
        let mut own = Self { entries: Vec::new(), buckets: Buckets::default(), fonts: flat.fonts, env, index: Index::default(), inherits: HashSet::new() };
        for (order, (sheet, n, origin, layer)) in flat.rules.iter().enumerate() {
            let rule = &sheet.rules[*n];
            let important = rule.block.iter().any(|d| d.important);
            own.inherits.extend(rule.block.iter().filter_map(inherits));
            for (n, selector) in rule.selectors.iter().enumerate() {
                if selector.pseudo == Some(Pseudo::Other) {
                    continue;
                }
                let at = own.entries.len() as u32;
                own.index.add(at, selector);
                own.entries.push(Entry {
                    selectors: rule.selectors.clone(),
                    n,
                    block: rule.block.clone(),
                    origin: *origin,
                    layer: layer.map_or(NO_LAYER, |l| ranks[l]),
                    order: order as u32,
                    above: Filter::needed(selector),
                    important,
                });
                let parts = &selector.parts[0];
                if parts.1 == Comb::Slot && selector.parts.len() > 1 || parts.0.iter().any(|p| matches!(p, Part::Host(..))) {
                    own.buckets.outside.push(at);
                } else {
                    own.buckets.put(&parts.0, at, 0);
                }
            }
        }
        own
    }

    pub(crate) fn entry(&self, n: u32) -> &Selector {
        self.entries[n as usize].selector()
    }
    pub(crate) fn entry_of(&self, n: u32) -> &Entry {
        &self.entries[n as usize]
    }
    /// The entries that may be for an element, or for one outside of the tree that the sheets are in.
    pub(crate) fn candidates(&self, e: &Element, outside: bool, out: &mut Vec<u32>) {
        out.clear();
        if outside {
            return out.extend(&self.buckets.outside);
        }
        out.extend(&self.buckets.rest);
        let lower = |s: &str| -> String { s.to_ascii_lowercase() };
        if let Some(l) = self.buckets.tags.get(&e.name) {
            out.extend(l);
        }
        if let Some(l) = e.attr(a::ID).and_then(|id| self.buckets.ids.get(&lower(id))) {
            out.extend(l);
        }
        for c in e.classes() {
            if let Some(l) = self.buckets.classes.get(&*if c.bytes().any(|b| b.is_ascii_uppercase()) { Cow::Owned(lower(c)) } else { Cow::Borrowed(c) }) {
                out.extend(l);
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    pub(crate) fn rank(&self, n: u32) -> (Origin, u32, u32, u32) {
        let e = &self.entries[n as usize];
        (e.origin, e.layer, e.selector().weight, e.order)
    }

    /// The style from the rules that match, from the weakest to the strongest one.
    pub(crate) fn compute(&self, parent: &Rc<Style>, matched: &[(u8, &Entry)], hinted: &Block, inline: Option<&Block>, rem: Option<f32>, measure: Measure) -> Style {
        // All declarations from the strongest on, each with its origin and its layer.
        let mut all: Vec<(&Decl, Origin, u32)> = Vec::new();
        let entries = || matched.iter().rev().map(|m| m.1);
        let inline_layer = NO_LAYER - 1;
        let mut loud: Vec<&(u8, &Entry)> = matched.iter().rev().filter(|e| e.1.important).collect();
        loud.sort_by_key(|e| (e.1.origin, e.0, e.1.layer));
        let loud: Vec<&Entry> = loud.into_iter().map(|e| e.1).collect();

        for e in loud.iter().filter(|e| e.origin == Origin::Browser) {
            all.extend(e.block.iter().rev().filter(|d| d.important).map(|d| (d, e.origin, e.layer)));
        }
        if let Some(block) = inline {
            all.extend(block.iter().rev().filter(|d| d.important).map(|d| (d, Origin::Page, inline_layer)));
        }
        for e in loud.iter().filter(|e| e.origin != Origin::Browser) {
            all.extend(e.block.iter().rev().filter(|d| d.important).map(|d| (d, e.origin, e.layer)));
        }
        if let Some(block) = inline {
            all.extend(block.iter().rev().filter(|d| !d.important).map(|d| (d, Origin::Page, inline_layer)));
        }
        let mut hinted = Some(hinted);
        for e in entries() {
            if e.origin != Origin::Page {
                if let Some(block) = hinted.take() {
                    all.extend(block.iter().rev().map(|d| (d, Origin::Hint, NO_LAYER)));
                }
            }
            all.extend(e.block.iter().rev().filter(|d| !d.important).map(|d| (d, e.origin, e.layer)));
        }
        if let Some(block) = hinted {
            all.extend(block.iter().rev().map(|d| (d, Origin::Hint, NO_LAYER)));
        }

        let mut s = parent.anonymous(Display::Inline);
        // `medium`, until it is known whether there is a line.
        (s.border_width, s.outline_width) = ([3.0; 4], 3.0);
        s.custom = self.custom(parent, &all);
        let custom = s.custom.clone();
        // The direction of the text comes first: it says which side a start is.
        #[derive(Clone, Copy, PartialEq)]
        enum State {
            Open,
            Done,
            /// Waits for what the browser itself says.
            Browser,
            /// Waits for the next layer.
            Layer(Origin, u32),
        }
        let pick = |rtl: bool, only: Option<Prop>| {
            let mut state = [State::Open; COUNT];
            let mut won: [Option<&Value>; COUNT] = [None; COUNT];
            for (d, origin, layer) in &all {
                let What::Prop(p) = d.what else { continue };
                let p = p.physical(rtl);
                if only.is_some_and(|o| o != p) {
                    continue;
                }
                let st = &mut state[p as usize];
                match *st {
                    State::Done => continue,
                    State::Browser if *origin != Origin::Browser => continue,
                    State::Layer(o, l) if (o, l) == (*origin, *layer) => continue,
                    _ => {}
                }
                match &d.value {
                    Value::Revert if *origin != Origin::Browser => *st = State::Browser,
                    Value::RevertLayer => *st = State::Layer(*origin, *layer),
                    value => {
                        won[p as usize] = Some(value);
                        *st = State::Done;
                    }
                }
            }
            won
        };
        let mut c = Context { em: parent.font_size, viewport: self.env.viewport, dark: false, ..Context::default() };
        c.rem = rem.unwrap_or(16.0);
        let won = pick(false, Some(Prop::Direction));
        let initial = Style::initial(false);
        let mut short: Vec<(*const (Box<str>, Vec<Token>), Parts)> = Vec::new();
        let mut apply = |s: &mut Style, parent: &Style, p: Prop, value: &Value, c: &Context| {
            let value = match value {
                Value::Is(t) => {
                    if set(s, parent, p, t, c) {
                        return;
                    }
                    Cow::Owned(Value::Unset)
                }
                Value::Later(t) => match substitute(t, &custom) {
                    Some(t) => match wide(&t) {
                        Some(w) => Cow::Owned(w),
                        None if set(s, parent, p, &t, c) => return,
                        None => Cow::Owned(Value::Unset),
                    },
                    None => Cow::Owned(Value::Unset),
                },
                Value::Short(whole) => {
                    let at = Rc::as_ptr(whole);
                    let n = short.iter().position(|(own, _)| *own == at).unwrap_or_else(|| {
                        let parts = substitute(&whole.1, &custom).and_then(|t| expand(&whole.0, &t)).unwrap_or_default();
                        short.push((at, parts));
                        short.len() - 1
                    });
                    // A start or an end keeps its own name in the list of a short property.
                    let mine = short[n].1.iter().find(|(own, _)| own.physical(s.is_rtl()) == p).map(|(_, v)| v);
                    match mine.map(|t| (wide(t), t)) {
                        Some((Some(w), _)) => Cow::Owned(w),
                        Some((None, t)) if set(s, parent, p, t, c) => return,
                        _ => Cow::Owned(Value::Unset),
                    }
                }
                value => Cow::Borrowed(value),
            };
            match &*value {
                Value::Inherit => p.copy(parent, s),
                Value::Initial => p.copy(&initial, s),
                _ if p.inherited() => p.copy(parent, s),
                _ => p.copy(&initial, s),
            }
            if p == Prop::Color && !matches!(&*value, Value::Inherit | Value::Unset | Value::Revert) && c.dark {
                s.color = crate::values::Rgba::WHITE;
            }
        };
        if let Some(v) = won[Prop::Direction as usize] {
            apply(&mut s, parent, Prop::Direction, v, &c);
        }
        let won = pick(s.is_rtl(), None);
        if let Some(v) = won[Prop::ColorScheme as usize] {
            apply(&mut s, parent, Prop::ColorScheme, v, &c);
        }
        c.dark = s.dark_scheme.1 || s.dark_scheme.0 && self.env.dark;
        if rem.is_none() && c.dark {
            s.color = crate::values::Rgba::WHITE;
        }
        // A fixed font without a size of its own is smaller, as it is everywhere.
        if let Some(v) = won[Prop::FontFamily as usize] {
            apply(&mut s, parent, Prop::FontFamily, v, &c);
        }
        let fixed = |s: &Style| *s.font_family == [Family::Mono];
        let scale = match (fixed(parent), fixed(&s)) {
            (false, true) => 13.0 / 16.0,
            (true, false) => 16.0 / 13.0,
            _ => 1.0,
        };
        let measure_unit = |s: &Style, c: &mut Context| (c.ex, c.ch) = measure(s);
        measure_unit(&s, &mut c);
        match won[Prop::FontSize as usize] {
            Some(v) => {
                let mut above = (**parent).clone();
                above.font_size *= scale;
                c.em = above.font_size;
                apply(&mut s, &above, Prop::FontSize, v, &c);
                let keyword = matches!(v, Value::Is(t) if matches!(&t[..], [Token::Ident(w)] if !matches!(&**w, "smaller" | "larger")));
                if keyword && fixed(&s) {
                    s.font_size *= 13.0 / 16.0;
                }
            }
            None => s.font_size = parent.font_size * scale,
        }
        c.em = s.font_size;
        if rem.is_none() {
            c.rem = s.font_size;
        }
        for p in [Prop::FontWeight, Prop::FontStyle] {
            if let Some(v) = won[p as usize] {
                apply(&mut s, parent, p, v, &c);
            }
        }
        measure_unit(&s, &mut c);
        let line = |s: &Style| match s.line_height {
            LineHeight::Normal => s.font_size * 1.2,
            LineHeight::Times(n) => n * s.font_size,
            LineHeight::Px(n) => n,
        };
        c.line = line(parent);
        if let Some(v) = won[Prop::LineHeight as usize] {
            apply(&mut s, parent, Prop::LineHeight, v, &c);
        }
        c.line = line(&s);
        for (n, v) in won.iter().enumerate() {
            let p = Prop::ALL[n];
            if matches!(p, Prop::Direction | Prop::ColorScheme | Prop::FontFamily | Prop::FontSize | Prop::FontWeight | Prop::FontStyle | Prop::LineHeight) {
                continue;
            }
            if let Some(v) = v {
                apply(&mut s, parent, p, v, &c);
            }
        }
        s
    }

    /// The custom properties of an element: its own with every `var()` in them done, and those from above.
    fn custom(&self, parent: &Style, all: &[(&Decl, Origin, u32)]) -> Rc<Custom> {
        let mut own: BTreeMap<Rc<str>, Option<Rc<[Token]>>> = BTreeMap::new();
        let mut skipped: Vec<(&Rc<str>, Origin, u32, bool)> = Vec::new();
        for (d, origin, layer) in all {
            let What::Custom(name) = &d.what else { continue };
            if own.contains_key(name) || skipped.iter().any(|(n, o, l, whole)| *n == name && o == origin && (*whole || l == layer)) {
                continue;
            }
            let value = match &d.value {
                Value::Is(t) => Some(t.clone()),
                Value::Initial => None,
                Value::Revert | Value::RevertLayer => {
                    skipped.push((name, *origin, *layer, d.value == Value::Revert));
                    continue;
                }
                _ => match parent.custom.get(name) {
                    Some(t) => Some(t.clone()),
                    None => None,
                },
            };
            own.insert(name.clone(), value);
        }
        if own.is_empty() {
            return parent.custom.clone();
        }
        // Each name is done when those that it speaks of are. One that comes back to itself has no value.
        struct Solver<'a> {
            own: &'a BTreeMap<Rc<str>, Option<Rc<[Token]>>>,
            up: &'a Custom,
            out: RefCell<BTreeMap<Rc<str>, Option<Rc<[Token]>>>>,
            open: RefCell<Vec<Rc<str>>>,
            looped: RefCell<Vec<Rc<str>>>,
            bad: RefCell<Vec<Rc<str>>>,
        }
        impl Solver<'_> {
            fn get(&self, name: &str) -> Option<Rc<[Token]>> {
                if let Some(Some(t)) = self.out.borrow().get(name) {
                    return Some(t.clone());
                }
                let Some((name, value)) = self.own.get_key_value(name) else { return self.up.get(name).cloned() };
                let at = self.open.borrow().iter().position(|n| n == name);
                if let Some(at) = at {
                    let open = self.open.borrow();
                    self.looped.borrow_mut().extend(open[at..].iter().cloned());
                    return None;
                }
                if self.bad.borrow().contains(name) || self.open.borrow().len() > 64 {
                    return None;
                }
                let value = value.clone()?;
                self.open.borrow_mut().push(name.clone());
                let done = if value.iter().any(|t| matches!(t, Token::Function(_))) { replace(&value, &|n| self.get(n), &mut { MOST }).map(Rc::from) } else { Some(value) };
                self.open.borrow_mut().pop();
                let done = done.filter(|_| !self.looped.borrow().contains(name));
                match &done {
                    Some(t) => {
                        self.out.borrow_mut().insert(name.clone(), Some(t.clone()));
                    }
                    None => self.bad.borrow_mut().push(name.clone()),
                }
                done
            }
        }
        // Without a value of its own, a name has none, whatever it is above.
        let out = own.keys().map(|n| (n.clone(), None)).collect();
        let solver = Solver { own: &own, up: &parent.custom, out: RefCell::new(out), open: RefCell::default(), looped: RefCell::default(), bad: RefCell::default() };
        for name in own.keys() {
            solver.get(name);
        }
        Rc::new(Custom::new(solver.out.into_inner(), &parent.custom))
    }
}

type Parts = Vec<(Prop, Vec<Token>)>;
const COUNT: usize = Prop::ALL.len();
/// A value is at most this many tokens when all its `var()` are done.
const MOST: usize = 50_000;

fn wide(t: &[Token]) -> Option<Value> {
    let [Token::Ident(w)] = trim(t) else { return None };
    Some(match &*w.to_ascii_lowercase() {
        "inherit" => Value::Inherit,
        "initial" => Value::Initial,
        "unset" | "revert" | "revert-layer" => Value::Unset,
        _ => return None,
    })
}

fn substitute(t: &[Token], custom: &Custom) -> Option<Vec<Token>> {
    replace(t, &|n| custom.get(n).cloned(), &mut { MOST })
}
fn replace(t: &[Token], get: &dyn Fn(&str) -> Option<Rc<[Token]>>, left: &mut usize) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut n = 0;
    while n < t.len() {
        *left = left.checked_sub(1)?;
        let Token::Function(f) = &t[n] else {
            out.push(t[n].clone());
            n += 1;
            continue;
        };
        if !matches!(&**f, "var" | "env") {
            out.push(t[n].clone());
            n += 1;
            continue;
        }
        let end = past_block(t, n);
        let inside = if t[end - 1] == Token::Close(')') && end > n + 1 { &t[n + 1..end - 1] } else { &t[n + 1..end] };
        let comma = inside.iter().position(|t| *t == Token::Comma);
        let (name, rest) = (trim(&inside[..comma.unwrap_or(inside.len())]), comma.map(|n| &inside[n + 1..]));
        let Some(Token::Ident(name)) = name.first() else { return None };
        let found = if &**f == "env" { name.starts_with("safe-area-inset-").then(|| Rc::from([Token::Dim(0.0, "px".into())])) } else { get(name) };
        match (found, rest) {
            (Some(value), _) => {
                *left = left.checked_sub(value.len())?;
                out.extend(value.iter().cloned());
            }
            (None, Some(rest)) => out.extend(replace(rest, get, left)?),
            (None, None) => return None,
        }
        n = end;
    }
    Some(out)
}

/// What a style becomes by what it is in and by what its own values ask of each other.
pub(crate) fn adjust(s: &mut Style, container: Display, root: bool) {
    for n in 0..4 {
        if matches!(s.border_style[n], BorderStyle::None | BorderStyle::Hidden) {
            s.border_width[n] = 0.0;
        } else if s.border_width[n] > 0.0 && s.border_width[n] < 1.0 {
            s.border_width[n] = 1.0;
        }
    }
    if s.outline_style == BorderStyle::None {
        s.outline_width = 0.0;
    }
    if s.rule_style == BorderStyle::None {
        s.rule_width = 0.0;
    }
    if s.is_placed() {
        s.float = Float::None;
    }
    if s.old_box && s.line_clamp.is_some() {
        s.display = if s.display == Display::InlineFlex { Display::InlineBlock } else { Display::FlowRoot };
    }
    let item = matches!(container, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
    if s.display != Display::None && s.display != Display::Contents && (root || item || s.is_placed() || s.float != Float::None) {
        s.in_line = s.display.is_inline();
        s.display = s.display.blockified();
    }
    if root && s.display == Display::Contents {
        s.display = Display::Block;
    }
    if item && !s.is_placed() {
        s.float = Float::None;
    }
    // Only what is placed, and what is in a flex or grid box, has a place in front or behind.
    if s.position == Position::Static && !item {
        s.z_index = None;
    }
    // One side cannot stay open when the other is cut.
    let open = |o: Overflow| matches!(o, Overflow::Visible | Overflow::Clip);
    if open(s.overflow[0]) != open(s.overflow[1]) {
        for o in &mut s.overflow {
            *o = match *o {
                Overflow::Visible => Overflow::Auto,
                Overflow::Clip => Overflow::Hidden,
                own => own,
            };
        }
    }
}

impl Buckets {
    /// Put an entry where the elements that it can match look for it.
    fn put(&mut self, parts: &[Part], at: u32, depth: u32) {
        let id = parts.iter().find_map(|p| if let Part::Id(id) = p { Some(id) } else { None });
        let class = parts.iter().find_map(|p| if let Part::Class(c) = p { Some(c) } else { None });
        let tag = parts.iter().find_map(|p| if let Part::Tag(lower, name) = p { Some((*lower, *name)) } else { None });
        if let Some(id) = id {
            self.ids.entry(id.to_ascii_lowercase()).or_default().push(at);
        } else if let Some(class) = class {
            self.classes.entry(class.to_ascii_lowercase()).or_default().push(at);
        } else if let Some((lower, name)) = tag {
            self.tags.entry(lower).or_default().push(at);
            if name != lower {
                self.tags.entry(name).or_default().push(at);
            }
        } else if let Some(Part::Is(all, _)) = parts.iter().find(|p| matches!(p, Part::Is(..))).filter(|_| depth < 8) {
            for s in all.iter() {
                self.put(&s.parts[0].0, at, depth + 1);
            }
        } else {
            self.rest.push(at);
        }
    }
}

/// Whether an element is one of HTML that only holds text for others to read.
pub fn is_hidden_kind(e: &Element) -> bool {
    e.ns == Ns::Html && matches!(e.name, a::SCRIPT | a::STYLE | a::TEMPLATE | a::HEAD | a::TITLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::{Color, Len, Rgba};
    use breener_dom::Kind;

    /// The style of the element with the ID `x` in a small document: `html`, `div`, and the element inside each other.
    fn style(css: &str, name: &str, attrs: &[(&str, &str)]) -> Style {
        let mut doc = Document::new();
        let root = doc.root();
        let mut at = root;
        for (name, attrs) in [("html", &[][..]), ("div", &[("class", "box")][..]), (name, attrs)] {
            let attrs = attrs.iter().map(|(n, v)| breener_dom::Attr::plain(Atom::new(n), v)).collect();
            let e = doc.element(Ns::Html, Atom::new(name), attrs);
            doc.append(at, e);
            at = e;
        }
        let text = doc.create(Kind::Text("t".into()));
        doc.append(at, text);
        let sheet = Rc::new(Tree::new(parse(css, &|u| u.into())));
        let make = |s: &[Rc<Tree>]| Cascade::new(s, Env::default(), Quirks::No);
        let rules = crate::restyle::Rules { page: make(&[sheet]), shadows: HashMap::new(), plain: Rc::new(make(&[])) };
        let styles = rules.styles(&crate::restyle::Asker { doc: &doc, seen: &crate::Seen::default(), measure: &|_| (0.5, 0.5), resolve: &|u| u.into() });
        (*styles.of(at).expect("a style").style).clone()
    }
    fn color(css: &str) -> [u8; 4] {
        style(css, "p", &[("id", "x"), ("class", "a b")]).color.0
    }
    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn who_wins() {
        for css in [
            "p { color: blue } .a { color: red }", ".a { color: red !important } #x { color: blue }", "@layer one { #x { color: blue } } p { color: red }",
            "@layer one, two; @layer two { p { color: red } } @layer one { #x { color: blue } }",
            "@layer one { p { color: red !important } } #x { color: blue !important }", ".box { color: red } p { color: revert; }",
            "p { color: red } @layer one { p { color: blue } } ", "@layer one { p { color: red } } @layer two { p { color: blue } .a { color: revert-layer } }",
            "html { color: red } .box { color: blue } .a { color: blue } #x { color: inherit } .box { color: red }",
            "@layer one { @layer in { #x { color: blue } } p { color: red } }", ":is(.a, #none) { color: red } p.b.a { color: blue }",
        ] {
            assert_eq!(color(css), RED, "{css}");
        }
    }

    #[test]
    fn custom_properties() {
        for css in [
            "html { --c: red } p { color: var(--c) }", "p { --a: var(--b); --b: red; color: var(--a) }", "p { color: var(--none, red) }",
            ".box { color: red } p { --a: var(--b); --b: var(--a); color: var(--a) }", "p { --a: var(--a); color: var(--a, red) }",
            "p { --r: 255; color: rgb(var(--r), 0, 0) }", ".box { color: red } p { color: blue; color: var(--none) }",
        ] {
            assert_eq!(color(css), RED, "{css}");
        }
        let s = style("p { --m: 1px 2px; margin: var(--m); --w: 3px; width: calc(var(--w) * 2) }", "p", &[]);
        assert_eq!((&s.margin[1], &s.margin[2], &s.width), (&Len::Px(2.0), &Len::Px(1.0), &Len::Px(6.0)));
        // Each doubles the one before: a billion, if nobody counted.
        let mut css = String::from("p { --a0: x x;");
        for n in 0..40 {
            css += &format!("--a{}: var(--a{n}) var(--a{n});", n + 1);
        }
        style(&(css + "margin: var(--a40) }"), "p", &[]);
    }

    #[test]
    fn what_is_computed() {
        let s = style(".box { font-size: 20px } p { font-size: 1.5em; width: 2em; height: 1rem; float: left; display: inline; border: 2px; line-height: 2 }", "p", &[]);
        assert_eq!((s.font_size, &s.width, &s.height, s.display), (30.0, &Len::Px(60.0), &Len::Px(16.0), Display::Block));
        assert_eq!((s.border_width[0], s.line_height), (0.0, LineHeight::Times(2.0)));
        let s = style("", "code", &[]);
        assert_eq!(s.font_size, 13.0);
        let s = style("p { margin-inline-start: 5px; text-align: left }", "p", &[("dir", "rtl"), ("style", "padding-inline: 1px 2px")]);
        assert_eq!((&s.margin[1], &s.margin[3], &s.padding[1], &s.padding[3]), (&Len::Px(5.0), &Len::ZERO, &Len::Px(1.0), &Len::Px(2.0)));
        let s = style("", "hr", &[("width", "50%"), ("color", "#f00")]);
        assert_eq!((&s.width, s.color), (&Len::Part(0.5), Rgba(RED)));
        let s = style("", "table", &[("bgcolor", "red"), ("cellspacing", "0")]);
        assert_eq!((s.bg_color, s.border_spacing), (Color::Is(Rgba(RED)), (0.0, 0.0)));
    }
}
