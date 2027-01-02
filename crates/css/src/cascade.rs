//! Which declarations an element gets, and its style from them (CSS Cascade 5).

use crate::hints;
use crate::media::{Around, Env};
use crate::properties::{expand, set};
use crate::selector::{Comb, Matcher, Part, Pseudo, Selector};
use crate::sheet::{parse, parse_inline, Block, Decl, FontFace, NamedForms, Resolve, Sheet, Value, What};
use crate::style::*;
use crate::syntax::{past_block, trim, Token};
use crate::values::Context;
use breener_dom::{a, Atom, Document, Element, NodeId, Ns, Quirks};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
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

/// The room in boxes that rules may ask for, by their elements.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Sizes(pub HashMap<NodeId, (f32, f32)>);

/// Who says it: the browser, an old attribute, or the page. Later ones win.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
enum Origin {
    Browser,
    Hint,
    Page,
}
/// The layer of all that is in none, which wins, and the one of what an element itself says.
const NO_LAYER: u32 = u32::MAX;
const INLINE: u32 = NO_LAYER - 1;

struct Entry {
    selectors: Rc<[Selector]>,
    /// Which of the selectors.
    n: usize,
    block: Rc<Block>,
    origin: Origin,
    layer: u32,
    order: u32,
    important: bool,
    /// What it asks of the boxes around: its sheet, and the place there.
    around: Option<(Rc<Sheet>, usize)>,
}
impl Entry {
    fn selector(&self) -> &Selector {
        &self.selectors[self.n]
    }
}

/// The bits of a name of a kind. The same ones can be those of another name, by chance.
fn bits(kind: char, name: &str) -> [u16; 3] {
    // FNV, whose lowest bits say the least.
    let h = name.bytes().fold(0xcbf2_9ce4_8422_2325 ^ kind as u64, |h, b| (h ^ u64::from(b.to_ascii_lowercase())).wrapping_mul(0x100_0000_01b3));
    [20, 34, 48].map(|n| (h >> n) as u16 & 1023)
}
/// The names of an element, or of those above one, as bits. What is not there has hardly ever all of its bits: a page's
/// root alone may have thirty classes.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Filter([u64; 16]);
impl Default for Filter {
    fn default() -> Self {
        let mut all = [0; 16];
        all[0] = 1;
        Self(all)
    }
}
impl Filter {
    fn add(&mut self, kind: char, name: &str) {
        for n in bits(kind, name) {
            self.0[usize::from(n >> 6)] |= 1 << (n & 63);
        }
    }
    fn has(&self, need: &Need) -> bool {
        need.0.iter().all(|n| self.0[usize::from(n >> 6)] >> (n & 63) & 1 == 1)
    }
    /// The same with the names of an element.
    fn element(mut self, e: &Element) -> Self {
        self.add('t', e.name.as_str());
        if let Some(id) = e.attr(a::ID) {
            self.add('#', id);
        }
        for c in e.classes() {
            self.add('.', c);
        }
        self
    }
    /// The names of an element and those of its attributes.
    fn whole(e: &Element) -> Self {
        let mut own = Self::default().element(e);
        e.attrs.iter().for_each(|at| own.add('[', at.name.as_str()));
        own
    }
}
/// The bits of the names that a selector asks for, or of the first ones of many. The first bit is always there.
#[derive(Clone, Copy, Default)]
struct Need([u16; 12]);
impl Need {
    fn part(&mut self, n: &mut usize, part: &Part) {
        let own = match part {
            Part::Tag(lower, _) => bits('t', lower.as_str()),
            Part::Id(id) => bits('#', id),
            Part::Class(c) => bits('.', c),
            Part::Attr { lower, .. } => bits('[', lower.as_str()),
            _ => return,
        };
        if let Some(place) = self.0.get_mut(*n..*n + 3) {
            place.copy_from_slice(&own);
            *n += 3;
        }
    }
    /// What an element has to have itself for a selector.
    fn own(s: &Selector) -> Self {
        let (mut out, mut n) = (Self::default(), 0);
        s.parts[0].0.iter().for_each(|p| out.part(&mut n, p));
        out
    }
    /// What has to be somewhere above it.
    fn above(s: &Selector) -> Self {
        let (mut out, mut n) = (Self::default(), 0);
        for (k, (parts, _)) in s.parts.iter().enumerate().skip(1) {
            if matches!(s.parts[k - 1].1, Comb::Below | Comb::Child) {
                parts.iter().filter(|p| !matches!(p, Part::Attr { .. })).for_each(|p| out.part(&mut n, p));
            }
        }
        out
    }
}

