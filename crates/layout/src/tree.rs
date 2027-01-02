//! The boxes of a document: what is laid out, in the order of the text. A box of blocks has blocks in it, or runs
//! of text and of what stands in lines with it. A block inside an inline box cuts the run in two there.

use crate::counters::{marker_text, Counters, Read};
use crate::images::{self, Natural};
use crate::math::{Math, Part, ATTRS};
use breener_css::restyle::{Marks, TREE};
use breener_css::style::*;
use breener_css::{Computed, Pseudo, Style, Styles};
use breener_dom::{a, Atom, Document, Element, Kind as NodeKind, NodeId, Ns};
use std::cell::OnceCell;
use std::rc::Rc;

pub type BoxId = u32;

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    /// A block, a cell, a flex box, or any other box that holds others. What it does with them is in its style.
    Box,
    /// A box in a line that can be cut where the line ends.
    Inline,
    /// A picture or another thing that comes with its own size.
    Replaced(Replaced),
    /// A part of a formula.
    Math(Math),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Replaced {
    pub what: What,
    pub natural: Natural,
}
#[derive(Clone, PartialEq, Debug)]
pub enum What {
    /// A picture by its address. Empty while there is none to show.
    Image(Rc<str>),
    /// An `svg` element in the page itself.
    Svg(NodeId),
    /// Something that this browser does not show yet, as an empty frame.
    Frame { keeps: bool },
    Check { round: bool, on: bool },
    /// A bar and how much of it is full, from 0 to 1.
    Bar(f32),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Child {
    Block(BoxId),
    Run(Rc<Run>),
}

/// Text and boxes that stand in lines together.
#[derive(Default, PartialEq, Debug)]
pub struct Run {
    pub items: Vec<Item>,
    /// The characters of all text in it, with a U+FFFC for each box in a line.
    pub text: Vec<char>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    /// The start of an inline box, and whether it is the first part of it.
    Open(BoxId, bool),
    /// The end, and whether it is the last part.
    Close(BoxId, bool),
    /// Characters from one place to another, of the box that they are in.
    Text(u32, u32, BoxId),
    /// A box that stands in the line as one.
    Atom(BoxId),
    Br(BoxId),
    Float(BoxId),
    Placed(BoxId),
}

#[derive(Debug)]
pub struct LBox {
    pub node: Option<NodeId>,
    pub style: Rc<Style>,
    pub kind: Kind,
    pub children: Vec<Child>,
    /// The sign of a list's item, when it stands beside the text.
    pub marker: Option<Marker>,
    /// The box around it in the tree. For the box at the top, itself.
    pub parent: BoxId,
    /// How many columns and rows a cell spans, or a column.
    pub span: (u32, u32),
    /// When it was built last, or taken over as it was.
    turn: u32,
    /// Whether it can be taken over, and on what that hangs.
    again: bool,
    keep: Option<Box<Keep>>,
}
/// What a box needs from around it to be the same again, and what it leaves there.
#[derive(Default, Debug)]
struct Keep {
    reads: Vec<Read>,
    ended: Vec<(Rc<str>, i32)>,
    /// The boxes in it that no element has.
    nameless: Vec<BoxId>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Marker {
    pub text: Vec<char>,
    pub image: Option<Rc<str>>,
    pub style: Rc<Style>,
}

pub struct Tree {
    pub boxes: Vec<LBox>,
    /// The first box of each node, by the node's place.
    nodes: Vec<BoxId>,
    fields: bool,
    turn: u32,
    /// Places of boxes that are gone.
    free: Vec<BoxId>,
    /// What the last turn made, or made different, and the boxes that went.
    pub touched: Vec<(BoxId, Differs)>,
    pub gone: Vec<BoxId>,
    order: OnceCell<Rc<[u32]>>,
    top: [BoxId; 2],
}
impl Tree {
    /// How far each box is from the start of the text.
    pub fn order(&self) -> Rc<[u32]> {
        self.order.get_or_init(|| {
            let mut out = vec![0; self.boxes.len()];
            let (mut next, mut waiting) = (0, vec![0]);
            while let Some(b) = waiting.pop() {
                out[b as usize] = next;
                next += 1;
                let first = waiting.len();
                self[b].each_inside(|c| waiting.push(c));
                waiting[first..].reverse();
            }
            out.into()
        }).clone()
    }
    /// Whether anything in it is a field or a button.
    pub fn has_fields(&self) -> bool {
        self.fields
    }
    /// Whether the window does for a box what others do themselves with what is too large for them: the root and the body.
    pub fn is_top(&self, id: BoxId) -> bool {
        id == 0 || self.top.contains(&id)
    }
    /// The boxes of the root and the body.
    pub fn tops(&self) -> impl Iterator<Item = &LBox> {
        self.top.iter().filter_map(|b| self.boxes.get(*b as usize))
    }
    /// The box of an element, if it has one.
    pub fn box_of(&self, n: NodeId) -> Option<BoxId> {
        self.nodes.get(n.index()).copied().filter(|b| self.boxes.get(*b as usize).is_some_and(|b| b.node == Some(n)))
    }
}
impl std::ops::Index<BoxId> for Tree {
    type Output = LBox;
    fn index(&self, id: BoxId) -> &LBox {
        &self.boxes[id as usize]
    }
}

/// What the tree asks about the page.
pub struct Source<'a> {
    pub doc: &'a Document,
    pub styles: &'a Styles,
    /// A whole address from one in the page.
    pub resolve: &'a dyn Fn(&str) -> String,
    /// The size of a picture that is there.
    pub natural: &'a dyn Fn(&str) -> Option<Natural>,
    /// The size of a picture that is there, to show in the place of another one that is not.
    pub instead: &'a dyn Fn(&str, &str) -> Option<Natural>,
    /// The width of the window and the pixels of the screen in one of CSS, for pictures that come in several sizes.
    pub window: (f32, f32),
}

struct Builder<'a> {
    src: &'a Source<'a>,
    boxes: Vec<LBox>,
    counters: Counters,
    quotes: usize,
    depth: usize,
    /// How the first letter of the block around here looks, until it comes.
    letter: Option<Rc<Style>>,
    /// The size of the letters in the formula that is being built, and whether it has room.
    formula: (f32, bool),
    marks: &'a Marks,
    nodes: Vec<BoxId>,
    free: Vec<BoxId>,
    turn: u32,
    fields: bool,
    /// How many of the elements around here have to be built with all that is in them.
    fresh: u32,
    /// The elements that were built, and how often a quote was opened or closed.
    number: u32,
    quoted: u32,
    /// The boxes without an element of the box that is being filled: those from the last turn, and those of this one.
    pool: Vec<BoxId>,
    made: Vec<BoxId>,
    /// What was there before, for the boxes that were built again, and for those that were taken over.
    olds: Vec<(BoxId, LBox)>,
    kept: Vec<(BoxId, Rc<Style>, BoxId)>,
    new: Vec<BoxId>,
}

/// A box that is being filled.
/// A table that nobody wrote, in a line, and where the line was behind it.
struct Waiting {
    table: BoxId,
    parts: Vec<Child>,
    items: usize,
    text: usize,
}
struct Filling {
    tables: Vec<Waiting>,
    id: BoxId,
    children: Vec<Child>,
    run: Run,
    /// The inline boxes that are open now.
    open: Vec<BoxId>,
    /// Whether the last character was a blank that swallows the next one.
    blank: bool,
}

