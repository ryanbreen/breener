//! What the document looks like: its sheets, the style of each element, the boxes, and where they stand. Everybody who
//! wants to know asks here, and what changed since the last time is laid out then, once.

use crate::gallery::Pictures;
use crate::hit;
use crate::paint::Gallery;
use crate::scene::{View, Want};
use breener_css::style::{Family, Overflow};
use breener_css::{Cascade, Env, FontFace, Media, Seen, Sheet, Style, Styles, Tree as SheetTree};
use breener_dom::{a, Atom, Change, Document, Kind, NodeId, Quirks};
use breener_layout::{build, Frag, Layout, Source, Tree};
use breener_script::show::{Box4, Show, Sizes};
use breener_script::World;
use breener_text::Fonts;
use breener_url::Url;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub enum Loaded<T> {
    Waiting,
    Failed,
    Here(T),
}

pub struct Look {
    pub view: View,
    pub scroll: (f32, f32),
    pub fonts: Fonts,
    pub sheets: HashMap<Rc<str>, Loaded<Rc<Sheet>>>,
    /// The sheets that stand in the page, by their element, with their texts.
    inline: HashMap<NodeId, (Rc<str>, Option<Box<str>>, Rc<Sheet>)>,
    /// Those of the page in their order.
    list: Vec<Rc<SheetTree>>,
    pub own_fonts: HashMap<Rc<str>, Loaded<()>>,
    pub faces: Vec<FontFace>,
    /// The sheets as they were asked last, and for what.
    cascade: Option<(Vec<Rc<SheetTree>>, Env, Quirks, Cascade)>,
    styles: Styles,
    pub pictures: Pictures,
    pub laid: Option<(Tree, Frag)>,
    pub title: String,
    pub has_title: bool,
    /// What has to come from outside.
    pub wants: Vec<(Url, Want)>,
    /// Whether the sheets have to be looked for again, and whether all has to be laid out.
    pub scans: bool,
    pub stale: bool,
    /// Whether something changed that no list of changes has, so that nothing of the last time holds.
    pub anew: bool,
    /// The texts of the sheets from outside.
    pub texts: HashMap<Rc<str>, Rc<str>>,
    /// Counts up with each layout.
    pub turn: u64,
    /// How far the parts of the page that scroll by themselves are scrolled.
    pub scrolled: HashMap<NodeId, (f32, f32)>,
    pub target: Option<NodeId>,
    /// How long the styles took, and the boxes with their places, since somebody asked.
    pub took: [Duration; 2],
}

pub struct Sight {
    pub look: RefCell<Look>,
    pub w: Rc<World>,
    /// Whether nothing is laid out before the sheets are there.
    pub waits: Cell<bool>,
}

impl Sight {
    pub fn new(w: Rc<World>, fonts: Fonts) -> Self {
        let look = Look {
            view: View { w: 800.0, h: 600.0, scale: 1.0, dark: false },
            scroll: (0.0, 0.0),
            fonts,
            sheets: HashMap::new(),
            inline: HashMap::new(),
            list: Vec::new(),
            own_fonts: HashMap::new(),
            faces: Vec::new(),
            cascade: None,
            styles: Styles::default(),
            pictures: Pictures::default(),
            laid: None,
            title: String::new(),
            has_title: false,
            wants: Vec::new(),
            scans: true,
            stale: true,
            anew: true,
            texts: HashMap::new(),
            turn: 0,
            scrolled: HashMap::new(),
            target: None,
            took: [Duration::ZERO; 2],
        };
        Self { look: RefCell::new(look), w, waits: Cell::new(false) }
    }
    /// Whether anything happened to the page since it was laid out.
    pub fn is_stale(&self) -> bool {
        let Ok(look) = self.look.try_borrow() else { return false };
        look.stale || look.scans || !self.w.changes.borrow().is_empty() || self.w.doc.try_borrow().is_ok_and(|d| d.has_changes())
    }
    /// Look for sheets, if there may be others than before.
    pub fn scan(&self) {
        let (Ok(mut look), Ok(mut doc)) = (self.look.try_borrow_mut(), self.w.doc.try_borrow_mut()) else { return };
        look.take_changes(&self.w, &mut doc);
        if std::mem::take(&mut look.scans) {
            look.scan(&self.w, &doc);
        }
    }
    /// Lay out what changed.
    pub fn settle(&self) {
        self.scan();
        let (Ok(mut look), Ok(doc)) = (self.look.try_borrow_mut(), self.w.doc.try_borrow()) else { return };
        if look.stale || look.laid.is_none() {
            look.lay_out(&self.w, &doc);
        }
    }
    /// The same, for somebody who asks before the page was ever shown.
    fn ready(&self) -> Option<std::cell::Ref<'_, Look>> {
        self.settle();
        self.look.try_borrow().ok()
    }
}