/// The styles of an element and of what its sheet puts into it.
#[derive(Clone, Debug)]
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
#[derive(Default, Debug)]
pub struct Styles {
    all: Vec<Option<Computed>>,
    /// Whether the document has more elements, which wait for the next time.
    pub part: bool,
}
impl Styles {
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
pub type Measure<'a> = &'a dyn Fn(&Style) -> (f32, f32, f32);

#[derive(Default)]
struct Buckets {
    ids: HashMap<String, Vec<u32>>,
    classes: HashMap<String, Vec<u32>>,
    tags: HashMap<Atom, Vec<u32>>,
    rest: Vec<u32>,
}

/// The sheets of a page for one window, ready to be asked.
pub struct Cascade {
    entries: Vec<Entry>,
    /// What an element and those above it have to have for each entry, side by side: most entries end here.
    sieve: Vec<[Need; 2]>,
    buckets: Buckets,
    pub fonts: Vec<FontFace>,
    pub forms: Vec<NamedForms>,
    env: Env,
    /// The custom properties that came of those above and of these declarations. Some sheets give fifty to every element.
    customs: RefCell<Customs>,
}
/// By the place of the ones above, which are kept with the answer, and by the places of the declarations.
type Customs = HashMap<(*const Custom, Vec<*const Decl>), (Rc<Custom>, Rc<Custom>)>;

thread_local!(static BROWSER: [Rc<Sheet>; 3] = {
    let none = |u: &str| u.to_owned();
    [Rc::new(parse(include_str!("ua.css"), &none)), Rc::new(parse(include_str!("quirks.css"), &none)), Rc::new(parse(include_str!("hints.css"), &none))]
});

struct Flat {
    rules: Vec<(Rc<Sheet>, usize, Origin, Option<usize>)>,
    /// Names of layers as they come.
    layers: Vec<Vec<Rc<str>>>,
    fonts: Vec<FontFace>,
    forms: Vec<NamedForms>,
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
        self.forms.extend(sheet.forms.iter().cloned());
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
        let mut flat = Flat { rules: Vec::new(), layers: Vec::new(), fonts: Vec::new(), forms: Vec::new(), sheets: 0 };
        let [ua, old, hints] = BROWSER.with(Clone::clone);
        flat.add(&ua, &[], Origin::Browser, &[], &env, 0);
        if quirks == Quirks::Yes {
            flat.add(&old, &[], Origin::Browser, &[], &env, 0);
        }
        flat.add(&hints, &[], Origin::Hint, &[], &env, 0);
        for tree in sheets {
            flat.add(&tree.sheet, &tree.imports, Origin::Page, &[], &env, 0);
        }
        let ranks = flat.ranks();
        let mut own = Self { entries: Vec::new(), sieve: Vec::new(), buckets: Buckets::default(), fonts: flat.fonts, forms: flat.forms, env, customs: RefCell::default() };
        for (order, (sheet, n, origin, layer)) in flat.rules.iter().enumerate() {
            let rule = &sheet.rules[*n];
            let important = rule.block.iter().any(|d| d.important);
            for (n, selector) in rule.selectors.iter().enumerate() {
                if selector.pseudo == Some(Pseudo::Other) {
                    continue;
                }
                let at = own.entries.len() as u32;
                own.sieve.push([Need::own(selector), Need::above(selector)]);
                own.entries.push(Entry {
                    selectors: rule.selectors.clone(),
                    n,
                    block: rule.block.clone(),
                    origin: *origin,
                    layer: layer.map_or(NO_LAYER, |l| ranks[l]),
                    order: order as u32,
                    important,
                    around: rule.around.map(|n| (sheet.clone(), n)),
                });
                own.buckets.put(&selector.parts[0].0, at, 0);
            }
        }
        own
    }

