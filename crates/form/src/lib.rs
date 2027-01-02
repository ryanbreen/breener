//! Forms after HTML, section 4.10, without anything that is drawn: what each field says, whether that is right, which
//! of them has the next turn, and the bytes that go out. A page for eyes and a script ask the same functions, so there
//! is one answer. What a person did is in `breener_dom::State`; nothing is kept here.

mod act;
mod check;
mod edit;
pub mod number;
pub mod parts;
mod pattern;
mod send;

pub use act::{click, details_of, found, label_of, label_target, neighbor, order, reset, send, send_by_key, set_checked, step, tab_index, Done};
pub use check::{email, is_barred, message, range, wrong, Range, Wrong};
pub use edit::{around, next, prev, word_end, word_start, Past};
pub use pattern::fits;
pub use send::{boundary, destination, entries, form_encoded, multipart, plain, submission, Encode, Entry, Given, Method, Part, Sent};

use breener_dom::{a, Atom, Document, Element, Kind as NodeKind, NodeId, Ns};
use std::collections::HashMap;

/// What a field is, by its name and its `type`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Text,
    Search,
    Tel,
    Url,
    Email,
    Password,
    Number,
    Date,
    Month,
    Week,
    Time,
    Local,
    Range,
    Color,
    Checkbox,
    Radio,
    File,
    Hidden,
    Submit,
    Image,
    Reset,
    Button,
    Select,
    Area,
    Output,
    Fieldset,
    Object,
}
impl Kind {
    pub fn of(e: &Element) -> Option<Self> {
        if e.ns != Ns::Html {
            return None;
        }
        let kind = || e.attr(a::TYPE).unwrap_or("").to_ascii_lowercase();
        Some(match e.name {
            a::INPUT => match &*kind() {
                "search" => Self::Search,
                "tel" => Self::Tel,
                "url" => Self::Url,
                "email" => Self::Email,
                "password" => Self::Password,
                "number" => Self::Number,
                "date" => Self::Date,
                "month" => Self::Month,
                "week" => Self::Week,
                "time" => Self::Time,
                "datetime-local" => Self::Local,
                "range" => Self::Range,
                "color" => Self::Color,
                "checkbox" => Self::Checkbox,
                "radio" => Self::Radio,
                "file" => Self::File,
                "hidden" => Self::Hidden,
                "submit" => Self::Submit,
                "image" => Self::Image,
                "reset" => Self::Reset,
                "button" => Self::Button,
                _ => Self::Text,
            },
            a::BUTTON => match &*kind() {
                "reset" => Self::Reset,
                "button" => Self::Button,
                _ => Self::Submit,
            },
            a::SELECT => Self::Select,
            a::TEXTAREA => Self::Area,
            a::OUTPUT => Self::Output,
            a::FIELDSET => Self::Fieldset,
            a::OBJECT => Self::Object,
            _ => return None,
        })
    }
    /// Whether it has a line of letters that somebody writes.
    pub fn is_typed(self) -> bool {
        matches!(self, Self::Text | Self::Search | Self::Tel | Self::Url | Self::Email | Self::Password | Self::Number | Self::Area)
    }
    /// Whether it is a date or a time, which is written part by part.
    pub fn is_dated(self) -> bool {
        matches!(self, Self::Date | Self::Month | Self::Week | Self::Time | Self::Local)
    }
    pub fn is_button(self) -> bool {
        matches!(self, Self::Submit | Self::Image | Self::Reset | Self::Button)
    }
    pub fn sends(self) -> bool {
        matches!(self, Self::Submit | Self::Image)
    }
    /// Whether `readonly` means anything for it.
    fn can_be_read_only(self) -> bool {
        self.is_typed() || self.is_dated()
    }
    /// Whether what it says goes into a form that is sent.
    fn can_be_sent(self) -> bool {
        !matches!(self, Self::Output | Self::Fieldset | Self::Object)
    }
}
pub fn kind(doc: &Document, n: NodeId) -> Option<Kind> {
    Kind::of(doc.el(n)?)
}

