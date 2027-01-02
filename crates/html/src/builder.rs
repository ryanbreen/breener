//! Tags and text into a tree (section 13.2.6 of the HTML standard). The names of the modes and the order of the
//! cases are the standard's.

use crate::tokenizer::{State, Tag, Token};
use breener_dom::{a, Atom, Attr, AttrNs, Document, Element, Kind, NodeId, Ns, Quirks};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    Text,
    InTable,
    InTableText,
    InCaption,
    InColumnGroup,
    InTableBody,
    InRow,
    InCell,
    InTemplate,
    AfterBody,
    InFrameset,
    AfterFrameset,
    AfterAfterBody,
    AfterAfterFrameset,
}

/// What a token leads to.
enum Next {
    Done,
    /// The same token once more, in the mode that is set now.
    Again,
}
use Next::{Again, Done};

/// How deep elements can be in one another. What is deeper goes beside the last one: no page that people
/// read comes near, and everything that walks the tree can count on it.
const DEEPEST: usize = 512;

enum Active {
    Marker,
    El(NodeId),
}

pub struct Builder {
    pub doc: Document,
    mode: Mode,
    original: Mode,
    open: Vec<NodeId>,
    active: Vec<Active>,
    templates: Vec<Mode>,
    /// A template can be the shadow tree of what it is in.
    pub declares: bool,
    head: Option<NodeId>,
    form: Option<NodeId>,
    frameset_ok: bool,
    foster: bool,
    pending: Vec<String>,
    skip_line: bool,
    scripting: bool,
    /// The element that a fragment is parsed for.
    context: Option<NodeId>,
    /// What the tokenizer does from here on.
    pub state: Option<State>,
    /// A script whose end tag was the last token.
    pub script: Option<NodeId>,
}

const HEADINGS: &[Atom] = &[a::H1, a::H2, a::H3, a::H4, a::H5, a::H6];
const IMPLIED: &[Atom] = &[a::DD, a::DT, a::LI, a::OPTGROUP, a::OPTION, a::P, a::RB, a::RP, a::RT, a::RTC];
const ALL_IMPLIED: &[Atom] = &[
    a::DD, a::DT, a::LI, a::OPTGROUP, a::OPTION, a::P, a::RB, a::RP, a::RT, a::RTC, a::CAPTION, a::COLGROUP, a::TBODY, a::TD,
    a::TFOOT, a::TH, a::THEAD, a::TR,
];
const SCOPE: &[Atom] = &[a::APPLET, a::CAPTION, a::HTML, a::TABLE, a::TD, a::TH, a::MARQUEE, a::OBJECT, a::SELECT, a::TEMPLATE];
const TABLE_SCOPE: &[Atom] = &[a::HTML, a::TABLE, a::TEMPLATE];
const ROWS: &[Atom] = &[a::TBODY, a::TFOOT, a::THEAD];
const FORMATTING: &[Atom] =
    &[a::A, a::B, a::BIG, a::CODE, a::EM, a::FONT, a::I, a::NOBR, a::S, a::SMALL, a::STRIKE, a::STRONG, a::TT, a::U];

fn special(e: &Element) -> bool {
    match e.ns {
        Ns::MathMl => matches!(e.name, a::MI | a::MO | a::MN | a::MS | a::MTEXT | a::ANNOTATION_XML),
        Ns::Svg => matches!(e.name, a::FOREIGNOBJECT | a::DESC | a::TITLE),
        Ns::Other(_) => false,
        Ns::Html => matches!(
            e.name,
            a::ADDRESS | a::APPLET | a::AREA | a::ARTICLE | a::ASIDE | a::BASE | a::BASEFONT | a::BGSOUND | a::BLOCKQUOTE | a::BODY | a::BR
                | a::BUTTON | a::CAPTION | a::CENTER | a::COL | a::COLGROUP | a::DD | a::DETAILS | a::DIR | a::DIV | a::DL | a::DT | a::EMBED
                | a::FIELDSET | a::FIGCAPTION | a::FIGURE | a::FOOTER | a::FORM | a::FRAME | a::FRAMESET | a::H1 | a::H2 | a::H3 | a::H4
                | a::H5 | a::H6 | a::HEAD | a::HEADER | a::HGROUP | a::HR | a::HTML | a::IFRAME | a::IMG | a::INPUT | a::KEYGEN | a::LI
                | a::LINK | a::LISTING | a::MAIN | a::MARQUEE | a::MENU | a::META | a::NAV | a::NOEMBED | a::NOFRAMES | a::NOSCRIPT
                | a::OBJECT | a::OL | a::P | a::PARAM | a::PLAINTEXT | a::PRE | a::SCRIPT | a::SEARCH | a::SECTION | a::SELECT | a::SOURCE
                | a::STYLE | a::SUMMARY | a::TABLE | a::TBODY | a::TD | a::TEMPLATE | a::TEXTAREA | a::TFOOT | a::TH | a::THEAD | a::TITLE
                | a::TR | a::TRACK | a::UL | a::WBR | a::XMP
        ),
    }
}

fn blank(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r'))
}

fn html_attrs(tag: &Tag) -> Vec<Attr> {
    tag.attrs.iter().map(|(name, value)| Attr { ns: AttrNs::None, prefix: a::EMPTY, name: Atom::new(name), value: value.clone() }).collect()
}

impl Builder {
    pub fn new(scripting: bool) -> Self {
        Self {
            doc: Document::new(),
            mode: Mode::Initial,
            original: Mode::Initial,
            open: Vec::new(),
            active: Vec::new(),
            templates: Vec::new(),
            declares: true,
            head: None,
            form: None,
            frameset_ok: true,
            foster: false,
            pending: Vec::new(),
            skip_line: false,
            scripting,
            context: None,
            state: None,
            script: None,
        }
    }

    /// One that parses what is inside an element. The tree is below the `html` element of its document.
    pub fn fragment(ns: Ns, name: Atom, attrs: Vec<Attr>, quirks: Quirks, scripting: bool) -> Self {
        let mut own = Self::new(scripting);
        own.doc.quirks = quirks;
        let context = own.doc.element(ns, name, attrs);
        own.context = Some(context);
        let html = own.doc.element(Ns::Html, a::HTML, vec![]);
        own.doc.append(own.doc.root(), html);
        own.open.push(html);
        if own.doc.is(context, a::TEMPLATE) {
            own.templates.push(Mode::InTemplate);
        }
        own.reset_mode();
        own.form = own.doc.is(context, a::FORM).then_some(context);
        own
    }

    /// What the tokenizer starts with inside this element.
    pub fn first_state(ns: Ns, name: Atom, scripting: bool) -> State {
        match name {
            _ if ns != Ns::Html => State::Data,
            a::TITLE | a::TEXTAREA => State::Rcdata,
            a::STYLE | a::XMP | a::IFRAME | a::NOEMBED | a::NOFRAMES => State::Rawtext,
            a::SCRIPT => State::Script,
            a::NOSCRIPT if scripting => State::Rawtext,
            a::PLAINTEXT => State::Plaintext,
            _ => State::Data,
        }
    }

    /// Whether `<![CDATA[` starts text here.
    pub fn foreign(&self) -> bool {
        self.adjusted().and_then(|n| self.doc.el(n)).is_some_and(|e| e.ns != Ns::Html)
    }

    // The stack of open elements.

