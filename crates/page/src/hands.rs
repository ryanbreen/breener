//! What a person does with the fields of a page: writes, chooses, goes from one to the next, and sends. The rules are in
//! breener-form; here they meet the places on the page, the mouse, and the keys.

use crate::fields::{box_of, Fields};
use crate::popup::{self, Popup, Row, What};
use crate::scene::{Edit, FromPage, Held, Layer, Move, Piece, Rect};
use crate::{Body, Page};
use breener_css::{Seen, Uses};
use breener_dom::{a, Atom, Document, NodeId, Picked};
use breener_form::number::{self, week_of, Date, DAY};
use breener_form::parts::{self, Unit};
use breener_form::{self as form, Done, Index, Kind, Past};
use breener_html::encoding::Encoding;
use breener_layout::{Frag, Tree};
use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

const MAC: bool = cfg!(target_os = "macos");
/// How long the letters of a name can lie apart that somebody types in a list.
const TYPING: Duration = Duration::from_millis(1000);

/// What the mouse holds.
#[derive(Clone, Debug)]
enum Hold {
    /// Text that is being chosen, from this part on.
    Text(NodeId, (usize, usize), u8),
    Thumb(NodeId),
    /// Options of a list, from this one on.
    Rows(NodeId, usize),
    Click(NodeId),
}

#[derive(Default)]
pub struct Hands {
    pub fields: Fields,
    pub seen: Seen,
    pub popup: Option<Popup>,
    index: Option<(usize, Rc<Index>)>,
    past: Past,
    hold: Option<Hold>,
    /// How far from the left the caret wants to be while it goes up and down.
    goal: Option<f32>,
    /// The digits of a part of a date, and the letters of a name in a list.
    digits: String,
    typed: (String, Option<Instant>),
    /// What the field said when it got the keyboard.
    before: String,
    /// How the field was, as far as selectors ask for it.
    marks: (bool, bool, bool),
    /// Where the last click was in a button that is a picture.
    at: (i32, i32),
    /// Whether the caret, or what has the keyboard, has to be seen after the next drawing.
    follow: bool,
    /// Whether a field says something else than when its lines were measured.
    pub stale: bool,
    pub was_target: Option<NodeId>,
    /// Whether the page was asked for its first field already.
    started: bool,
    /// Whether the complete page was searched for a field for a password.
    pub searched: bool,
    hears: Option<(bool, bool, bool, u32)>,
    /// Whether the window does not know yet what the fields say, and whether somebody is still writing.
    pub unkept: bool,
    pub writing: bool,
    /// What the fields said when somebody was here before.
    pub before_all: Option<crate::wire::Bytes>,
    /// Where the options of a list that are chosen with the shift key begin.
    from: usize,
    /// The room of the list that is open, and how high it is inside.
    pub list: Option<(Rect, f32)>,
}

fn chars(doc: &Document, n: NodeId) -> Vec<char> {
    form::raw(doc, n).chars().collect()
}
fn today() -> i64 {
    // Good enough for a ring around a day: nobody tells this process where the clock of the wall stands.
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as i64)
}
fn list_of(doc: &Document, n: NodeId) -> Option<NodeId> {
    std::iter::once(n).chain(doc.ancestors(n)).find(|p| doc.is(*p, a::SELECT))
}
/// Whether a list shows its options all the time.
fn is_list(doc: &Document, n: NodeId) -> bool {
    doc.is(n, a::SELECT) && (form::rows(doc, n) > 1 || form::is_multiple(doc, n))
}
/// Where the first box of an element is, as if no part of the page were scrolled.
pub fn rect_of(tree: &Tree, root: &Frag, n: NodeId) -> Option<Rect> {
    fn walk(tree: &Tree, f: &Frag, want: u32, x: f32, y: f32) -> Option<Rect> {
        let (x, y) = (x + f.x + f.shift.0, y + f.y + f.shift.1);
        if f.id == want && !matches!(f.piece, breener_layout::Piece::Line) {
            return Some([x, y, f.w, f.h]);
        }
        f.children.iter().find_map(|c| walk(tree, c, want, x, y))
    }
    walk(tree, root, box_of(tree, n)?, 0.0, 0.0)
}

impl Page {
    /// Do something with the document, which is taken out of the page meanwhile.
    pub(crate) fn with<T>(&mut self, f: impl FnOnce(&mut Self, &mut Document) -> T) -> Option<T> {
        let mut body = std::mem::replace(&mut self.body, Body::Unread(Vec::new()));
        let doc = match &mut body {
            Body::Unread(_) => None,
            Body::Reading(p, _) => Some(p.document_mut()),
            Body::Done(d) => Some(&mut **d),
        };
        let out = doc.map(|d| f(self, d));
        self.body = body;
        out
    }
    pub(crate) fn index(&mut self, doc: &Document) -> Rc<Index> {
        let now = doc.count();
        match &self.hands.index {
            Some((count, i)) if *count == now => i.clone(),
            _ => {
                let i = Rc::new(Index::new(doc));
                self.hands.index = Some((now, i.clone()));
                i
            }
        }
    }
    fn uses(&self) -> Uses {
        self.cascade.as_ref().map(|c| c.3.uses).unwrap_or_default()
    }

    // ---- The keyboard: who has it ----