/// Names of attributes that the document has no constants for.
pub mod names {
    use breener_dom::Atom;
    macro_rules! names {
        ($($f:ident $name:literal)*) => { $(pub fn $f() -> Atom { Atom::new($name) })* };
    }
    names! { required "required" readonly "readonly" multiple "multiple" min "min" max "max" step "step" pattern "pattern" minlength "minlength"
        maxlength "maxlength" list "list" form "form" placeholder "placeholder" tabindex "tabindex" autofocus "autofocus" accept "accept"
        novalidate "novalidate" dirname "dirname" }
}
pub(crate) fn has(e: &Element, name: Atom) -> bool {
    e.attr(name).is_some()
}

/// Who belongs to whom in a document: the fields of each form, and the round buttons of which one is chosen. It is made
/// in one pass, so that nobody looks through the whole page for each field of it.
#[derive(Default)]
pub struct Index {
    all: Vec<NodeId>,
    owner: HashMap<NodeId, NodeId>,
    fields: HashMap<NodeId, Vec<NodeId>>,
    groups: HashMap<(Option<NodeId>, Box<str>), Vec<NodeId>>,
    defaults: HashMap<NodeId, NodeId>,
}
impl Index {
    pub fn new(doc: &Document) -> Self {
        let mut own = Self::default();
        let mut forms: HashMap<&str, NodeId> = HashMap::new();
        for n in doc.all(doc.root()) {
            if let Some(id) = doc.el(n).and_then(|e| e.attr(a::ID)) {
                forms.entry(id).or_insert(n);
            }
        }
        // The nearest form around each place, as the walk goes down and up again.
        let mut around: Vec<(NodeId, Option<NodeId>)> = Vec::new();
        for n in doc.all(doc.root()) {
            let Some(e) = doc.el(n) else { continue };
            let parent = doc.parent(n);
            while around.last().is_some_and(|l| Some(l.0) != parent) {
                around.pop();
            }
            let above = around.last().and_then(|l| l.1);
            let here = if e.is(a::FORM) { Some(n) } else { above };
            around.push((n, here));
            let Some(kind) = Kind::of(e) else { continue };
            own.all.push(n);
            let form = match e.attr(names::form()) {
                Some(id) => forms.get(id).copied().filter(|f| doc.is(*f, a::FORM)),
                None => above.or_else(|| e.state.as_ref()?.form.filter(|f| doc.alive(*f).is_some() && doc.is(*f, a::FORM))),
            };
            if let Some(f) = form {
                own.owner.insert(n, f);
                own.fields.entry(f).or_default().push(n);
                if kind.sends() {
                    own.defaults.entry(f).or_insert(n);
                }
            }
            if kind == Kind::Radio {
                if let Some(name) = e.attr(a::NAME).filter(|n| !n.is_empty()) {
                    own.groups.entry((form, name.into())).or_default().push(n);
                }
            }
        }
        own
    }
    /// All fields of the page in their order.
    pub fn all(&self) -> &[NodeId] {
        &self.all
    }
    /// The form that a field belongs to.
    pub fn form(&self, n: NodeId) -> Option<NodeId> {
        self.owner.get(&n).copied()
    }
    /// The fields of a form in the order of the page.
    pub fn fields(&self, form: NodeId) -> &[NodeId] {
        self.fields.get(&form).map_or(&[], |f| f)
    }
    /// The round buttons that one belongs to, and itself.
    pub fn group<'a>(&'a self, doc: &Document, n: &'a NodeId) -> &'a [NodeId] {
        let name = doc.el(*n).and_then(|e| e.attr(a::NAME)).filter(|t| !t.is_empty());
        name.and_then(|t| self.groups.get(&(self.form(*n), t.into()))).filter(|g| g.contains(n)).map_or(std::slice::from_ref(n), |g| g)
    }
    /// The button that the Return key stands for.
    pub fn default_button(&self, form: NodeId) -> Option<NodeId> {
        self.defaults.get(&form).copied()
    }
}