    fn cur(&self) -> Option<NodeId> {
        self.open.last().copied()
    }
    fn adjusted(&self) -> Option<NodeId> {
        if self.open.len() == 1 && self.context.is_some() { self.context } else { self.cur() }
    }
    fn html(&self, n: NodeId, names: &[Atom]) -> bool {
        self.doc.el(n).is_some_and(|e| e.ns == Ns::Html && names.contains(&e.name))
    }
    fn cur_is(&self, names: &[Atom]) -> bool {
        self.cur().is_some_and(|n| self.html(n, names))
    }
    fn is_open(&self, name: Atom) -> bool {
        self.open.iter().any(|&n| self.doc.is(n, name))
    }
    fn context_is(&self, name: Atom) -> bool {
        self.context.is_some_and(|c| self.doc.is(c, name))
    }
    fn in_template_contents(&self) -> bool {
        self.is_open(a::TEMPLATE) || self.context_is(a::TEMPLATE)
    }
    fn scope_by(&self, found: impl Fn(NodeId) -> bool, ends: &[Atom], foreign: bool) -> bool {
        for &n in self.open.iter().rev() {
            if found(n) {
                return true;
            }
            let Some(e) = self.doc.el(n) else { return false };
            if if e.ns == Ns::Html { ends.contains(&e.name) } else { foreign && special(e) } {
                return false;
            }
        }
        false
    }
    fn in_scope(&self, names: &[Atom]) -> bool {
        self.scope_by(|n| self.html(n, names), SCOPE, true)
    }
    fn in_list_scope(&self, name: Atom) -> bool {
        let found = |n| self.doc.is(n, name);
        self.scope_by(|n| found(n) || self.html(n, &[a::OL, a::UL]), SCOPE, true)
            && self.open.iter().rev().find(|&&n| found(n) || self.html(n, &[a::OL, a::UL])).is_some_and(|&n| found(n))
    }
    fn p_in_button_scope(&self) -> bool {
        self.open.iter().rev().find(|&&n| self.html(n, &[a::P, a::BUTTON]) || self.doc.el(n).is_some_and(|e| {
            if e.ns == Ns::Html { SCOPE.contains(&e.name) } else { special(e) }
        })).is_some_and(|&n| self.doc.is(n, a::P))
    }
    fn in_table_scope(&self, names: &[Atom]) -> bool {
        self.scope_by(|n| self.html(n, names), TABLE_SCOPE, false)
    }
    /// Close elements up to and with the nearest of these.
    fn pop_to(&mut self, names: &[Atom]) {
        while let Some(n) = self.open.pop() {
            if self.html(n, names) {
                break;
            }
        }
    }
    fn imply(&mut self, but: Atom) {
        while self.cur().and_then(|n| self.doc.el(n)).is_some_and(|e| e.ns == Ns::Html && e.name != but && IMPLIED.contains(&e.name)) {
            self.open.pop();
        }
    }
    fn close_p(&mut self) {
        self.imply(a::P);
        self.pop_to(&[a::P]);
    }
    fn close_p_in_button_scope(&mut self) {
        if self.p_in_button_scope() {
            self.close_p();
        }
    }
    fn clear_to(&mut self, names: &[Atom]) {
        while !self.cur_is(names) && !self.cur_is(&[a::HTML, a::TEMPLATE]) && !self.open.is_empty() {
            self.open.pop();
        }
    }

    // Where nodes go.

    /// The appropriate place for inserting a node: what it goes into, and what it goes before.
    fn place(&self, target: NodeId) -> (NodeId, Option<NodeId>) {
        let inside = |n: NodeId| (self.doc.el(n).and_then(|e| e.contents).unwrap_or(n), None);
        if !(self.foster && self.html(target, &[a::TABLE, a::TBODY, a::TFOOT, a::THEAD, a::TR])) {
            return inside(target);
        }
        let template = self.open.iter().rposition(|&n| self.doc.is(n, a::TEMPLATE));
        let table = self.open.iter().rposition(|&n| self.doc.is(n, a::TABLE));
        match (template, table) {
            (Some(t), at) if at.is_none_or(|at| t > at) => inside(self.open[t]),
            (_, None) => inside(self.open[0]),
            (_, Some(at)) => match self.doc.parent(self.open[at]) {
                Some(parent) => (parent, Some(self.open[at])),
                None => inside(self.open[at - 1]),
            },
        }
    }
    fn here(&self) -> (NodeId, Option<NodeId>) {
        self.cur().map_or((self.doc.root(), None), |n| self.place(n))
    }
    fn insert(&mut self, ns: Ns, name: Atom, attrs: Vec<Attr>) -> NodeId {
        let node = self.doc.element(ns, name, attrs);
        if self.open.len() >= DEEPEST {
            self.open.pop();
        }
        let (parent, before) = self.here();
        self.doc.insert(parent, node, before);
        self.open.push(node);
        node
    }
    fn insert_html(&mut self, tag: &Tag) -> NodeId {
        self.insert(Ns::Html, tag.name, html_attrs(tag))
    }
    /// The shadow tree that a template stands for. The template itself is nowhere in the document.
    fn insert_shadow(&mut self, tag: &Tag) -> bool {
        let get = |name: &str| tag.attrs.iter().find(|a| &*a.0 == name).map(|a| &*a.1);
        let Some(mode) = get("shadowrootmode").map(str::to_ascii_lowercase).filter(|m| self.declares && (m == "open" || m == "closed")) else { return false };
        let Some(&host) = self.open.last().filter(|_| self.open.len() > 1 && self.open.len() < DEEPEST) else { return false };
        if self.doc.shadow_of(host).is_some() || !self.doc.can_host(host) {
            return false;
        }
        let root = self.doc.attach_shadow(host, breener_dom::Shadow {
            host, open: mode == "open", declared: true, delegates: get("shadowrootdelegatesfocus").is_some(), clonable: get("shadowrootclonable").is_some(),
            serializable: get("shadowrootserializable").is_some(), manual: get("shadowrootslotassignment").is_some_and(|m| m.eq_ignore_ascii_case("manual")), given: vec![],
        });
        let node = self.doc.element(Ns::Html, a::TEMPLATE, html_attrs(tag));
        if let Some(e) = self.doc.el_mut(node) {
            e.contents = Some(root);
        }
        self.open.push(node);
        true
    }
    /// An element without an end tag.
    fn insert_void(&mut self, tag: &Tag) {
        self.insert_html(tag);
        self.open.pop();
    }
    fn insert_text(&mut self, text: &str) {
        let (parent, before) = self.here();
        if parent != self.doc.root() && !text.is_empty() {
            self.doc.insert_text(parent, text, before);
        }
    }
    /// A comment or an instruction, at the end of WHERE or where the next node goes.
    fn insert_note(&mut self, t: &Token, at: Option<NodeId>) {
        let kind = match t {
            Token::Comment(text) => Kind::Comment(text.as_str().into()),
            Token::Instruction(target, data) => Kind::Instruction { target: target.as_str().into(), data: data.as_str().into() },
            _ => return,
        };
        let (parent, before) = at.map_or_else(|| self.here(), |n| (n, None));
        let node = self.doc.create(kind);
        self.doc.insert(parent, node, before);
    }
    fn raw(&mut self, tag: &Tag, state: State) {
        self.insert_html(tag);
        self.state = Some(state);
        self.original = self.mode;
        self.mode = Mode::Text;
    }

    // The list of active formatting elements.

    fn reconstruct(&mut self) {
        let Some(mut at) = self.active.len().checked_sub(1) else { return };
        let done = |own: &Self, at: usize| match &own.active[at] {
            Active::Marker => true,
            Active::El(n) => own.open.contains(n),
        };
        if done(self, at) {
            return;
        }
        while at > 0 && !done(self, at - 1) {
            at -= 1;
        }
        for at in at..self.active.len() {
            if let Active::El(n) = self.active[at] {
                let Some(e) = self.doc.el(n).cloned() else { continue };
                self.active[at] = Active::El(self.insert(Ns::Html, e.name, e.attrs));
            }
        }
    }
    fn push_active(&mut self, node: NodeId) {
        let same = |x: &Element, y: &Element| {
            x.name == y.name && x.attrs.len() == y.attrs.len() && x.attrs.iter().all(|at| y.attrs.contains(at))
        };
        let Some(own) = self.doc.el(node) else { return };
        let twins: Vec<usize> = self.active.iter().enumerate().rev()
            .map_while(|(at, entry)| if let Active::El(n) = entry { Some((at, *n)) } else { None })
            .filter(|(_, n)| self.doc.el(*n).is_some_and(|e| same(e, own))).map(|(at, _)| at).collect();
        if twins.len() >= 3 {
            self.active.remove(twins[twins.len() - 1]);
        }
        self.active.push(Active::El(node));
    }
    fn clear_active(&mut self) {
        while let Some(Active::El(_)) = self.active.pop() {}
    }
    fn active_at(&self, node: NodeId) -> Option<usize> {
        self.active.iter().position(|e| matches!(e, Active::El(n) if *n == node))
    }
    /// The nearest active element of a name, up to a marker.
    fn active_named(&self, name: Atom) -> Option<NodeId> {
        self.active.iter().rev().map_while(|e| if let Active::El(n) = e { Some(*n) } else { None }).find(|&n| self.doc.is(n, name))
    }

