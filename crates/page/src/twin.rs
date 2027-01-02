//! A page that changes, beside one that is made anew from the same tree each time. Whatever happens, both have to look the
//! same: this is how the suite proves that a change that costs only itself leaves nothing behind.

use crate::paint::paint;
use crate::scene::{Item, Layer, View};
use crate::sight::{Loaded, Look, Sight};
use breener_css::style::Style;
use breener_dom::{Change, Document, NodeId};
use breener_layout::{Frag, Tree};
use breener_picture::Image;
use breener_script::World;
use breener_text::Fonts;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

pub type Load = fn(u16) -> Option<Vec<u8>>;

pub struct Twin {
    pub w: Rc<World>,
    old: Sight,
    new: Sight,
    /// The pictures that the window would have, by their numbers.
    shown: [RefCell<HashMap<u32, Image>>; 2],
}

fn fonts(load: Load) -> Fonts {
    Fonts::new(1.0, Box::new(move |n, part| load(u16::try_from(n).ok()?).filter(|_| part.is_none())))
}

impl Twin {
    /// BEFORE lends its fonts, which take long to read.
    pub fn new(doc: Document, before: Option<Self>, load: Load) -> Self {
        let (a, b) = match before {
            Some(t) => (t.old.look.into_inner().fonts, t.new.look.into_inner().fonts),
            None => (fonts(load), fonts(load)),
        };
        let w = World::new();
        *w.doc.borrow_mut() = doc;
        let w = Rc::new(w);
        let twin = Self { old: Sight::new(w.clone(), a), new: Sight::new(w.clone(), b), w, shown: Default::default() };
        twin.view(View { w: 800.0, h: 600.0, scale: 1.0, dark: false });
        twin
    }
    fn both(&self, each: impl Fn(&mut Look)) {
        each(&mut self.old.look.borrow_mut());
        each(&mut self.new.look.borrow_mut());
    }
    pub fn view(&self, view: View) {
        self.both(|l| {
            l.fonts.set_scale(view.scale);
            l.view = view.clone();
            (l.stale, l.scans) = (true, true);
        });
    }
    pub fn target(&self, n: Option<NodeId>) {
        self.both(|l| (l.target, l.stale) = (n, true));
    }
    /// The addresses of pictures that nobody answered yet.
    pub fn wanted(&self) -> Vec<Rc<str>> {
        let mut all: Vec<Rc<str>> = self.old.look.borrow().pictures.wanted.borrow_mut().drain(..).chain(self.new.look.borrow().pictures.wanted.borrow_mut().drain(..)).collect();
        all.sort();
        all.dedup();
        all
    }
    pub fn picture(&self, url: &str, bytes: Option<&[u8]>) {
        self.both(|l| {
            match bytes {
                Some(b) => l.pictures.arrived(url, b.to_vec()),
                None => l.pictures.failed(url),
            }
            (l.stale, l.resized) = (true, true);
        });
    }

