//! What the document looks like: its sheets, the style of each element, the boxes, and where they stand. Everybody who
//! wants to know asks here, and what changed since the last time is laid out then, once.

use crate::easel::Easel;
use crate::gallery::Pictures;
use crate::hit;
use crate::paint::Gallery;
use crate::scene::{View, Want};
use breener_css::style::Family;
use breener_css::restyle::{self, Asker, Marks, Restyled, Rules};
use breener_css::{Cascade, Env, FontFace, Media, Seen, Sheet, Style, Styles, Tree as SheetTree};
use breener_dom::{a, Atom, Change, Document, Kind, NodeId, Quirks};
use breener_layout::{rebuild, Frag, Layout, Memory, Source, Tree};
use breener_picture::board;
use breener_script::show::{Box4, Order, Show, Sizes};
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
    /// Whether the page's scripts run.
    pub scripts: bool,
    pub scroll: (f32, f32),
    pub fonts: Fonts,
    pub sheets: HashMap<Rc<str>, Loaded<Rc<Sheet>>>,
    /// The sheets that stand in the page, by their element, with their texts.
    inline: HashMap<NodeId, (Rc<str>, Option<Box<str>>, Rc<Sheet>)>,
    /// Those that scripts made, and those of shadow trees, by their texts. Many have the same one.
    shared: HashMap<Rc<str>, Rc<Sheet>>,
    /// Those of the page in their order.
    list: Vec<Rc<SheetTree>>,
    pub own_fonts: HashMap<Rc<str>, Loaded<()>>,
    pub faces: Vec<FontFace>,
    /// Those of each shadow tree.
    shadows: Vec<(NodeId, Vec<Rc<SheetTree>>)>,
    /// The sheets as they were asked last, and for what.
    rules: Option<(Vec<Rc<SheetTree>>, Env, Quirks, Rules)>,
    /// The same of shadow trees, which often have the same sheets.
    cascades: Vec<(Vec<Rc<SheetTree>>, Rc<Cascade>)>,
    pub(crate) styles: Styles,
    /// What changed since the page was laid out, and what was looked at then.
    changes: Vec<Change>,
    lines: restyle::Lines,
    /// The elements that say something of sheets, as they were found last.
    sayers: Vec<NodeId>,
    memory: Memory,
    /// The families that the boxes ask for, and the letters on the page.
    families: HashSet<String>,
    asked: HashSet<*const Family>,
    held: Vec<Rc<[Family]>>,
    letters: HashSet<u32>,
    pub pictures: Pictures,
    pub easel: Easel,
    /// The size of the whole page, when it is known.
    size: Cell<Option<(f32, f32)>>,
    /// Whether the size of a picture became known, or the fonts did.
    pub resized: bool,
    pub refont: bool,
    pub laid: Option<(Tree, Frag)>,
    pub title: String,
    pub has_title: bool,
    /// What has to come from outside.
    pub wants: Vec<(Url, Want)>,
    /// Whether the sheets have to be looked for again, and whether all has to be laid out.
    pub scans: bool,
    pub stale: bool,
    /// It was laid out, maybe for a script that asked for a size, and not drawn yet.
    pub unseen: bool,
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