    /// The adoption agency algorithm.
    fn adopt(&mut self, name: Atom) {
        if self.cur_is(&[name]) && self.cur().and_then(|n| self.active_at(n)).is_none() {
            self.open.pop();
            return;
        }
        for _ in 0..8 {
            let Some(formatting) = self.active_named(name) else { return self.other_end(name) };
            let Some(mut in_active) = self.active_at(formatting) else { return };
            let Some(in_open) = self.open.iter().position(|&n| n == formatting) else {
                self.active.remove(in_active);
                return;
            };
            if !self.scope_by(|n| n == formatting, SCOPE, true) {
                return;
            }
            let Some(mut furthest_at) = (in_open + 1..self.open.len()).find(|&at| self.doc.el(self.open[at]).is_some_and(special)) else {
                self.open.truncate(in_open);
                self.active.remove(in_active);
                return;
            };
            let furthest = self.open[furthest_at];
            let ancestor = self.open[in_open - 1];
            let mut bookmark = in_active;
            let mut last = furthest;
            let mut at = furthest_at;
            let mut inner = 0;
            loop {
                inner += 1;
                at -= 1;
                let node = self.open[at];
                if node == formatting {
                    break;
                }
                let mut listed = self.active_at(node);
                if let (true, Some(there)) = (inner > 3, listed) {
                    self.active.remove(there);
                    if there < bookmark {
                        bookmark -= 1;
                    }
                    listed = None;
                }
                let Some(there) = listed else {
                    self.open.remove(at);
                    furthest_at -= 1;
                    continue;
                };
                let Some(e) = self.doc.el(node).cloned() else { break };
                let new = self.doc.element(Ns::Html, e.name, e.attrs);
                self.active[there] = Active::El(new);
                self.open[at] = new;
                if last == furthest {
                    bookmark = there + 1;
                }
                self.doc.append(new, last);
                last = new;
            }
            self.doc.detach(last);
            let foster = std::mem::replace(&mut self.foster, true);
            let (parent, before) = self.place(ancestor);
            self.foster = foster;
            self.doc.insert(parent, last, before);
            let Some(e) = self.doc.el(formatting).cloned() else { return };
            let new = self.doc.element(Ns::Html, e.name, e.attrs);
            while let Some(child) = self.doc.first(furthest) {
                self.doc.append(new, child);
            }
            self.doc.append(furthest, new);
            in_active = self.active_at(formatting).unwrap_or(in_active);
            self.active.remove(in_active);
            if in_active < bookmark {
                bookmark -= 1;
            }
            self.active.insert(bookmark.min(self.active.len()), Active::El(new));
            self.open.retain(|&n| n != formatting);
            let at = self.open.iter().position(|&n| n == furthest).map_or(self.open.len(), |at| at + 1);
            self.open.insert(at, new);
        }
    }

    fn other_end(&mut self, name: Atom) {
        for at in (0..self.open.len()).rev() {
            let n = self.open[at];
            if self.doc.is(n, name) {
                self.imply(name);
                self.open.truncate(at);
                return;
            }
            if self.doc.el(n).is_some_and(special) {
                return;
            }
        }
    }

    fn reset_mode(&mut self) {
        for at in (0..self.open.len()).rev() {
            let last = at == 0;
            let node = if last { self.context.unwrap_or(self.open[0]) } else { self.open[at] };
            let name = match self.doc.el(node) {
                Some(e) if e.ns == Ns::Html => e.name,
                _ => a::EMPTY,
            };
            self.mode = match name {
                a::TD | a::TH if !last => Mode::InCell,
                a::TR => Mode::InRow,
                a::TBODY | a::THEAD | a::TFOOT => Mode::InTableBody,
                a::CAPTION => Mode::InCaption,
                a::COLGROUP => Mode::InColumnGroup,
                a::TABLE => Mode::InTable,
                a::TEMPLATE => self.templates.last().copied().unwrap_or(Mode::InBody),
                a::HEAD if !last => Mode::InHead,
                a::BODY => Mode::InBody,
                a::FRAMESET => Mode::InFrameset,
                a::HTML if self.head.is_none() => Mode::BeforeHead,
                a::HTML => Mode::AfterHead,
                _ if last => Mode::InBody,
                _ => continue,
            };
            return;
        }
    }

    // Tokens.

    pub fn token(&mut self, mut t: Token) {
        if let Token::Text(text) = &mut t {
            if std::mem::take(&mut self.skip_line) && text.starts_with('\n') {
                text.remove(0);
            }
            if text.is_empty() {
                return;
            }
            let text = std::mem::take(text);
            // Most modes ask whether text is blank, so it goes in parts that are all blank or not at all.
            let mut rest = text.as_str();
            while !rest.is_empty() {
                if self.mode == Mode::InBody && !self.foreign() || self.mode == Mode::Text {
                    self.run(Token::Text(rest.into()));
                    return;
                }
                let space = blank(&rest[..rest.chars().next().map_or(0, char::len_utf8)]);
                let end = rest.char_indices().find(|(at, c)| blank(&rest[*at..*at + c.len_utf8()]) != space).map_or(rest.len(), |(at, _)| at);
                self.run(Token::Text(rest[..end].into()));
                rest = &rest[end..];
            }
            return;
        }
        self.skip_line = false;
        self.run(t);
    }

    fn run(&mut self, mut t: Token) {
        // No token asks for more than a few modes one after the other.
        for _ in 0..100_000 {
            let next = if self.in_foreign(&t) { self.foreign_content(&mut t) } else { self.step(self.mode, &mut t) };
            if let Done = next {
                return;
            }
        }
    }

    fn in_foreign(&self, t: &Token) -> bool {
        let Some(e) = self.adjusted().and_then(|n| self.doc.el(n)) else { return false };
        if e.ns == Ns::Html || *t == Token::Eof {
            return false;
        }
        let start = if let Token::Start(tag) = t { Some(tag.name) } else { None };
        let text = matches!(t, Token::Text(_));
        if math_text_point(e) && (text || start.is_some_and(|n| n != a::MGLYPH && n != a::MALIGNMARK)) {
            return false;
        }
        if e.ns == Ns::MathMl && e.name == a::ANNOTATION_XML && start == Some(a::SVG) {
            return false;
        }
        !(html_point(e) && (text || start.is_some()))
    }

    fn step(&mut self, mode: Mode, t: &mut Token) -> Next {
        match mode {
            Mode::Initial => self.initial(t),
            Mode::BeforeHtml => self.before_html(t),
            Mode::BeforeHead => self.before_head(t),
            Mode::InHead => self.in_head(t),
            Mode::InHeadNoscript => self.in_head_noscript(t),
            Mode::AfterHead => self.after_head(t),
            Mode::InBody => self.in_body(t),
            Mode::Text => self.in_text(t),
            Mode::InTable => self.in_table(t),
            Mode::InTableText => self.in_table_text(t),
            Mode::InCaption => self.in_caption(t),
            Mode::InColumnGroup => self.in_column_group(t),
            Mode::InTableBody => self.in_table_body(t),
            Mode::InRow => self.in_row(t),
            Mode::InCell => self.in_cell(t),
            Mode::InTemplate => self.in_template(t),
            Mode::AfterBody | Mode::AfterAfterBody => self.after_body(t),
            Mode::InFrameset => self.in_frameset(t),
            Mode::AfterFrameset | Mode::AfterAfterFrameset => self.after_frameset(t),
        }
    }