/// A document that was just read, where of several round buttons of one group that the page wants to be on the last one is.
pub fn settled(mut doc: Document) -> Document {
    let index = Index::new(&doc);
    settle(&mut doc, &index);
    doc
}
pub(crate) fn settle(doc: &mut Document, index: &Index) {
    for group in index.groups.values() {
        let is_on = |doc: &Document, n: NodeId| doc.el(n).is_some_and(Element::is_checked);
        let Some(last) = group.iter().copied().rfind(|n| is_on(doc, *n)) else { continue };
        for &n in group.iter().filter(|n| **n != last) {
            if let Some(e) = doc.el_mut(n).filter(|e| e.is_checked()) {
                e.state().checked = Some(false);
            }
        }
    }
}

/// Whether nobody can use it, by its own word or by that of a `fieldset` around it, whose first `legend` is free.
pub fn is_disabled(doc: &Document, n: NodeId) -> bool {
    let Some(e) = doc.el(n).filter(|e| e.ns == Ns::Html) else { return false };
    let own = has(e, a::DISABLED);
    match e.name {
        a::OPTGROUP => own,
        a::OPTION => own || doc.ancestors(n).take_while(|p| !doc.is(*p, a::SELECT)).any(|p| doc.is(p, a::OPTGROUP) && doc.el(p).is_some_and(|e| has(e, a::DISABLED))),
        a::BUTTON | a::INPUT | a::SELECT | a::TEXTAREA | a::FIELDSET => {
            let mut below = n;
            own || doc.ancestors(n).any(|p| {
                let from = std::mem::replace(&mut below, p);
                doc.el(p).is_some_and(|e| e.is(a::FIELDSET) && has(e, a::DISABLED)) && doc.children(p).find(|c| doc.is(*c, a::LEGEND)) != Some(from)
            })
        }
        _ => false,
    }
}
/// Whether a person can change what it says.
pub fn is_writable(doc: &Document, n: NodeId) -> bool {
    let Some(e) = doc.el(n) else { return false };
    Kind::of(e).is_some_and(|k| !(k.can_be_read_only() && has(e, names::readonly()))) && !is_disabled(doc, n)
}

/// The text right in an element, without that of elements in it.
fn own_text(doc: &Document, n: NodeId) -> String {
    doc.children(n).filter_map(|c| if let NodeKind::Text(t) = doc.kind(c) { Some(t.as_str()) } else { None }).collect()
}
/// Line ends as a field has them, each one character.
fn lines(text: &str) -> String {
    if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text.to_owned() }
}
fn strip(text: &str) -> &str {
    text.trim_matches(breener_dom::is_space)
}