    /// Another element has the keyboard. RING says that it came there by a key, or that somebody writes in it.
    pub(crate) fn focus(&mut self, doc: &mut Document, n: Option<NodeId>, ring: bool) {
        let kind = n.and_then(|n| form::kind(doc, n));
        let ring = ring || kind.is_some_and(|k| k.is_typed() || k.is_dated());
        if self.hands.fields.focus != n {
            self.leave(doc);
            self.hands.fields.focus = n;
            self.hands.past = Past::default();
            (self.hands.goal, self.hands.fields.back, self.hands.fields.marked) = (None, false, None);
            self.hands.digits.clear();
            self.hands.fields.part = None;
            self.hands.typed = (String::new(), None);
            if let Some(n) = n {
                self.hands.before = form::value(doc, n);
                self.hands.marks = self.marks(doc, n);
                if kind.is_some_and(Kind::is_dated) {
                    self.hands.fields.part = self.units(doc, n).first().copied();
                }
                if let Some((_, field, to)) = self.asks(doc, n) {
                    self.say(FromPage::Asks { at: n.index() as u32, what: field.index() as u32, to, seen: self.is_seen(field) });
                }
            }
        }
        if (self.hands.seen.focus, self.hands.seen.ring) != (n, ring) {
            (self.hands.seen.focus, self.hands.seen.ring) = (n, ring);
            self.dirty |= self.uses().focus;
            self.repaint = true;
        }
        self.tell(doc);
    }
    /// The field that had the keyboard is done.
    fn leave(&mut self, doc: &mut Document) {
        self.close();
        self.hands.writing = false;
        let Some(n) = self.hands.fields.focus.and_then(|n| doc.alive(n)) else { return };
        if form::kind(doc, n).is_some() && form::value(doc, n) != self.hands.before {
            if let Some(e) = doc.el_mut(n) {
                e.state().tried = true;
            }
            self.dirty |= self.uses().value;
        }
    }
    pub(crate) fn close(&mut self) {
        self.repaint |= self.hands.popup.take().is_some();
        self.hands.list = None;
    }
    /// Say to the window what the page listens to.
    pub(crate) fn tell(&mut self, doc: &Document) {
        let own = self.hands.fields.focus;
        let kind = own.and_then(|n| form::kind(doc, n));
        let writes = kind.is_some_and(|k| k.is_typed() || k.is_dated());
        let now = (self.uses().hover || self.hands.popup.is_some(), own.is_some() || self.hands.popup.is_some(), writes, own.map_or(0, |n| n.index() as u32));
        if self.hands.hears != Some(now) {
            self.hands.hears = Some(now);
            self.say(FromPage::Hears { pointer: now.0, field: now.1, writes: now.2, what: now.3 });
        }
    }
    /// The Tab key. None is given back at the end of the page.
    pub(crate) fn tab(&mut self, doc: &mut Document, back: bool) -> bool {
        let index = self.index(doc);
        let Some((tree, root)) = &self.laid else { return false };
        let mut boxes: Vec<NodeId> = tree.boxes.iter().filter_map(|b| b.node).collect();
        boxes.sort_unstable();
        let order = form::order(doc, &index, &|n| boxes.binary_search(&n).is_ok());
        let now = self.hands.fields.focus;
        let next = match now.and_then(|n| order.iter().position(|o| *o == n)) {
            Some(at) if back => at.checked_sub(1),
            Some(at) => Some(at + 1),
            None => match now {
                // From one that has no turn it goes to the next one in the page.
                Some(n) => { let p = order.partition_point(|o| *o < n); if back { p.checked_sub(1) } else { Some(p) } }
                None => {
                    let (top, end) = (self.scroll, self.scroll + self.view.h);
                    let is_seen = |n: &NodeId| rect_of(tree, root, *n).is_some_and(|r| r[1] + r[3] > top && r[1] < end);
                    if back { order.iter().rposition(is_seen).or(order.len().checked_sub(1)) } else { order.iter().take(3000).position(is_seen).or(Some(0)) }
                }
            },
        };
        let next = next.and_then(|n| order.get(n)).copied();
        self.focus(doc, next, next.is_some());
        if let Some(n) = next {
            if form::kind(doc, n).is_some_and(|k| k.is_typed() && k != Kind::Area) {
                let end = chars(doc, n).len();
                self.choose_text(doc, n, 0, end);
            }
            if back && form::kind(doc, n).is_some_and(Kind::is_dated) {
                self.hands.fields.part = self.units(doc, n).last().copied();
            }
            self.hands.follow = true;
            self.repaint = true;
        }
        next.is_some()
    }
    /// The field that gets the keyboard at first, because the page wants it to, if nobody did anything yet.
    pub(crate) fn first_field(&self, doc: &Document) -> Option<NodeId> {
        if self.hands.started || self.hands.fields.focus.is_some() || self.scroll > 0.0 || self.anchor.is_some() {
            return None;
        }
        let (tree, _) = self.laid.as_ref()?;
        let first = doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.attr(Atom::new("autofocus")).is_some()) && form::tab_index(doc, *n).is_some());
        first.filter(|n| box_of(tree, *n).is_some())
    }
    pub(crate) fn start_field(&mut self) {
        if self.hands.started || self.laid.is_none() {
            return;
        }
        let is_last = matches!(self.body, Body::Done(_));
        self.with(|p, doc| {
            if let Some(n) = p.first_field(doc) {
                p.hands.started = true;
                p.focus(doc, Some(n), false);
                p.hands.follow = true;
            }
        });
        self.hands.started |= is_last;
    }

    // ---- What a click or a key came to ----

    pub(crate) fn done(&mut self, doc: &mut Document, d: Done) {
        match d {
            Done::Nothing => {}
            Done::Changed | Done::Said(_) => (self.dirty, self.hands.unkept) = (true, true),
            Done::Reset(f) => {
                let index = self.index(doc);
                form::reset(doc, &index, f);
                self.hands.past = Past::default();
                (self.dirty, self.hands.unkept) = (true, true);
            }
            Done::Stop(n, w) => {
                self.dirty |= self.uses().value;
                let text = form::message(doc, n, w);
                let is_there = self.laid.as_ref().is_some_and(|(t, _)| box_of(t, n).is_some());
                let of = if is_there { n } else { self.index(doc).form(n).unwrap_or(n) };
                if form::tab_index(doc, n).is_some() && is_there {
                    self.focus(doc, Some(n), true);
                }
                self.hands.popup = Some(Popup { of, what: What::Said { text } });
                self.hands.follow = true;
                self.repaint = true;
            }
            Done::Send(f, by) => self.submit(doc, f, by),
            Done::Open(n) => self.open(doc, n),
        }
        self.tell(doc);
    }
    fn submit(&mut self, doc: &mut Document, f: NodeId, by: Option<NodeId>) {
        let index = self.index(doc);
        if form::Method::of(doc, f, by) == form::Method::Dialog {
            let dialog = doc.ancestors(f).find(|p| doc.is(*p, a::DIALOG));
            if let Some(d) = dialog {
                if let Some(e) = doc.el_mut(d) {
                    e.attrs.retain(|at| at.name != a::OPEN);
                }
                self.dirty = true;
            }
            return;
        }
        // The first encoding of its own list that is known here, or else that of the page.
        let own = doc.el(f).and_then(|e| e.attr(Atom::new("accept-charset"))).and_then(|l| l.split([' ', ',', '\n', '\t']).find_map(Encoding::of));
        let encoding = own.or(self.encoding).unwrap_or(Encoding::Utf8).to_send();
        let encode = move |t: &str| encoding.encode(t);
        let rtl = |n: NodeId| {
            let dir = std::iter::once(n).chain(doc.ancestors(n)).find_map(|n| doc.el(n)?.attr(a::DIR).map(str::to_ascii_lowercase));
            match dir.as_deref() {
                Some("rtl") => true,
                Some("auto") => breener_text::bidi::first_level(&chars(doc, n)) == Some(1),
                _ => false,
            }
        };
        let half = || u128::from(RandomState::new().hash_one(Instant::now()));
        let random = half() << 64 | half();
        let sent = form::submission(doc, &index, f, by, self.hands.at, (&self.base, &self.url), (encoding.name(), &encode), &rtl, random);
        let Some(sent) = sent else { return };
        let post = sent.post.map(|(kind, parts)| (kind, parts.into_iter().map(|p| match p {
            form::Part::Bytes(b) => Piece::Bytes { bytes: crate::wire::Bytes(b) },
            form::Part::File(id) => Piece::File { id },
        }).collect()));
        let password = index.fields(f).iter().copied().find(|n| form::kind(doc, *n) == Some(Kind::Password) && !form::value(doc, *n).is_empty());
        let keep = password.and_then(|n| Some((self.login(doc, n)?.0.map(|n| form::value(doc, n)).unwrap_or_default(), form::value(doc, n))));
        let secret = index.fields(f).iter().any(|n| form::kind(doc, *n) == Some(Kind::Password));
        self.say(FromPage::Submit { url: sent.url.to_string(), post, target: sent.target, quiet: sent.no_referrer, keep, secret });
    }
    /// The fields for a name and for a password that belong together with this password.
    fn login(&mut self, doc: &Document, n: NodeId) -> Option<(Option<NodeId>, NodeId)> {
        let index = self.index(doc);
        let all: Vec<NodeId> = match index.form(n) {
            Some(f) => index.fields(f).to_vec(),
            None => doc.all(doc.root()).filter(|n| form::kind(doc, *n).is_some()).collect(),
        };
        let at = all.iter().position(|f| *f == n)?;
        let name = all[..at].iter().rev().copied().find(|f| matches!(form::kind(doc, *f), Some(Kind::Text | Kind::Email | Kind::Tel)));
        Some((name, n))
    }
    /// The fields for a name and a password that the field with the keyboard is one of, and where their form goes.
    fn asks(&mut self, doc: &Document, own: NodeId) -> Option<(Option<NodeId>, NodeId, String)> {
        let index = self.index(doc);
        let of = index.form(own);
        let password = if form::kind(doc, own) == Some(Kind::Password) { own } else { index.fields(of?).iter().copied().find(|n| form::kind(doc, *n) == Some(Kind::Password))? };
        let (name, _) = self.login(doc, password)?;
        let to = of.and_then(|f| form::destination(doc, &index, f, (&self.base, &self.url))).map_or_else(String::new, |u| u.to_string());
        (own == password || name == Some(own)).then_some((name, password, to))
    }
    /// Whether a field was drawn the last time so that a person sees it. Where it is, and what lies over it, is for the
    /// window to say.
    fn is_seen(&self, n: NodeId) -> bool {
        self.hands.fields.views.get(&n).is_some_and(|v| v.fade >= 0.5)
    }
    /// The name and the password that somebody asked for. Only the form with the keyboard gets them, if its field for the
    /// password is still the one that they saw, and it still goes where they were told.
    pub(crate) fn fill(&mut self, what: u32, to: &str, name: &str, password: &str) {
        self.with(|p, doc| {
            let Some((field, n, now)) = p.hands.fields.focus.and_then(|own| p.asks(doc, own)) else { return };
            if n.index() as u32 != what || now != to || !p.is_seen(n) {
                return;
            }
            for (n, text) in [(field.filter(|f| p.is_seen(*f)), name), (Some(n), password)] {
                if let Some(n) = n.filter(|n| form::is_writable(doc, *n)) {
                    form::write(doc, n, text);
                }
            }
            p.hands.past = Past::default();
            p.dirty |= p.uses().value;
            p.repaint = true;
        });
    }
    pub(crate) fn files(&mut self, what: u32, files: Vec<crate::scene::File>) {
        self.with(|p, doc| {
            let Some(n) = doc.with_index(what).filter(|n| form::kind(doc, *n) == Some(Kind::File)) else { return };
            if let Some(e) = doc.el_mut(n) {
                let s = e.state();
                s.files = files.into_iter().map(|f| Picked { id: f.id, name: f.name.into(), kind: f.kind.into(), size: f.size }).collect();
                s.tried = true;
            }
            p.dirty = true;
        });
    }

    // ---- What opens ----

    fn open(&mut self, doc: &mut Document, n: NodeId) {
        let Some(kind) = form::kind(doc, n) else { return };
        let what = match kind {
            Kind::File => {
                let e = doc.el(n);
                let many = e.is_some_and(|e| e.attr(Atom::new("multiple")).is_some());
                let accept = e.and_then(|e| e.attr(Atom::new("accept"))).unwrap_or("").to_owned();
                return self.say(FromPage::Pick { what: n.index() as u32, many, accept });
            }
            Kind::Select => {
                let now = form::chosen(doc, n).first().copied();
                let mut rows = Vec::new();
                let mut here = doc.first(n);
                while let Some(c) = here {
                    let option = doc.is(c, a::OPTION);
                    if doc.is(c, a::OPTGROUP) {
                        let text = doc.el(c).and_then(|e| e.attr(a::LABEL)).unwrap_or("").to_owned();
                        rows.push(Row { text, note: String::new(), option: None, value: String::new(), free: false, head: true, deep: false });
                    } else if option && !doc.el(c).is_some_and(|e| e.attr(a::HIDDEN).is_some()) {
                        let deep = doc.parent(c).is_some_and(|p| doc.is(p, a::OPTGROUP));
                        rows.push(Row { text: form::option_label(doc, c), note: String::new(), option: Some(c), value: String::new(), free: !form::is_disabled(doc, c), head: false, deep });
                    }
                    here = if option { doc.beyond(c, n) } else { doc.following(c, n) };
                }
                let at = rows.iter().position(|r| r.option.is_some() && r.option == now);
                What::Rows { rows, at, words: false }
            }
            Kind::Color => What::Colors { chosen: form::color(&form::value(doc, n)).unwrap_or_default(), typed: String::new() },
            Kind::Date | Kind::Local | Kind::Month | Kind::Week => {
                let value = number::number(kind, &form::value(doc, n));
                let today = today();
                let r = doc.el(n).map(|e| form::range(e, kind));
                let end = |n: Option<f64>| n.map(|n| if kind == Kind::Month { n as i64 + 1970 * 12 } else { (n as i64).div_euclid(DAY) });
                let ends = (end(r.and_then(|r| r.min)), end(r.and_then(|r| r.max)));
                let chosen = end(value);
                let now = Date::of_days(today);
                let today = if kind == Kind::Month { now.year * 12 + i64::from(now.month) - 1 } else { today };
                let at = chosen.unwrap_or_else(|| today.clamp(ends.0.unwrap_or(i64::MIN), ends.1.unwrap_or(i64::MAX).max(ends.0.unwrap_or(i64::MIN))));
                let shown = if kind == Kind::Month { (at.div_euclid(12), at.rem_euclid(12) as u32 + 1) } else { let d = Date::of_days(at); (d.year, d.month) };
                What::Days { kind, shown, chosen, today, ends }
            }
            _ => return self.offer(doc, n, true),
        };
        self.hands.popup = Some(Popup { of: n, what });
        self.show_row(true);
        self.repaint = true;
        self.tell(doc);
    }
    /// The words that a field has for what is in it so far, or all of them.
    fn offer(&mut self, doc: &Document, n: NodeId, all: bool) {
        let now = form::value(doc, n).to_lowercase();
        let fits = |t: &str| all || t.to_lowercase().contains(&now);
        let rows: Vec<Row> = form::offers(doc, n).into_iter().filter(|(v, l)| (fits(v) || fits(l)) && (all || *v.to_lowercase() != *now)).take(500)
            .map(|(value, note)| Row { text: value.clone(), note: if note == value { String::new() } else { note }, option: None, value, free: true, head: false, deep: false }).collect();
        self.hands.popup = (!rows.is_empty()).then(|| Popup { of: n, what: What::Rows { rows, at: None, words: true } });
        self.hands.fields.scrolls.remove(&popup::LIST);
        self.say(FromPage::PartTo { id: popup::LIST, to: (0.0, 0.0) });
        self.repaint = true;
        self.tell(doc);
    }
    /// Scroll an open list so that the row is seen that the keyboard is at.
    fn show_row(&mut self, first: bool) {
        let Some(Popup { what: What::Rows { rows, at, .. }, .. }) = &self.hands.popup else { return };
        let high = self.hands.list.filter(|_| !first).map_or((rows.len() as f32 * 22.0 + 8.0).min(self.view.h * 0.6), |l| l.0[3]);
        let y = at.map_or(0.0, |n| n as f32 * 22.0);
        let now = if first { 0.0 } else { self.hands.fields.scrolls.get(&popup::LIST).copied().unwrap_or(0.0) };
        let most = (rows.len() as f32 * 22.0 + 6.0 - high).max(0.0);
        let to = if first { y - high / 2.0 } else if y < now { y } else if y + 30.0 > now + high { y + 30.0 - high } else { now }.clamp(0.0, most);
        let to = to.clamp(0.0, most);
        if first || to != now {
            self.hands.fields.scrolls.insert(popup::LIST, to);
            self.say(FromPage::PartTo { id: popup::LIST, to: (0.0, to) });
        }
        self.repaint = true;
    }
    /// Somebody takes a part of what is open.
    fn pick(&mut self, doc: &mut Document, cell: u32) {
        let Some(Popup { of: n, what }) = self.hands.popup.clone() else { return };
        match what {
            What::Rows { rows, words, .. } => {
                let Some(r) = rows.get(cell as usize).filter(|r| r.free) else { return };
                self.close();
                if words {
                    let len = chars(doc, n).len();
                    self.write(doc, n, (0, len), &r.value, false);
                    self.close();
                } else if let Some(o) = r.option {
                    form::choose(doc, n, &[o]);
                    (self.dirty, self.hands.unkept) = (true, true);
                }
            }
            What::Days { kind, shown, chosen, today, ends } => {
                let mut next = shown;
                let took = match cell {
                    popup::BACK => { next = popup::month_on(shown, -1); None }
                    popup::ON => { next = popup::month_on(shown, 1); None }
                    popup::YEAR_BACK => { next = popup::month_on(shown, -12); None }
                    popup::YEAR_ON => { next = popup::month_on(shown, 12); None }
                    popup::TODAY => Some(today),
                    popup::CLEAR => {
                        form::write(doc, n, "");
                        self.close();
                        return self.said(doc, n);
                    }
                    n if kind == Kind::Month && n < 12 => Some(shown.0 * 12 + i64::from(n)),
                    n if kind != Kind::Month && n < 42 => Some(popup::first_day(kind, shown) + i64::from(n)),
                    _ => return,
                };
                let Some(day) = took else {
                    self.hands.popup = Some(Popup { of: n, what: What::Days { kind, shown: (next.0.clamp(1, 9999), next.1), chosen, today, ends } });
                    self.repaint = true;
                    return;
                };
                let text = match kind {
                    Kind::Month => number::text(kind, (day - 1970 * 12) as f64),
                    Kind::Local => {
                        let old = form::raw(doc, n);
                        let time = old.split_once('T').map_or("__:__", |t| t.1);
                        number::text(Kind::Date, (day * DAY) as f64).map(|d| format!("{d}T{time}"))
                    }
                    Kind::Week => { let (y, w) = week_of(day); Some(format!("{y:04}-W{w:02}")) }
                    _ => number::text(Kind::Date, (day * DAY) as f64),
                };
                if let Some(t) = text {
                    form::write(doc, n, &t);
                }
                self.close();
                self.said(doc, n);
            }
            What::Colors { .. } => {
                let Some(c) = popup::color(cell as usize) else { return };
                form::write(doc, n, &format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
                self.close();
                self.said(doc, n);
            }
            What::Said { .. } => {}
        }
        self.tell(doc);
    }
    /// A key while something is open. Whether it was for that is given back.
    fn key_open(&mut self, doc: &mut Document, key: &str, held: &Held) -> bool {
        let Some(mut p) = self.hands.popup.take() else { return false };
        let n = p.of;
        let plain = !held.ctrl && !held.logo;
        let mut taken = true;
        match &mut p.what {
            What::Said { .. } => {
                self.repaint = true;
                self.tell(doc);
                return key == "Escape";
            }
            What::Rows { rows, at, words } => {
                let free: Vec<usize> = (0..rows.len()).filter(|n| rows[*n].free).collect();
                let now = at.and_then(|a| free.iter().position(|f| *f == a));
                let page = self.hands.list.map_or(8, |l| (l.0[3] / 22.0) as usize).max(2) - 1;
                let to = match key {
                    "ArrowDown" => Some(now.map_or(0, |n| n + 1)),
                    "ArrowUp" => match now { None => Some(usize::MAX), Some(0) if *words => None, Some(n) => Some(n.saturating_sub(1)) },
                    "PageDown" => Some(now.unwrap_or(0) + page),
                    "PageUp" => Some(now.unwrap_or(0).saturating_sub(page)),
                    "Home" if !*words => Some(0),
                    "End" if !*words => Some(usize::MAX),
                    "Escape" => {
                        self.repaint = true;
                        self.tell(doc);
                        return true;
                    }
                    "Enter" | "Tab" | " " if (!*words || at.is_some() && key != " ") => {
                        let cell = *at;
                        self.hands.popup = Some(p);
                        match cell {
                            Some(c) => self.pick(doc, c as u32),
                            None => self.close(),
                        }
                        self.tell(doc);
                        return key != "Tab";
                    }
                    _ if *words => {
                        // The letters go on into the field, and the list follows them.
                        self.hands.popup = Some(p);
                        return false;
                    }
                    k if plain && k.chars().count() == 1 => {
                        let all: Vec<NodeId> = free.iter().filter_map(|f| rows[*f].option).collect();
                        self.letters(k);
                        form::found(doc, &all, now, &self.hands.typed.0).or(now)
                    }
                    _ => {
                        taken = key.starts_with("Arrow");
                        now
                    }
                };
                *at = to.and_then(|t| free.get(t.min(free.len().saturating_sub(1)))).copied();
                self.hands.popup = Some(p);
                self.show_row(false);
            }
            What::Days { kind, shown, chosen, today, ends } => {
                let months = *kind == Kind::Month;
                let now = chosen.unwrap_or(*today);
                let to = match key {
                    "ArrowLeft" => now - 1,
                    "ArrowRight" => now + 1,
                    "ArrowUp" => now - if months { 4 } else { 7 },
                    "ArrowDown" => now + if months { 4 } else { 7 },
                    "PageUp" => if months { now - 12 } else { popup::day_on(now, -1) },
                    "PageDown" => if months { now + 12 } else { popup::day_on(now, 1) },
                    "Enter" | " " | "Escape" | "Tab" => {
                        self.repaint = true;
                        self.tell(doc);
                        return key != "Tab";
                    }
                    _ => {
                        // Digits go into the field.
                        self.repaint = true;
                        self.tell(doc);
                        return false;
                    }
                };
                let to = to.max(ends.0.unwrap_or(i64::MIN)).min(ends.1.unwrap_or(i64::MAX));
                *chosen = Some(to);
                *shown = if months { (to.div_euclid(12), to.rem_euclid(12) as u32 + 1) } else { let d = Date::of_days(to); (d.year, d.month) };
                let cell = if months { to.rem_euclid(12) } else { to - popup::first_day(*kind, *shown) };
                let own = p.clone();
                self.hands.popup = Some(p);
                self.pick(doc, cell as u32);
                self.hands.popup = Some(own);
                self.repaint = true;
            }
            What::Colors { chosen, typed } => {
                match key {
                    "Enter" | "Escape" | "Tab" | " " => {
                        self.repaint = true;
                        self.tell(doc);
                        return key != "Tab";
                    }
                    "Backspace" => drop(typed.pop()),
                    k if k.len() == 1 && k.bytes().all(|b| b.is_ascii_hexdigit()) && typed.len() < 6 => typed.push_str(&k.to_ascii_lowercase()),
                    _ => taken = key.starts_with("Arrow") || key == "#",
                }
                if let Some(c) = form::color(&format!("#{typed}")) {
                    (*chosen, *typed) = (c, String::new());
                    form::write(doc, n, &format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
                }
                self.hands.popup = Some(p);
                self.repaint = true;
            }
        }
        self.tell(doc);
        taken
    }
    /// Letters that come soon after each other are the start of one name.
    fn letters(&mut self, k: &str) {
        let (text, last) = &mut self.hands.typed;
        if last.is_none_or(|l| l.elapsed() > TYPING) {
            text.clear();
        }
        text.push_str(k);
        *last = Some(Instant::now());
    }

    // ---- Writing ----

    fn marks(&mut self, doc: &Document, n: NodeId) -> (bool, bool, bool) {
        let index = self.index(doc);
        let wrong = form::wrong(doc, &index, n);
        (wrong.is_empty(), form::raw(doc, n).is_empty(), wrong.iter().any(|w| matches!(w.name(), "rangeUnderflow" | "rangeOverflow")))
    }
    /// A field says something else. Only what the page's sheets ask for needs new styles.
    fn said(&mut self, doc: &mut Document, n: NodeId) {
        if self.uses().value {
            let now = self.marks(doc, n);
            self.dirty |= now != self.hands.marks;
            self.hands.marks = now;
        }
        self.hands.follow = true;
        self.repaint = true;
        (self.hands.unkept, self.hands.writing) = (true, self.hands.fields.focus == Some(n));
    }
    fn choose_text(&mut self, doc: &mut Document, n: NodeId, from: usize, to: usize) {
        if let Some(e) = doc.el_mut(n) {
            e.state().chosen = Some((from.min(to) as u32, from.max(to) as u32));
        }
        self.hands.fields.back = to < from;
        self.repaint = true;
    }
    /// What is chosen: where it began, and where the caret is.
    fn chosen(&self, doc: &Document, n: NodeId, len: usize) -> (usize, usize) {
        let (a, b) = self.hands.fields.chosen(doc, n, len);
        if self.hands.fields.back { (b, a) } else { (a, b) }
    }
    /// NEW comes into the place of some characters, as far as the field takes it.
    fn write(&mut self, doc: &mut Document, n: NodeId, range: (usize, usize), new: &str, typed: bool) {
        let Some(kind) = form::kind(doc, n).filter(|_| form::is_writable(doc, n)) else { return };
        let text = chars(doc, n);
        let mut new = if kind == Kind::Area { new.replace("\r\n", "\n").replace('\r', "\n") } else {
            // What was several lines is one.
            new.trim_end_matches(['\n', '\r']).replace("\r\n", " ").replace(['\n', '\r'], " ")
        };
        new.retain(|c| c == '\n' || c == '\t' || !c.is_control());
        if kind == Kind::Number && typed && !new.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')) {
            return;
        }
        if kind == Kind::Number && !typed {
            new = new.trim().replace(',', "");
        }
        if let Some(most) = doc.el(n).and_then(|e| e.attr(Atom::new("maxlength"))).and_then(number::whole).filter(|m| *m >= 0) {
            let count = |c: &[char]| c.iter().map(|c| c.len_utf16()).sum::<usize>();
            let mut left = (most as usize).saturating_sub(count(&text) - count(&text[range.0.min(text.len())..range.1.min(text.len())]));
            new = new.chars().take_while(|c| { let w = c.len_utf16(); let fits = w <= left; left = left.saturating_sub(w); fits }).collect();
        }
        if new.is_empty() && range.0 == range.1 {
            return;
        }
        let (text, caret) = self.hands.past.write(&text, range, &new, typed);
        self.put(doc, n, text, (caret, caret));
        if form::has_offers(doc, n) {
            self.offer(doc, n, false);
        }
    }
    fn put(&mut self, doc: &mut Document, n: NodeId, text: String, chosen: (u32, u32)) {
        if let Some(e) = doc.el_mut(n) {
            let s = e.state();
            (s.value, s.written, s.chosen) = (Some(text.into()), true, Some(chosen));
        }
        self.hands.fields.back = false;
        self.hands.goal = None;
        self.hands.stale = true;
        if matches!(self.hands.popup, Some(Popup { what: What::Said { .. }, .. })) {
            self.close();
        }
        self.said(doc, n);
    }
    /// What somebody pastes, or what an input method gives.
    pub(crate) fn insert(&mut self, text: &str) {
        self.with(|p, doc| {
            p.hands.fields.marked = None;
            let Some(n) = p.hands.fields.focus else { return };
            let Some(kind) = form::kind(doc, n).filter(|_| form::is_writable(doc, n)) else { return };
            if kind.is_dated() {
                if let Some(t) = parts::pasted(kind, text) {
                    form::write(doc, n, &t);
                    p.said(doc, n);
                }
            } else if kind.is_typed() {
                let (a, b) = p.hands.fields.chosen(doc, n, chars(doc, n).len());
                p.write(doc, n, (a, b), text, false);
            }
        });
    }
    pub(crate) fn mark(&mut self, text: String, at: usize) {
        let focus = self.hands.fields.focus;
        self.with(|p, doc| {
            let Some(n) = focus.filter(|n| form::kind(doc, *n).is_some_and(Kind::is_typed) && form::is_writable(doc, *n)) else { return };
            // What was chosen goes away with the first letter of something new.
            let (a, b) = p.hands.fields.chosen(doc, n, chars(doc, n).len());
            if !text.is_empty() && a != b {
                p.write(doc, n, (a, b), "", false);
            }
            p.hands.fields.marked = (!text.is_empty()).then_some((text, at));
            p.hands.follow = true;
            p.repaint = true;
        });
    }
    pub(crate) fn edit(&mut self, what: &Edit) {
        self.with(|p, doc| {
            let Some(n) = p.hands.fields.focus else { return };
            let Some(kind) = form::kind(doc, n) else { return };
            if *what == Edit::All && is_list(doc, n) && form::is_multiple(doc, n) {
                let all: Vec<NodeId> = form::options(doc, n).into_iter().filter(|o| !form::is_disabled(doc, *o)).collect();
                form::choose(doc, n, &all);
                (p.dirty, p.hands.unkept) = (true, true);
                return;
            }
            if kind.is_dated() && *what == Edit::Copy {
                let value = form::value(doc, n);
                return p.say(FromPage::Copy { text: parts::spoken(kind, &value).unwrap_or(value) });
            }
            if !kind.is_typed() {
                return;
            }
            let text = chars(doc, n);
            let (a, b) = p.hands.fields.chosen(doc, n, text.len());
            let writable = form::is_writable(doc, n);
            match what {
                // Nobody gets a password out of its field again.
                Edit::Copy | Edit::Cut if kind == Kind::Password || a == b => {}
                Edit::Copy => p.say(FromPage::Copy { text: text[a..b].iter().collect() }),
                Edit::Cut => {
                    p.say(FromPage::Copy { text: text[a..b].iter().collect() });
                    p.write(doc, n, (a, b), "", false);
                }
                Edit::Delete => p.write(doc, n, (a, b), "", false),
                Edit::All => p.choose_text(doc, n, 0, text.len()),
                Edit::Undo | Edit::Redo if writable => {
                    let step = if *what == Edit::Undo { p.hands.past.undo(&text) } else { p.hands.past.redo(&text) };
                    if let Some((text, chosen)) = step {
                        p.put(doc, n, text, chosen);
                    }
                }
                _ => {}
            }
        });
    }

    // ---- Keys ----

    /// A key. Whether the page did something with it is given back.
    pub(crate) fn key(&mut self, key: &str, held: &Held) -> bool {
        self.with(|p, doc| p.key_in(doc, key, held)).unwrap_or(false)
    }
    fn key_in(&mut self, doc: &mut Document, key: &str, held: &Held) -> bool {
        if self.hands.popup.is_some() && self.key_open(doc, key, held) {
            return true;
        }
        let command = if MAC { held.logo } else { held.ctrl };
        if key == "Tab" && !command && !held.ctrl {
            if self.next_part(doc, if held.shift { -1 } else { 1 }) {
                return true;
            }
            if !self.tab(doc, held.shift) {
                self.say(FromPage::Leave { back: held.shift });
            }
            return true;
        }
        let Some(n) = self.hands.fields.focus.and_then(|n| doc.alive(n)) else { return false };
        self.hands.at = (0, 0);
        let index = self.index(doc);
        let Some(kind) = form::kind(doc, n) else {
            // A link, or what opens a part of the page.
            let enter = key == "Enter";
            if enter && doc.is(n, a::A) {
                if let Some(u) = doc.el(n).and_then(|e| e.attr(a::HREF)).and_then(|h| self.base.join(h)) {
                    let how = doc.el(n).map_or(0, apart);
                    self.say(FromPage::Go { url: u.to_string(), aside: held.logo || held.ctrl || how & 1 != 0, quiet: how & 2 != 0 });
                }
                return true;
            }
            if (enter || key == " ") && form::details_of(doc, n).is_some() {
                let d = form::click(doc, &index, n);
                self.done(doc, d);
                return true;
            }
            if key == "Escape" {
                self.focus(doc, None, false);
                return true;
            }
            return false;
        };
        if kind.is_typed() {
            return self.key_text(doc, n, kind, key, held);
        }
        if kind.is_dated() {
            return self.key_date(doc, n, kind, key, held);
        }
        // From here on a key shows where the keyboard is.
        if !self.hands.seen.ring && key.starts_with("Arrow") {
            self.focus(doc, Some(n), true);
        }
        match (kind, key) {
            (_, "Escape") => {
                self.focus(doc, None, false);
                return true;
            }
            (Kind::Range, _) => {
                let e = doc.el(n).map(|e| form::range(e, kind));
                let most = e.and_then(|r| Some((r.max? - r.min?) / 10.0 / r.step.unwrap_or(1.0))).unwrap_or(10.0).max(1.0).round();
                let by = match key {
                    "ArrowUp" | "ArrowRight" => 1.0,
                    "ArrowDown" | "ArrowLeft" => -1.0,
                    "PageUp" => most,
                    "PageDown" => -most,
                    "Home" => f64::from(i32::MIN),
                    "End" => f64::from(i32::MAX),
                    "Enter" => { let d = form::send_by_key(doc, &index, n); self.done(doc, d); return true }
                    _ => return false,
                };
                if form::step(doc, n, by) {
                    self.said(doc, n);
                }
            }
            (Kind::Radio, "ArrowDown" | "ArrowRight" | "ArrowUp" | "ArrowLeft") => {
                let group: Vec<NodeId> = index.group(doc, &n).iter().copied().filter(|o| !form::is_disabled(doc, *o)).collect();
                if let Some(at) = group.iter().position(|o| *o == n) {
                    let by = if matches!(key, "ArrowDown" | "ArrowRight") { 1 } else { group.len() - 1 };
                    let next = group[(at + by) % group.len()];
                    form::set_checked(doc, &index, next, true);
                    self.focus(doc, Some(next), true);
                    self.hands.follow = true;
                    (self.dirty, self.hands.unkept) = (true, true);
                }
            }
            (Kind::Select, _) => return self.key_list(doc, n, key, held),
            (Kind::Checkbox | Kind::Radio, "Enter") => {
                let d = form::send_by_key(doc, &index, n);
                self.done(doc, d);
            }
            (_, "Enter" | " ") if !command && !held.ctrl => {
                self.hands.at = (0, 0);
                let d = form::click(doc, &index, n);
                self.done(doc, d);
            }
            _ => return false,
        }
        true
    }

    fn key_text(&mut self, doc: &mut Document, n: NodeId, kind: Kind, key: &str, held: &Held) -> bool {
        let text = chars(doc, n);
        let len = text.len();
        let (from, at) = self.chosen(doc, n, len);
        let (a, b) = (from.min(at), from.max(at));
        let area = kind == Kind::Area;
        let (by_word, by_line) = if MAC { (held.alt, held.logo) } else { (held.ctrl, false) };
        let secret = kind == Kind::Password;
        let view = self.hands.fields.views.get(&n);
        let line = |at: usize| view.filter(|_| area).map_or((0, len), |v| v.line_of(at));
        let word_start = |at| if secret { 0 } else { form::word_start(&text, at) };
        let word_end = |at| if secret { len } else { form::word_end(&text, at) };
        // The short ways of the Mac, which are as old as its text fields.
        let key = match key {
            "a" if MAC && held.ctrl => "Home",
            "e" if MAC && held.ctrl => "End",
            "b" if MAC && held.ctrl => "ArrowLeft",
            "f" if MAC && held.ctrl => "ArrowRight",
            "p" if MAC && held.ctrl => "ArrowUp",
            "n" if MAC && held.ctrl => "ArrowDown",
            "h" if MAC && held.ctrl => "Backspace",
            "d" if MAC && held.ctrl => "Delete",
            k => k,
        };
        // Up and down keep the distance from the left that they began with.
        let goal = view.map(|v| self.hands.goal.unwrap_or_else(|| v.edge(at)[0]));
        let lines = |by: isize| view.and_then(|v| v.beside(at, by, goal?));
        let to = match key {
            "ArrowLeft" if by_line => Some(line(at).0),
            "ArrowRight" if by_line => Some(line(at).1),
            "ArrowLeft" if by_word => Some(word_start(at)),
            "ArrowRight" if by_word => Some(word_end(at)),
            "ArrowLeft" if a != b && !held.shift => Some(a),
            "ArrowRight" if a != b && !held.shift => Some(b),
            "ArrowLeft" => Some(form::prev(&text, at)),
            "ArrowRight" => Some(form::next(&text, at)),
            "ArrowUp" if by_line => Some(0),
            "ArrowDown" if by_line => Some(len),
            "ArrowUp" | "ArrowDown" if kind == Kind::Number => {
                if form::step(doc, n, if key == "ArrowUp" { 1.0 } else { -1.0 }) {
                    self.hands.past = Past::default();
                    self.said(doc, n);
                }
                return true;
            }
            "ArrowDown" if !area && form::has_offers(doc, n) => {
                self.offer(doc, n, true);
                self.key_open(doc, "ArrowDown", held);
                return true;
            }
            "ArrowUp" => Some(if area { lines(-1).unwrap_or(0) } else { 0 }),
            "ArrowDown" => Some(if area { lines(1).unwrap_or(len) } else { len }),
            "PageUp" if area => Some(lines(-view.map_or(1, |v| v.page())).unwrap_or(0)),
            "PageDown" if area => Some(lines(view.map_or(1, |v| v.page())).unwrap_or(len)),
            "Home" if by_word => Some(0),
            "End" if by_word => Some(len),
            "Home" => Some(line(at).0),
            "End" => Some(line(at).1),
            _ => None,
        };
        if let Some(to) = to {
            self.hands.goal = goal.filter(|_| matches!(key, "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown"));
            self.choose_text(doc, n, if held.shift { from } else { to }, to);
            self.hands.past.pause();
            self.hands.follow = true;
            return true;
        }
        let writable = form::is_writable(doc, n);
        match key {
            "Backspace" | "Delete" => {
                if !writable {
                    return true;
                }
                let back = key == "Backspace";
                let cut = if a != b { (a, b) } else if back {
                    (if by_line { line(at).0 } else if by_word { word_start(at) } else { form::prev(&text, at) }, at)
                } else {
                    (at, if by_line { line(at).1 } else if by_word { word_end(at) } else { form::next(&text, at) })
                };
                self.write(doc, n, cut, "", false);
            }
            "k" if MAC && held.ctrl => self.write(doc, n, (a, if a == b { line(at).1.max(a) } else { b }), "", false),
            "Enter" if area => self.write(doc, n, (a, b), "\n", false),
            "Enter" => {
                let index = self.index(doc);
                let d = form::send_by_key(doc, &index, n);
                self.done(doc, d);
            }
            "Escape" => {
                if kind == Kind::Search && writable && len > 0 {
                    self.write(doc, n, (0, len), "", false);
                } else {
                    return false;
                }
            }
            // Letters, of which a key can give several.
            k if !held.logo && !(held.ctrl && !held.alt) && !is_named(k) => {
                if writable {
                    self.hands.fields.marked = None;
                    self.write(doc, n, (a, b), k, true);
                }
            }
            _ => return false,
        }
        true
    }

    // ---- Dates ----

    fn units(&self, doc: &Document, n: NodeId) -> Vec<Unit> {
        let Some((kind, e)) = form::kind(doc, n).zip(doc.el(n)) else { return Vec::new() };
        parts::shown(kind, &form::raw(doc, n), form::range(e, kind).has_seconds()).into_iter().filter_map(|p| p.unit).collect()
    }
    fn next_part(&mut self, doc: &Document, by: isize) -> bool {
        let Some(n) = self.hands.fields.focus.filter(|n| form::kind(doc, *n).is_some_and(Kind::is_dated)) else { return false };
        let units = self.units(doc, n);
        let at = units.iter().position(|u| Some(*u) == self.hands.fields.part).unwrap_or(0);
        let next = at.checked_add_signed(by).and_then(|n| units.get(n)).copied();
        self.hands.digits.clear();
        if next.is_some() {
            self.hands.fields.part = next;
            self.repaint = true;
        }
        next.is_some()
    }
    fn key_date(&mut self, doc: &mut Document, n: NodeId, kind: Kind, key: &str, held: &Held) -> bool {
        let Some(unit) = self.hands.fields.part.or_else(|| self.units(doc, n).first().copied()) else { return false };
        self.hands.fields.part = Some(unit);
        let raw = form::raw(doc, n);
        let writable = form::is_writable(doc, n);
        let new = match key {
            "ArrowLeft" => return { self.next_part(doc, -1); true },
            "ArrowRight" | "/" | "-" | ":" | "," | "." => return { self.next_part(doc, 1); true },
            "ArrowDown" if held.alt && writable => return { self.open(doc, n); true },
            "ArrowUp" | "ArrowDown" => {
                self.hands.digits.clear();
                let year = Date::of_days(today()).year;
                Some((parts::turn(kind, &raw, unit, if key == "ArrowUp" { 1 } else { -1 }, year), false))
            }
            " " if writable && kind != Kind::Time => return { self.open(doc, n); true },
            "Backspace" | "Delete" => {
                self.hands.digits.clear();
                Some((parts::clear(kind, &raw, unit), false))
            }
            "Enter" => {
                let index = self.index(doc);
                let d = form::send_by_key(doc, &index, n);
                self.done(doc, d);
                return true;
            }
            k if !held.ctrl && !held.logo && k.chars().count() == 1 => {
                let c = k.chars().next().unwrap_or(' ');
                parts::typed(kind, &raw, unit, &mut self.hands.digits, c)
            }
            _ => return false,
        };
        let Some((text, next)) = new.filter(|_| writable) else { return true };
        // Nothing but blanks is nothing.
        let text = if parts::is_begun(&text) { text } else { String::new() };
        if text != raw {
            if let Some(e) = doc.el_mut(n) {
                let s = e.state();
                (s.value, s.written) = (Some(text.into()), true);
            }
            self.said(doc, n);
        }
        if next {
            self.next_part(doc, 1);
        }
        true
    }

    // ---- Lists ----

    fn key_list(&mut self, doc: &mut Document, n: NodeId, key: &str, held: &Held) -> bool {
        let all = form::options(doc, n);
        let list = is_list(doc, n);
        let now = form::chosen(doc, n);
        let at = now.iter().filter_map(|c| all.iter().position(|o| o == c)).collect::<Vec<_>>();
        // The one that the keyboard was at last is at the end of what it chose.
        let here = if at.contains(&self.hands.from) && at.len() > 1 { at.iter().copied().max_by_key(|n| n.abs_diff(self.hands.from)) } else { at.first().copied() };
        let page = form::rows(doc, n).max(2) as isize - 1;
        if !list && (matches!(key, " " | "Enter") || held.alt && key == "ArrowDown") {
            self.open(doc, n);
            return true;
        }
        let to = match key {
            "ArrowDown" | "ArrowRight" if !list || key == "ArrowDown" => form::neighbor(doc, &all, here, 1),
            "ArrowUp" | "ArrowLeft" if !list || key == "ArrowUp" => form::neighbor(doc, &all, here, -1),
            "PageDown" => form::neighbor(doc, &all, here, page),
            "PageUp" => form::neighbor(doc, &all, here, -page),
            "Home" => form::neighbor(doc, &all, None, 1),
            "End" => form::neighbor(doc, &all, None, -1),
            "Enter" => {
                let index = self.index(doc);
                let d = form::send_by_key(doc, &index, n);
                self.done(doc, d);
                return true;
            }
            "Escape" => {
                self.focus(doc, None, false);
                return true;
            }
            k if !held.ctrl && !held.logo && !is_named(k) => {
                self.letters(k);
                form::found(doc, &all, here, &self.hands.typed.0.clone())
            }
            _ => return false,
        };
        let Some(to) = to else { return true };
        if held.shift && form::is_multiple(doc, n) {
            self.range(doc, n, &all, to);
        } else {
            self.hands.from = to;
            form::choose(doc, n, &[all[to]]);
        }
        self.show_option(all[to], n);
        (self.dirty, self.hands.unkept) = (true, true);
        true
    }
    /// Choose the options from the one where it began to this one.
    fn range(&mut self, doc: &mut Document, n: NodeId, all: &[NodeId], to: usize) {
        let from = self.hands.from.min(all.len().saturating_sub(1));
        let own: Vec<NodeId> = all[from.min(to)..=from.max(to)].iter().copied().filter(|o| !form::is_disabled(doc, *o)).collect();
        form::choose(doc, n, &own);
        (self.dirty, self.hands.unkept) = (true, true);
    }
    /// Scroll a list so that an option is seen.
    fn show_option(&mut self, o: NodeId, list: NodeId) {
        let Some((tree, root)) = &self.laid else { return };
        let (Some(id), Some(own), Some(of)) = (box_of(tree, list), rect_of(tree, root, list), rect_of(tree, root, o)) else { return };
        let now = self.hands.fields.scrolls.get(&id).copied().unwrap_or(0.0);
        let y = of[1] - own[1];
        let to = if y < now { y - 1.0 } else if y + of[3] + 2.0 > now + own[3] { y + of[3] + 2.0 - own[3] } else { now }.max(0.0);
        if to != now {
            self.hands.fields.scrolls.insert(id, to);
            self.say(FromPage::PartTo { id, to: (0.0, to) });
        }
    }

    // ---- The mouse ----

    pub(crate) fn touch(&mut self, what: u32, on: &Move, at: (f32, f32), many: u8, held: &Held) {
        self.with(|p, doc| p.touch_in(doc, what, on, at, many, held));
    }
    fn touch_in(&mut self, doc: &mut Document, what: u32, on: &Move, at: (f32, f32), many: u8, held: &Held) {
        if self.hands.popup.is_some() {
            if matches!(self.hands.popup, Some(Popup { what: What::Said { .. }, .. })) {
                if *on == Move::Down {
                    self.close();
                }
            } else if what & popup::PART != 0 {
                let cell = what & !popup::PART;
                match on {
                    Move::Down if what == popup::OUT => {
                        self.close();
                        self.tell(doc);
                    }
                    // A mouse that came down on the field can let go on a row.
                    Move::Up if what != popup::OUT => self.pick(doc, cell),
                    Move::Move | Move::Down if what != popup::OUT => {
                        if let Some(Popup { what: What::Rows { rows, at, .. }, .. }) = &mut self.hands.popup {
                            let now = Some(cell as usize).filter(|n| rows.get(*n).is_some_and(|r| r.free));
                            if now.is_some() && *at != now {
                                *at = now;
                                self.repaint = true;
                            }
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
        if what & popup::PART != 0 {
            return;
        }
        let n = doc.with_index(what);
        match on {
            Move::Move if self.hands.hold.is_none() => {
                if self.hands.seen.hover != n {
                    self.hands.seen.hover = n;
                    self.dirty |= self.uses().hover;
                }
            }
            Move::Leave => {
                self.dirty |= self.hands.seen.hover.take().is_some() && self.uses().hover;
            }
            Move::Move => self.drag(doc, n, at),
            Move::Down => match n.filter(|_| what != 0) {
                Some(n) => self.press(doc, n, at, many, held),
                // A click beside all of them takes the keyboard away.
                None => self.focus(doc, None, false),
            },
            Move::Up => {
                let hold = self.hands.hold.take();
                self.dirty |= self.hands.seen.active.take().is_some() && self.uses().active;
                if let (Some(Hold::Click(own)), Some(n)) = (hold, n) {
                    if own == n {
                        self.click(doc, n, at);
                    }
                }
            }
        }
    }
    fn press(&mut self, doc: &mut Document, n: NodeId, at: (f32, f32), many: u8, held: &Held) {
        self.hands.seen.active = Some(n);
        self.dirty |= self.uses().active;
        // An option belongs to its list.
        if let Some(list) = list_of(doc, n).filter(|l| *l != n || is_list(doc, *l)) {
            if form::is_disabled(doc, list) {
                return;
            }
            self.focus(doc, Some(list), false);
            let all = form::options(doc, list);
            let Some(to) = all.iter().position(|o| *o == n).filter(|_| !form::is_disabled(doc, n)) else { return };
            let many = form::is_multiple(doc, list);
            if held.shift && many {
                self.range(doc, list, &all, to);
            } else if (held.logo || held.ctrl) && many {
                let mut next = form::chosen(doc, list);
                if next.contains(&n) { next.retain(|o| *o != n) } else { next.push(n) }
                form::choose(doc, list, &next);
                self.hands.from = to;
            } else {
                form::choose(doc, list, &[n]);
                self.hands.from = to;
            }
            self.hands.hold = Some(Hold::Rows(list, to));
            (self.dirty, self.hands.unkept) = (true, true);
            return;
        }
        let Some(kind) = form::kind(doc, n).filter(|_| !doc.is(n, a::LABEL)) else {
            self.hands.hold = Some(Hold::Click(n));
            return;
        };
        if form::is_disabled(doc, n) {
            return;
        }
        let was = self.hands.fields.focus == Some(n);
        self.focus(doc, Some(n), false);
        let writable = form::is_writable(doc, n);
        let sign = self.hands.fields.views.get(&n).and_then(|v| v.sign).filter(|s| at.0 >= s[0] && at.0 < s[0] + s[2]);
        if let Some(s) = sign.filter(|_| writable) {
            return match kind {
                Kind::Number => {
                    if form::step(doc, n, if at.1 < s[1] + s[3] / 2.0 { 1.0 } else { -1.0 }) {
                        self.hands.past = Past::default();
                        self.said(doc, n);
                    }
                }
                Kind::Search => {
                    let len = chars(doc, n).len();
                    self.write(doc, n, (0, len), "", false);
                }
                _ => self.open(doc, n),
            };
        }
        if kind.is_dated() {
            let part = self.hands.fields.views.get(&n).and_then(|v| v.parts.iter().min_by(|a, b| {
                let off = |p: &(Unit, f32, f32)| (p.1 - at.0).max(at.0 - p.2).max(0.0);
                off(a).total_cmp(&off(b))
            })).map(|p| p.0);
            self.hands.digits.clear();
            self.hands.fields.part = part.or(self.hands.fields.part);
            self.repaint = true;
        } else if kind.is_typed() {
            let text = chars(doc, n);
            let empty = text.is_empty();
            let to = self.hands.fields.views.get(&n).map_or(0, |v| v.near(at.0, at.1)).min(text.len());
            let (from, _) = self.chosen(doc, n, text.len());
            let own = match many {
                _ if empty => (0, 0),
                2 if kind != Kind::Password => form::around(&text, to),
                2 | 3 => paragraph(&text, to),
                _ if held.shift && was => (from, from),
                _ => (to, to),
            };
            let (from, to) = if many >= 2 { own } else { (own.0, to) };
            self.choose_text(doc, n, from, to);
            self.hands.past.pause();
            self.hands.goal = None;
            self.hands.hold = Some(Hold::Text(n, own, many));
        } else if kind == Kind::Range {
            self.hands.hold = Some(Hold::Thumb(n));
            self.slide(doc, n, at.0);
        } else if kind == Kind::Select {
            self.open(doc, n);
        } else {
            self.hands.hold = Some(Hold::Click(n));
        }
    }
    fn drag(&mut self, doc: &mut Document, over: Option<NodeId>, at: (f32, f32)) {
        match self.hands.hold.clone() {
            Some(Hold::Text(n, own, many)) => {
                let text = chars(doc, n);
                let to = self.hands.fields.views.get(&n).map_or(0, |v| v.near(at.0, at.1)).min(text.len());
                let here = match many {
                    2 if form::kind(doc, n) != Some(Kind::Password) => form::around(&text, to),
                    2 | 3 => paragraph(&text, to),
                    _ => (to, to),
                };
                let (from, to) = if here.0 < own.0 { (own.1, here.0) } else { (own.0, here.1.max(own.1)) };
                if self.chosen(doc, n, text.len()) != (from, to) {
                    self.choose_text(doc, n, from, to);
                    self.hands.follow = true;
                }
            }
            Some(Hold::Thumb(n)) => self.slide(doc, n, at.0),
            Some(Hold::Rows(list, from)) => {
                let all = form::options(doc, list);
                let Some(to) = over.and_then(|n| all.iter().position(|o| *o == n)).filter(|t| !form::is_disabled(doc, all[*t])) else { return };
                if form::is_multiple(doc, list) {
                    self.hands.from = from;
                    self.range(doc, list, &all, to);
                } else if form::chosen(doc, list) != [all[to]] {
                    form::choose(doc, list, &[all[to]]);
                    (self.dirty, self.hands.unkept) = (true, true);
                }
            }
            _ => {}
        }
    }
    fn slide(&mut self, doc: &mut Document, n: NodeId, x: f32) {
        let (Some(v), Some(e)) = (self.hands.fields.views.get(&n), doc.el(n)) else { return };
        let r = form::range(e, Kind::Range);
        let side = v.room[3].clamp(4.0, 16.0);
        let mut part = f64::from(((x - v.room[0] - side / 2.0) / (v.room[2] - side).max(1.0)).clamp(0.0, 1.0));
        if self.laid.as_ref().and_then(|(t, _)| Some(t[box_of(t, n)?].style.is_rtl())) == Some(true) {
            part = 1.0 - part;
        }
        let (low, high) = (r.min.unwrap_or(0.0), r.max.unwrap_or(100.0));
        let to = r.nearest(low + (high - low).max(0.0) * part).map(number::shown);
        if let Some(t) = to.filter(|t| *t != form::value(doc, n)) {
            form::write(doc, n, &t);
            self.said(doc, n);
        }
    }
    fn click(&mut self, doc: &mut Document, n: NodeId, at: (f32, f32)) {
        let index = self.index(doc);
        if let Some(v) = self.hands.fields.views.get(&n).filter(|_| form::kind(doc, n) == Some(Kind::Image)) {
            self.hands.at = ((at.0 - v.all[0]).max(0.0) as i32, (at.1 - v.all[1]).max(0.0) as i32);
        }
        if doc.is(n, a::LABEL) {
            if let Some(t) = form::label_target(doc, n).filter(|t| !form::is_disabled(doc, *t)) {
                if form::tab_index(doc, t).is_some() {
                    self.focus(doc, Some(t), false);
                }
                // A list does not open by its name.
                if matches!(form::kind(doc, t), Some(Kind::Select | Kind::Color)) {
                    return;
                }
            }
        }
        let d = form::click(doc, &index, n);
        self.done(doc, d);
    }

    // ---- After a drawing ----

    /// Scroll so that the caret is seen, or what the keyboard came to.
    pub(crate) fn follow(&mut self, doc: &Document) {
        if !std::mem::take(&mut self.hands.follow) {
            return;
        }
        let of = match &self.hands.popup {
            Some(p) => Some(p.of),
            None => self.hands.fields.focus,
        };
        let Some(n) = of else { return };
        let Some((tree, root)) = &self.laid else { return };
        let own = self.hands.fields.views.get(&n);
        let mut at = match own.map(|v| v.all).or_else(|| rect_of(tree, root, n)) {
            Some(r) => r,
            None => return,
        };
        let stays = own.is_some_and(|v| v.around.iter().any(|l| matches!(l, Layer::Fixed)));
        if let Some(v) = own.filter(|v| !v.rows.is_empty() && form::kind(doc, n) == Some(Kind::Area)) {
            let (a, b) = self.chosen(doc, n, usize::MAX);
            let _ = a;
            let edge = v.edge(b);
            let id = v.scroller.map(|s| s.0);
            let now = id.and_then(|id| self.hands.fields.scrolls.get(&id)).copied().unwrap_or(0.0);
            let mut to = now;
            if let Some((_, high)) = v.scroller {
                let (top, room) = (edge[1] - v.all[1], v.all[3]);
                to = if top - 4.0 < now { top - 4.0 } else if top + edge[3] + 4.0 > now + room { top + edge[3] + 4.0 - room } else { now }.min(high - room + 2.0).max(0.0);
            }
            at = [edge[0], edge[1] - to, 1.0, edge[3]];
            if let Some(id) = id.filter(|_| to != now) {
                self.hands.fields.scrolls.insert(id, to);
                self.repaint |= (to - now).abs() > v.all[3];
                self.say(FromPage::PartTo { id, to: (0.0, to) });
            }
        }
        if stays {
            return;
        }
        // Whatever scrolls around it goes first, from the outermost on.
        let around: Vec<NodeId> = doc.ancestors(n).collect();
        for p in around.into_iter().rev() {
            let Some(id) = box_of(tree, p) else { continue };
            let Some(&(room, high)) = self.hands.fields.rooms.get(&id) else { continue };
            let now = self.hands.fields.scrolls.get(&id).copied().unwrap_or(0.0);
            let to = if at[1] - now < room[1] { at[1] - room[1] - 8.0 } else if at[1] + at[3] - now > room[1] + room[3] { at[1] + at[3] - room[1] - room[3] + 8.0 } else { now }.min(high - room[3]).max(0.0);
            at[1] -= to;
            if to != now {
                self.hands.fields.scrolls.insert(id, to);
                (self.line.borrow_mut().to)(FromPage::PartTo { id, to: (0.0, to) });
            }
        }
        let (top, high) = (self.scroll, self.view.h);
        let room = if self.hands.popup.is_some() { 60.0 } else { 8.0 };
        if at[1] - 8.0 < top || at[1] + at[3] + room > top + high {
            let y = if at[3] > high * 0.6 { at[1] - 20.0 } else { at[1] + at[3] / 2.0 - high / 2.0 }.max(0.0);
            self.scroll = y;
            self.say(FromPage::ScrollTo { y });
        }
    }
}

/// What is special about a link, as `Scene::apart` has it.
pub(crate) fn apart(e: &breener_dom::Element) -> u8 {
    let rel = e.attr(a::REL).unwrap_or("");
    let quiet = rel.split_ascii_whitespace().any(|r| r.eq_ignore_ascii_case("noreferrer")) || e.attr(Atom::new("referrerpolicy")).is_some_and(|p| p.trim().eq_ignore_ascii_case("no-referrer"));
    let target = e.attr(Atom::new("target")).unwrap_or("").trim();
    let here = target.is_empty() || ["_self", "_top", "_parent"].iter().any(|t| target.eq_ignore_ascii_case(t));
    u8::from(!here) | u8::from(quiet) << 1
}

/// Whether this is the name of a key and no letter.
fn is_named(key: &str) -> bool {
    key.len() > 1 && key.bytes().all(|b| b.is_ascii_alphanumeric()) && key.as_bytes()[0].is_ascii_uppercase() && NAMES.contains(&key)
}
const NAMES: &[&str] = &[
    "Enter", "Tab", "Escape", "Backspace", "Delete", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown", "Insert", "F1", "F2", "F3",
    "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "Unidentified", "Dead", "Shift", "Control", "Alt", "Meta", "CapsLock",
];
/// The lines around a place up to the next ends of them that somebody wrote.
fn paragraph(text: &[char], at: usize) -> (usize, usize) {
    let at = at.min(text.len());
    let from = text[..at].iter().rposition(|c| *c == '\n').map_or(0, |n| n + 1);
    let to = text[at..].iter().position(|c| *c == '\n').map_or(text.len(), |n| at + n);
    (from, to)
}