    fn initial(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) if blank(text) => Done,
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, Some(self.doc.root()));
                Done
            }
            Token::Doctype { name, public, system, quirks } => {
                self.doc.quirks = quirks_of(name.as_deref(), public.as_deref(), system.as_deref(), *quirks);
                let text = |o: &Option<String>| o.as_deref().unwrap_or("").into();
                let node = self.doc.create(Kind::Doctype { name: text(name), public: text(public), system: text(system) });
                self.doc.append(self.doc.root(), node);
                self.mode = Mode::BeforeHtml;
                Done
            }
            _ => {
                self.doc.quirks = Quirks::Yes;
                self.mode = Mode::BeforeHtml;
                Again
            }
        }
    }

    fn before_html(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Doctype { .. } => return Done,
            Token::Text(text) if blank(text) => return Done,
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, Some(self.doc.root()));
                return Done;
            }
            Token::Start(tag) if tag.name == a::HTML => {
                self.insert_html(tag);
                self.mode = Mode::BeforeHead;
                return Done;
            }
            Token::End(tag) if !matches!(tag.name, a::HEAD | a::BODY | a::HTML | a::BR) => return Done,
            _ => {}
        }
        self.insert(Ns::Html, a::HTML, vec![]);
        self.mode = Mode::BeforeHead;
        Again
    }

    fn before_head(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) if blank(text) => return Done,
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, None);
                return Done;
            }
            Token::Doctype { .. } => return Done,
            Token::Start(tag) if tag.name == a::HTML => return self.in_body(t),
            Token::Start(tag) if tag.name == a::HEAD => {
                self.head = Some(self.insert_html(tag));
                self.mode = Mode::InHead;
                return Done;
            }
            Token::End(tag) if !matches!(tag.name, a::HEAD | a::BODY | a::HTML | a::BR) => return Done,
            _ => {}
        }
        self.head = Some(self.insert(Ns::Html, a::HEAD, vec![]));
        self.mode = Mode::InHead;
        Again
    }

    fn in_head(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) if blank(text) => {
                self.insert_text(text);
                return Done;
            }
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, None);
                return Done;
            }
            Token::Doctype { .. } => return Done,
            Token::Start(tag) => match tag.name {
                a::HTML => return self.in_body(t),
                a::BASE | a::BASEFONT | a::BGSOUND | a::LINK | a::META => {
                    self.insert_void(tag);
                    return Done;
                }
                a::TITLE => {
                    self.raw(tag, State::Rcdata);
                    return Done;
                }
                a::NOSCRIPT if !self.scripting => {
                    self.insert_html(tag);
                    self.mode = Mode::InHeadNoscript;
                    return Done;
                }
                a::NOSCRIPT | a::NOFRAMES | a::STYLE => {
                    self.raw(tag, State::Rawtext);
                    return Done;
                }
                a::SCRIPT => {
                    self.raw(tag, State::Script);
                    return Done;
                }
                a::TEMPLATE => {
                    self.active.push(Active::Marker);
                    self.frameset_ok = false;
                    self.mode = Mode::InTemplate;
                    self.templates.push(Mode::InTemplate);
                    if !self.insert_shadow(tag) {
                        self.insert_html(tag);
                    }
                    return Done;
                }
                a::HEAD => return Done,
                _ => {}
            },
            Token::End(tag) => match tag.name {
                a::HEAD => {
                    self.open.pop();
                    self.mode = Mode::AfterHead;
                    return Done;
                }
                a::TEMPLATE => {
                    if self.is_open(a::TEMPLATE) {
                        while self.cur_is(ALL_IMPLIED) {
                            self.open.pop();
                        }
                        self.pop_to(&[a::TEMPLATE]);
                        self.clear_active();
                        self.templates.pop();
                        self.reset_mode();
                    }
                    return Done;
                }
                a::BODY | a::HTML | a::BR => {}
                _ => return Done,
            },
            _ => {}
        }
        self.open.pop();
        self.mode = Mode::AfterHead;
        Again
    }

    fn in_head_noscript(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Doctype { .. } => return Done,
            Token::Start(tag) if tag.name == a::HTML => return self.in_body(t),
            Token::End(tag) if tag.name == a::NOSCRIPT => {
                self.open.pop();
                self.mode = Mode::InHead;
                return Done;
            }
            Token::Text(text) if blank(text) => return self.in_head(t),
            Token::Comment(_) | Token::Instruction(..) => return self.in_head(t),
            Token::Start(tag) if matches!(tag.name, a::BASEFONT | a::BGSOUND | a::LINK | a::META | a::NOFRAMES | a::STYLE) => return self.in_head(t),
            Token::Start(tag) if matches!(tag.name, a::HEAD | a::NOSCRIPT) => return Done,
            Token::End(tag) if tag.name != a::BR => return Done,
            _ => {}
        }
        self.open.pop();
        self.mode = Mode::InHead;
        Again
    }

    fn after_head(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) if blank(text) => {
                self.insert_text(text);
                return Done;
            }
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, None);
                return Done;
            }
            Token::Doctype { .. } => return Done,
            Token::Start(tag) => match tag.name {
                a::HTML => return self.in_body(t),
                a::BODY => {
                    self.insert_html(tag);
                    self.frameset_ok = false;
                    self.mode = Mode::InBody;
                    return Done;
                }
                a::FRAMESET => {
                    self.insert_html(tag);
                    self.mode = Mode::InFrameset;
                    return Done;
                }
                a::BASE | a::BASEFONT | a::BGSOUND | a::LINK | a::META | a::NOFRAMES | a::SCRIPT | a::STYLE | a::TEMPLATE | a::TITLE => {
                    let Some(head) = self.head else { return Done };
                    self.open.push(head);
                    let next = self.in_head(t);
                    self.open.retain(|&n| n != head);
                    return next;
                }
                a::HEAD => return Done,
                _ => {}
            },
            Token::End(tag) => match tag.name {
                a::TEMPLATE => return self.in_head(t),
                a::BODY | a::HTML | a::BR => {}
                _ => return Done,
            },
            _ => {}
        }
        self.insert(Ns::Html, a::BODY, vec![]);
        self.frameset_ok = true;
        self.mode = Mode::InBody;
        Again
    }

    fn in_body(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) => {
                if text.contains('\0') {
                    *text = text.replace('\0', "");
                }
                if !text.is_empty() {
                    self.reconstruct();
                    self.insert_text(text);
                    self.frameset_ok &= blank(text);
                }
            }
            Token::Comment(_) | Token::Instruction(..) => self.insert_note(t, None),
            Token::Doctype { .. } => {}
            Token::Eof => {
                if !self.templates.is_empty() {
                    return self.in_template(t);
                }
            }
            Token::Start(tag) => return self.start_in_body(tag),
            Token::End(tag) => return self.end_in_body(tag.name),
        }
        Done
    }

    fn start_in_body(&mut self, tag: &mut Tag) -> Next {
        match tag.name {
            a::HTML => {
                if !self.is_open(a::TEMPLATE) {
                    self.add_attrs(self.open[0], tag);
                }
            }
            a::BASE | a::BASEFONT | a::BGSOUND | a::LINK | a::META | a::NOFRAMES | a::SCRIPT | a::STYLE | a::TEMPLATE | a::TITLE => {
                return self.in_head(&mut Token::Start(tag.clone()));
            }
            a::BODY => {
                if let Some(&body) = self.open.get(1) {
                    if self.doc.is(body, a::BODY) && !self.is_open(a::TEMPLATE) {
                        self.frameset_ok = false;
                        self.add_attrs(body, tag);
                    }
                }
            }
            a::FRAMESET => {
                if let Some(&body) = self.open.get(1) {
                    if self.doc.is(body, a::BODY) && self.frameset_ok {
                        self.doc.detach(body);
                        self.open.truncate(1);
                        self.insert_html(tag);
                        self.mode = Mode::InFrameset;
                    }
                }
            }
            a::ADDRESS | a::ARTICLE | a::ASIDE | a::BLOCKQUOTE | a::CENTER | a::DETAILS | a::DIALOG | a::DIR | a::DIV | a::DL | a::FIELDSET
            | a::FIGCAPTION | a::FIGURE | a::FOOTER | a::HEADER | a::HGROUP | a::MAIN | a::MENU | a::NAV | a::OL | a::P | a::SEARCH
            | a::SECTION | a::SUMMARY | a::UL => {
                self.close_p_in_button_scope();
                self.insert_html(tag);
            }
            a::H1 | a::H2 | a::H3 | a::H4 | a::H5 | a::H6 => {
                self.close_p_in_button_scope();
                if self.cur_is(HEADINGS) {
                    self.open.pop();
                }
                self.insert_html(tag);
            }
            a::PRE | a::LISTING => {
                self.close_p_in_button_scope();
                self.insert_html(tag);
                self.skip_line = true;
                self.frameset_ok = false;
            }
            a::FORM => {
                let template = self.in_template_contents();
                if self.form.is_none() || template {
                    self.close_p_in_button_scope();
                    let form = self.insert_html(tag);
                    if !template {
                        self.form = Some(form);
                    }
                }
            }
            a::LI | a::DD | a::DT => {
                self.frameset_ok = false;
                let names: &[Atom] = if tag.name == a::LI { &[a::LI] } else { &[a::DD, a::DT] };
                for &n in self.open.iter().rev() {
                    if self.html(n, names) {
                        let name = self.doc.el(n).map_or(a::LI, |e| e.name);
                        self.imply(name);
                        self.pop_to(&[name]);
                        break;
                    }
                    if self.doc.el(n).is_some_and(special) && !self.html(n, &[a::ADDRESS, a::DIV, a::P]) {
                        break;
                    }
                }
                self.close_p_in_button_scope();
                self.insert_html(tag);
            }
            a::PLAINTEXT => {
                self.close_p_in_button_scope();
                self.insert_html(tag);
                self.state = Some(State::Plaintext);
            }
            a::BUTTON => {
                if self.in_scope(&[a::BUTTON]) {
                    self.imply(a::EMPTY);
                    self.pop_to(&[a::BUTTON]);
                }
                self.reconstruct();
                self.insert_html(tag);
                self.frameset_ok = false;
            }
            a::A => {
                if let Some(old) = self.active_named(a::A) {
                    self.adopt(a::A);
                    if let Some(at) = self.active_at(old) {
                        self.active.remove(at);
                    }
                    self.open.retain(|&n| n != old);
                }
                self.reconstruct();
                let node = self.insert_html(tag);
                self.push_active(node);
            }
            a::NOBR => {
                self.reconstruct();
                if self.in_scope(&[a::NOBR]) {
                    self.adopt(a::NOBR);
                    self.reconstruct();
                }
                let node = self.insert_html(tag);
                self.push_active(node);
            }
            name if FORMATTING.contains(&name) => {
                self.reconstruct();
                let node = self.insert_html(tag);
                self.push_active(node);
            }
            a::APPLET | a::MARQUEE | a::OBJECT => {
                self.reconstruct();
                self.insert_html(tag);
                self.active.push(Active::Marker);
                self.frameset_ok = false;
            }
            a::TABLE => {
                if self.doc.quirks != Quirks::Yes {
                    self.close_p_in_button_scope();
                }
                self.insert_html(tag);
                self.frameset_ok = false;
                self.mode = Mode::InTable;
            }
            a::AREA | a::BR | a::EMBED | a::IMG | a::KEYGEN | a::WBR => {
                self.reconstruct();
                self.insert_void(tag);
                self.frameset_ok = false;
            }
            a::INPUT => {
                if self.context_is(a::SELECT) {
                    return Done;
                }
                if self.in_scope(&[a::SELECT]) {
                    self.pop_to(&[a::SELECT]);
                }
                self.reconstruct();
                self.insert_void(tag);
                if !hidden(tag) {
                    self.frameset_ok = false;
                }
            }
            a::PARAM | a::SOURCE | a::TRACK => self.insert_void(tag),
            a::HR => {
                self.close_p_in_button_scope();
                if self.in_scope(&[a::SELECT]) {
                    self.imply(a::EMPTY);
                }
                self.insert_void(tag);
                self.frameset_ok = false;
            }
            a::IMAGE => {
                tag.name = a::IMG;
                return self.start_in_body(tag);
            }
            a::TEXTAREA => {
                self.raw(tag, State::Rcdata);
                self.skip_line = true;
                self.frameset_ok = false;
            }
            a::XMP => {
                self.close_p_in_button_scope();
                self.reconstruct();
                self.frameset_ok = false;
                self.raw(tag, State::Rawtext);
            }
            a::IFRAME => {
                self.frameset_ok = false;
                self.raw(tag, State::Rawtext);
            }
            a::NOEMBED => self.raw(tag, State::Rawtext),
            a::NOSCRIPT if self.scripting => self.raw(tag, State::Rawtext),
            a::SELECT => {
                if self.context_is(a::SELECT) {
                    return Done;
                }
                if self.in_scope(&[a::SELECT]) {
                    self.pop_to(&[a::SELECT]);
                    return Done;
                }
                self.reconstruct();
                self.insert_html(tag);
                self.frameset_ok = false;
            }
            a::OPTION | a::OPTGROUP => {
                if self.in_scope(&[a::SELECT]) {
                    self.imply(if tag.name == a::OPTION { a::OPTGROUP } else { a::EMPTY });
                } else if self.cur_is(&[a::OPTION]) {
                    self.open.pop();
                }
                self.reconstruct();
                self.insert_html(tag);
            }
            a::RB | a::RTC | a::RP | a::RT => {
                if self.in_scope(&[a::RUBY]) {
                    self.imply(if matches!(tag.name, a::RP | a::RT) { a::RTC } else { a::EMPTY });
                }
                self.insert_html(tag);
            }
            a::MATH | a::SVG => {
                self.reconstruct();
                let ns = if tag.name == a::SVG { Ns::Svg } else { Ns::MathMl };
                self.insert(ns, tag.name, foreign_attrs(tag, ns));
                if tag.closed {
                    self.open.pop();
                }
            }
            a::CAPTION | a::COL | a::COLGROUP | a::FRAME | a::HEAD | a::TBODY | a::TD | a::TFOOT | a::TH | a::THEAD | a::TR => {}
            _ => {
                self.reconstruct();
                self.insert_html(tag);
            }
        }
        Done
    }

    fn add_attrs(&mut self, node: NodeId, tag: &Tag) {
        let attrs = html_attrs(tag);
        if let Some(e) = self.doc.el_mut(node) {
            for at in attrs {
                if e.attr(at.name).is_none() {
                    e.attrs.push(at);
                }
            }
        }
    }

    fn end_in_body(&mut self, name: Atom) -> Next {
        match name {
            a::TEMPLATE => return self.in_head(&mut Token::End(Tag { name, attrs: vec![], closed: false })),
            a::BODY | a::HTML => {
                if self.in_scope(&[a::BODY]) {
                    self.mode = Mode::AfterBody;
                    if name == a::HTML {
                        return Again;
                    }
                }
            }
            a::ADDRESS | a::ARTICLE | a::ASIDE | a::BLOCKQUOTE | a::BUTTON | a::CENTER | a::DETAILS | a::DIALOG | a::DIR | a::DIV | a::DL
            | a::FIELDSET | a::FIGCAPTION | a::FIGURE | a::FOOTER | a::HEADER | a::HGROUP | a::LISTING | a::MAIN | a::MENU | a::NAV | a::OL
            | a::PRE | a::SEARCH | a::SECTION | a::SELECT | a::SUMMARY | a::UL => {
                if self.in_scope(&[name]) {
                    self.imply(a::EMPTY);
                    self.pop_to(&[name]);
                }
            }
            a::FORM => {
                if self.in_template_contents() {
                    if self.in_scope(&[a::FORM]) {
                        self.imply(a::EMPTY);
                        self.pop_to(&[a::FORM]);
                    }
                } else if let Some(form) = self.form.take() {
                    if self.scope_by(|n| n == form, SCOPE, true) {
                        self.imply(a::EMPTY);
                        self.open.retain(|&n| n != form);
                    }
                }
            }
            a::P => {
                if !self.p_in_button_scope() {
                    self.insert(Ns::Html, a::P, vec![]);
                }
                self.close_p();
            }
            a::LI => {
                if self.in_list_scope(a::LI) {
                    self.imply(a::LI);
                    self.pop_to(&[a::LI]);
                }
            }
            a::DD | a::DT => {
                if self.in_scope(&[name]) {
                    self.imply(name);
                    self.pop_to(&[name]);
                }
            }
            a::H1 | a::H2 | a::H3 | a::H4 | a::H5 | a::H6 => {
                if self.in_scope(HEADINGS) {
                    self.imply(a::EMPTY);
                    self.pop_to(HEADINGS);
                }
            }
            name if FORMATTING.contains(&name) => self.adopt(name),
            a::APPLET | a::MARQUEE | a::OBJECT => {
                if self.in_scope(&[name]) {
                    self.imply(a::EMPTY);
                    self.pop_to(&[name]);
                    self.clear_active();
                }
            }
            a::BR => {
                self.reconstruct();
                self.insert(Ns::Html, a::BR, vec![]);
                self.open.pop();
                self.frameset_ok = false;
            }
            name => self.other_end(name),
        }
        Done
    }

    fn in_text(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) => {
                self.insert_text(text);
                Done
            }
            Token::Eof => {
                self.open.pop();
                self.mode = self.original;
                Again
            }
            _ => {
                let closed = self.open.pop();
                self.script = closed.filter(|&n| self.doc.is(n, a::SCRIPT));
                self.mode = self.original;
                Done
            }
        }
    }

    /// The rules of the body, with what does not belong into a table put before it.
    fn fostered(&mut self, t: &mut Token) -> Next {
        self.foster = true;
        let next = self.in_body(t);
        self.foster = false;
        next
    }

    fn in_table(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(_) if self.cur_is(&[a::TABLE, a::TBODY, a::TEMPLATE, a::TFOOT, a::THEAD, a::TR]) => {
                self.pending.clear();
                self.original = self.mode;
                self.mode = Mode::InTableText;
                Again
            }
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, None);
                Done
            }
            Token::Doctype { .. } => Done,
            Token::Eof => self.in_body(t),
            Token::Start(tag) => match tag.name {
                a::CAPTION => {
                    self.clear_to(&[a::TABLE]);
                    self.active.push(Active::Marker);
                    self.insert_html(tag);
                    self.mode = Mode::InCaption;
                    Done
                }
                a::COLGROUP => {
                    self.clear_to(&[a::TABLE]);
                    self.insert_html(tag);
                    self.mode = Mode::InColumnGroup;
                    Done
                }
                a::COL => {
                    self.clear_to(&[a::TABLE]);
                    self.insert(Ns::Html, a::COLGROUP, vec![]);
                    self.mode = Mode::InColumnGroup;
                    Again
                }
                a::TBODY | a::TFOOT | a::THEAD => {
                    self.clear_to(&[a::TABLE]);
                    self.insert_html(tag);
                    self.mode = Mode::InTableBody;
                    Done
                }
                a::TD | a::TH | a::TR => {
                    self.clear_to(&[a::TABLE]);
                    self.insert(Ns::Html, a::TBODY, vec![]);
                    self.mode = Mode::InTableBody;
                    Again
                }
                a::TABLE => {
                    if !self.in_table_scope(&[a::TABLE]) {
                        return Done;
                    }
                    self.pop_to(&[a::TABLE]);
                    self.reset_mode();
                    Again
                }
                a::STYLE | a::SCRIPT | a::TEMPLATE => self.in_head(t),
                a::INPUT if hidden(tag) => {
                    self.insert_void(tag);
                    Done
                }
                a::FORM => {
                    let template = self.in_template_contents();
                    if template || self.form.is_none() {
                        let form = self.insert_html(tag);
                        self.open.pop();
                        if !template {
                            self.form = Some(form);
                        }
                    }
                    Done
                }
                _ => self.fostered(t),
            },
            Token::End(tag) => match tag.name {
                a::TABLE => {
                    if self.in_table_scope(&[a::TABLE]) {
                        self.pop_to(&[a::TABLE]);
                        self.reset_mode();
                    }
                    Done
                }
                a::BODY | a::CAPTION | a::COL | a::COLGROUP | a::HTML | a::TBODY | a::TD | a::TFOOT | a::TH | a::THEAD | a::TR => Done,
                a::TEMPLATE => self.in_head(t),
                _ => self.fostered(t),
            },
            Token::Text(_) => self.fostered(t),
        }
    }

    fn in_table_text(&mut self, t: &mut Token) -> Next {
        if let Token::Text(text) = t {
            self.pending.push(text.replace('\0', ""));
            return Done;
        }
        let pending = std::mem::take(&mut self.pending).concat();
        if blank(&pending) {
            self.insert_text(&pending);
        } else {
            self.fostered(&mut Token::Text(pending));
        }
        self.mode = self.original;
        Again
    }

    fn in_caption(&mut self, t: &mut Token) -> Next {
        let (ends, again) = match t {
            Token::End(tag) if tag.name == a::CAPTION => (true, false),
            Token::End(tag) if tag.name == a::TABLE => (true, true),
            Token::Start(tag) => (matches!(
                tag.name, a::CAPTION | a::COL | a::COLGROUP | a::TBODY | a::TD | a::TFOOT | a::TH | a::THEAD | a::TR
            ), true),
            Token::End(tag) if matches!(
                tag.name, a::BODY | a::COL | a::COLGROUP | a::HTML | a::TBODY | a::TD | a::TFOOT | a::TH | a::THEAD | a::TR
            ) => return Done,
            _ => (false, false),
        };
        if !ends {
            return self.in_body(t);
        }
        if !self.in_table_scope(&[a::CAPTION]) {
            return Done;
        }
        self.imply(a::EMPTY);
        self.pop_to(&[a::CAPTION]);
        self.clear_active();
        self.mode = Mode::InTable;
        if again { Again } else { Done }
    }

    fn in_column_group(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) if blank(text) => {
                self.insert_text(text);
                return Done;
            }
            Token::Comment(_) | Token::Instruction(..) => {
                self.insert_note(t, None);
                return Done;
            }
            Token::Doctype { .. } => return Done,
            Token::Eof => return self.in_body(t),
            Token::Start(tag) => match tag.name {
                a::HTML => return self.in_body(t),
                a::COL => {
                    self.insert_void(tag);
                    return Done;
                }
                a::TEMPLATE => return self.in_head(t),
                _ => {}
            },
            Token::End(tag) => match tag.name {
                a::COLGROUP => {
                    if self.cur_is(&[a::COLGROUP]) {
                        self.open.pop();
                        self.mode = Mode::InTable;
                    }
                    return Done;
                }
                a::COL => return Done,
                a::TEMPLATE => return self.in_head(t),
                _ => {}
            },
            _ => {}
        }
        if !self.cur_is(&[a::COLGROUP]) {
            return Done;
        }
        self.open.pop();
        self.mode = Mode::InTable;
        Again
    }

    fn in_table_body(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Start(tag) => match tag.name {
                a::TR => {
                    self.clear_to(ROWS);
                    self.insert_html(tag);
                    self.mode = Mode::InRow;
                    return Done;
                }
                a::TH | a::TD => {
                    self.clear_to(ROWS);
                    self.insert(Ns::Html, a::TR, vec![]);
                    self.mode = Mode::InRow;
                    return Again;
                }
                a::CAPTION | a::COL | a::COLGROUP | a::TBODY | a::TFOOT | a::THEAD => {}
                _ => return self.in_table(t),
            },
            Token::End(tag) => match tag.name {
                a::TBODY | a::TFOOT | a::THEAD => {
                    if self.in_table_scope(&[tag.name]) {
                        self.clear_to(ROWS);
                        self.open.pop();
                        self.mode = Mode::InTable;
                    }
                    return Done;
                }
                a::TABLE => {}
                a::BODY | a::CAPTION | a::COL | a::COLGROUP | a::HTML | a::TD | a::TH | a::TR => return Done,
                _ => return self.in_table(t),
            },
            _ => return self.in_table(t),
        }
        if !self.in_table_scope(ROWS) {
            return Done;
        }
        self.clear_to(ROWS);
        self.open.pop();
        self.mode = Mode::InTable;
        Again
    }

    fn in_row(&mut self, t: &mut Token) -> Next {
        let again = match t {
            Token::Start(tag) => match tag.name {
                a::TH | a::TD => {
                    self.clear_to(&[a::TR]);
                    self.insert_html(tag);
                    self.mode = Mode::InCell;
                    self.active.push(Active::Marker);
                    return Done;
                }
                a::CAPTION | a::COL | a::COLGROUP | a::TBODY | a::TFOOT | a::THEAD | a::TR => true,
                _ => return self.in_table(t),
            },
            Token::End(tag) => match tag.name {
                a::TR => false,
                a::TABLE => true,
                a::TBODY | a::TFOOT | a::THEAD => {
                    if !self.in_table_scope(&[tag.name]) {
                        return Done;
                    }
                    true
                }
                a::BODY | a::CAPTION | a::COL | a::COLGROUP | a::HTML | a::TD | a::TH => return Done,
                _ => return self.in_table(t),
            },
            _ => return self.in_table(t),
        };
        if !self.in_table_scope(&[a::TR]) {
            return Done;
        }
        self.clear_to(&[a::TR]);
        self.open.pop();
        self.mode = Mode::InTableBody;
        if again { Again } else { Done }
    }

    fn close_cell(&mut self) {
        self.imply(a::EMPTY);
        self.pop_to(&[a::TD, a::TH]);
        self.clear_active();
        self.mode = Mode::InRow;
    }

    fn in_cell(&mut self, t: &mut Token) -> Next {
        match t {
            Token::End(tag) => match tag.name {
                a::TD | a::TH => {
                    if self.in_table_scope(&[tag.name]) {
                        self.imply(a::EMPTY);
                        self.pop_to(&[tag.name]);
                        self.clear_active();
                        self.mode = Mode::InRow;
                    }
                    Done
                }
                a::BODY | a::CAPTION | a::COL | a::COLGROUP | a::HTML => Done,
                a::TABLE | a::TBODY | a::TFOOT | a::THEAD | a::TR => {
                    if !self.in_table_scope(&[tag.name]) {
                        return Done;
                    }
                    self.close_cell();
                    Again
                }
                _ => self.in_body(t),
            },
            Token::Start(tag) if matches!(
                tag.name, a::CAPTION | a::COL | a::COLGROUP | a::TBODY | a::TD | a::TFOOT | a::TH | a::THEAD | a::TR
            ) => {
                if !self.in_table_scope(&[a::TD, a::TH]) {
                    return Done;
                }
                self.close_cell();
                Again
            }
            _ => self.in_body(t),
        }
    }

    fn in_template(&mut self, t: &mut Token) -> Next {
        let mode = match t {
            Token::Text(_) | Token::Comment(_) | Token::Instruction(..) | Token::Doctype { .. } => return self.in_body(t),
            Token::Start(tag) => match tag.name {
                a::BASE | a::BASEFONT | a::BGSOUND | a::LINK | a::META | a::NOFRAMES | a::SCRIPT | a::STYLE | a::TEMPLATE | a::TITLE => {
                    return self.in_head(t);
                }
                a::CAPTION | a::COLGROUP | a::TBODY | a::TFOOT | a::THEAD => Mode::InTable,
                a::COL => Mode::InColumnGroup,
                a::TR => Mode::InTableBody,
                a::TD | a::TH => Mode::InRow,
                _ => Mode::InBody,
            },
            Token::End(tag) => return if tag.name == a::TEMPLATE { self.in_head(t) } else { Done },
            Token::Eof => {
                if !self.is_open(a::TEMPLATE) {
                    return Done;
                }
                self.pop_to(&[a::TEMPLATE]);
                self.clear_active();
                self.templates.pop();
                self.reset_mode();
                return Again;
            }
        };
        self.templates.pop();
        self.templates.push(mode);
        self.mode = mode;
        Again
    }

    fn after_body(&mut self, t: &mut Token) -> Next {
        let after = self.mode == Mode::AfterAfterBody;
        match t {
            Token::Text(text) if blank(text) => return self.in_body(t),
            Token::Comment(_) | Token::Instruction(..) => {
                let place = if after { self.doc.root() } else { self.open[0] };
                self.insert_note(t, Some(place));
                return Done;
            }
            Token::Doctype { .. } => return if after { self.in_body(t) } else { Done },
            Token::Start(tag) if tag.name == a::HTML => return self.in_body(t),
            Token::End(tag) if tag.name == a::HTML && !after => {
                if self.context.is_none() {
                    self.mode = Mode::AfterAfterBody;
                }
                return Done;
            }
            Token::Eof => return Done,
            _ => {}
        }
        self.mode = Mode::InBody;
        Again
    }

    fn in_frameset(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) if blank(text) => self.insert_text(text),
            Token::Comment(_) | Token::Instruction(..) => self.insert_note(t, None),
            Token::Start(tag) => match tag.name {
                a::HTML => return self.in_body(t),
                a::FRAMESET => {
                    self.insert_html(tag);
                }
                a::FRAME => self.insert_void(tag),
                a::NOFRAMES => return self.in_head(t),
                _ => {}
            },
            Token::End(tag) if tag.name == a::FRAMESET && self.open.len() > 1 => {
                self.open.pop();
                if self.context.is_none() && !self.cur_is(&[a::FRAMESET]) {
                    self.mode = Mode::AfterFrameset;
                }
            }
            _ => {}
        }
        Done
    }

    fn after_frameset(&mut self, t: &mut Token) -> Next {
        let after = self.mode == Mode::AfterAfterFrameset;
        match t {
            Token::Text(text) if blank(text) => {
                if after {
                    return self.in_body(t);
                }
                self.insert_text(text);
            }
            Token::Comment(_) | Token::Instruction(..) => self.insert_note(t, after.then(|| self.doc.root())),
            Token::Start(tag) if tag.name == a::HTML => return self.in_body(t),
            Token::Start(tag) if tag.name == a::NOFRAMES => return self.in_head(t),
            Token::End(tag) if tag.name == a::HTML && !after => self.mode = Mode::AfterAfterFrameset,
            _ => {}
        }
        Done
    }

    fn foreign_content(&mut self, t: &mut Token) -> Next {
        match t {
            Token::Text(text) => {
                self.insert_text(&text.replace('\0', "\u{fffd}"));
                self.frameset_ok &= blank(&text.replace('\0', ""));
            }
            Token::Comment(_) | Token::Instruction(..) => self.insert_note(t, None),
            Token::Doctype { .. } | Token::Eof => {}
            Token::Start(tag) => {
                let breaks = matches!(
                    tag.name,
                    a::B | a::BIG | a::BLOCKQUOTE | a::BODY | a::BR | a::CENTER | a::CODE | a::DD | a::DIV | a::DL | a::DT | a::EM | a::EMBED
                        | a::H1 | a::H2 | a::H3 | a::H4 | a::H5 | a::H6 | a::HEAD | a::HR | a::I | a::IMG | a::LI | a::LISTING | a::MENU
                        | a::META | a::NOBR | a::OL | a::P | a::PRE | a::RUBY | a::S | a::SMALL | a::SPAN | a::STRONG | a::STRIKE | a::SUB
                        | a::SUP | a::TABLE | a::TT | a::U | a::UL | a::VAR
                ) || tag.name == a::FONT && tag.attrs.iter().any(|(name, _)| matches!(&**name, "color" | "face" | "size"));
                if breaks {
                    self.leave_foreign();
                    return self.step(self.mode, t);
                }
                let ns = self.adjusted().and_then(|n| self.doc.el(n)).map_or(Ns::Html, |e| e.ns);
                let name = if ns == Ns::Svg { svg_tag(tag.name) } else { tag.name };
                self.insert(ns, name, foreign_attrs(tag, ns));
                if tag.closed {
                    let closed = self.open.pop();
                    self.script = closed.filter(|_| ns == Ns::Svg && name == a::SCRIPT);
                }
            }
            Token::End(tag) => {
                if matches!(tag.name, a::BR | a::P) {
                    self.leave_foreign();
                    return self.step(self.mode, t);
                }
                let mut at = self.open.len() - 1;
                loop {
                    let Some(e) = self.doc.el(self.open[at]) else { return Done };
                    if e.name.as_str().eq_ignore_ascii_case(tag.name.as_str()) {
                        if at > 0 || self.context.is_none() {
                            self.script = Some(self.open[at]).filter(|_| e.ns == Ns::Svg && e.name == a::SCRIPT);
                            self.open.truncate(at);
                        }
                        return Done;
                    }
                    if at == 0 {
                        return Done;
                    }
                    at -= 1;
                    if self.doc.el(self.open[at]).is_some_and(|e| e.ns == Ns::Html) {
                        return self.step(self.mode, t);
                    }
                }
            }
        }
        Done
    }

    fn leave_foreign(&mut self) {
        while self.cur().and_then(|n| self.doc.el(n)).is_some_and(|e| e.ns != Ns::Html && !math_text_point(e) && !html_point(e)) && self.open.len() > 1 {
            self.open.pop();
        }
    }
}