/// The box of a whole page, or None for a page without an element.
pub fn build(src: &Source) -> Option<Tree> {
    rebuild(src, None, &Marks::everything())
}
/// The same after a change, from the tree that was there before. A box keeps its number as long as its element has one.
pub fn rebuild(src: &Source, old: Option<Tree>, marks: &Marks) -> Option<Tree> {
    let html = src.doc.html()?;
    let computed = src.styles.of(html)?;
    let old = old.unwrap_or(Tree { boxes: vec![], nodes: vec![], fields: false, turn: 0, free: vec![], touched: vec![], gone: vec![], order: OnceCell::new(), top: [BoxId::MAX; 2] });
    let mut b = Builder {
        src, boxes: old.boxes, counters: Counters::default(), quotes: 0, depth: 0, letter: None, formula: (1.0, false),
        marks, nodes: old.nodes, free: old.free, turn: old.turn.wrapping_add(1), fields: old.fields, fresh: u32::from(marks.all), number: 1, quoted: 0,
        pool: vec![], made: vec![], olds: vec![], kept: vec![], new: vec![],
    };
    b.nodes.resize(src.doc.places(), BoxId::MAX);
    // The box around the root has the size of the window.
    let style = Style { display: Display::FlowRoot, border_width: [0.0; 4], ..Style::initial(false) };
    if b.boxes.is_empty() {
        b.add(None, Rc::new(style), Kind::Box, 0);
        b.made.clear();
    } else {
        b.pool.push(0);
        b.add(None, Rc::new(style), Kind::Box, 0);
        b.made.clear();
        b.pool = b.olds[0].1.keep.as_ref().map(|k| k.nameless.clone()).unwrap_or_default();
        b.pool.reverse();
    }
    let mut f = Filling::new(0);
    b.element(&mut f, html, computed);
    let children = b.finish(f);
    b.boxes[0].children = children;
    b.boxes[0].keep = Some(Box::new(Keep { nameless: std::mem::take(&mut b.made), ..Keep::default() }));
    Some(b.end())
}

impl LBox {
    /// The boxes right inside this one, those in its lines too.
    pub fn inside(&self) -> Vec<BoxId> {
        let mut out = vec![];
        self.each_inside(|b| out.push(b));
        out
    }
    fn each_inside(&self, mut each: impl FnMut(BoxId)) {
        for c in &self.children {
            match c {
                Child::Block(b) => each(*b),
                Child::Run(r) => r.items.iter().for_each(|i| {
                    if let Item::Open(b, true) | Item::Atom(b) | Item::Br(b) | Item::Float(b) | Item::Placed(b) = i {
                        each(*b);
                    }
                }),
            }
        }
    }
}

impl Builder<'_> {
    /// Say what is different from the turn before, and give back the places of boxes that are in no other one now.
    fn end(mut self) -> Tree {
        let mut touched: Vec<(BoxId, Differs)> = self.new.iter().map(|b| (*b, Differs::Inside)).collect();
        let mut gone = vec![];
        for (id, mut old) in std::mem::take(&mut self.olds) {
            let mut waiting = old.inside();
            waiting.extend(old.keep.iter().flat_map(|k| &k.nameless));
            while let Some(b) = waiting.pop() {
                let own = &mut self.boxes[b as usize];
                if own.turn == self.turn {
                    continue;
                }
                own.turn = self.turn;
                waiting.extend(own.inside());
                waiting.extend(own.keep.take().iter().flat_map(|k| &k.nameless));
                if let Some(n) = own.node.take() {
                    if self.nodes[n.index()] == b {
                        self.nodes[n.index()] = BoxId::MAX;
                    }
                }
                own.children.clear();
                gone.push(b);
            }
            let new = &mut self.boxes[id as usize];
            // Lines that say the same are the same lines.
            for (n, o) in new.children.iter_mut().zip(&mut old.children) {
                if n == o {
                    std::mem::swap(n, o);
                }
            }
            let style = if new.style == old.style { std::mem::swap(&mut new.style, &mut old.style); Differs::No } else { new.style.differs(&old.style) };
            let same = new.kind == old.kind && new.span == old.span && new.children.len() == old.children.len()
                && new.children.iter().zip(&old.children).all(|(n, o)| match (n, o) {
                    (Child::Block(n), Child::Block(o)) => n == o,
                    (Child::Run(n), Child::Run(o)) => n == o,
                    _ => false,
                });
            let marker = match (&new.marker, &old.marker) {
                (Some(n), Some(o)) if n.text == o.text && n.image == o.image => n.style.differs(&o.style),
                (None, None) => Differs::No,
                _ => Differs::Place,
            };
            let all = style.max(marker).max(if new.parent != old.parent { Differs::Inside } else if same { Differs::No } else { Differs::Place });
            if all != Differs::No {
                touched.push((id, all));
            }
        }
        for (id, style, parent) in std::mem::take(&mut self.kept) {
            let own = &mut self.boxes[id as usize];
            let all = if own.parent != parent { Differs::Inside } else { own.style.differs(&style) };
            if all == Differs::No {
                own.style = style;
            } else {
                touched.push((id, all));
            }
        }
        self.free.extend(&gone);
        let top = [self.src.doc.html(), self.src.doc.body()].map(|n| n.map_or(BoxId::MAX, |n| self.nodes[n.index()]));
        Tree { boxes: self.boxes, nodes: self.nodes, fields: self.fields, turn: self.turn, free: self.free, touched, gone, order: OnceCell::new(), top }
    }
}

impl Filling {
    fn new(id: BoxId) -> Self {
        Self { id, children: Vec::new(), run: Run::default(), open: Vec::new(), blank: true, tables: Vec::new() }
    }
}

/// How many elements can be inside each other.
const DEEPEST: usize = 600;
/// How much smaller the letters are that stand low or high.
const SMALLER: f32 = 0.71;

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

impl<'a> Builder<'a> {
    /// The box that an element had in the turn before, if it was not used in this one yet.
    fn known(&self, n: NodeId) -> Option<BoxId> {
        self.nodes.get(n.index()).copied().filter(|b| self.boxes.get(*b as usize).is_some_and(|b| b.node == Some(n) && b.turn != self.turn))
    }
    fn add(&mut self, node: Option<NodeId>, style: Rc<Style>, kind: Kind, parent: BoxId) -> BoxId {
        let own = LBox { node, style, kind, children: Vec::new(), marker: None, parent, span: (1, 1), turn: self.turn, again: false, keep: None };
        let known = match node {
            Some(n) => self.known(n),
            None => std::iter::from_fn(|| self.pool.pop()).find(|b| self.boxes.get(*b as usize).is_some_and(|b| b.node.is_none() && b.turn != self.turn)),
        };
        let id = match known {
            Some(id) => {
                self.olds.push((id, std::mem::replace(&mut self.boxes[id as usize], own)));
                id
            }
            None => {
                let id = match self.free.pop() {
                    Some(id) => {
                        self.boxes[id as usize] = own;
                        id
                    }
                    None => {
                        self.boxes.push(own);
                        (self.boxes.len() - 1) as BoxId
                    }
                };
                self.new.push(id);
                id
            }
        };
        match node {
            None => self.made.push(id),
            Some(n) => {
                let at = self.nodes[n.index()];
                if at == BoxId::MAX || self.boxes[at as usize].node != Some(n) || self.boxes[at as usize].turn != self.turn {
                    self.nodes[n.index()] = id;
                }
                self.fields |= self.src.doc.el(n).is_some_and(|e| matches!(e.name, a::INPUT | a::SELECT | a::TEXTAREA | a::BUTTON));
            }
        }
        id
    }
    /// Take over the box of an element with all that is in it, if nothing in it changed.
    fn take_over(&mut self, n: NodeId, style: &Rc<Style>, parent: BoxId) -> Option<BoxId> {
        if self.fresh > 0 || self.marks.of(n) != 0 || self.letter.is_some() || self.formula != (1.0, false) {
            return None;
        }
        let id = self.known(n).filter(|b| self.boxes[*b as usize].again)?;
        let keep = self.boxes[id as usize].keep.take();
        let same = keep.as_ref().is_none_or(|k| self.counters.same(&k.reads));
        if same {
            if let Some(k) = &keep {
                self.counters.ended(&k.ended);
            }
        }
        let own = &mut self.boxes[id as usize];
        own.keep = keep;
        if !same {
            return None;
        }
        own.turn = self.turn;
        self.kept.push((id, std::mem::replace(&mut own.style, style.clone()), std::mem::replace(&mut own.parent, parent)));
        Some(id)
    }
    fn style(&self, id: BoxId) -> &Rc<Style> {
        &self.boxes[id as usize].style
    }