    /// Lay both out, and say what is different.
    pub fn compare(&self) -> Result<(), String> {
        self.old.look.borrow_mut().stale = true;
        self.old.settle();
        {
            let mut look = self.new.look.borrow_mut();
            let fresh = look.renewed();
            *look = fresh;
        }
        self.new.settle();
        // Nothing from outside is there.
        self.both(|l| {
            for (url, _) in std::mem::take(&mut l.wants) {
                let url: Rc<str> = url.bare().to_string().into();
                l.sheets.insert(url.clone(), Loaded::Failed);
                l.own_fonts.insert(url, Loaded::Failed);
            }
        });
        let (mut a, mut b) = (self.old.look.borrow_mut(), self.new.look.borrow_mut());
        let (a, b) = (&mut *a, &mut *b);
        let doc = self.w.doc.borrow();
        for n in doc.every_shown() {
            let (x, y) = (a.style(n), b.style(n));
            if x != y {
                return Err(format!("the style of {} is {}\n{}", name(&doc, n), difference(x.map(|s| &**s), y.map(|s| &**s)), tree(&doc, doc.root(), 0)));
            }
        }
        let (x, y) = match (&a.laid, &b.laid) {
            (Some(x), Some(y)) => (x, y),
            (None, None) => return Ok(()),
            (x, _) => return Err(format!("there is a page before: {}", x.is_some())),
        };
        places(&doc, (&x.0, &x.1), (&y.0, &y.1), &mut HashMap::new()).map_err(|e| format!("{e}\n{}before:\n{}anew:\n{}", tree(&doc, doc.root(), 0), written(&doc, &x.0, &x.1, 0), written(&doc, &y.0, &y.1, 0)))?;
        let resolve = |u: &str| u.to_owned();
        a.pictures.start();
        b.pictures.start();
        a.easel.keeps = true;
        let all = (a.whole(), b.whole());
        paint(&x.0, &doc, &a.fonts, &mut a.pictures, a.view.scale, a.view.dark, &x.1, all.0, &resolve, &mut a.easel);
        paint(&y.0, &doc, &b.fonts, &mut b.pictures, b.view.scale, b.view.dark, &y.1, all.1, &resolve, &mut b.easel);
        let (x, y) = (&a.easel, &b.easel);
        if x.canvas != y.canvas {
            return Err(format!("the color behind all: {:?}, {:?}", x.canvas, y.canvas));
        }
        for (l, shown) in [(&mut *a, &self.shown[0]), (&mut *b, &self.shown[1])] {
            l.pictures.near = (0.0, 1200.0);
            // Large ones are slow, and show nothing more than small ones.
            l.pictures.less = 184 << 20;
            l.pictures.settle(&doc, &l.fonts, |id, image| {
                let mut all = shown.borrow_mut();
                match image {
                    Some(i) => drop(all.insert(id, i)),
                    None => drop(all.remove(&id)),
                }
            });
        }
        // Which pictures have no room can depend on their numbers.
        let tight = a.pictures.tight || b.pictures.tight;
        let (x, y) = (&a.easel, &b.easel);
        let mut numbers = HashMap::new();
        for n in 0..x.items.len().max(y.items.len()) {
            let (Some(p), Some(q)) = (x.items.get(n), y.items.get(n)) else {
                return Err(format!("{} things to draw and {}: {:?}\nanew: {:?}", x.items.len(), y.items.len(), &x.items[..x.items.len().min(12)], &y.items[..y.items.len().min(12)]));
            };
            let links = (&*x.links, &*y.links);
            if !same_item(p, q, links, &mut numbers) {
                return Err(format!("number {n} of the things to draw: {p:?}\nanew: {q:?}"));
            }
        }
        let all = self.shown.each_ref().map(|s| s.borrow());
        for (p, q) in numbers {
            let pair = (all[0].get(&p), all[1].get(&q));
            if pair.0 == pair.1 {
                continue;
            }
            // One that was near before may still be there, and nobody has to have one that is not.
            let item = x.items.iter().find(|i| matches!(i, Item::Picture { id, .. } if *id == p));
            let near = matches!(item, Some(Item::Picture { area, .. }) if area[1] < 1200.0 && area[1] + area[3] > 0.0);
            if pair.0.is_some() && pair.1.is_some() || near && !tight {
                return Err(format!("what the picture {p} shows, which is {q} anew: {item:?}, {:?}", pair.0.zip(pair.1).map(|(a, b)| a.pixels.iter().zip(&b.pixels).enumerate().find(|(_, (a, b))| a != b).map(|(n, p)| format!("{n}: {p:?}")))));
            }
        }
        Ok(())
    }
}

fn name(doc: &Document, n: NodeId) -> String {
    doc.el(n).map_or_else(|| format!("{:?}", doc.kind(n)), |e| {
        let all: String = e.attrs.iter().map(|a| format!(" {}={:?}", a.full_name(), a.value)).collect();
        format!("<{}{all}> ({})", e.name, n.index())
    })
}
fn difference(a: Option<&Style>, b: Option<&Style>) -> String {
    let all = |s: Option<&Style>| -> Vec<String> { format!("{s:#?}").lines().map(str::to_owned).collect() };
    let (a, b) = (all(a), all(b));
    let mut out = String::new();
    for (x, y) in a.iter().zip(&b).filter(|(x, y)| x != y).take(6) {
        out.push_str(&format!("{} and anew {}; ", x.trim(), y.trim()));
    }
    if a.len() != b.len() {
        out.push_str(&format!("{} lines and {}", a.len(), b.len()));
    }
    out
}

