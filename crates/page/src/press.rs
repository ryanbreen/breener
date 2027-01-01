//! What a click changes in a page without any script: parts that open and close, and boxes that are checked.

use breener_dom::{a, Atom, Attr, AttrNs, Document, NodeId};

fn checks(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| e.name == a::INPUT && matches!(&*e.attr(a::TYPE).unwrap_or("").to_ascii_lowercase(), "checkbox" | "radio") && e.attr(a::DISABLED).is_none())
}

/// The element that a click on this one changes: the `details` of its summary, or the box of a label.
pub fn target(doc: &Document, n: NodeId) -> Option<NodeId> {
    let e = doc.el(n)?;
    match e.name {
        a::SUMMARY => doc.parent(n).filter(|p| doc.is(*p, a::DETAILS) && doc.children(*p).find(|c| doc.is(*c, a::SUMMARY)) == Some(n)),
        a::INPUT => Some(n).filter(|n| checks(doc, *n)),
        a::LABEL => match e.attr(Atom::new("for")) {
            Some(id) => doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.attr(a::ID) == Some(id))),
            None => doc.all(n).find(|n| doc.el(*n).is_some_and(|e| matches!(e.name, a::INPUT | a::SELECT | a::TEXTAREA | a::BUTTON))),
        }.filter(|n| checks(doc, *n)),
        _ => None,
    }
}

/// Do it. Whether the page has to be laid out again is given back.
pub fn press(doc: &mut Document, n: NodeId) -> bool {
    let Some(e) = doc.el(n) else { return false };
    if e.name == a::DETAILS {
        flip(doc, n, a::OPEN);
        return true;
    }
    if !checks(doc, n) {
        return false;
    }
    if !e.attr(a::TYPE).is_some_and(|t| t.eq_ignore_ascii_case("radio")) {
        flip(doc, n, a::CHECKED);
        return true;
    }
    if e.attr(a::CHECKED).is_some() {
        return false;
    }
    // Of those with one name only one is chosen.
    if let Some(name) = e.attr(a::NAME).map(str::to_owned) {
        let others: Vec<NodeId> = doc.all(doc.root()).filter(|o| checks(doc, *o) && doc.el(*o).is_some_and(|e| e.attr(a::NAME) == Some(&name) && e.attr(a::CHECKED).is_some())).collect();
        others.into_iter().for_each(|o| flip(doc, o, a::CHECKED));
    }
    flip(doc, n, a::CHECKED);
    true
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