/// What somebody wrote, as it stands in the field. It can be half a number or half a date.
pub fn raw(doc: &Document, n: NodeId) -> String {
    let Some(e) = doc.el(n) else { return String::new() };
    let own = e.state.as_ref().and_then(|s| s.value.as_deref());
    match Kind::of(e) {
        Some(Kind::Area) => lines(own.map_or_else(|| own_text(doc, n), str::to_owned).as_str()),
        Some(Kind::Output) => doc.text(n),
        Some(k) if k.is_typed() || k.is_dated() => {
            // What the page says at first has to be right, and what a person is writing not yet.
            match own {
                Some(own) => own.to_owned(),
                None => sanitized(e, k, e.attr(a::VALUE).unwrap_or("")),
            }
        }
        _ => value(doc, n),
    }
}
/// What a field says to its form and to scripts.
pub fn value(doc: &Document, n: NodeId) -> String {
    let Some(e) = doc.el(n) else { return String::new() };
    let own = e.state.as_ref().and_then(|s| s.value.as_deref());
    let said = || own.or(e.attr(a::VALUE)).unwrap_or("");
    match Kind::of(e) {
        Some(Kind::Area | Kind::Output) => raw(doc, n),
        Some(Kind::Select) => chosen(doc, n).first().map_or(String::new(), |o| option_value(doc, *o)),
        Some(Kind::Checkbox | Kind::Radio) => e.attr(a::VALUE).unwrap_or("on").to_owned(),
        Some(Kind::Hidden | Kind::Submit | Kind::Image | Kind::Reset | Kind::Button) => e.attr(a::VALUE).unwrap_or("").to_owned(),
        // Nobody is told where a file is.
        Some(Kind::File) => e.state.as_ref().and_then(|s| s.files.first()).map_or(String::new(), |f| format!("C:\\fakepath\\{}", f.name)),
        Some(k) => sanitized(e, k, said()),
        None if e.is(a::OPTION) => option_value(doc, n),
        None => e.attr(a::VALUE).unwrap_or("").to_owned(),
    }
}
/// The value sanitization of each kind (HTML, section 4.10.5.1).
pub fn sanitized(e: &Element, kind: Kind, text: &str) -> String {
    let flat = || text.chars().filter(|c| !matches!(c, '\n' | '\r')).collect::<String>();
    match kind {
        Kind::Url => strip(&flat()).to_owned(),
        Kind::Email if has(e, names::multiple()) => text.split(',').map(|t| strip(t).chars().filter(|c| !matches!(c, '\n' | '\r')).collect::<String>()).collect::<Vec<_>>().join(","),
        Kind::Email => strip(&flat()).to_owned(),
        Kind::Number => number::strict(text).map_or(String::new(), |_| text.to_owned()),
        Kind::Local => number::number(kind, text).and_then(|n| number::text(kind, n)).unwrap_or_default(),
        k if k.is_dated() => number::number(k, text).map_or(String::new(), |_| text.to_owned()),
        Kind::Range => number::shown(in_range(e, number::strict(text))),
        Kind::Color => color(text).map_or("#000000".into(), |c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])),
        _ => flat(),
    }
}
/// The color that a field of that kind has.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let hex = strip(text).strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
/// The nearest value that a slider can have.
fn in_range(e: &Element, n: Option<f64>) -> f64 {
    let r = range(e, Kind::Range);
    let (low, high) = (r.min.unwrap_or(0.0), r.max.unwrap_or(100.0));
    let middle = if high < low { low } else { low + (high - low) / 2.0 };
    let n = n.unwrap_or(middle);
    let n = if high < low { low } else { n.clamp(low, high) };
    r.nearest(n).unwrap_or(n)
}