impl Look {
    fn new(fonts: Fonts) -> Self {
        Self {
            view: View { w: 800.0, h: 600.0, scale: 1.0, dark: false },
            scroll: (0.0, 0.0),
            fonts,
            sheets: HashMap::new(),
            inline: HashMap::new(),
            shared: HashMap::new(),
            list: Vec::new(),
            own_fonts: HashMap::new(),
            faces: Vec::new(),
            shadows: Vec::new(),
            rules: None,
            cascades: Vec::new(),
            styles: Styles::default(),
            changes: Vec::new(),
            scripts: false,
            lines: Default::default(),
            sayers: Vec::new(),
            memory: Memory::default(),
            families: HashSet::new(),
            asked: HashSet::new(),
            held: Vec::new(),
            letters: HashSet::new(),
            resized: false,
            refont: false,
            pictures: Pictures::default(),
            easel: Easel::default(),
            size: Cell::new(None),
            laid: None,
            title: String::new(),
            has_title: false,
            wants: Vec::new(),
            scans: true,
            stale: true,
            unseen: false,
            anew: true,
            texts: HashMap::new(),
            turn: 0,
            scrolled: HashMap::new(),
            target: None,
            took: [Duration::ZERO; 2],
        }
    }
    /// The same page as if it were looked at for the first time, with the fonts, the pictures, and the sheets that came.
    pub(crate) fn renewed(&mut self) -> Self {
        let empty = Fonts::new(1.0, Box::new(|_, _| None));
        let mut pictures = std::mem::take(&mut self.pictures);
        pictures.styles.clear();
        Self {
            view: self.view.clone(), scripts: self.scripts, scroll: self.scroll, pictures, target: self.target,
            sheets: std::mem::take(&mut self.sheets), texts: std::mem::take(&mut self.texts), own_fonts: std::mem::take(&mut self.own_fonts),
            scrolled: std::mem::take(&mut self.scrolled),
            ..Self::new(std::mem::replace(&mut self.fonts, empty))
        }
    }
}
impl Sight {
    pub fn new(w: Rc<World>, fonts: Fonts) -> Self {
        Self { look: RefCell::new(Look::new(fonts)), w, waits: Cell::new(false) }
    }
    /// Whether anything happened to the page since it was drawn.
    pub fn is_stale(&self) -> bool {
        let Ok(look) = self.look.try_borrow() else { return false };
        look.stale || look.unseen || look.scans || !self.w.changes.borrow().is_empty() || self.w.doc.try_borrow().is_ok_and(|d| d.has_changes())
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
        self.pictures.boards.values_mut().for_each(|b| b.changed = false);
        all.extend(doc.changes());
        doc.watch();
        for c in &all {
            self.stale = true;
            if self.scans {
                break;
            }
            self.scans = match c {
                Change::All | Change::Sheets(_) => true,
                Change::Attr { node, .. } | Change::Text(node) => doc.alive(*node).is_some_and(|n| is_sheet(doc, n)),
                Change::Inserted { node, .. } => doc.alive(*node).is_some_and(|n| is_sheet(doc, n) || doc.first(n).is_some() && doc.all(n).any(|n| is_sheet(doc, n))),
                Change::Removed { .. } => self.sayers.iter().any(|n| doc.alive(*n).is_none() || !doc.is_shown(*n)),
                Change::State(_) => false,
            };
        }
        if self.changes.len() + all.len() > doc.places().max(1000) {
            self.changes = vec![Change::All];
        } else {
            self.changes.extend(all);
        }
    }
    pub fn env(&self) -> Env {
        Env { viewport: (self.view.w, self.view.h), dark: self.view.dark, scale: self.view.scale, scripts: self.scripts }
    }