/// The nodes as lines.
fn tree(doc: &Document, n: NodeId, depth: usize) -> String {
    let what = match doc.kind(n) {
        breener_dom::Kind::Text(t) => format!("{} {:?}", n.index(), t.chars().take(if depth > 1 && doc.parent(n).is_some_and(|p| doc.is(p, breener_dom::a::STYLE)) { 900 } else { 12 }).collect::<String>()),
        _ => name(doc, n),
    };
    let mut out = format!("{}{what}\n", "  ".repeat(depth));
    if let Some(s) = doc.shadow_of(n) {
        out.push_str(&tree(doc, s, depth + 2));
    }
    doc.children(n).for_each(|c| out.push_str(&tree(doc, c, depth + 1)));
    out
}
/// A page as lines: what each part is, and where.
fn written(doc: &Document, t: &Tree, f: &Frag, depth: usize) -> String {
    let b = &t[f.id];
    let what = match &f.piece {
        breener_layout::Piece::Text(t) => format!("{:?}", t.shown),
        breener_layout::Piece::Line => "line".into(),
        breener_layout::Piece::Shape { what, .. } => format!("{what:?}"),
        breener_layout::Piece::Box => format!("{} {:?}", b.node.and_then(|n| doc.el(n)).map_or("-".into(), |e| e.name.to_string()), b.style.display),
    };
    let mut out = format!("{}{} {} {} {} {} {what}\n", "  ".repeat(depth), f.id, f.x, f.y, f.w, f.h);
    f.children.iter().for_each(|c| out.push_str(&written(doc, t, c, depth + 1)));
    out
}
fn places(doc: &Document, (ta, a): (&Tree, &Frag), (tb, b): (&Tree, &Frag), ids: &mut HashMap<u32, u32>) -> Result<(), String> {
    let (x, y) = (&ta[a.id], &tb[b.id]);
    let say = |what: &str| Err(format!("{what} of {}: {a:?}\nanew: {b:?}", x.node.map_or_else(|| "a box without an element".into(), |n| name(doc, n))).chars().take(300).collect());
    if *ids.entry(a.id).or_insert(b.id) != b.id || x.node != y.node {
        return say("the box");
    }
    if x.style != y.style {
        return Err(format!("the style of a box of {:?} is {}", x.node.map(|n| name(doc, n)), difference(Some(&x.style), Some(&y.style))));
    }
    if format!("{:?}", a.piece) != format!("{:?}", b.piece) {
        return say("the piece");
    }
    let numbers = |f: &Frag| {
        let mut all = vec![f.x, f.y, f.w, f.h, f.shift.0, f.shift.1, f.base.unwrap_or(-1e9), f.last.unwrap_or(-1e9)];
        all.extend(f.border.iter().chain(&f.padding));
        all
    };
    // The floats of a block are counted from its own corner or from another one, and the last bits of sums differ.
    if numbers(a).iter().zip(numbers(b)).any(|(p, q)| p.to_bits() != q.to_bits() && !((p - q).abs() <= (p.abs() * 1e-5).max(0.01))) || a.ends != b.ends || a.edges != b.edges {
        return say("the place");
    }
    if a.children.len() != b.children.len() {
        return say("the number of parts");
    }
    for (c, d) in a.children.iter().zip(&b.children) {
        places(doc, (ta, c), (tb, d), ids)?;
    }
    Ok(())
}

fn same_item(a: &Item, b: &Item, links: (&[Arc<str>], &[Arc<str>]), numbers: &mut HashMap<u32, u32>) -> bool {
    match (a, b) {
        (Item::Link { at: p, to: m }, Item::Link { at: q, to: n }) => near(p, q) && links.0.get(*m as usize) == links.1.get(*n as usize),
        (Item::Picture { id: p, area: a1, first: a2, step: a3 }, Item::Picture { id: q, area: b1, first: b2, step: b3 }) => {
            *numbers.entry(*p).or_insert(*q) == *q && near(a1, b1) && near(a2, b2) && near(&[a3.0, a3.1], &[b3.0, b3.1])
        }
        // A part that scrolls has the number of its element, if it has one.
        (Item::Begin { layer: Layer::Scroll { id: p, at: a1, size: a2 } }, Item::Begin { layer: Layer::Scroll { id: q, at: b1, size: b2 } }) => {
            (p == q || p & q & 1 << 31 != 0) && near(a1, b1) && near(&[a2.0, a2.1], &[b2.0, b2.1])
        }
        _ => a == b || digits(a) == digits(b),
    }
}
fn near(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(p, q)| p == q || p.is_nan() && q.is_nan() || (p - q).abs() <= (p.abs() * 1e-5).max(0.01))
}
/// What an item says, with numbers of a hundredth of a pixel.
fn digits(i: &Item) -> String {
    format!("{i:.1?}")
}

/// Say that something else than the document changed a thing that selectors ask for.
pub fn state(doc: &mut Document, n: NodeId) {
    doc.note(Change::State(n));
}