/// The options of a list, or the words that a `datalist` offers.
pub fn options(doc: &Document, n: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut here = doc.first(n);
    while let Some(c) = here {
        let is = |name| doc.is(c, name);
        if is(a::OPTION) {
            out.push(c);
        }
        here = if is(a::OPTION) || is(a::SELECT) || is(a::DATALIST) && c != n { doc.beyond(c, n) } else { doc.following(c, n) };
    }
    out
}
pub fn option_text(doc: &Document, n: NodeId) -> String {
    doc.text(n).split(breener_dom::is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
/// What a person reads of an option.
pub fn option_label(doc: &Document, n: NodeId) -> String {
    doc.el(n).and_then(|e| e.attr(a::LABEL)).filter(|l| !l.is_empty()).map_or_else(|| option_text(doc, n), str::to_owned)
}
pub fn option_value(doc: &Document, n: NodeId) -> String {
    doc.el(n).and_then(|e| e.attr(a::VALUE)).map_or_else(|| option_text(doc, n), str::to_owned)
}
pub fn is_multiple(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| has(e, names::multiple()))
}
/// How many rows a list shows. One of one row opens when it is used.
pub fn rows(doc: &Document, n: NodeId) -> u32 {
    let own = doc.el(n).and_then(|e| e.attr(a::SIZE)).and_then(number::whole).filter(|s| *s > 0);
    own.map_or(if is_multiple(doc, n) { 4 } else { 1 }, |s| s.min(1000) as u32)
}
fn is_marked(doc: &Document, o: NodeId) -> bool {
    doc.el(o).is_some_and(|e| e.state.as_ref().and_then(|s| s.checked).unwrap_or_else(|| has(e, a::SELECTED)))
}
/// The options of a list that are chosen. In one of a single row there is always one, if any can be.
pub fn chosen(doc: &Document, n: NodeId) -> Vec<NodeId> {
    chosen_of(doc, n, &options(doc, n))
}
fn chosen_of(doc: &Document, n: NodeId, all: &[NodeId]) -> Vec<NodeId> {
    let mut marked: Vec<NodeId> = all.iter().copied().filter(|o| is_marked(doc, *o)).collect();
    if is_multiple(doc, n) {
        return marked;
    }
    if let Some(last) = marked.pop() {
        return vec![last];
    }
    // A script can say that none is.
    let none = !all.is_empty() && all.iter().all(|o| doc.el(*o).is_some_and(|e| e.state.as_ref().is_some_and(|s| s.indeterminate)));
    if none || rows(doc, n) != 1 {
        return Vec::new();
    }
    all.iter().copied().find(|o| !is_disabled(doc, *o)).into_iter().collect()
}
/// Whether an option is chosen in the list that it is in.
pub fn is_chosen(doc: &Document, o: NodeId) -> bool {
    match doc.ancestors(o).find(|p| doc.is(*p, a::SELECT)) {
        Some(s) => chosen(doc, s).contains(&o),
        None => is_marked(doc, o),
    }
}
/// Choose these options of a list and no others.
pub fn choose(doc: &mut Document, n: NodeId, these: &[NodeId]) {
    for o in options(doc, n) {
        if let Some(e) = doc.el_mut(o) {
            let s = e.state();
            (s.checked, s.indeterminate) = (Some(these.contains(&o)), these.is_empty());
        }
    }
}

/// Say something else in a field, as a person does it. The caret goes to the end.
pub fn write(doc: &mut Document, n: NodeId, text: &str) {
    set_value(doc, n, text);
    if let Some(e) = doc.el_mut(n) {
        e.state().written = true;
    }
}
/// The same as a page's script does it, which can say what is too long for a person.
pub fn set_value(doc: &mut Document, n: NodeId, text: &str) {
    match kind(doc, n) {
        Some(Kind::Select) => {
            let found = options(doc, n).into_iter().find(|o| option_value(doc, *o) == text);
            choose(doc, n, found.as_slice());
        }
        Some(Kind::File) => {
            if let (true, Some(e)) = (text.is_empty(), doc.el_mut(n)) {
                e.state().files.clear();
            }
        }
        Some(k) if k.is_typed() || k.is_dated() || matches!(k, Kind::Range | Kind::Color) => {
            let text = if k == Kind::Area { lines(text) } else { text.to_owned() };
            let end = text.chars().count() as u32;
            if let Some(e) = doc.el_mut(n) {
                let s = e.state();
                (s.value, s.chosen, s.written) = (Some(text.into()), Some((end, end)), false);
            }
        }
        _ => {}
    }
}
/// Whether a field has a `datalist`.
pub fn has_offers(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| has(e, Atom::new("list"))) && !offers(doc, n).is_empty()
}
/// How full a `progress` or a `meter` is, from 0 to 1, and how good that is: 0 for good, 1 for not so good, and 2 for
/// bad. None for a progress that nobody knows.
pub fn gauge(e: &Element) -> Option<(f64, u8)> {
    let get = |name: &str| e.attr(Atom::new(name)).and_then(number::loose);
    if e.name == a::PROGRESS {
        let most = get("max").filter(|m| *m > 0.0).unwrap_or(1.0);
        return get("value").map(|v| ((v / most).clamp(0.0, 1.0), 0));
    }
    let min = get("min").unwrap_or(0.0);
    let max = get("max").unwrap_or(1.0).max(min);
    let value = get("value").unwrap_or(0.0).clamp(min, max);
    let low = get("low").unwrap_or(min).clamp(min, max);
    let high = get("high").unwrap_or(max).clamp(low, max);
    let best = get("optimum").unwrap_or((min + max) / 2.0).clamp(min, max);
    let part = if max > min { (value - min) / (max - min) } else { 0.0 };
    let state = if best < low {
        if value <= low { 0 } else if value <= high { 1 } else { 2 }
    } else if best > high {
        if value >= high { 0 } else if value >= low { 1 } else { 2 }
    } else {
        u8::from(value < low || value > high)
    };
    Some((part, state))
}