fn hidden(tag: &Tag) -> bool {
    tag.attrs.iter().any(|(name, value)| &**name == "type" && value.eq_ignore_ascii_case("hidden"))
}
fn math_text_point(e: &Element) -> bool {
    e.ns == Ns::MathMl && matches!(e.name, a::MI | a::MO | a::MN | a::MS | a::MTEXT)
}
fn html_point(e: &Element) -> bool {
    match e.ns {
        Ns::Svg => matches!(e.name, a::FOREIGNOBJECT | a::DESC | a::TITLE),
        Ns::MathMl => e.name == a::ANNOTATION_XML && e.attr(a::ENCODING).is_some_and(|v| {
            v.eq_ignore_ascii_case("text/html") || v.eq_ignore_ascii_case("application/xhtml+xml")
        }),
        Ns::Html | Ns::Other(_) => false,
    }
}

/// The names of SVG that have capitals, which a page can write in any case.
const SVG_TAGS: &str = "altGlyph altGlyphDef altGlyphItem animateColor animateMotion animateTransform clipPath feBlend feColorMatrix \
    feComponentTransfer feComposite feConvolveMatrix feDiffuseLighting feDisplacementMap feDistantLight feDropShadow feFlood feFuncA \
    feFuncB feFuncG feFuncR feGaussianBlur feImage feMerge feMergeNode feMorphology feOffset fePointLight feSpecularLighting \
    feSpotLight feTile feTurbulence foreignObject glyphRef linearGradient radialGradient textPath";