/// An element whose change can mean another sheet.
fn is_sheet(doc: &Document, n: NodeId) -> bool {
    let of = |n: NodeId| doc.el(n).is_some_and(|e| matches!(e.name, a::STYLE | a::LINK | a::BASE | a::TITLE | a::META));
    of(n) || doc.parent(n).is_some_and(of)
}

impl Look {
    fn take_changes(&mut self, w: &World, doc: &mut Document) {
        let mut all = std::mem::take(&mut *w.changes.borrow_mut());
        all.extend(doc.changes());
        doc.watch();
        for c in &all {
            self.stale = true;
            if self.scans {
                break;
            }
            self.scans = match c {
                Change::All => true,
                Change::Attr { node, .. } | Change::Text(node) => doc.alive(*node).is_some_and(|n| is_sheet(doc, n)),
                Change::Inserted { node, .. } => doc.alive(*node).is_some_and(|n| is_sheet(doc, n) || doc.first(n).is_some() && doc.all(n).any(|n| is_sheet(doc, n))),
                Change::Removed { .. } => !self.inline.is_empty() || !self.list.is_empty(),
                Change::State(_) => false,
            };
        }
    }
    pub fn env(&self) -> Env {
        Env { viewport: (self.view.w, self.view.h), dark: self.view.dark, scale: self.view.scale }
    }

    /// Look for what the page needs: its title, its base, and its sheets, which come back in their order.
    fn scan(&mut self, w: &World, doc: &Document) {
        let env = self.env();
        let mut list: Vec<Result<Rc<str>, NodeId>> = Vec::new();
        let mut title = None;
        let mut base = None;
        let changed = w.sheets.borrow();
        for n in doc.all(doc.root()) {
            let Kind::Element(e) = doc.kind(n) else { continue };
            match e.name {
                a::BASE if base.is_none() && e.is(a::BASE) => base = e.attr(a::HREF).and_then(|h| w.url().join(h)),
                a::TITLE if title.is_none() && e.is(a::TITLE) => title = Some(doc.text(n).split_whitespace().collect::<Vec<_>>().join(" ")),
                a::STYLE if e.is(a::STYLE) || e.ns == breener_dom::Ns::Svg => list.push(Err(n)),
                a::LINK if changed.contains_key(&n) => list.push(Err(n)),
                a::LINK if e.is(a::LINK) => {
                    let rel = e.attr(a::REL).unwrap_or("").to_ascii_lowercase();
                    let is = |w: &str| rel.split_ascii_whitespace().any(|r| r == w);
                    if !is("stylesheet") || is("alternate") || e.attr(Atom::new("disabled")).is_some() {
                        continue;
                    }
                    if e.attr(a::MEDIA).is_some_and(|m| !Media::read(&breener_css::syntax::tokens(m)).holds(&env)) {
                        continue;
                    }
                    let base = base.clone().unwrap_or_else(|| w.base.borrow().clone());
                    if let Some(u) = e.attr(a::HREF).filter(|h| !h.trim().is_empty()).and_then(|h| base.join(h)) {
                        list.push(Ok(u.bare().to_string().into()));
                    }
                }
                _ => {}
            }
        }
        if let Some(b) = base {
            *w.base.borrow_mut() = b;
        }
        let base = w.base.borrow().clone();
        self.has_title |= title.is_some();
        self.title = title.unwrap_or_default();
        let mut out = Vec::new();
        for l in list {
            match l {
                Ok(url) => out.extend(self.sheet(&url, 0)),
                Err(n) => {
                    let text: Rc<str> = match changed.get(&n) {
                        Some(t) => t.clone(),
                        None => doc.text(n).into(),
                    };
                    let media = doc.el(n).and_then(|e| e.attr(a::MEDIA));
                    out.push(self.own_sheet(n, text, media, &base));
                }
            }
        }
        for (n, text) in w.adopted.borrow().iter() {
            out.push(self.own_sheet(*n, text.clone(), None, &base));
        }
        self.list = out;
        self.stale = true;
    }
    fn own_sheet(&mut self, n: NodeId, text: Rc<str>, media: Option<&str>, base: &Url) -> Rc<SheetTree> {
        let known = self.inline.get(&n).filter(|s| s.0 == text && s.1.as_deref() == media).map(|s| s.2.clone());
        let sheet = known.unwrap_or_else(|| {
            let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
            let sheet = Rc::new(match media {
                Some(m) => breener_css::parse_with(&text, &resolve, Media::read(&breener_css::syntax::tokens(m))),
                None => breener_css::parse(&text, &resolve),
            });
            self.inline.insert(n, (text, media.map(Into::into), sheet.clone()));
            sheet
        });
        self.with_imports(sheet, 0)
    }
    /// A sheet by its address, asked for if nobody did so yet.
    fn sheet(&mut self, url: &Rc<str>, depth: u32) -> Option<Rc<SheetTree>> {
        match self.sheets.get(url) {
            Some(Loaded::Here(s)) => {
                let s = s.clone();
                Some(self.with_imports(s, depth))
            }
            Some(_) => None,
            None => {
                self.sheets.insert(url.clone(), Loaded::Waiting);
                match Url::parse(url) {
                    Some(u) => self.wants.push((u, Want::Style)),
                    None => drop(self.sheets.insert(url.clone(), Loaded::Failed)),
                }
                None
            }
        }
    }
    fn with_imports(&mut self, sheet: Rc<Sheet>, depth: u32) -> Rc<SheetTree> {
        let env = self.env();
        let imports = sheet.imports.iter().map(|i| {
            let holds = i.media.is_none_or(|m| {
                let mut at = Some(m);
                while let Some((media, around)) = at.and_then(|n| sheet.media.get(n)) {
                    if !media.holds(&env) {
                        return false;
                    }
                    at = *around;
                }
                true
            });
            if holds && depth < 5 { self.sheet(&i.url, depth + 1) } else { None }
        }).collect();
        Rc::new(SheetTree { sheet, imports })
    }
    pub fn waits_for_sheets(&self) -> bool {
        self.sheets.values().any(|s| matches!(s, Loaded::Waiting))
    }

