//! What a click and a key do with a field, and the order in which the Tab key goes through them (HTML, sections 4.10,
//! 6.4, and 6.6). Each function changes the document and says what there is to do beyond it. Nothing asks a script here:
//! whoever has one asks it before, and tells it after.

use crate::number::{number, text};
use crate::send::is_unchecked;
use crate::{has, is_disabled, is_writable, kind, names, option_label, options, range, value, wrong, Index, Kind, Wrong};
use breener_dom::{a, Atom, Attr, AttrNs, Document, NodeId};

/// What came of a click.
#[derive(Clone, PartialEq, Debug)]
pub enum Done {
    Nothing,
    /// The page looks different now.
    Changed,
    /// A field says something else, and its page looks different.
    Said(NodeId),
    /// A form goes out, by this button.
    Send(NodeId, Option<NodeId>),
    /// A form has a field that is wrong, and this is the first of them.
    Stop(NodeId, Wrong),
    Reset(NodeId),
    /// A list, a calendar, colors, or files: what somebody chooses from.
    Open(NodeId),
}

/// The field that a `label` speaks of.
pub fn label_target(doc: &Document, n: NodeId) -> Option<NodeId> {
    let can = |t: NodeId| kind(doc, t).is_some_and(|k| !matches!(k, Kind::Hidden | Kind::Fieldset | Kind::Object)) || doc.is(t, a::METER) || doc.is(t, a::PROGRESS);
    match doc.el(n).filter(|e| e.is(a::LABEL))?.attr(Atom::new("for")) {
        Some(id) => doc.all(doc.root()).find(|t| doc.el(*t).is_some_and(|e| e.attr(a::ID) == Some(id))).filter(|t| can(*t)),
        None => doc.all(n).skip(1).find(|t| can(*t)),
    }
}
/// What a field is called, by its label, or by what the page says of it in another way.
pub fn label_of(doc: &Document, n: NodeId) -> String {
    let words = |t: String| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let own = |name: &str| doc.el(n).and_then(|e| e.attr(Atom::new(name))).map(|t| words(t.into())).filter(|t| !t.is_empty());
    if let Some(l) = own("aria-label") {
        return l;
    }
    let id = doc.el(n).and_then(|e| e.attr(a::ID)).filter(|i| !i.is_empty());
    let label = doc.all(doc.root()).find(|l| doc.el(*l).is_some_and(|e| e.is(a::LABEL) && id.is_some() && e.attr(Atom::new("for")) == id)).or_else(|| doc.ancestors(n).find(|l| doc.is(*l, a::LABEL)));
    label.map(|l| words(doc.text(l))).filter(|t| !t.is_empty()).or_else(|| own("placeholder")).or_else(|| own("title")).unwrap_or_default()
}

/// The `details` that a `summary` opens.
pub fn details_of(doc: &Document, n: NodeId) -> Option<NodeId> {
    doc.parent(n).filter(|p| doc.is(n, a::SUMMARY) && doc.is(*p, a::DETAILS) && doc.children(*p).find(|c| doc.is(*c, a::SUMMARY)) == Some(n))
}
fn flip(doc: &mut Document, n: NodeId, name: Atom) {
    if let Some(e) = doc.el_mut(n) {
        let had = e.attrs.len();
        e.attrs.retain(|at| at.name != name);
        if e.attrs.len() == had {
            e.attrs.push(Attr { name, ns: AttrNs::None, value: "".into() });
        }
    }
}

/// Tick a box, or choose one round button of several.
pub fn set_checked(doc: &mut Document, index: &Index, n: NodeId, to: bool) {
    if to && kind(doc, n) == Some(Kind::Radio) {
        for o in index.group(doc, &n).to_vec() {
            if let Some(e) = doc.el_mut(o).filter(|e| e.is_checked()) {
                e.state().checked = Some(false);
            }
        }
    }
    if let Some(e) = doc.el_mut(n) {
        let s = e.state();
        (s.checked, s.indeterminate) = (Some(to), false);
    }
}