    /// The entries that may match an element with these names above it.
    fn candidates(&self, e: &Element, above: &Filter, out: &mut Vec<u32>) {
        out.clear();
        let own = Filter::whole(e);
        let mut add = |all: &[u32]| out.extend(all.iter().filter(|n| {
            let [a, b] = &self.sieve[**n as usize];
            own.has(a) && above.has(b)
        }));
        add(&self.buckets.rest);
        let lower = |s: &str| -> String { s.to_ascii_lowercase() };
        if let Some(l) = self.buckets.tags.get(&e.name) {
            add(l);
        }
        if let Some(l) = e.attr(a::ID).and_then(|id| self.buckets.ids.get(&lower(id))) {
            add(l);
        }
        for c in e.classes() {
            if let Some(l) = self.buckets.classes.get(&*if c.bytes().any(|b| b.is_ascii_uppercase()) { Cow::Owned(lower(c)) } else { Cow::Borrowed(c) }) {
                add(l);
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Whether some rule asks for the size of a box around.
    pub fn asks_sizes(&self) -> bool {
        self.entries.iter().any(|e| e.around.is_some())
    }

    /// The styles of all elements of a document, or of the first MOST of them. SIZES are those of a layout before this
    /// one, if there was any.
    pub fn styles(&self, doc: &Document, target: Option<NodeId>, measure: Measure, resolve: Resolve, sizes: &Sizes, most: usize) -> Styles {
        let matcher = Matcher::new(doc, target);
        let page = hints::Page::new(doc);
        let mut out = Styles { all: Vec::new(), part: false };
        let mut left = most;
        out.all.resize_with(doc.places(), || None);
        let Some(html) = doc.html() else { return out };

        struct Level {
            node: NodeId,
            computed: Computed,
            filter: Filter,
            /// How the nearest box around lays out what is in it.
            container: Display,
            /// The room in the nearest box whose size can be asked for.
            near: (f32, f32),
        }
        type Key = (*const Style, Display, Vec<u32>, String, [u32; 2]);
        let mut cache: HashMap<Key, (Rc<Style>, Computed)> = HashMap::new();
        let mut inline: HashMap<Box<str>, Rc<Block>> = HashMap::new();
        let mut stack: Vec<Level> = Vec::new();
        let (mut found, mut matched) = (Vec::new(), Vec::new());
        let first = Rc::new(Style::initial(false));
        let mut rem = 16.0;
        let mut whole_open = true;
        let mut here = Some(html);
        while let Some(id) = here {
            let Some(e) = doc.el(id) else {
                here = doc.beyond(id, html);
                continue;
            };
            if left == 0 {
                out.part = true;
                break;
            }
            left -= 1;
            let parent = doc.parent(id);
            while stack.last().is_some_and(|l| Some(l.node) != parent) {
                stack.pop();
            }
            let (above, filter, container, near) = match stack.last() {
                Some(l) => (l.computed.style.clone(), l.filter, l.container, l.near),
                None => (first.clone(), Filter::default(), Display::Block, self.env.viewport),
            };
            let script = e.any_attr(a::LANG).map(Script::of).filter(|s| *s != above.script);
            let above = script.map_or(above.clone(), |script| Rc::new(Style { script, ..(*above).clone() }));
            self.candidates(e, &filter, &mut found);
            matched.clear();
            let size = |name: Option<&str>, kind: Container| stack.iter().rev().find_map(|l| {
                let s = &l.computed.style;
                let fits = name.is_none_or(|n| s.container_name.iter().any(|own| **own == *n)) && match kind {
                    Container::No => true,
                    Container::Width => s.container != Container::No,
                    Container::Both => s.container == Container::Both,
                };
                // One that was not laid out yet can say nothing.
                fits.then(|| if kind == Container::No { Some((0.0, 0.0)) } else { sizes.0.get(&l.node).copied() }.map(|wh| (wh, s.font_size)))
            }).flatten();
            let holds = |around: &Option<(Rc<Sheet>, usize)>| {
                let Some((sheet, n)) = around else { return true };
                let mut at = Some(*n);
                while let Some((own, next)) = at.and_then(|n| sheet.around.get(n)) {
                    if !Around::holds(own, &size) {
                        return false;
                    }
                    at = *next;
                }
                true
            };
            for &n in &found {
                let entry = &self.entries[n as usize];
                if matcher.matches(entry.selector(), id) && holds(&entry.around) {
                    matched.push(n);
                }
            }
            matched.sort_by_key(|&n| self.rank(n));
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
            let has_attr = matched.iter().any(|&n| self.entries[n as usize].selector().pseudo.is_some());
            let key = (Rc::as_ptr(&above), container, matched.clone(), key, [near.0.to_bits(), near.1.to_bits()]);
            let computed = match cache.get(&key) {
                Some((_, c)) => c.clone(),
                None => {
                    let hinted = if key.3.is_empty() { Block::new() } else { hints::hints(doc, id, e, &page, resolve) };
                    let own = style_attr.map(|s| inline.entry(s.into()).or_insert_with(|| Rc::new(parse_inline(s, resolve))).clone());
                    let plain: Vec<u32> = matched.iter().copied().filter(|&n| self.entries[n as usize].selector().pseudo.is_none()).collect();
                    let root = id == html;
                    let mut style = self.compute(&above, &plain, &hinted, own.as_deref(), if root { None } else { Some(rem) }, measure, near);
                    adjust(&mut style, container, root);
                    if asks && style.display == Display::Inline {
                        style.display = Display::InlineBlock;
                    }
                    // The window has what the root says of its overflow, or else what the body says.
                    if root {
                        whole_open = style.overflow == [Overflow::Visible; 2];
                    }
                    if root || whole_open && parent == Some(html) && e.ns == Ns::Html && e.name == a::BODY {
                        style.overflow = [Overflow::Visible; 2];
                    }
                    if root {
                        rem = style.font_size;
                    }
                    if has_attr && !style.bar_width && !style.bar_color && style.overflow.iter().any(|o| matches!(o, Overflow::Auto | Overflow::Scroll)) {
                        let list: Vec<u32> = matched.iter().copied().filter(|&n| self.entries[n as usize].selector().pseudo == Some(Pseudo::Bar)).collect();
                        if !list.is_empty() {
                            let bar = self.compute(&Rc::new(style.clone()), &list, &Block::new(), None, Some(rem), measure, near);
                            let size = |l: &crate::Len| l.of(None).filter(|_| bar.display != Display::None).unwrap_or(0.0).max(0.0);
                            style.bars = [size(&bar.width), size(&bar.height)];
                        }
                    }
                    let style = Rc::new(style);
                    let mut pseudos: Vec<(Pseudo, Rc<Style>)> = Vec::new();
                    if has_attr {
                        for which in [Pseudo::Before, Pseudo::After, Pseudo::Marker, Pseudo::FirstLine, Pseudo::FirstLetter, Pseudo::Placeholder] {
                            let list: Vec<u32> = matched.iter().copied().filter(|&n| self.entries[n as usize].selector().pseudo == Some(which)).collect();
                            if !list.is_empty() {
                                let mut own = self.compute(&style, &list, &Block::new(), None, Some(rem), measure, near);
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
            let display = computed.style.display;
            out.all[id.index()] = Some(computed.clone());
            if display == Display::None {
                here = doc.beyond(id, html);
                continue;
            }
            let container = if display == Display::Contents { container } else { display };
            let near = match (computed.style.container, sizes.0.get(&id)) {
                (Container::Width, Some(s)) => (s.0, near.1),
                (Container::Both, Some(s)) => *s,
                _ => near,
            };
            stack.push(Level { node: id, computed, filter: filter.element(e), container, near });
            here = doc.following(id, html);
        }
        out
    }

    fn rank(&self, n: u32) -> (Origin, u32, u32, u32) {
        let e = &self.entries[n as usize];
        (e.origin, e.layer, e.selector().weight, e.order)
    }

    /// The style from the rules that match, from the weakest to the strongest one.
    fn compute(&self, parent: &Rc<Style>, matched: &[u32], hinted: &Block, inline: Option<&Block>, rem: Option<f32>, measure: Measure, near: (f32, f32)) -> Style {
        // To measure a font, somebody has to open it, and hardly an element asks for that.
        let (style, asked) = self.compute_by(parent, matched, hinted, inline, rem, &|_| (0.5, 0.5, 1.2), near);
        if asked { self.compute_by(parent, matched, hinted, inline, rem, measure, near).0 } else { style }
    }
    /// The same, and whether it depends on what MEASURE says.
    #[allow(clippy::too_many_arguments)]
    fn compute_by(&self, parent: &Rc<Style>, matched: &[u32], hinted: &Block, inline: Option<&Block>, rem: Option<f32>, measure: Measure, near: (f32, f32)) -> (Style, bool) {
        // All declarations from the strongest on, each with its origin and its layer.
        let mut all: Vec<(&Decl, Origin, u32)> = Vec::new();
        let entries = || matched.iter().rev().map(|&n| &self.entries[n as usize]);
        let mut loud: Vec<&Entry> = entries().filter(|e| e.important).collect();
        loud.sort_by_key(|e| (e.origin, e.layer));

        for e in loud.iter().filter(|e| e.origin == Origin::Browser) {
            all.extend(e.block.iter().rev().filter(|d| d.important).map(|d| (d, e.origin, e.layer)));
        }
        if let Some(block) = inline {
            all.extend(block.iter().rev().filter(|d| d.important).map(|d| (d, Origin::Page, INLINE)));
        }
        for e in loud.iter().filter(|e| e.origin != Origin::Browser) {
            all.extend(e.block.iter().rev().filter(|d| d.important).map(|d| (d, e.origin, e.layer)));
        }
        if let Some(block) = inline {
            all.extend(block.iter().rev().filter(|d| !d.important).map(|d| (d, Origin::Page, INLINE)));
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
        let mut c = Context { em: parent.font_size, viewport: self.env.viewport, near, dark: false, ..Context::default() };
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
        s.exact_size = parent.exact_size;
        s.script = parent.script;
        let scale = match (fixed(parent), fixed(&s)) {
            _ if parent.exact_size => 1.0,
            (false, true) => 13.0 / 16.0,
            (true, false) => 16.0 / 13.0,
            _ => 1.0,
        };
        let normal = std::cell::Cell::new(1.2);
        let measure_unit = |s: &Style, c: &mut Context| {
            let (ex, ch, line) = measure(s);
            (c.ex, c.ch) = (ex, ch);
            normal.set(line);
        };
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
            LineHeight::Normal => s.font_size * normal.get(),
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
        (s, c.asked.get())
    }

    /// The custom properties of an element: its own with every `var()` in them done, and those from above.
    fn custom(&self, parent: &Style, all: &[(&Decl, Origin, u32)]) -> Rc<Custom> {
        let own = || all.iter().filter(|d| matches!(d.0.what, What::Custom(_)));
        // What an element itself says, by its style or by old attributes, does not stay where it is, as the rules do.
        if own().next().is_none() || own().any(|d| d.2 == INLINE || d.1 == Origin::Hint) {
            return Self::solve(parent, all);
        }
        let key = (Rc::as_ptr(&parent.custom), own().map(|d| std::ptr::from_ref(d.0)).collect::<Vec<_>>());
        if let Some((_, known)) = self.customs.borrow().get(&key) {
            return known.clone();
        }
        let out = Self::solve(parent, all);
        let mut customs = self.customs.borrow_mut();
        if customs.len() >= 4096 {
            customs.clear();
        }
        customs.insert(key, (parent.custom.clone(), out.clone()));
        out
    }
    fn solve(parent: &Style, all: &[(&Decl, Origin, u32)]) -> Rc<Custom> {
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
        let out = solver.out.into_inner();
        // Some sheets give every element the same ones again.
        if out.iter().all(|(name, v)| v.as_ref() == parent.custom.get(name)) {
            return parent.custom.clone();
        }
        Rc::new(Custom::new(out, &parent.custom))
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
fn adjust(s: &mut Style, container: Display, root: bool) {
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
    if s.contain.1 {
        for o in s.overflow.iter_mut().filter(|o| **o == Overflow::Visible) {
            *o = Overflow::Clip;
        }
    }
    if s.container != Container::No && s.display == Display::Block {
        s.display = Display::FlowRoot;
    }
    let item = matches!(container, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
    if s.display != Display::None && s.display != Display::Contents && (root || item || s.is_placed() || s.float != Float::None) {
        s.in_line = s.display.is_inline();
        s.display = s.display.blockified();
    }
    // The standard leaves open what these do to a cell, and other browsers do nothing with them.
    if s.display == Display::Cell {
        (s.min_height, s.max_height) = (crate::Len::Auto, crate::Len::None);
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
            let attrs = attrs.iter().map(|(n, v)| breener_dom::Attr { ns: breener_dom::AttrNs::None, name: Atom::new(n), value: (*v).into() }).collect();
            let e = doc.element(Ns::Html, Atom::new(name), attrs);
            doc.append(at, e);
            at = e;
        }
        let text = doc.create(Kind::Text("t".into()));
        doc.append(at, text);
        let sheet = Rc::new(Tree::new(parse(css, &|u| u.into())));
        let styles = Cascade::new(&[sheet], Env::default(), Quirks::No).styles(&doc, None, &|_| (0.5, 0.5, 1.2), &|u| u.into(), &Sizes::default(), usize::MAX);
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