    /// End the run of text that a box is at. One without anything to see in it goes away.
    fn cut(&mut self, f: &mut Filling) {
        let run = std::mem::take(&mut f.run);
        f.blank = true;
        let seen = run.items.iter().any(|i| match *i {
            Item::Text(from, to, id) => {
                let keeps = self.style(id).collapse != Collapse::Collapse;
                run.text[from as usize..to as usize].iter().any(|c| !blank(*c) || keeps && (*c == '\n' || self.style(id).collapse != Collapse::PreserveBreaks))
            }
            Item::Atom(_) | Item::Br(_) | Item::Float(_) | Item::Placed(_) => true,
            Item::Open(id, _) | Item::Close(id, _) => {
                let s = self.style(id);
                [1, 3].iter().any(|&n| s.border_width[n] > 0.0 || s.padding[n] != breener_css::Len::ZERO || s.margin[n] != breener_css::Len::ZERO)
            }
        });
        if seen {
            f.children.push(Child::Run(Rc::new(run)));
        }
    }
    fn finish(&mut self, mut f: Filling) -> Vec<Child> {
        self.cut(&mut f);
        let id = f.id;
        for t in std::mem::take(&mut f.tables) {
            let children = self.table_parts(t.table, Display::InlineTable, t.parts);
            self.hold(t.table, &children);
            self.boxes[t.table as usize].children = children;
        }
        let display = self.style(id).display;
        let mut children = f.children;
        // A flex or grid box has only boxes in it: text becomes one. What is floated stays what it is.
        if matches!(display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid) {
            children = children.into_iter().filter(|c| !only_blanks(c)).map(|c| match c {
                Child::Run(r) => {
                    let style = Rc::new(self.style(id).anonymous(Display::Block));
                    let own = self.add(None, style, Kind::Box, id);
                    let children = vec![Child::Run(r)];
                    self.hold(own, &children);
                    self.boxes[own as usize].children = children;
                    Child::Block(own)
                }
                block => block,
            }).collect();
        }
        if matches!(display, Display::Table | Display::InlineTable | Display::RowGroup | Display::HeaderGroup | Display::FooterGroup | Display::Row | Display::ColumnGroup | Display::Column) {
            children = self.table_parts(id, display, children);
        } else if children.iter().any(|c| matches!(c, Child::Block(b) if self.style(*b).display.is_table_part())) {
            children = self.wrap(id, children, |d| d.is_table_part(), Display::Table);
        }
        children
    }