    fn lay_out(&mut self, w: &World, doc: &Document) {
        self.stale = false;
        let base = w.base.borrow().clone();
        let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
        let start = Instant::now();
        let env = self.env();
        let quirks = doc.quirks;
        let same = self.cascade.as_ref().is_some_and(|(key, e, q, _)| *e == env && *q == quirks && key.len() == self.list.len() && key.iter().zip(&self.list).all(|(a, b)| same_tree(a, b)));
        if !same {
            self.cascade = Some((self.list.clone(), env, quirks, Cascade::new(&self.list, env, quirks)));
        }
        let Some((_, _, _, cascade)) = &self.cascade else { return };
        self.faces = cascade.fonts.clone();
        let alive = |n: Option<NodeId>| n.filter(|n| doc.alive(*n).is_some());
        let seen = Seen { target: alive(self.target), hover: alive(w.hover.get()), active: alive(w.active.get()), focus: alive(w.focus.get()) };
        self.styles = cascade.styles(doc, &seen, &|s: &Style| self.fonts.units(s), &resolve);
        let styles = &self.styles;
        let styled = start.elapsed();
        for n in doc.all(doc.root()).filter(|n| doc.el(*n).is_some_and(|e| e.is(a::IMG) && e.attr(Atom::new("loading")).is_some_and(|l| l.eq_ignore_ascii_case("lazy")))) {
            let chosen = breener_layout::choose(doc, n, (self.view.w, self.view.scale));
            if let Some(u) = chosen.and_then(|u| base.join(&u)) {
                self.pictures.lazy.insert(u.to_string().into());
            }
        }
        let seen: RefCell<Vec<Rc<str>>> = RefCell::default();
        let natural = |u: &str| {
            let own = self.pictures.natural(u);
            if own.is_none() && !u.is_empty() {
                seen.borrow_mut().push(u.into());
            }
            own
        };
        let urgent: RefCell<Vec<Rc<str>>> = RefCell::default();
        let instead = |u: &str, of: &str| {
            let own = self.pictures.natural(u)?;
            urgent.borrow_mut().push(of.into());
            Some(own)
        };
        let source = Source { doc, styles, resolve: &resolve, natural: &natural, instead: &instead, window: (self.view.w, self.view.scale) };
        let tree = build(&source);
        let (seen, urgent) = (seen.take(), urgent.take());
        for u in &urgent {
            self.pictures.lazy.remove(u);
        }
        self.pictures.note(seen);
        self.pictures.note(urgent);
        let drawn = |n: &NodeId| doc.el(*n).is_some_and(|e| e.ns == breener_dom::Ns::Svg);
        self.pictures.styles = doc.all(doc.root()).filter(drawn).filter_map(|n| Some((n, styles.of(n)?.style.clone()))).collect();
        self.turn += 1;
        let Some(tree) = tree else {
            self.laid = None;
            return;
        };
        self.want_fonts(&tree, doc);
        let root = Layout::new(&tree, &self.fonts, (self.view.w, self.view.h), quirks).page();
        self.laid = Some((tree, root));
        let whole = start.elapsed();
        self.took[0] += styled;
        self.took[1] += whole - styled;
    }