/// The words that a field offers while somebody writes: the value of each, and what is said of it.
pub fn offers(doc: &Document, n: NodeId) -> Vec<(String, String)> {
    let Some(id) = doc.el(n).and_then(|e| e.attr(names::list())) else { return Vec::new() };
    let Some(list) = doc.all(doc.root()).find(|l| doc.is(*l, a::DATALIST) && doc.el(*l).is_some_and(|e| e.attr(a::ID) == Some(id))) else { return Vec::new() };
    options(doc, list).into_iter().filter(|o| !is_disabled(doc, *o)).map(|o| (option_value(doc, o), option_label(doc, o))).filter(|(v, _)| !v.is_empty()).collect()
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    pub fn page(text: &str) -> Document {
        breener_html::parse(text)
    }
    pub fn by_id(doc: &Document, id: &str) -> NodeId {
        doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.attr(a::ID) == Some(id))).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    #[test]
    fn a_field_knows_its_form() {
        let doc = page("<input id=x form=f><table><form id=f><tr><td><input id=a name=q></table><input id=b form=no></form><form id=g><input id=c><div><input id=d form=f></div></form><input id=e>");
        let i = Index::new(&doc);
        let of = |id: &str| i.form(by_id(&doc, id)).and_then(|f| doc.el(f)?.attr(a::ID).map(str::to_owned));
        let all: Vec<_> = ["x", "a", "b", "c", "d", "e"].iter().map(|n| of(n)).collect();
        let want = [Some("f"), Some("f"), None, Some("g"), Some("f"), None];
        assert_eq!(all, want.map(|w| w.map(str::to_owned)));
        assert_eq!(i.fields(by_id(&doc, "f")), [by_id(&doc, "x"), by_id(&doc, "a"), by_id(&doc, "d")]);
    }

    #[test]
    fn the_first_legend_of_a_fieldset_is_free() {
        let doc = page("<fieldset disabled><legend><input id=a></legend><legend><input id=b></legend><input id=c><fieldset><legend><input id=d></legend></fieldset></fieldset><select><optgroup disabled><option id=o>");
        let all: Vec<bool> = ["a", "b", "c", "d", "o"].iter().map(|n| is_disabled(&doc, by_id(&doc, n))).collect();
        assert_eq!(all, [false, true, true, true, true]);
    }

    #[test]
    fn values_as_each_kind_has_them() {
        let all = [
            ("<input id=x value='a\nb'>", "ab"),
            ("<input id=x type=url value=' http://a \n'>", "http://a"),
            ("<input id=x type=email multiple value=' a@b , c@d '>", "a@b,c@d"),
            ("<input id=x type=number value='1e3'>", "1e3"),
            ("<input id=x type=number value='a'>", ""),
            ("<input id=x type=date value='2024-02-30'>", ""),
            ("<input id=x type=datetime-local value='2024-02-03 04:05:00'>", "2024-02-03T04:05"),
            ("<input id=x type=range>", "50"),
            ("<input id=x type=range min=10 max=5>", "10"),
            ("<input id=x type=range value=7 step=5>", "7"),
            ("<input id=x type=range min=0 value=7.5 step=5>", "10"),
            ("<input id=x type=range min=0 max=12 step=5 value=12>", "10"),
            ("<input id=x type=range step=any value=12.25>", "12.25"),
            ("<input id=x type=color value='#ABCDEF'>", "#abcdef"),
            ("<input id=x type=color value=red>", "#000000"),
            ("<input id=x type=checkbox>", "on"),
            ("<input id=x type=nonsense value=1>", "1"),
            ("<textarea id=x>\na\r\nb</textarea>", "a\nb"),
            ("<select id=x><option>a<option selected value=2>b<option selected> c  d </select>", "c d"),
            ("<select id=x><option disabled>a<option>b</select>", "b"),
            ("<select id=x size=2><option>a<option>b</select>", ""),
            ("<select id=x multiple><optgroup label=g><option>a<option selected>b</optgroup></select>", "b"),
        ];
        for (text, want) in all {
            let doc = page(text);
            assert_eq!(value(&doc, by_id(&doc, "x")), want, "{text}");
        }
    }
}