    /// Put each row of children that PICK takes into a box of its own (CSS Tables 3, section 2).
    fn wrap(&mut self, parent: BoxId, children: Vec<Child>, pick: impl Fn(Display) -> bool, display: Display) -> Vec<Child> {
        let mut out: Vec<Child> = Vec::new();
        let mut inside: Vec<Child> = Vec::new();
        let mut gap = None;
        for c in children {
            let fits = match &c {
                Child::Block(b) => pick(self.style(*b).display),
                Child::Run(_) => false,
            };
            if fits {
                // Blanks between two of them are nothing, also where blanks count.
                gap = None;
                inside.push(c);
                continue;
            }
            if !inside.is_empty() {
                if gap.is_none() && only_blanks(&c) {
                    gap = Some(c);
                    continue;
                }
                out.push(self.box_of(parent, std::mem::take(&mut inside), display));
                out.extend(gap.take());
            }
            out.push(c);
        }
        if !inside.is_empty() {
            out.push(self.box_of(parent, inside, display));
            out.extend(gap);
        }
        out
    }
    /// What was in one box is in another one, which nobody wrote.
    fn hold(&mut self, own: BoxId, children: &[Child]) {
        for c in children {
            match c {
                Child::Block(b) => self.boxes[*b as usize].parent = own,
                Child::Run(r) => {
                    let mut depth = 0;
                    for i in &r.items {
                        if let Item::Open(b, _) | Item::Atom(b) | Item::Br(b) | Item::Float(b) | Item::Placed(b) = *i {
                            if depth == 0 {
                                self.boxes[b as usize].parent = own;
                            }
                        }
                        match i {
                            Item::Open(..) => depth += 1,
                            Item::Close(..) => depth -= 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    fn box_of(&mut self, parent: BoxId, children: Vec<Child>, display: Display) -> Child {
        let style = Rc::new(self.style(parent).anonymous(display));
        let own = self.add(None, style, Kind::Box, parent);
        let children = if display == Display::Table || display == Display::Row { self.table_parts(own, display, children) } else { children };
        self.hold(own, &children);
        self.boxes[own as usize].children = children;
        Child::Block(own)
    }
    /// A table has rows in it, and a row has cells. What is something else gets the boxes that are missing.
    fn table_parts(&mut self, id: BoxId, display: Display, mut children: Vec<Child>) -> Vec<Child> {
        if matches!(display, Display::ColumnGroup | Display::Column) {
            children.retain(|c| matches!(c, Child::Block(b) if display == Display::ColumnGroup && self.style(*b).display == Display::Column));
            return children;
        }
        let good = |d: Display| match display {
            Display::Table | Display::InlineTable => d.is_table_part() && d != Display::Cell,
            Display::Row => d == Display::Cell,
            _ => d == Display::Row,
        };
        let missing = if display == Display::Row { Display::Cell } else { Display::Row };
        let mut out = Vec::new();
        let mut inside: Vec<Child> = Vec::new();
        for c in children {
            let (fits, placed) = match &c {
                Child::Block(b) => (good(self.style(*b).display), self.style(*b).is_placed()),
                Child::Run(_) => (false, false),
            };
            if fits {
                if inside.last().is_some_and(only_blanks) {
                    inside.pop();
                }
                if !inside.is_empty() {
                    out.push(self.box_of(id, std::mem::take(&mut inside), missing));
                }
                out.push(c);
            } else if inside.is_empty() && only_blanks(&c) {
            } else if placed && inside.is_empty() {
                out.push(c);
            } else {
                inside.push(c);
            }
        }
        if inside.last().is_some_and(only_blanks) {
            inside.pop();
        }
        if !inside.is_empty() {
            out.push(self.box_of(id, inside, missing));
        }
        out
    }

    /// A block is no part of the inline boxes around it, and still goes with them: it is as faint, is drawn when they are,
    /// and has their lines under its text.
    fn look_through(&mut self, open: &[BoxId], id: BoxId) {
        let mut own = Style::clone(self.style(id));
        let mut changed = false;
        for &o in open.iter().rev() {
            let over = self.style(o).clone();
            if over.opacity < 1.0 {
                own.opacity *= over.opacity;
                changed = true;
            }
            if over.position == Position::Relative && matches!(own.position, Position::Static | Position::Relative) && own.z_index.is_none() {
                if own.position == Position::Static {
                    own.inset = Style::default().inset;
                }
                (own.position, own.z_index) = (Position::Relative, over.z_index);
                changed = true;
            }
            if over.decoration.contains(&true) && !own.decoration.contains(&true) {
                own.decoration = over.decoration;
                own.decoration_color = breener_css::Color::Is(over.decoration_color.with(over.color));
                (own.decoration_style, own.decoration_width, own.underline_offset) = (over.decoration_style, over.decoration_width.clone(), over.underline_offset.clone());
                changed = true;
            }
        }
        if changed {
            self.boxes[id as usize].style = Rc::new(own);
        }
    }

    /// Put a block where the box is now. Inline boxes that are open end before it, and go on behind it.
    fn block(&mut self, f: &mut Filling, id: BoxId) {
        let open = f.open.clone();
        for &o in open.iter().rev() {
            f.run.items.push(Item::Close(o, false));
        }
        self.look_through(&open, id);
        self.cut(f);
        f.children.push(Child::Block(id));
        for &o in &open {
            f.run.items.push(Item::Open(o, false));
        }
    }

    fn nodes(&mut self, f: &mut Filling, parent: NodeId) {
        let doc = self.src.doc;
        if doc.has_shadows() {
            for n in doc.shown_children(parent) {
                self.node(f, n);
            }
            return;
        }
        let mut here = doc.first(parent);
        while let Some(n) = here {
            self.node(f, n);
            here = doc.next(n);
        }
    }
    fn node(&mut self, f: &mut Filling, n: NodeId) {
        match self.src.doc.kind(n) {
            NodeKind::Text(t) => {
                let id = f.open.last().copied().unwrap_or(f.id);
                self.text(f, t, id);
            }
            NodeKind::Element(_) => {
                if let Some(c) = self.src.styles.of(n) {
                    self.element(f, n, c);
                }
            }
            _ => {}
        }
    }

    fn element(&mut self, f: &mut Filling, n: NodeId, c: &Computed) {
        let src = self.src;
        let Some(e) = src.doc.el(n) else { return };
        let s = &c.style;
        // No parser makes a page as deep as that, and no script should.
        if s.display == Display::None || self.depth > DEEPEST {
            return;
        }
        let fresh = self.marks.of(n) & TREE != 0;
        self.fresh += u32::from(fresh);
        self.depth += 1;
        self.number += 1;
        let (number, around_number) = (self.number, std::mem::replace(&mut self.counters.now, self.number));
        self.count(n, e, s);
        if s.display == Display::Contents {
            self.pseudo(f, n, c, Pseudo::Before);
            self.nodes(f, n);
            self.pseudo(f, n, c, Pseudo::After);
        } else if e.is(a::BR) {
            let id = f.open.last().copied().unwrap_or(f.id);
            let own = self.add(Some(n), s.clone(), Kind::Inline, id);
            f.run.items.push(Item::Br(own));
            f.blank = true;
        } else if e.is(a::WBR) {
            let id = f.open.last().copied().unwrap_or(f.id);
            push_char(f, '\u{200b}', id);
        } else if e.ns == Ns::MathMl && !matches!(e.name.as_str(), "mtable" | "mtr" | "mtd") {
            let parent = f.open.last().copied().unwrap_or(f.id);
            let around = std::mem::replace(&mut self.formula, (1.0, s.display == Display::Math));
            let own = self.math(n, e, c, parent);
            self.formula = around;
            self.place(f, own);
        } else {
            let parent = f.open.last().copied().unwrap_or(f.id);
            match self.replaced(n, e, s) {
                Some(r) => {
                    let own = self.add(Some(n), s.clone(), Kind::Replaced(r), parent);
                    self.place(f, own);
                }
                None if s.display == Display::Ruby => self.ruby(f, n, c, parent),
                None if s.display == Display::Inline || matches!(s.display, Display::Ruby | Display::RubyText) => self.inline(f, n, c, parent),
                None => if let Some(own) = self.take_over(n, s, parent) {
                    self.place(f, own);
                } else {
                    let again = self.letter.is_none() && self.formula == (1.0, false);
                    let before = self.olds.len();
                    let own = self.add(Some(n), s.clone(), Kind::Box, parent);
                    let old = self.olds.get_mut(before).and_then(|o| o.1.keep.as_mut()).map(|k| k.nameless.clone()).unwrap_or_default();
                    let (pool, made) = (std::mem::replace(&mut self.pool, old), std::mem::take(&mut self.made));
                    self.pool.reverse();
                    let (wrote, reads) = (std::mem::replace(&mut self.counters.wrote, u32::MAX), std::mem::take(&mut self.counters.reads));
                    let quoted = self.quoted;
                    // A first letter is looked for in the blocks in a block, and not in what stands apart.
                    let apart = !matches!(s.display, Display::Block | Display::ListItem) || s.float != Float::None || s.is_placed();
                    let around = if apart { self.letter.take() } else { None };
                    let own_letter = c.pseudo(Pseudo::FirstLetter).filter(|_| matches!(s.display, Display::Block | Display::ListItem | Display::FlowRoot | Display::InlineBlock | Display::Cell | Display::Caption)).cloned();
                    let has = own_letter.is_some();
                    self.letter = own_letter.or(self.letter.take());
                    self.fill(own, n, e, c);
                    let keep = Keep { reads: self.counters.outer_reads(number), ended: self.counters.made_by(number), nameless: std::mem::replace(&mut self.made, made) };
                    self.pool = pool;
                    let b = &mut self.boxes[own as usize];
                    b.again = again && self.counters.wrote >= number && self.quoted == quoted;
                    b.keep = (!keep.reads.is_empty() || !keep.ended.is_empty() || !keep.nameless.is_empty()).then(|| Box::new(keep));
                    self.counters.wrote = self.counters.wrote.min(wrote);
                    let inner = std::mem::replace(&mut self.counters.reads, reads);
                    self.counters.reads.extend(inner.into_iter().filter(|r| r.is_from_before(number)));
                    if has || apart {
                        self.letter = None;
                    }
                    if apart && (s.float != Float::None || s.is_placed()) {
                        self.letter = around;
                    }
                    self.place(f, own);
                }
            }
        }
        self.depth -= 1;
        self.counters.leave(self.depth + 1);
        self.counters.now = around_number;
        self.fresh -= u32::from(fresh);
    }

    /// A part of a formula, with those in it (MathML Core, section 3).
    fn math(&mut self, n: NodeId, e: &Element, c: &Computed, parent: BoxId) -> BoxId {
        let doc = self.src.doc;
        let name = e.name.as_str();
        let part = match name {
            "mi" | "mn" | "mtext" | "ms" => Part::Token,
            "mo" => Part::Op,
            "mspace" => Part::Space,
            "mprescripts" => Part::Before,
            "mfrac" => Part::Fraction,
            "msqrt" | "mroot" => Part::Root,
            "msub" => Part::Scripts(true, false),
            "msup" => Part::Scripts(false, true),
            "msubsup" => Part::Scripts(true, true),
            "munder" => Part::Limits(true, false),
            "mover" => Part::Limits(false, true),
            "munderover" => Part::Limits(true, true),
            "mmultiscripts" => Part::Many,
            "mpadded" => Part::Padded,
            _ => Part::Row,
        };
        let get = |name: &str| e.attr(Atom::new(name));
        let around = self.formula;
        if let Some(d) = get("displaystyle") {
            self.formula.1 = d.eq_ignore_ascii_case("true");
        }
        if let Some((by, n)) = get("scriptlevel").and_then(|v| Some((v.trim().starts_with(['+', '-']), v.trim().parse::<i32>().ok()?.clamp(-10, 10)))) {
            self.formula.0 = if by { self.formula.0 } else { 1.0 } * SMALLER.powi(n);
        }
        let (scale, tall) = self.formula;
        let mut m = Math { part, scale, tall, text: Vec::new(), attrs: ATTRS.iter().filter_map(|a| Some((*a, get(a)?.into()))).collect() };
        let mut children = Vec::new();
        if matches!(part, Part::Token | Part::Op) {
            let text = doc.text(n);
            m.text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
            if name == "mi" && m.text.len() == 1 && get("mathvariant").is_none() {
                m.attrs.push(("slanted", "".into()));
            }
        }
        let is_row = part == Part::Row || part == Part::Padded || name == "msqrt";
        let own = self.add(Some(n), c.style.clone(), Kind::Math(m), parent);
        if !matches!(part, Part::Token | Part::Op | Part::Space | Part::Before) {
            // What is in `msqrt` stands in a row by itself.
            let parent = if name == "msqrt" {
                let style = Rc::new(c.style.anonymous(Display::InlineMath));
                let row = self.add(None, style, Kind::Math(Math { part: Part::Row, scale, tall, text: Vec::new(), attrs: Vec::new() }), own);
                children.push(Child::Block(row));
                row
            } else {
                own
            };
            let mut inside = Vec::new();
            let mut count = 0;
            let mut here = doc.first(n);
            while let Some(k) = here {
                here = doc.next(k);
                let (Some(e), Some(c)) = (doc.el(k), self.src.styles.of(k)) else { continue };
                if c.style.display == Display::None {
                    continue;
                }
                let same = self.formula;
                let smaller = (same.0 * SMALLER, false);
                let yes = |name: &str| get(name).is_some_and(|v| v.eq_ignore_ascii_case("true"));
                self.formula = match part {
                    Part::Fraction => if same.1 { (same.0, false) } else { smaller },
                    Part::Root if !is_row && count > 0 => (same.0 * SMALLER * SMALLER, false),
                    Part::Limits(low, _) if count > 0 && yes(if low && count == 1 { "accentunder" } else { "accent" }) => (same.0, false),
                    Part::Scripts(..) | Part::Limits(..) | Part::Many if count > 0 => smaller,
                    _ => same,
                };
                self.depth += 1;
                let fresh = u32::from(self.marks.of(k) & TREE != 0);
                self.fresh += fresh;
                let id = if e.ns == Ns::MathMl && e.name.as_str() != "mtable" {
                    self.math(k, e, c, parent)
                } else {
                    // A table, or another thing from outside.
                    self.formula.1 = e.attr(Atom::new("displaystyle")).is_some_and(|v| v.eq_ignore_ascii_case("true"));
                    let style = if c.style.display == Display::Inline { Rc::new(Style { display: Display::InlineBlock, ..(*c.style).clone() }) } else { c.style.clone() };
                    let id = self.add(Some(k), style, Kind::Box, parent);
                    self.fill(id, k, e, c);
                    id
                };
                self.depth -= 1;
                self.fresh -= fresh;
                self.formula = same;
                inside.push(Child::Block(id));
                count += 1;
            }
            if name == "msqrt" {
                self.boxes[parent as usize].children = inside;
            } else {
                children = inside;
            }
        }
        self.boxes[own as usize].children = children;
        self.formula = around;
        own
    }

    /// Words with others over them that say how they are read (CSS Ruby 1). Each pair is a box in the line.
    fn ruby(&mut self, f: &mut Filling, n: NodeId, c: &Computed, parent: BoxId) {
        let (doc, styles) = (self.src.doc, self.src.styles);
        let own = self.add(Some(n), c.style.clone(), Kind::Inline, parent);
        f.run.items.push(Item::Open(own, true));
        f.open.push(own);
        let mut words: Vec<NodeId> = Vec::new();
        let mut here = doc.first(n);
        while let Some(k) = here {
            here = doc.next(k);
            let over = doc.el(k).and_then(|e| Some((e, styles.of(k)?))).filter(|(_, c)| c.style.display == Display::RubyText);
            let Some((e, over)) = over else {
                words.push(k);
                continue;
            };
            let s = &c.style;
            let high = match s.line_height {
                LineHeight::Normal => 0.0,
                LineHeight::Times(n) => n * s.font_size,
                LineHeight::Px(px) => px,
            };
            // It may stand in the room that is between the lines anyway.
            let spare = ((high - 1.2 * s.font_size) / 2.0).clamp(0.0, 1.2 * over.style.font_size);
            let mut style = s.anonymous(Display::InlineBlock);
            (style.line_height, style.wrap, style.text_align) = (LineHeight::Normal, Wrap::NoWrap, TextAlign::Center);
            style.margin[0] = breener_css::Len::Px(-spare);
            (style.text_indent, style.collapse) = (breener_css::Len::ZERO, Collapse::Collapse);
            let pair = self.add(None, Rc::new(style), Kind::Box, own);
            let mut inside = Filling::new(pair);
            let top = Style { display: Display::Block, line_height: LineHeight::Normal, ..(*over.style).clone() };
            let top = self.add(Some(k), Rc::new(top), Kind::Box, pair);
            self.fill(top, k, e, over);
            inside.children.push(Child::Block(top));
            for w in words.drain(..) {
                self.node(&mut inside, w);
            }
            let children = self.finish(inside);
            self.boxes[pair as usize].children = children;
            self.place(f, pair);
        }
        for w in words {
            self.node(f, w);
        }
        f.open.pop();
        f.run.items.push(Item::Close(own, true));
    }

    fn inline(&mut self, f: &mut Filling, n: NodeId, c: &Computed, parent: BoxId) {
        let own = self.add(Some(n), c.style.clone(), Kind::Inline, parent);
        f.run.items.push(Item::Open(own, true));
        f.open.push(own);
        self.pseudo(f, n, c, Pseudo::Before);
        if let Some(alt) = self.src.doc.el(n).filter(|e| e.is(a::IMG)).and_then(|e| e.attr(a::ALT)) {
            self.text(f, alt, own);
        }
        self.nodes(f, n);
        self.pseudo(f, n, c, Pseudo::After);
        f.open.pop();
        f.run.items.push(Item::Close(own, true));
    }

    /// What is in a cell of a formula's table is a row.
    fn cell_of_formula(&mut self, inside: &mut Filling, n: NodeId, c: &Computed) {
        let doc = self.src.doc;
        let style = Rc::new(c.style.anonymous(Display::InlineMath));
        let (scale, tall) = self.formula;
        let row = self.add(None, style, Kind::Math(Math { part: Part::Row, scale, tall, text: Vec::new(), attrs: Vec::new() }), inside.id);
        let mut children = Vec::new();
        let mut here = doc.first(n);
        while let Some(k) = here {
            here = doc.next(k);
            let (Some(e), Some(c)) = (doc.el(k), self.src.styles.of(k)) else { continue };
            if c.style.display == Display::None {
                continue;
            }
            children.push(Child::Block(if e.ns == Ns::MathMl && e.name.as_str() != "mtable" {
                self.math(k, e, c, row)
            } else {
                let id = self.add(Some(k), c.style.clone(), Kind::Box, row);
                self.fill(id, k, e, c);
                id
            }));
        }
        self.boxes[row as usize].children = children;
        self.place(inside, row);
    }

    /// What is in a box of its own.
    fn fill(&mut self, own: BoxId, n: NodeId, e: &Element, c: &Computed) {
        let mut inside = Filling::new(own);
        if c.style.display == Display::ListItem {
            self.marker(&mut inside, n, c);
        }
        self.pseudo(&mut inside, n, c, Pseudo::Before);
        if let Some(text) = self.control(n, e) {
            let style = match (text.1, c.pseudo(Pseudo::Placeholder)) {
                (true, Some(s)) => s.clone(),
                _ => c.style.clone(),
            };
            if text.1 {
                let p = self.add(None, Rc::new(Style { display: Display::Inline, ..style.anonymous(Display::Inline) }), Kind::Inline, own);
                inside.run.items.push(Item::Open(p, true));
                inside.open.push(p);
                self.text(&mut inside, &text.0, p);
                inside.open.pop();
                inside.run.items.push(Item::Close(p, true));
            } else {
                self.text(&mut inside, &text.0, own);
            }
        } else if e.ns == Ns::MathMl && e.name.as_str() == "mtd" {
            self.cell_of_formula(&mut inside, n, c);
        } else {
            self.nodes(&mut inside, n);
        }
        self.pseudo(&mut inside, n, c, Pseudo::After);
        let children = self.finish(inside);
        let number = |name: Atom, most: u32, least: u32| e.attr(name).and_then(|v| v.trim().parse::<u32>().ok()).map_or(1, |v| v.clamp(least, most));
        if matches!(e.name, a::TD | a::TH) && e.ns == Ns::Html {
            self.boxes[own as usize].span = (number(a::COLSPAN, 1000, 1), number(a::ROWSPAN, 65534, 0));
        } else if matches!(e.name, a::COL | a::COLGROUP) && e.ns == Ns::Html {
            self.boxes[own as usize].span = (number(a::SPAN, 1000, 1), 1);
        }
        self.boxes[own as usize].children = children;
    }

    /// Put a box into the line or between the blocks, as it asks for.
    fn place(&mut self, f: &mut Filling, own: BoxId) {
        let s = self.style(own).clone();
        let container = self.style(f.id).display;
        let items = matches!(container, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
        let in_line = !f.run.text.is_empty() || !f.open.is_empty() || f.run.items.iter().any(|i| !matches!(i, Item::Open(..) | Item::Close(..)));
        if items && f.open.is_empty() {
            self.cut(f);
            f.children.push(Child::Block(own));
        } else if s.is_placed() {
            if in_line { f.run.items.push(Item::Placed(own)) } else { f.children.push(Child::Block(own)) }
        } else if s.float != Float::None {
            if in_line { f.run.items.push(Item::Float(own)) } else { f.children.push(Child::Block(own)) }
        } else if s.display.is_table_part() && !f.open.is_empty() {
            self.part_in_line(f, own);
        } else if s.display.is_inline() {
            self.letter = None;
            f.run.items.push(Item::Atom(own));
            f.run.text.push('\u{fffc}');
            f.blank = false;
        } else {
            self.block(f, own);
        }
    }

    /// A part of a table without one, in the middle of a line: it gets a table that stands there like a letter, together
    /// with those that follow it.
    fn part_in_line(&mut self, f: &mut Filling, own: BoxId) {
        let (items, text) = (&mut f.run.items, &mut f.run.text);
        let follows = f.tables.last().is_some_and(|t| {
            t.items <= items.len() && t.text <= text.len() && items[t.items..].iter().all(|i| matches!(i, Item::Text(..))) && text[t.text..].iter().all(|c| blank(*c))
        });
        if let (true, Some(t)) = (follows, f.tables.last_mut()) {
            items.truncate(t.items);
            text.truncate(t.text);
            t.parts.push(Child::Block(own));
        } else {
            let parent = self.boxes[own as usize].parent;
            let style = Rc::new(self.style(parent).anonymous(Display::InlineTable));
            let table = self.add(None, style, Kind::Box, parent);
            self.letter = None;
            f.run.items.push(Item::Atom(table));
            f.run.text.push('\u{fffc}');
            f.tables.push(Waiting { table, parts: vec![Child::Block(own)], items: f.run.items.len(), text: f.run.text.len() });
        }
        f.blank = false;
    }

    /// The first letter of a block, in a box of its own, with the quotes and brackets around it (CSS Pseudo 4).
    fn first_letter(&mut self, f: &mut Filling, text: &str, id: BoxId, style: Rc<Style>) {
        let start = text.find(|c| !blank(c)).unwrap_or(text.len());
        let (before, rest) = text.split_at(start);
        let mut end = 0;
        let mut found = false;
        for (n, c) in rest.char_indices() {
            let is_point = breener_text::is_point(c);
            if !(is_point || !found && !blank(c) || found && breener_text::is_mark(c)) {
                break;
            }
            found |= !is_point;
            end = n + c.len_utf8();
        }
        let (own, rest) = rest.split_at(end);
        self.text(f, before, id);
        if style.float != Float::None {
            let letter = self.add(None, style, Kind::Box, id);
            let mut inside = Filling::new(letter);
            self.text(&mut inside, own, letter);
            let children = self.finish(inside);
            self.boxes[letter as usize].children = children;
            self.place(f, letter);
        } else {
            let letter = self.add(None, style, Kind::Inline, id);
            f.run.items.push(Item::Open(letter, true));
            self.text(f, own, letter);
            f.run.items.push(Item::Close(letter, true));
        }
        self.text(f, rest, id);
    }

    /// The language of the text in a box, in small letters and without its region.
    fn language(&self, id: BoxId) -> String {
        let (mut here, doc) = (Some(id), self.src.doc);
        let node = std::iter::from_fn(|| { let b = here?; here = Some(self.boxes[b as usize].parent).filter(|p| *p != b); Some(b) }).take(600).find_map(|b| self.boxes[b as usize].node);
        let lang = node.and_then(|n| std::iter::once(n).chain(doc.ancestors(n)).find_map(|n| doc.el(n)?.any_attr(a::LANG))).unwrap_or("");
        let mut parts = lang.split('-');
        let first = parts.next().unwrap_or("").to_ascii_lowercase();
        // Written in another script than its own, a language has no rules of its own here.
        if parts.any(|p| p.len() == 4 && p.is_ascii() && !p.eq_ignore_ascii_case("latn") && !(first == "el" && p.eq_ignore_ascii_case("grek"))) { String::new() } else { first }
    }

    fn text(&mut self, f: &mut Filling, text: &str, id: BoxId) {
        if self.letter.is_some() && text.contains(|c| !blank(c)) {
            if let Some(style) = self.letter.take() {
                return self.first_letter(f, text, id, style);
            }
        }
        let mut s = self.style(id).clone();
        let changed = if s.text_transform == TextTransform::None { None } else { crate::cases::change(text, s.text_transform, &self.language(id)) };
        if changed.is_some() {
            Rc::make_mut(&mut s).text_transform = TextTransform::None;
        }
        let text = changed.as_deref().unwrap_or(text);
        let start = f.run.text.len();
        let collapses = matches!(s.collapse, Collapse::Collapse | Collapse::PreserveBreaks);
        let breaks = s.collapse == Collapse::PreserveBreaks;
        let mut word = f.run.text.last().is_none_or(|c| !breener_text::is_word(*c));
        let mut gap_has_line = false;
        for c in text.chars() {
            if collapses && blank(c) {
                if breaks && c == '\n' {
                    while f.run.text.len() > start && f.run.text.last() == Some(&' ') {
                        f.run.text.pop();
                    }
                    f.run.text.push('\n');
                    f.blank = true;
                } else if !f.blank {
                    f.run.text.push(' ');
                    f.blank = true;
                    gap_has_line = false;
                }
                gap_has_line |= c == '\n';
                word = true;
                continue;
            }
            // A new line in the source between two Chinese characters is no blank.
            if gap_has_line && f.run.text.len() >= start + 2 && f.run.text.last() == Some(&' ') && wide(c) && wide(f.run.text[f.run.text.len() - 2]) {
                f.run.text.pop();
            }
            gap_has_line = false;
            let c = if s.collapse == Collapse::PreserveSpaces && (c == '\n' || c == '\t') { ' ' } else { c };
            f.blank = false;
            match s.text_transform {
                TextTransform::None => f.run.text.push(c),
                TextTransform::Uppercase => f.run.text.extend(c.to_uppercase()),
                TextTransform::Lowercase => f.run.text.extend(c.to_lowercase()),
                TextTransform::Capitalize if word && breener_text::is_word(c) => f.run.text.extend(crate::cases::title(c)),
                TextTransform::Capitalize => f.run.text.push(c),
                TextTransform::FullWidth => f.run.text.push(match c {
                    '!'..='~' => char::from_u32(c as u32 + 0xfee0).unwrap_or(c),
                    ' ' => '\u{3000}',
                    c => c,
                }),
            }
            word = !(breener_text::is_word(c) || c == '\'' || c == '\u{2019}' || breener_text::is_mark(c));
        }
        if s.collapse == Collapse::Preserve || s.collapse == Collapse::BreakSpaces {
            f.blank = false;
        }
        if f.run.text.len() > start {
            f.run.items.push(Item::Text(start as u32, f.run.text.len() as u32, id));
        }
    }

    fn count(&mut self, n: NodeId, e: &Element, s: &Style) {
        let depth = self.depth;
        for (name, value) in s.counter_reset.iter() {
            let mut value = *value;
            if &**name == "list-item" && e.is(a::OL) {
                let start = e.attr(a::START).and_then(|v| v.trim().parse::<i32>().ok());
                // What a sheet of the page says counts, where the list itself says nothing.
                value = match (start, e.attr(a::REVERSED)) {
                    (Some(s), None) => s.saturating_sub(1),
                    (Some(s), Some(_)) => s.saturating_add(1),
                    (None, Some(_)) => self.src.doc.children(n).filter(|&c| self.src.doc.is(c, a::LI)).count() as i32 + 1,
                    (None, None) => value,
                };
            }
            self.counters.reset(name, value, depth);
        }
        let item = s.display == Display::ListItem;
        if item && !s.counter_increment.iter().any(|(n, _)| &**n == "list-item") {
            let back = self.src.doc.parent(n).and_then(|p| self.src.doc.el(p)).is_some_and(|p| p.is(a::OL) && p.attr(a::REVERSED).is_some());
            self.counters.add(&"list-item".into(), if back { -1 } else { 1 }, depth);
        }
        for (name, value) in s.counter_increment.iter() {
            self.counters.add(name, *value, depth);
        }
        if let Some(v) = e.attr(a::VALUE).filter(|_| item && e.is(a::LI)).and_then(|v| v.trim().parse().ok()) {
            self.counters.set(&"list-item".into(), v, depth);
        }
        for (name, value) in s.counter_set.iter() {
            self.counters.set(name, *value, depth);
        }
    }

    fn marker(&mut self, f: &mut Filling, n: NodeId, c: &Computed) {
        let own = c.pseudo(Pseudo::Marker);
        let style = own.cloned().unwrap_or_else(|| Rc::new(c.style.anonymous(Display::Inline)));
        let mut text: Vec<char> = Vec::new();
        let mut image = None;
        match &style.content {
            Content::None => return,
            Content::Parts(parts) => text.extend(self.content(n, parts, &style).0.chars()),
            Content::Normal => match &c.style.list_image {
                Image::Url(u) if (self.src.natural)(u).is_some() => image = Some(u.clone()),
                _ => match &c.style.list_style {
                    ListStyle::None => return,
                    ListStyle::Text(t) => text.extend(t.chars()),
                    ListStyle::Name(name) => text.extend(marker_text(name, self.counters.get("list-item"), true).chars()),
                },
            },
        }
        if text.is_empty() && image.is_none() {
            return;
        }
        if c.style.list_position == ListPosition::Inside {
            let mut own = (*style).clone();
            own.collapse = Collapse::Preserve;
            let p = self.add(None, Rc::new(own), Kind::Inline, f.id);
            f.run.items.push(Item::Open(p, true));
            if let Some(u) = image {
                self.picture(f, u, p);
            }
            let text: String = text.into_iter().collect();
            self.text(f, &text, p);
            f.run.items.push(Item::Close(p, true));
            f.blank = false;
            return;
        }
        self.boxes[f.id as usize].marker = Some(Marker { text, image, style });
    }

    fn picture(&mut self, f: &mut Filling, url: Rc<str>, parent: BoxId) {
        let natural = (self.src.natural)(&url).unwrap_or_default();
        let style = Rc::new(self.style(parent).anonymous(Display::InlineBlock));
        let own = self.add(None, style, Kind::Replaced(Replaced { what: What::Image(url), natural }), parent);
        f.run.items.push(Item::Atom(own));
        f.run.text.push('\u{fffc}');
        f.blank = false;
    }

    /// What `content` says, as text and pictures in their order.
    fn content(&mut self, n: NodeId, parts: &[ContentPart], s: &Style) -> (String, Vec<(usize, Rc<str>)>) {
        let (mut out, mut pictures) = (String::new(), Vec::new());
        let pair = |depth: usize| -> (Rc<str>, Rc<str>) {
            match &s.quotes {
                Quotes::None => ("".into(), "".into()),
                Quotes::Auto => if depth == 0 { ("\u{201c}".into(), "\u{201d}".into()) } else { ("\u{2018}".into(), "\u{2019}".into()) },
                Quotes::Pairs(all) => all[depth.min(all.len() - 1)].clone(),
            }
        };
        for p in parts {
            match p {
                ContentPart::Text(t) => out += t,
                ContentPart::Attr(name) => out += self.src.doc.el(n).and_then(|e| e.attr(*name)).unwrap_or(""),
                ContentPart::Counter(name, between, style) => {
                    let all = self.counters.all(name);
                    let all = match between {
                        None => &all[all.len() - 1..],
                        Some(_) => &all[..],
                    };
                    let texts: Vec<String> = all.iter().map(|v| marker_text(&style.to_ascii_lowercase(), *v, false)).collect();
                    out += &texts.join(between.as_deref().unwrap_or(""));
                }
                ContentPart::Image(u) => pictures.push((out.chars().count(), u.clone())),
                ContentPart::OpenQuote | ContentPart::CloseQuote | ContentPart::NoOpenQuote | ContentPart::NoCloseQuote if { self.quoted += 1; false } => {}
                ContentPart::OpenQuote => {
                    out += &pair(self.quotes).0;
                    self.quotes += 1;
                }
                ContentPart::CloseQuote => {
                    self.quotes = self.quotes.saturating_sub(1);
                    out += &pair(self.quotes).1;
                }
                ContentPart::NoOpenQuote => self.quotes += 1,
                ContentPart::NoCloseQuote => self.quotes = self.quotes.saturating_sub(1),
            }
        }
        (out, pictures)
    }

    fn pseudo(&mut self, f: &mut Filling, n: NodeId, c: &Computed, which: Pseudo) {
        let Some(s) = c.pseudo(which) else { return };
        let Content::Parts(parts) = &s.content else { return };
        if s.display == Display::None {
            return;
        }
        self.depth += 1;
        for (name, value) in s.counter_reset.iter() {
            self.counters.reset(name, *value, self.depth);
        }
        for (name, value) in s.counter_increment.iter() {
            self.counters.add(name, *value, self.depth);
        }
        for (name, value) in s.counter_set.iter() {
            self.counters.set(name, *value, self.depth);
        }
        let (text, pictures) = self.content(n, parts, s);
        let parent = f.open.last().copied().unwrap_or(f.id);
        let put = |b: &mut Self, f: &mut Filling, id: BoxId| {
            let chars: Vec<char> = text.chars().collect();
            let mut at = 0;
            for (place, url) in &pictures {
                let part: String = chars[at..*place].iter().collect();
                b.text(f, &part, id);
                at = *place;
                if (b.src.natural)(url).is_some() {
                    b.picture(f, url.clone(), id);
                }
            }
            let part: String = chars[at..].iter().collect();
            b.text(f, &part, id);
        };
        if matches!(s.display, Display::Inline | Display::Contents | Display::Ruby | Display::RubyText) {
            let own = self.add(None, s.clone(), Kind::Inline, parent);
            f.run.items.push(Item::Open(own, true));
            f.open.push(own);
            put(self, f, own);
            f.open.pop();
            f.run.items.push(Item::Close(own, true));
        } else {
            let own = self.add(None, s.clone(), Kind::Box, parent);
            let mut inside = Filling::new(own);
            put(self, &mut inside, own);
            let children = self.finish(inside);
            self.boxes[own as usize].children = children;
            self.place(f, own);
        }
        self.depth -= 1;
        self.counters.leave(self.depth + 1);
    }

    /// The text that a control shows, and whether it is only a hint of what belongs there.
    fn control(&self, n: NodeId, e: &Element) -> Option<(String, bool)> {
        if e.ns != Ns::Html {
            return None;
        }
        let doc = self.src.doc;
        let hint = || e.attr(Atom::new("placeholder")).map(|p| (p.to_owned(), true));
        match e.name {
            a::INPUT => {
                let kind = e.attr(a::TYPE).unwrap_or("text").to_ascii_lowercase();
                let own = e.state.as_ref().and_then(|s| s.value.as_deref());
                let value = own.or_else(|| e.attr(a::VALUE)).filter(|v| !v.is_empty());
                Some(match (&*kind, value) {
                    ("submit", None) => ("Submit".into(), false),
                    ("reset", None) => ("Reset".into(), false),
                    ("file", _) => ("Choose File".into(), false),
                    ("password", Some(v)) => ("\u{2022}".repeat(v.chars().count()), false),
                    (_, Some(v)) => (v.into(), false),
                    (_, None) => hint().unwrap_or(("\u{200b}".into(), false)),
                })
            }
            a::TEXTAREA => {
                let text = e.state.as_ref().and_then(|s| s.value.as_deref()).map_or_else(|| doc.text(n), str::to_owned);
                Some(if text.is_empty() { hint().unwrap_or((text, false)) } else { (text, false) })
            }
            a::SELECT => {
                let options: Vec<NodeId> = doc.all(n).filter(|&o| doc.is(o, a::OPTION)).collect();
                let said = |o: NodeId| doc.el(o).and_then(|e| e.state.as_ref()?.checked);
                let chosen = options.iter().find(|&&o| said(o) == Some(true)).or_else(|| options.iter().find(|&&o| said(o).is_none() && doc.el(o).is_some_and(|e| e.attr(a::SELECTED).is_some()))).or(options.first());
                let text = chosen.map(|&o| doc.text(o).split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
                Some((text + " \u{25be}", false))
            }
            _ => None,
        }
    }

    fn replaced(&self, n: NodeId, e: &Element, s: &Style) -> Option<Replaced> {
        if let (Content::Parts(parts), true) = (&s.content, e.ns == Ns::Html) {
            // An element whose `content` is one picture becomes that picture.
            if let [ContentPart::Image(u)] = &parts[..] {
                return Some(Replaced { what: What::Image(u.clone()), natural: (self.src.natural)(u).unwrap_or_default() });
            }
        }
        if e.ns == Ns::Svg && e.name == a::SVG {
            return Some(Replaced { what: What::Svg(n), natural: images::svg_size(e) });
        }
        if e.ns != Ns::Html {
            return None;
        }
        let image = |url: Option<String>| {
            let url = url.map(|u| (self.src.resolve)(&u));
            url.map(|u| {
                // A drawing that says nothing of its size is as wide as any frame.
                let natural = (self.src.natural)(&u).map(|n| if n == Natural::default() { Natural { width: Some(300.0), ..n } } else { n });
                Replaced { natural: natural.unwrap_or_default(), what: What::Image(u.into()) }
            })
        };
        // Only a canvas and a film keep the relation of their sides.
        let keeps = matches!(e.name, a::CANVAS | a::VIDEO);
        let frame = |w: f32, h: f32| Some(Replaced { what: What::Frame { keeps }, natural: Natural { width: Some(w), height: Some(h), ratio: None } });
        let attr = |name: &str| e.attr(Atom::new(name)).and_then(|v| v.trim().parse::<f32>().ok()).filter(|n| n.is_finite());
        match e.name {
            a::IMG => {
                let mut found = image(images::choose(self.src.doc, n, self.src.window));
                if let Some(Replaced { what: What::Image(url), natural }) = found.as_mut().filter(|r| r.natural == Natural::default()) {
                    // Another size of the same picture, as after the page became larger.
                    for other in images::named(self.src.doc, n) {
                        let other = (self.src.resolve)(&other);
                        if let Some(known) = (self.src.instead)(&other, url) {
                            (*url, *natural) = (other.into(), known);
                            break;
                        }
                    }
                }
                let missing = found.as_ref().is_none_or(|r| r.natural == Natural::default());
                // A picture that is not there shows its text in its place.
                let alt = e.attr(a::ALT).is_some_and(|t| !t.is_empty());
                if missing && alt && e.attr(a::WIDTH).is_none() && s.width.is_auto() && s.height.is_auto() {
                    return None;
                }
                found.or(Some(Replaced { what: What::Image("".into()), natural: Natural::default() }))
            }
            a::INPUT => match &*e.attr(a::TYPE).unwrap_or("").to_ascii_lowercase() {
                "image" => image(e.attr(a::SRC).map(str::to_owned)),
                kind @ ("checkbox" | "radio") => {
                    let size = Natural { width: Some(13.0), height: Some(13.0), ratio: None };
                    Some(Replaced { what: What::Check { round: kind == "radio", on: e.is_checked() }, natural: size })
                }
                "range" => Some(Replaced { what: What::Bar(0.5), natural: Natural { width: Some(129.0), height: Some(16.0), ratio: None } }),
                _ => None,
            },
            a::VIDEO => {
                let poster = e.attr(Atom::new("poster")).filter(|p| !p.is_empty());
                image(poster.map(str::to_owned)).filter(|r| r.natural != Natural::default()).or_else(|| frame(300.0, 150.0))
            }
            a::AUDIO => frame(300.0, 32.0),
            a::IFRAME | a::CANVAS | a::EMBED => {
                let canvas = e.name == a::CANVAS;
                frame(if canvas { attr("width").unwrap_or(300.0) } else { 300.0 }, if canvas { attr("height").unwrap_or(150.0) } else { 150.0 })
            }
            a::OBJECT => {
                let kind = e.attr(a::TYPE).unwrap_or("");
                let data = e.attr(a::DATA).filter(|d| !d.is_empty() && (kind.starts_with("image/") || kind.is_empty()));
                image(data.map(str::to_owned)).filter(|r| r.natural != Natural::default())
            }
            a::PROGRESS | a::METER => {
                let (most, least) = (attr("max").unwrap_or(1.0), attr("min").unwrap_or(0.0));
                let value = attr("value").map_or(0.0, |v| ((v - least) / (most - least).max(0.0001)).clamp(0.0, 1.0));
                Some(Replaced { what: What::Bar(value), natural: Natural { width: Some(s.font_size * if e.name == a::METER { 5.0 } else { 10.0 }), height: Some(s.font_size), ratio: None } })
            }
            _ => None,
        }
    }
}

/// Text of blanks alone, which is nothing between the parts of a table or of a flex box even where blanks count.
fn only_blanks(c: &Child) -> bool {
    match c {
        Child::Run(r) => r.items.iter().all(|i| matches!(i, Item::Text(..))) && r.text.iter().all(|c| blank(*c)),
        Child::Block(_) => false,
    }
}

fn push_char(f: &mut Filling, c: char, id: BoxId) {
    let at = f.run.text.len() as u32;
    f.run.text.push(c);
    f.run.items.push(Item::Text(at, at + 1, id));
}

/// Characters of Chinese and Japanese, between which a new line in the source means nothing.
fn wide(c: char) -> bool {
    matches!(c as u32, 0x2e80..=0x312f | 0x3190..=0x9fff | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffdc | 0x20000..=0x3ffff)
}