    /// Ask for the fonts of the page that some text on it uses.
    fn want_fonts(&mut self, tree: &Tree, doc: &Document) {
        if self.faces.is_empty() {
            return;
        }
        let mut names: HashSet<String> = HashSet::new();
        let mut seen: HashSet<*const Family> = HashSet::new();
        for b in &tree.boxes {
            if seen.insert(b.style.font_family.as_ptr()) {
                names.extend(b.style.font_family.iter().filter_map(|f| if let Family::Name(n) = f { Some(n.to_lowercase()) } else { None }));
            }
        }
        let mut blocks: HashSet<u32> = HashSet::new();
        for n in doc.all(doc.root()) {
            if let Kind::Text(t) = doc.kind(n) {
                blocks.extend(t.chars().map(|c| c as u32));
            }
        }
        for f in self.faces.clone() {
            let fits = names.contains(&f.family.to_lowercase()) && (f.ranges.is_empty() || blocks.iter().any(|c| f.ranges.iter().any(|r| r.0 <= *c && *c <= r.1)));
            if !fits {
                continue;
            }
            for u in &f.urls {
                if let Some(name) = u.strip_prefix("local:") {
                    if self.fonts.local(name).is_some() {
                        break;
                    }
                    continue;
                }
                match self.own_fonts.get(u) {
                    Some(Loaded::Failed) => continue,
                    Some(_) => break,
                    None => {
                        let Some(url) = Url::parse(u) else { continue };
                        self.own_fonts.insert(u.clone(), Loaded::Waiting);
                        self.wants.push((url, Want::Font));
                        break;
                    }
                }
            }
        }
    }

    pub fn style(&self, n: NodeId) -> Option<&Rc<Style>> {
        self.styles.of(n).map(|c| &c.style)
    }
    /// How wide the box is that the percentages of this one are of.
    pub fn width_around(&self, tree: &Tree, b: breener_layout::BoxId) -> f32 {
        let mut at = b;
        let placed = tree[b].style.is_placed();
        loop {
            let up = tree[at].parent;
            if up == at || up == 0 {
                return self.view.w;
            }
            at = up;
            let s = &tree[at].style;
            let holds = if placed { s.position != breener_css::style::Position::Static } else { !matches!(tree[at].kind, breener_layout::Kind::Inline) };
            if holds {
                if let Some(f) = hit::first(self, at) {
                    let sides = if placed { f.border[1] + f.border[3] } else { f.border[1] + f.border[3] + f.padding[1] + f.padding[3] };
                    return f.w - sides;
                }
            }
        }
    }
    pub fn uses_hover(&self) -> bool {
        self.cascade.as_ref().is_some_and(|c| c.3.uses.hover)
    }
    pub fn uses_active(&self) -> bool {
        self.cascade.as_ref().is_some_and(|c| c.3.uses.active)
    }

    /// The size of the whole page.
    pub fn whole(&self) -> (f32, f32) {
        let Some((tree, root)) = &self.laid else { return (self.view.w, self.view.h) };
        let (mut w, h) = crate::paint::size(tree, root, 0.0, 0.0);
        // A page that hides what goes over its right edge is not scrolled there.
        let hides = |n: usize| tree.boxes.get(n).map(|b| b.style.overflow[0]).filter(|o| *o != Overflow::Visible);
        if hides(1).or_else(|| hides(2)).is_some_and(|o| matches!(o, Overflow::Hidden | Overflow::Clip)) {
            w = w.min(self.view.w);
        }
        (w.max(self.view.w), h.max(self.view.h))
    }
}