/// A click on an element itself, or the key that stands for one.
pub fn click(doc: &mut Document, index: &Index, n: NodeId) -> Done {
    if let Some(d) = details_of(doc, n) {
        flip(doc, d, a::OPEN);
        return Done::Changed;
    }
    if doc.is(n, a::LABEL) {
        return label_target(doc, n).map_or(Done::Nothing, |t| click(doc, index, t));
    }
    let Some(kind) = kind(doc, n).filter(|_| !is_disabled(doc, n)) else { return Done::Nothing };
    match kind {
        Kind::Checkbox => {
            let to = !doc.el(n).is_some_and(|e| e.is_checked());
            set_checked(doc, index, n, to);
            Done::Said(n)
        }
        Kind::Radio if doc.el(n).is_some_and(|e| e.is_checked()) => Done::Nothing,
        Kind::Radio => {
            set_checked(doc, index, n, true);
            Done::Said(n)
        }
        Kind::Submit | Kind::Image => index.form(n).map_or(Done::Nothing, |f| send(doc, index, f, Some(n))),
        Kind::Reset => index.form(n).map_or(Done::Nothing, Done::Reset),
        Kind::Select | Kind::File => Done::Open(n),
        Kind::Color if is_writable(doc, n) => Done::Open(n),
        _ => Done::Nothing,
    }
}
/// A form is to go out. Each field of it counts as tried from now on.
pub fn send(doc: &mut Document, index: &Index, form: NodeId, by: Option<NodeId>) -> Done {
    for n in index.fields(form) {
        if let Some(e) = doc.el_mut(*n) {
            e.state().tried = true;
        }
    }
    if !is_unchecked(doc, form, by) {
        let bad = index.fields(form).iter().find_map(|n| Some((*n, *wrong(doc, index, *n).first()?)));
        if let Some((n, w)) = bad {
            return Done::Stop(n, w);
        }
    }
    Done::Send(form, by)
}
/// The Return key in a field sends its form, as the first button of that would.
pub fn send_by_key(doc: &mut Document, index: &Index, n: NodeId) -> Done {
    let Some(form) = index.form(n) else { return Done::Nothing };
    if let Some(b) = index.default_button(form) {
        return click(doc, index, b);
    }
    let lines = index.fields(form).iter().filter(|f| kind(doc, **f).is_some_and(|k| k != Kind::Area && (k.is_typed() || k.is_dated()))).count();
    if lines > 1 { Done::Nothing } else { send(doc, index, form, None) }
}