    /// Look for what the page needs: its title, its base, and its sheets, which come back in their order.
    fn scan(&mut self, w: &World, doc: &Document) {
        let env = self.env();
        let mut list: Vec<Result<Rc<str>, NodeId>> = Vec::new();
        let mut title = None;
        let mut base = None;
        let changed = w.sheets.borrow();
        self.sayers.clear();
        for n in doc.all(doc.root()) {
            let Kind::Element(e) = doc.kind(n) else { continue };
            if matches!(e.name, a::STYLE | a::LINK | a::BASE | a::TITLE) {
                self.sayers.push(n);
            }
            match e.name {
                a::BASE if base.is_none() && e.is(a::BASE) => base = e.attr(a::HREF).and_then(|h| w.url_of(doc).join(h)),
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
                        None => doc.own_text(n).into(),
                    };
                    let media = doc.el(n).and_then(|e| e.attr(a::MEDIA));
                    out.push(self.own_sheet(n, text, media, &base));
                }
            }
        }
        for (_, text) in w.adopted.borrow().iter().filter(|a| a.0 == doc.root()) {
            out.push(self.shared_sheet(text, &base));
        }
        self.list = out;
        self.shadows.clear();
        for root in doc.shadow_roots() {
            let mut out = Vec::new();
            for n in doc.all(root).filter(|n| doc.is(*n, a::STYLE)).collect::<Vec<_>>() {
                let text: Rc<str> = match changed.get(&n) {
                    Some(t) => t.clone(),
                    None => doc.own_text(n).into(),
                };
                self.sayers.push(n);
                out.push(match doc.el(n).and_then(|e| e.attr(a::MEDIA)) {
                    Some(m) => self.own_sheet(n, text, Some(m), &base),
                    None => self.shared_sheet(&text, &base),
                });
            }
            for n in doc.all(root).filter(|n| doc.is(*n, a::LINK)).collect::<Vec<_>>() {
                let Some(e) = doc.el(n).filter(|e| e.attr(a::REL).is_some_and(|r| r.eq_ignore_ascii_case("stylesheet"))) else { continue };
                self.sayers.push(n);
                if let Some(u) = e.attr(a::HREF).and_then(|h| base.join(h)) {
                    out.extend(self.sheet(&u.bare().to_string().into(), 0));
                }
            }
            for (_, text) in w.adopted.borrow().iter().filter(|a| a.0 == root) {
                out.push(self.shared_sheet(text, &base));
            }
            self.shadows.push((root, out));
        }
        self.stale = true;
    }
    fn shared_sheet(&mut self, text: &Rc<str>, base: &Url) -> Rc<SheetTree> {
        let sheet = self.shared.entry(text.clone()).or_insert_with(|| {
            let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
            Rc::new(breener_css::parse(text, &resolve))
        }).clone();
        self.with_imports(sheet, 0)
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

    /// The sheets for the page as it is now. The shadow trees with other ones than the last time come back, or None when
    /// those of the page itself are others.
    fn rules(&mut self, quirks: Quirks) -> Option<Vec<NodeId>> {
        let env = self.env();
        let same = |a: &[Rc<SheetTree>], b: &[Rc<SheetTree>]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_tree(a, b));
        let context = self.rules.as_ref().is_some_and(|(_, e, q, _)| *e == env && *q == quirks);
        if !context {
            self.cascades.clear();
        }
        let mut shadows = HashMap::new();
        for (root, list) in self.shadows.iter().filter(|s| !s.1.is_empty()) {
            let known = self.cascades.iter().find(|(key, _)| same(key, list)).map(|c| c.1.clone());
            let own = known.unwrap_or_else(|| {
                let own = Rc::new(Cascade::new(list, env, quirks));
                self.cascades.push((list.clone(), own.clone()));
                own
            });
            shadows.insert(*root, own);
        }
        match &mut self.rules {
            Some((key, _, _, rules)) if context && same(key, &self.list) => {
                let others = shadows.iter().filter(|(n, c)| !rules.shadows.get(n).is_some_and(|o| Rc::ptr_eq(c, o))).map(|(n, _)| *n)
                    .chain(rules.shadows.keys().copied().filter(|n| !shadows.contains_key(n))).collect();
                rules.shadows = shadows;
                Some(others)
            }
            _ => {
                let plain = match &self.rules {
                    Some(r) if context => r.3.plain.clone(),
                    _ => Rc::new(Cascade::new(&[], env, quirks)),
                };
                self.rules = Some((self.list.clone(), env, quirks, Rules { page: Cascade::new(&self.list, env, quirks), shadows, plain }));
                None
            }
        }
    }

    fn lay_out(&mut self, w: &World, doc: &Document) {
        (self.stale, self.unseen) = (false, true);
        let base = w.base.borrow().clone();
        let resolve = |u: &str| base.join(u).map_or_else(String::new, |u| u.to_string());
        let start = Instant::now();
        let quirks = doc.quirks;
        let old_env = self.rules.as_ref().map(|r| r.1);
        let others = self.rules(quirks);
        let env = self.env();
        let Some((_, _, _, rules)) = &self.rules else { return };
        let changes = std::mem::take(&mut self.changes);
        let alive = |n: Option<NodeId>| n.filter(|n| doc.alive(*n).is_some() && doc.is_shown(*n));
        let seen = Seen { target: alive(self.target), hover: alive(w.hover.get()), active: alive(w.active.get()), focus: alive(w.focus.get()), visible: alive(w.visible(doc)) };
        let anew = std::mem::take(&mut self.anew) || self.laid.is_none();
        if others.as_ref().is_none_or(|o| !o.is_empty()) {
            self.faces = rules.page.fonts.iter().chain(rules.shadows.values().flat_map(|c| &c.fonts)).cloned().collect();
        }
        let refont = std::mem::take(&mut self.refont);
        let lines = restyle::lines(doc, &seen);
        let mut found = restyle::find(doc, rules, &changes, &self.lines, &lines);
        for root in others.iter().flatten() {
            if let Some(s) = doc.shadow(*root).filter(|_| doc.alive(*root).is_some()) {
                found.add(doc, s.host, restyle::TREE);
            }
        }
        let all = anew || refont || others.is_none() || found.all;
        let mut marks = if all { Marks::everything() } else { found };
        self.lines = lines;
        for c in &changes {
            if let Change::Removed { node, .. } = c {
                if doc.alive(*node).is_some() {
                    self.styles.forget(doc, *node);
                }
            }
        }
        let measure = |s: &Style| self.fonts.units(s);
        let different = rules.update(&Asker { doc, seen: &seen, measure: &measure, resolve: &resolve }, &mut self.styles, &marks);
        let styled = start.elapsed();

        self.look_at(doc, if all { None } else { Some(&changes) }, &different, &base);
        if !all {
            different.iter().filter(|r| doc.alive(r.node).is_some()).for_each(|r| marks.add(doc, r.node, restyle::OWN));
        }
        let resized = std::mem::take(&mut self.resized);
        // Sizes of pictures can be anywhere.
        let marks = if resized { Marks::everything() } else { marks };
        let styles = &self.styles;
        let missing: RefCell<Vec<Rc<str>>> = RefCell::default();
        let natural = |u: &str| {
            let own = self.pictures.natural(u);
            if own.is_none() && !u.is_empty() {
                missing.borrow_mut().push(u.into());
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
        let tree = rebuild(&source, self.laid.take().map(|l| l.0), &marks);
        let (missing, urgent) = (missing.take(), urgent.take());
        for u in &urgent {
            self.pictures.lazy.remove(u);
        }
        self.pictures.note(missing);
        self.pictures.note(urgent);
        self.turn += 1;
        self.size.set(None);
        let Some(tree) = tree else {
            self.memory.clear();
            self.easel.clear();
            return;
        };
        // The height of the window is the room of all that is as high as a part of it.
        if refont || old_env.is_some_and(|e| e != env) {
            self.memory.clear();
            self.easel.clear();
        }
        self.memory.follow(&tree);
        self.easel.follow(&tree);
        self.see_changes(doc, &tree, if all { None } else { Some(&changes) }, &different);
        self.want_fonts(&tree);
        let root = Layout::new(&tree, &self.fonts, (self.view.w, self.view.h), quirks, &self.memory).page();
        self.laid = Some((tree, root));
        let whole = start.elapsed();
        self.took[0] += styled;
        self.took[1] += whole - styled;
    }

    /// What changed that the boxes do not say, and that looks different all the same: links, and drawings.
    fn see_changes(&mut self, doc: &Document, tree: &Tree, changes: Option<&[Change]>, different: &[Restyled]) {
        let Some(changes) = changes else {
            self.pictures.redraw_all();
            return self.easel.clear();
        };
        let svg = Atom::new("svg");
        let inside = |n: NodeId| std::iter::once(n).chain(doc.ancestors(n)).filter(|n| doc.el(*n).is_some_and(|e| e.ns == breener_dom::Ns::Svg && e.name == svg)).last();
        let drawing = |n: NodeId| if doc.is(n, a::CANVAS) { Some(n) } else { inside(n) };
        let mut drawings: HashSet<NodeId> = HashSet::new();
        let mut removed: HashSet<NodeId> = HashSet::new();
        for c in changes {
            let at = match c {
                Change::Attr { node, name, .. } => {
                    if *name == a::HREF {
                        self.easel.clear();
                    }
                    *node
                }
                Change::Text(n) | Change::State(n) => *n,
                Change::Removed { parent, node, .. } => {
                    removed.insert(*node);
                    *parent
                }
                Change::Inserted { parent, node } => {
                    // It can have come out of a link, or into one, and stand where it was.
                    if removed.contains(node) {
                        self.easel.clear();
                    }
                    *parent
                }
                Change::Sheets(_) | Change::All => continue,
            };
            if doc.alive(at).is_some() {
                drawings.extend(drawing(at));
            }
        }
        let svgs = different.iter().filter(|r| doc.el(r.node).is_some_and(|e| e.ns == breener_dom::Ns::Svg));
        drawings.extend(svgs.filter_map(|r| drawing(r.node)));
        let mut done = HashSet::new();
        for n in drawings {
            self.pictures.redraw(n);
            if let Some(b) = tree.box_of(n) {
                self.easel.mark(tree, b, &mut done);
            }
        }
    }

    /// See to what elements want that is no box: pictures that can wait, letters for the fonts, and parts of drawings. CHANGES
    /// is None when everything has to be looked at.
    fn look_at(&mut self, doc: &Document, changes: Option<&[Change]>, different: &[Restyled], base: &Url) {
        let lazy_name = Atom::new("loading");
        let mut nodes: Vec<NodeId> = vec![];
        match changes {
            None => {
                self.pictures.styles.clear();
                nodes.extend(doc.every_shown());
            }
            Some(all) => for c in all {
                match c {
                    Change::Inserted { node, .. } if doc.alive(*node).is_some() => nodes.extend(doc.all(*node)),
                    Change::Attr { node: n, .. } | Change::Text(n) if doc.alive(*n).is_some() => nodes.push(*n),
                    _ => {}
                }
            },
        }
        for n in nodes {
            match doc.kind(n) {
                Kind::Text(t) => self.letters.extend(t.chars().map(|c| c as u32)),
                Kind::Element(e) if e.is(a::IMG) && e.attr(lazy_name).is_some_and(|l| l.eq_ignore_ascii_case("lazy")) => {
                    let chosen = breener_layout::choose(doc, n, (self.view.w, self.view.scale));
                    if let Some(u) = chosen.and_then(|u| base.join(&u)) {
                        self.pictures.lazy.insert(u.to_string().into());
                    }
                }
                _ => {}
            }
        }
        // Those whose style is the same as before are missing too when everything was forgotten.
        let others: Vec<NodeId> = if changes.is_none() { doc.every_shown() } else { vec![] };
        for n in different.iter().map(|r| r.node).chain(others) {
            if doc.el(n).is_some_and(|e| e.ns == breener_dom::Ns::Svg) {
                if let Some(c) = self.styles.of(n) {
                    self.pictures.styles.insert(n, c.style.clone());
                }
            }
        }
    }

    /// Ask for the fonts of the page that some text on it uses.
    fn want_fonts(&mut self, tree: &Tree) {
        if self.faces.is_empty() {
            return;
        }
        for (b, _) in &tree.touched {
            let family = &tree[*b].style.font_family;
            if self.asked.insert(family.as_ptr()) {
                // The list stays where it is as long as somebody has it, so that no other one can be there.
                self.held.push(family.clone());
                self.families.extend(family.iter().filter_map(|f| if let Family::Name(n) = f { Some(n.to_lowercase()) } else { None }));
            }
        }
        for f in self.faces.clone() {
            let fits = self.families.contains(&f.family.to_lowercase()) && (f.ranges.is_empty() || self.letters.iter().any(|c| f.ranges.iter().any(|r| r.0 <= *c && *c <= r.1)));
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
        self.rules.as_ref().is_some_and(|c| c.3.uses()[0])
    }
    pub fn uses_active(&self) -> bool {
        self.rules.as_ref().is_some_and(|c| c.3.uses()[1])
    }

    /// The size of the whole page.
    pub fn whole(&self) -> (f32, f32) {
        let Some((tree, root)) = &self.laid else { return (self.view.w, self.view.h) };
        let (w, h) = self.size.get().unwrap_or_else(|| crate::paint::size(tree, root, 0.0, 0.0));
        self.size.set(Some((w, h)));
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
        hit::at(&look, &doc, breener_script::top::modal(&doc, &self.w.tops.borrow()), x, y)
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
    fn sheet_mark(&self, n: NodeId) -> Option<f64> {
        self.scan();
        let look = self.look.try_borrow().ok()?;
        let doc = self.w.doc.borrow();
        let e = doc.el(n)?;
        if e.name == a::STYLE {
            let mut h = std::hash::DefaultHasher::new();
            for t in doc.all(n) {
                if let Kind::Text(t) = doc.kind(t) {
                    std::hash::Hash::hash(&**t, &mut h);
                }
            }
            return Some((std::hash::Hasher::finish(&h) >> 12) as f64);
        }
        let url = self.w.base.borrow().join(e.attr(a::HREF)?)?.bare().to_string();
        look.texts.get(&*url).map(|t| std::rc::Rc::as_ptr(t).cast::<u8>() as usize as f64)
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
    fn canvas(&self, n: NodeId, o: &Order) -> Option<Vec<u8>> {
        let mut look = self.look.try_borrow_mut().ok()?;
        let Look { pictures, fonts, .. } = &mut *look;
        let doc = self.w.doc.borrow();
        let at = |k: usize| o.numbers.get(k).copied().unwrap_or(0.0);
        let numbers = |list: Vec<f64>| Some(list.iter().flat_map(|n| n.to_le_bytes()).collect());
        match o.name {
            "text" => return numbers(board::line(fonts, o.text, at(0) > 0.0)),
            "size" => {
                let fits = pictures.make_board(&doc, n, at(0) as usize, at(1) as usize);
                self.w.changes.borrow_mut().push(Change::State(n));
                return fits.then(Vec::new);
            }
            _ => {}
        }
        // What a picture from elsewhere shows is not for scripts, and where one came from in the end is not known here. So only
        // pictures that stand in the page's own text can be read again.
        let mut taints = false;
        let picture = if let Some(from) = o.from {
            let other = pictures.boards.get(&from)?;
            taints = other.tainted;
            Some(Rc::new(other.image()))
        } else if o.text.is_empty() {
            None
        } else {
            taints = !(o.text.starts_with("data:") || o.text.starts_with("blob:"));
            Some(pictures.lend(o.text, &doc, fonts)?)
        };
        let b = pictures.boards.get_mut(&n)?;
        let changed = match o.name {
            "read" if b.tainted => return None,
            "read" => return Some(b.read((at(0) as i64, at(1) as i64, (at(2) as usize).min(1 << 14), (at(3) as usize).min(1 << 14)))),
            "png" if b.tainted => return None,
            "png" => return Some(board::png(&b.image())),
            "write" => {
                b.write(o.bytes, at(0) as usize, (at(1) as i64, at(2) as i64), [at(3), at(4), at(5), at(6)].map(|n| n as i64));
                true
            }
            name => b.order(name, o.numbers, picture),
        };
        b.tainted |= taints;
        if changed && !std::mem::replace(&mut b.changed, true) {
            self.w.changes.borrow_mut().push(Change::State(n));
        }
        Some(vec![])
    }
    fn picture(&self, url: &str) -> (Option<(f32, f32)>, bool) {
        let Ok(look) = self.look.try_borrow() else { return (None, false) };
        (look.pictures.natural(url).map(|n| (n.width.unwrap_or(300.0), n.height.unwrap_or(150.0))), look.pictures.has_failed(url))
    }
}