pub fn same_tree(a: &Rc<SheetTree>, b: &Rc<SheetTree>) -> bool {
    Rc::ptr_eq(&a.sheet, &b.sheet) && a.imports.len() == b.imports.len() && a.imports.iter().zip(&b.imports).all(|(a, b)| match (a, b) {
        (Some(a), Some(b)) => same_tree(a, b),
        (None, None) => true,
        _ => false,
    })
}

impl Show for Sight {
    fn boxes(&self, n: NodeId) -> Vec<Box4> {
        let Some(look) = self.ready() else { return vec![] };
        let doc = self.w.doc.borrow();
        hit::places(&look, &doc, n).into_iter().map(|p| p.at).collect()
    }
    fn sizes(&self, n: NodeId) -> Option<Sizes> {
        let look = self.ready()?;
        let doc = self.w.doc.borrow();
        hit::sizes(&look, &doc, n)
    }
    fn text_boxes(&self, n: NodeId, from: usize, to: usize) -> Vec<Box4> {
        let Some(look) = self.ready() else { return vec![] };
        let doc = self.w.doc.borrow();
        hit::text_places(&look, &doc, n, from, to)
    }
    fn computed(&self, n: NodeId, pseudo: &str, name: &str) -> Option<String> {
        let look = self.ready()?;
        let doc = self.w.doc.borrow();
        let own = look.styles.of(n)?;
        let style = match pseudo {
            "" => &own.style,
            "before" => own.pseudo(breener_css::Pseudo::Before)?,
            "after" => own.pseudo(breener_css::Pseudo::After)?,
            _ => return None,
        };
        let used = if pseudo.is_empty() { hit::used(&look, &doc, n) } else { None };
        breener_css::computed::computed(style, name, used.as_ref())
    }
    fn at(&self, x: f32, y: f32) -> Vec<NodeId> {
        let Some(look) = self.ready() else { return vec![] };
        let doc = self.w.doc.borrow();
        hit::at(&look, &doc, x, y)
    }
    fn media(&self, query: &str) -> bool {
        let Ok(look) = self.look.try_borrow() else { return false };
        Media::read(&breener_css::syntax::tokens(query)).holds(&look.env())
    }
    fn sheet(&self, n: NodeId) -> Option<String> {
        self.scan();
        let look = self.look.try_borrow().ok()?;
        let doc = self.w.doc.borrow();
        let e = doc.el(n)?;
        if e.name == a::STYLE {
            return Some(doc.text(n));
        }
        let url = self.w.base.borrow().join(e.attr(a::HREF)?)?.bare().to_string();
        look.texts.get(&*url).map(|t| t.to_string())
    }
    fn scroll_page(&self, x: f32, y: f32) {
        self.settle();
        let Ok(mut look) = self.look.try_borrow_mut() else { return };
        let whole = look.whole();
        look.scroll = (x.clamp(0.0, (whole.0 - look.view.w).max(0.0)), y.clamp(0.0, (whole.1 - look.view.h).max(0.0)));
    }
    fn scroll(&self) -> (f32, f32) {
        self.look.try_borrow().map_or((0.0, 0.0), |l| l.scroll)
    }
    fn page(&self) -> (f32, f32) {
        self.ready().map_or((0.0, 0.0), |l| l.whole())
    }
    fn window(&self) -> (f32, f32, f32) {
        self.look.try_borrow().map_or((800.0, 600.0, 1.0), |l| (l.view.w, l.view.h, l.view.scale))
    }
    fn is_dark(&self) -> bool {
        self.look.try_borrow().is_ok_and(|l| l.view.dark)
    }
    fn scroll_part(&self, n: NodeId, x: f32, y: f32) {
        if let Ok(mut look) = self.look.try_borrow_mut() {
            look.scrolled.insert(n, (x, y));
        }
    }
    fn picture(&self, url: &str) -> (Option<(f32, f32)>, bool) {
        let Ok(look) = self.look.try_borrow() else { return (None, false) };
        (look.pictures.natural(url).map(|n| (n.width.unwrap_or(300.0), n.height.unwrap_or(150.0))), look.pictures.has_failed(url))
    }
}