/// A form says again what the page says.
pub fn reset(doc: &mut Document, index: &Index, form: NodeId) {
    for &n in index.fields(form) {
        for n in options(doc, n).into_iter().chain([n]) {
            if let Some(s) = doc.el_mut(n).and_then(|e| e.state.as_mut()) {
                (s.value, s.written, s.checked, s.indeterminate, s.chosen, s.tried) = (None, false, None, false, None, false);
                s.files.clear();
            }
        }
    }
    crate::settle(doc, index);
}
/// A number, a date, or a slider goes so many steps up or down. Whether it says something else is given back.
pub fn step(doc: &mut Document, n: NodeId, by: f64) -> bool {
    let Some(kind) = kind(doc, n).filter(|_| is_writable(doc, n)) else { return false };
    let was = value(doc, n);
    let Some(r) = doc.el(n).map(|e| range(e, kind)) else { return false };
    let new = r.stepped(number(kind, &was), by).and_then(|v| text(kind, v)).filter(|t| *t != was);
    if let Some(t) = &new {
        crate::set_value(doc, n, t);
    }
    new.is_some()
}
/// The next option in a list that can be chosen, from AT on, BACK for the one before.
pub fn neighbor(doc: &Document, all: &[NodeId], at: Option<usize>, by: isize) -> Option<usize> {
    let can = |n: &usize| !is_disabled(doc, all[*n]);
    let last = all.len().checked_sub(1)?;
    let to = match at {
        Some(at) => at.saturating_add_signed(by).min(last),
        None => if by > 0 { 0 } else { last },
    };
    // The nearest that can be chosen beyond it, and if there is none, the nearest before it.
    let beyond: Box<dyn Iterator<Item = usize>> = if by > 0 { Box::new(to..=last) } else { Box::new((0..=to).rev()) };
    let back: Box<dyn Iterator<Item = usize>> = match (by > 0, at) {
        (true, Some(at)) => Box::new((at..to).rev()),
        (false, Some(at)) => Box::new(to..=at),
        _ => Box::new(std::iter::empty()),
    };
    let (mut beyond, mut back) = (beyond, back);
    beyond.find(can).or_else(|| back.find(can))
}
/// The option that begins with what somebody types, from the one after AT on, or that one itself for more letters.
pub fn found(doc: &Document, all: &[NodeId], at: Option<usize>, typed: &str) -> Option<usize> {
    let want = typed.to_lowercase();
    // The same letter again means the next one with it.
    let mut letters = want.chars();
    let first = letters.next()?;
    let same = want.chars().count() > 1 && letters.all(|c| c == first);
    let want = if same { first.to_string() } else { want };
    let from = at.map_or(0, |a| a + usize::from(same || want.chars().count() == 1));
    (0..all.len()).map(|n| (from + n) % all.len()).find(|n| !is_disabled(doc, all[*n]) && option_label(doc, all[*n]).to_lowercase().starts_with(&want))
}