const SVG_ATTRS: &str = "attributeName attributeType baseFrequency baseProfile calcMode clipPathUnits diffuseConstant edgeMode \
    filterUnits glyphRef gradientTransform gradientUnits kernelMatrix kernelUnitLength keyPoints keySplines keyTimes lengthAdjust \
    limitingConeAngle markerHeight markerUnits markerWidth maskContentUnits maskUnits numOctaves pathLength patternContentUnits \
    patternTransform patternUnits pointsAtX pointsAtY pointsAtZ preserveAlpha preserveAspectRatio primitiveUnits refX refY \
    repeatCount repeatDur requiredExtensions requiredFeatures specularConstant specularExponent spreadMethod startOffset \
    stdDeviation stitchTiles surfaceScale systemLanguage tableValues targetX targetY textLength viewBox viewTarget \
    xChannelSelector yChannelSelector zoomAndPan";

fn cased(names: &'static str, name: &str) -> Option<&'static str> {
    names.split_ascii_whitespace().find(|n| n.eq_ignore_ascii_case(name))
}
fn svg_tag(name: Atom) -> Atom {
    cased(SVG_TAGS, name.as_str()).map_or(name, Atom::new)
}
fn foreign_attrs(tag: &Tag, ns: Ns) -> Vec<Attr> {
    tag.attrs.iter().map(|(name, value)| {
        let (space, local) = match &**name {
            "xlink:actuate" | "xlink:arcrole" | "xlink:href" | "xlink:role" | "xlink:show" | "xlink:title" | "xlink:type" => (AttrNs::Xlink, &name[6..]),
            "xml:lang" | "xml:space" => (AttrNs::Xml, &name[4..]),
            "xmlns" => (AttrNs::Xmlns, "xmlns"),
            "xmlns:xlink" => (AttrNs::Xmlns, "xlink"),
            "definitionurl" if ns == Ns::MathMl => (AttrNs::None, "definitionURL"),
            own if ns == Ns::Svg => (AttrNs::None, cased(SVG_ATTRS, own).unwrap_or(own)),
            own => (AttrNs::None, own),
        };
        let prefix = if local.len() == name.len() { a::EMPTY } else { Atom::new(&name[..name.len() - local.len() - 1]) };
        Attr { ns: space, prefix, name: Atom::new(local), value: value.clone() }
    }).collect()
}

fn quirks_of(name: Option<&str>, public: Option<&str>, system: Option<&str>, forced: bool) -> Quirks {
    const OLD: &[&str] = &[
        "+//silmaril//dtd html pro v0r11 19970101//", "-//as//dtd html 3.0 aswedit + extensions//",
        "-//advasoft ltd//dtd html 3.0 aswedit + extensions//", "-//ietf//dtd html 2.0 level 1//", "-//ietf//dtd html 2.0 level 2//",
        "-//ietf//dtd html 2.0 strict level 1//", "-//ietf//dtd html 2.0 strict level 2//", "-//ietf//dtd html 2.0 strict//",
        "-//ietf//dtd html 2.0//", "-//ietf//dtd html 2.1e//", "-//ietf//dtd html 3.0//", "-//ietf//dtd html 3.2 final//",
        "-//ietf//dtd html 3.2//", "-//ietf//dtd html 3//", "-//ietf//dtd html level 0//", "-//ietf//dtd html level 1//",
        "-//ietf//dtd html level 2//", "-//ietf//dtd html level 3//", "-//ietf//dtd html strict level 0//",
        "-//ietf//dtd html strict level 1//", "-//ietf//dtd html strict level 2//", "-//ietf//dtd html strict level 3//",
        "-//ietf//dtd html strict//", "-//ietf//dtd html//", "-//metrius//dtd metrius presentational//",
        "-//microsoft//dtd internet explorer 2.0 html strict//", "-//microsoft//dtd internet explorer 2.0 html//",
        "-//microsoft//dtd internet explorer 2.0 tables//", "-//microsoft//dtd internet explorer 3.0 html strict//",
        "-//microsoft//dtd internet explorer 3.0 html//", "-//microsoft//dtd internet explorer 3.0 tables//",
        "-//netscape comm. corp.//dtd html//", "-//netscape comm. corp.//dtd strict html//", "-//o'reilly and associates//dtd html 2.0//",
        "-//o'reilly and associates//dtd html extended 1.0//", "-//o'reilly and associates//dtd html extended relaxed 1.0//",
        "-//sq//dtd html 2.0 hotmetal + extensions//", "-//softquad software//dtd hotmetal pro 6.0::19990601::extensions to html 4.0//",
        "-//softquad//dtd hotmetal pro 4.0::19971010::extensions to html 4.0//", "-//spyglass//dtd html 2.0 extended//",
        "-//sun microsystems corp.//dtd hotjava html//", "-//sun microsystems corp.//dtd hotjava strict html//",
        "-//w3c//dtd html 3 1995-03-24//", "-//w3c//dtd html 3.2 draft//", "-//w3c//dtd html 3.2 final//", "-//w3c//dtd html 3.2//",
        "-//w3c//dtd html 3.2s draft//", "-//w3c//dtd html 4.0 frameset//", "-//w3c//dtd html 4.0 transitional//",
        "-//w3c//dtd html experimental 19960712//", "-//w3c//dtd html experimental 970421//", "-//w3c//dtd w3 html//",
        "-//w3o//dtd w3 html 3.0//", "-//webtechs//dtd mozilla html 2.0//", "-//webtechs//dtd mozilla html//",
    ];
    let p = public.map(str::to_ascii_lowercase);
    let p = p.as_deref().unwrap_or("");
    let s = system.map(str::to_ascii_lowercase);
    let frames = ["-//w3c//dtd html 4.01 frameset//", "-//w3c//dtd html 4.01 transitional//"].iter().any(|own| p.starts_with(own));
    if forced || name != Some("html") || OLD.iter().any(|own| p.starts_with(own))
        || matches!(p, "-//w3o//dtd w3 html strict 3.0//en//" | "-/w3c/dtd html 4.0 transitional/en" | "html")
        || s.as_deref() == Some("http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd")
        || frames && s.is_none()
    {
        return Quirks::Yes;
    }
    let limited = ["-//w3c//dtd xhtml 1.0 frameset//", "-//w3c//dtd xhtml 1.0 transitional//"].iter().any(|own| p.starts_with(own));
    if limited || frames { Quirks::Limited } else { Quirks::No }
}