/// Whether an element can have the keyboard, and its turn among the others. A negative one has no turn.
pub fn tab_index(doc: &Document, n: NodeId) -> Option<i64> {
    let e = doc.el(n)?;
    let free = !is_disabled(doc, n);
    let usual = match kind(doc, n) {
        Some(Kind::Hidden | Kind::Output | Kind::Fieldset | Kind::Object) => false,
        Some(_) => free,
        None => e.is(a::A) && has(e, a::HREF) || e.is(a::AREA) && has(e, a::HREF) || details_of(doc, n).is_some(),
    };
    if kind(doc, n).is_some() && !free {
        return None;
    }
    match e.attr(names::tabindex()).and_then(crate::number::whole) {
        Some(own) => Some(own),
        None => usual.then_some(0),
    }
}
/// What the Tab key goes through, in its order. IS_SEEN says whether an element has a place in the page.
pub fn order(doc: &Document, index: &Index, is_seen: &dyn Fn(NodeId) -> bool) -> Vec<NodeId> {
    let mut all: Vec<(i64, NodeId)> = doc.all(doc.root()).filter_map(|n| Some((tab_index(doc, n).filter(|t| *t >= 0)?, n))).filter(|(_, n)| {
        // Round buttons have one turn together, which is that of the chosen one.
        let of_group = kind(doc, *n) != Some(Kind::Radio) || {
            let group = index.group(doc, n);
            let turn = group.iter().find(|o| doc.el(**o).is_some_and(|e| e.is_checked()) && !is_disabled(doc, **o)).or_else(|| group.iter().find(|o| !is_disabled(doc, **o) && is_seen(**o)));
            turn == Some(n)
        };
        of_group && is_seen(*n)
    }).collect();
    all.sort_by_key(|(t, _)| if *t == 0 { i64::MAX } else { *t });
    all.into_iter().map(|a| a.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn boxes_and_round_buttons() {
        let mut doc = page("<form><input id=a type=checkbox checked><label id=l for=a>x</label><input id=b type=radio name=r checked><input id=c type=radio name=r><input id=d type=radio name=r disabled></form><input id=e type=radio name=r checked>");
        let index = Index::new(&doc);
        let id = |doc: &Document, t: &str| by_id(doc, t);
        let (a, b, c, d, e) = (id(&doc, "a"), id(&doc, "b"), id(&doc, "c"), id(&doc, "d"), id(&doc, "e"));
        let l = id(&doc, "l");
        assert_eq!(click(&mut doc, &index, l), Done::Said(a));
        assert_eq!(click(&mut doc, &index, c), Done::Said(c));
        assert_eq!(click(&mut doc, &index, c), Done::Nothing);
        assert_eq!(click(&mut doc, &index, d), Done::Nothing);
        let on: Vec<bool> = [a, b, c, e].iter().map(|n| doc.el(*n).unwrap().is_checked()).collect();
        assert_eq!(on, [false, false, true, true]);
        let form = index.form(a).unwrap();
        reset(&mut doc, &index, form);
        let on: Vec<bool> = [a, b, c, e].iter().map(|n| doc.el(*n).unwrap().is_checked()).collect();
        assert_eq!(on, [true, true, false, true]);
    }

    #[test]
    fn a_form_with_a_hole_stays() {
        let mut doc = page("<form id=f><input id=a required><button id=b>go</button><button id=c formnovalidate>go</button></form>");
        let index = Index::new(&doc);
        let (f, a, b, c) = (by_id(&doc, "f"), by_id(&doc, "a"), by_id(&doc, "b"), by_id(&doc, "c"));
        assert_eq!(click(&mut doc, &index, b), Done::Stop(a, Wrong::Missing));
        assert_eq!(send_by_key(&mut doc, &index, a), Done::Stop(a, Wrong::Missing));
        assert_eq!(click(&mut doc, &index, c), Done::Send(f, Some(c)));
        crate::set_value(&mut doc, a, "x");
        assert_eq!(send_by_key(&mut doc, &index, a), Done::Send(f, Some(b)));
    }

    #[test]
    fn return_without_a_button() {
        let mut doc = page("<form><input id=a></form><form><input id=b><input><textarea></textarea></form><form><input id=c><button id=d disabled></button></form>");
        let index = Index::new(&doc);
        let (a, b, c) = (by_id(&doc, "a"), by_id(&doc, "b"), by_id(&doc, "c"));
        assert!(matches!(send_by_key(&mut doc, &index, a), Done::Send(_, None)));
        assert_eq!(send_by_key(&mut doc, &index, b), Done::Nothing);
        assert_eq!(send_by_key(&mut doc, &index, c), Done::Nothing);
    }

    #[test]
    fn the_tab_key() {
        let doc = page("<a id=a href=x>a</a><a>b</a><input id=c tabindex=2><input type=radio name=r><input id=d type=radio name=r checked><input disabled><input type=hidden><div id=e tabindex=1>x</div><div tabindex=-1>y</div><details><summary id=g>s</summary></details>");
        let index = Index::new(&doc);
        let all: Vec<_> = order(&doc, &index, &|_| true).into_iter().map(|n| doc.el(n).unwrap().attr(a::ID).unwrap_or("?").to_owned()).collect();
        assert_eq!(all, ["e", "c", "a", "d", "g"]);
    }

    #[test]
    fn a_list_by_keys() {
        let doc = page("<select id=s><option disabled>a<option>Bob<option disabled>c<option>bill<option>x<option disabled>y</select>");
        let all = options(&doc, by_id(&doc, "s"));
        let go = |at, by| neighbor(&doc, &all, at, by);
        assert_eq!((go(None, 1), go(Some(1), 1), go(Some(4), 1), go(Some(1), -1), go(Some(0), 100), go(None, -1)), (Some(1), Some(3), Some(4), Some(1), Some(4), Some(4)));
        let find = |at, t| found(&doc, &all, at, t);
        assert_eq!((find(None, "b"), find(Some(1), "b"), find(Some(1), "bb"), find(Some(1), "bo"), find(Some(3), "c"), find(None, "z")), (Some(1), Some(3), Some(3), Some(1), None, None));
    }
}
