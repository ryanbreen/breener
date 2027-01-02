//! Element, with its attributes, its markup, and its places (DOM, section 4.9, CSSOM View, and HTML, section 8).

use super::node::{is_attr_name, split_name};
use crate::bind::{class, slot, Cx};
use crate::glue::i;
use crate::show::{Box4, Sizes};
use crate::world::{words, Ask, List};
use breener_dom::{a, Atom, Attr, AttrNs, Kind, NodeId, Ns, Quirks, Shadow};
use bu_js::{Res, Value};

pub fn element_namespace_uri(cx: &mut Cx, me: NodeId) -> Option<&'static str> {
    cx.doc().el(me).and_then(|e| e.ns.url())
}
pub fn element_prefix(cx: &mut Cx, me: NodeId) -> Option<String> {
    cx.doc().el(me).map(|e| e.prefix.as_str().to_owned()).filter(|p| !p.is_empty())
}
pub fn element_local_name(cx: &mut Cx, me: NodeId) -> Option<Atom> {
    cx.doc().el(me).map(|e| e.name)
}
pub fn element_tag_name(cx: &mut Cx, me: NodeId) -> String {
    let html = cx.w.is_html(me);
    let doc = cx.doc();
    let Some(e) = doc.el(me) else { return String::new() };
    let name = e.full_name();
    if html && e.ns == Ns::Html { name.to_ascii_uppercase() } else { name }
}
pub fn element_id(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark(me, a::ID)
}
pub fn set_element_id(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::ID, &v);
}
pub fn element_class_name(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark(me, a::CLASS)
}
pub fn set_element_class_name(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::CLASS, &v);
}
pub fn element_slot(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark(me, a::SLOT)
}
pub fn set_element_slot(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::SLOT, &v);
}
pub fn element_class_list(cx: &mut Cx, me: NodeId) -> Res {
    cx.tokens(me, a::CLASS)
}
pub fn element_has_attributes(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().el(me).is_some_and(|e| !e.attrs.is_empty())
}
pub fn element_attributes(cx: &mut Cx, me: NodeId) -> Value {
    let proto = cx.proto(i::NAMED_NODE_MAP);
    cx.same(me, slot::ATTRS, |cx| cx.vm.new_outside(class::ATTRS, me.number(), proto))
}
pub fn element_get_attribute_names(cx: &mut Cx, me: NodeId) -> Vec<Value> {
    let all: Vec<String> = cx.doc().el(me).map(|e| e.attrs.iter().map(Attr::full_name).collect()).unwrap_or_default();
    all.iter().map(|n| cx.vm.name(n)).collect()
}
/// A name of an attribute as elements of HTML have it.
fn low(cx: &Cx, me: NodeId, name: &str) -> String {
    let html = cx.doc().el(me).is_some_and(|e| e.ns == Ns::Html) && cx.w.is_html(me);
    if html { name.to_ascii_lowercase() } else { name.to_owned() }
}
pub fn element_get_attribute(cx: &mut Cx, me: NodeId, name: String) -> Option<String> {
    let name = low(cx, me, &name);
    cx.doc().el(me).and_then(|e| e.named(&name)).map(|at| at.value.to_string())
}
pub fn element_has_attribute(cx: &mut Cx, me: NodeId, name: String) -> bool {
    let name = low(cx, me, &name);
    cx.doc().el(me).is_some_and(|e| e.named(&name).is_some())
}
pub fn element_set_attribute(cx: &mut Cx, me: NodeId, name: String, v: Value) -> Res<()> {
    if !is_attr_name(&name) {
        return cx.fail("InvalidCharacterError", &format!("{name:?} is no name of an attribute"));
    }
    let v = cx.trusted(v)?;
    put_by_name(cx, me, &name, &v);
    Ok(())
}
fn put_by_name(cx: &mut Cx, me: NodeId, name: &str, v: &str) {
    let name = low(cx, me, name);
    let known = cx.doc().el(me).and_then(|e| e.named(&name)).cloned();
    match known {
        Some(at) => cx.put(me, Attr { value: v.into(), ..at }),
        None => cx.put_attr(me, Atom::new(&name), v),
    }
}
pub fn element_remove_attribute(cx: &mut Cx, me: NodeId, name: String) {
    let name = low(cx, me, &name);
    let known = cx.doc().el(me).and_then(|e| e.named(&name)).map(|at| (at.ns, at.name));
    if let Some((ns, name)) = known {
        cx.drop_attr_ns(me, ns, name);
    }
}
pub fn element_toggle_attribute(cx: &mut Cx, me: NodeId, name: String, force: Option<bool>) -> Res<bool> {
    if !is_attr_name(&name) {
        return cx.fail("InvalidCharacterError", &format!("{name:?} is no name of an attribute"));
    }
    let is = element_has_attribute(cx, me, name.clone());
    let to = force.unwrap_or(!is);
    if to && !is {
        put_by_name(cx, me, &name, "");
    } else if !to && is {
        element_remove_attribute(cx, me, name);
    }
    Ok(to)
}
fn space(ns: &Option<String>) -> AttrNs {
    ns.as_deref().filter(|n| !n.is_empty()).map_or(AttrNs::None, AttrNs::of)
}
pub fn element_get_attribute_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String) -> Option<String> {
    cx.doc().el(me).and_then(|e| e.in_space(space(&ns), &name)).map(|at| at.value.to_string())
}
pub fn element_has_attribute_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String) -> bool {
    cx.doc().el(me).is_some_and(|e| e.in_space(space(&ns), &name).is_some())
}
pub fn element_set_attribute_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String, v: Value) -> Res<()> {
    let ns = ns.filter(|n| !n.is_empty());
    let (prefix, local) = split_name(cx, ns.as_deref(), &name, true)?;
    let v = cx.trusted(v)?;
    cx.put(me, Attr { ns: space(&ns), prefix: Atom::new(&prefix), name: Atom::new(&local), value: v.into() });
    Ok(())
}
pub fn element_remove_attribute_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String) {
    cx.drop_attr_ns(me, space(&ns), Atom::new(&name));
}
pub fn element_get_attribute_node(cx: &mut Cx, me: NodeId, name: String) -> Value {
    let name = low(cx, me, &name);
    let known = cx.doc().el(me).and_then(|e| e.named(&name)).map(|at| (at.ns, at.name));
    known.map_or(Value::Null, |(ns, name)| cx.attr_object(me, ns, name))
}
pub fn element_get_attribute_node_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String) -> Value {
    cx.attr_object(me, space(&ns), Atom::new(&name))
}
pub fn element_set_attribute_node(cx: &mut Cx, me: NodeId, attr: u64) -> Res {
    cx.take_attr(me, attr)
}
pub fn element_set_attribute_node_ns(cx: &mut Cx, me: NodeId, attr: u64) -> Res {
    cx.take_attr(me, attr)
}
pub fn element_remove_attribute_node(cx: &mut Cx, me: NodeId, attr: u64) -> Res {
    let own = cx.w.attrs.borrow().get(attr).filter(|l| l.node == Some(me)).map(|l| (l.attr.ns, l.attr.name));
    let Some((ns, name)) = own else { return cx.fail("NotFoundError", "the element has no such attribute") };
    cx.drop_attr_ns(me, ns, name);
    Ok(cx.vm.outside(class::ATTR, attr).map_or(Value::Null, Into::into))
}

// Shadow trees.

pub fn element_attach_shadow(cx: &mut Cx, me: NodeId, init: Value) -> Res<NodeId> {
    let mode = { let v = cx.member(init, "mode")?; if v.is_undefined() { return cx.type_error("the options have no mode") } cx.text(v)? };
    if !matches!(&*mode, "open" | "closed") {
        return cx.type_error("the mode is open or closed");
    }
    let truth = |cx: &mut Cx, name: &str| { let v = cx.member(init, name)?; cx.truth(v) };
    let (delegates, clonable, serializable) = (truth(cx, "delegatesFocus")?, truth(cx, "clonable")?, truth(cx, "serializable")?);
    let manual = { let v = cx.member(init, "slotAssignment")?; !v.is_undefined() && cx.text(v)? == "manual" };
    let (fits, known) = { let doc = cx.doc(); (doc.can_host(me), doc.shadow_of(me)) };
    if let Some(root) = known.filter(|_| fits) {
        // A tree that the markup made is taken over once, and is empty then.
        let taken = { let doc = cx.doc(); doc.shadow(root).is_some_and(|s| s.declared && s.open == (mode == "open")) };
        if taken {
            if let Some(s) = cx.w.doc.borrow_mut().shadow_mut(root) {
                s.declared = false;
            }
            cx.replace_all(root, None);
            return Ok(root);
        }
    }
    if !fits || known.is_some() {
        return cx.fail("NotSupportedError", "this element gets no shadow tree");
    }
    let shadow = Shadow { host: me, open: mode == "open", manual, delegates, clonable, serializable, ..Shadow::of(me) };
    Ok(cx.w.doc.borrow_mut().attach_shadow(me, shadow))
}
pub fn element_shadow_root(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    doc.shadow_of(me).filter(|&r| doc.shadow(r).is_some_and(|s| s.open))
}

// Selectors.

pub fn element_matches(cx: &mut Cx, me: NodeId, text: String) -> Res<bool> {
    let Some(list) = cx.w.selector(&text) else { return cx.bad_selector(&text) };
    Ok(cx.w.matches_in(me, &list, me))
}
pub fn element_webkit_matches_selector(cx: &mut Cx, me: NodeId, text: String) -> Res<bool> {
    element_matches(cx, me, text)
}
pub fn element_closest(cx: &mut Cx, me: NodeId, text: String) -> Res<Option<NodeId>> {
    let Some(list) = cx.w.selector(&text) else { return cx.bad_selector(&text) };
    let up: Vec<NodeId> = { let doc = cx.doc(); std::iter::once(me).chain(doc.ancestors(me)).filter(|&n| doc.el(n).is_some()).collect() };
    Ok(up.into_iter().find(|&n| cx.w.matches_in(n, &list, me)))
}
pub fn element_get_elements_by_tag_name(_: &mut Cx, me: NodeId, name: String) -> List {
    List::Tags(me, Atom::new(&name), Atom::new(&name.to_ascii_lowercase()))
}
pub fn element_get_elements_by_tag_name_ns(_: &mut Cx, me: NodeId, ns: Option<String>, name: String) -> List {
    let ns = match ns.as_deref() {
        Some("*") => None,
        Some(n) => Some(Ns::of(n)),
        None => Some(Ns::of("")),
    };
    List::TagsNs(me, ns, (name != "*").then(|| Atom::new(&name)))
}
pub fn element_get_elements_by_class_name(_: &mut Cx, me: NodeId, names: String) -> List {
    List::Classes(me, words(&names).map(Box::from).collect())
}

// Markup.

impl Cx<'_> {
    /// What a text is as the children of an element, in a fragment.
    pub fn parse_fragment(&mut self, text: &str, at: Option<NodeId>, like: NodeId) -> Res<NodeId> {
        self.parse_markup(text, at, like, false)
    }
    /// The same, and with DECLARES a template can be a shadow tree.
    pub fn parse_markup(&mut self, text: &str, at: Option<NodeId>, like: NodeId, declares: bool) -> Res<NodeId> {
        let html = self.w.is_html(like);
        let top = self.new_node(Kind::Fragment, like);
        if !html {
            return self.parse_xml(text, at, top);
        }
        let (ns, name, attrs, quirks) = {
            let doc = self.doc();
            let e = at.and_then(|n| doc.el(n));
            (e.map_or(Ns::Html, |e| e.ns), e.map_or(a::BODY, |e| e.name), e.map_or(vec![], |e| e.attrs.clone()), if doc.is_shown(like) { doc.quirks } else { Quirks::No })
        };
        // A text without markup needs no parser.
        if !text.contains(['<', '&', '\0', '\r']) && ns == Ns::Html && !matches!(name, a::TABLE | a::TBODY | a::THEAD | a::TFOOT | a::TR | a::COLGROUP | a::SELECT | a::HTML | a::FRAMESET | a::TEXTAREA) {
            if !text.is_empty() {
                let t = self.new_node(Kind::Text(text.into()), like);
                self.w.doc.borrow_mut().append(top, t);
            }
            return Ok(top);
        }
        let (from, own) = breener_html::fragment(text, ns, name, attrs, quirks, !self.w.quiet.get(), declares);
        self.w.doc.borrow_mut().import(&from, own, top);
        self.after_import(top);
        Ok(top)
    }
    fn after_import(&mut self, top: NodeId) {
        self.note_templates(top);
        // Scripts that came this way never run.
        let w = self.w.clone();
        let doc = w.doc.borrow();
        let mut s = w.scripts.borrow_mut();
        for n in doc.all(top).filter(|&n| doc.is(n, a::SCRIPT)) {
            s.start(n);
        }
    }
    fn parse_xml(&mut self, text: &str, at: Option<NodeId>, top: NodeId) -> Res<NodeId> {
        let (name, spaces) = {
            let doc = self.doc();
            let mut spaces = String::new();
            let mut seen = vec![];
            for n in at.into_iter().chain(at.into_iter().flat_map(|n| doc.ancestors(n))) {
                let Some(e) = doc.el(n) else { continue };
                if let (false, Some(url)) = (seen.contains(&e.prefix), e.ns.url()) {
                    seen.push(e.prefix);
                    let to = if e.prefix == a::EMPTY { String::new() } else { format!(":{}", e.prefix) };
                    spaces += &format!(" xmlns{to}=\"{url}\"");
                }
            }
            ("x".to_owned(), spaces)
        };
        let (from, bad) = breener_html::xml::parse(&format!("<{name}{spaces}>{text}</{name}>"));
        if bad.is_some() {
            return self.fail("SyntaxError", "this is no XML");
        }
        let own = from.html().or_else(|| from.children(from.root()).find(|&n| from.el(n).is_some())).unwrap_or_else(|| from.root());
        self.w.doc.borrow_mut().import(&from, own, top);
        self.after_import(top);
        Ok(top)
    }
    pub fn rect(&mut self, b: Box4) -> Res {
        let make = self.w.stored(self.vm, "rect");
        self.vm.call(make, Value::Undefined, &b.map(|n| f64::from(n).into()))
    }
    pub fn rects(&mut self, all: &[Box4]) -> Res {
        let from = self.vm.hold_from();
        let mut out = vec![];
        for b in all {
            let r = self.rect(*b)?;
            self.vm.hold_on(r);
            out.push(r);
        }
        let list = self.vm.new_array(out);
        self.vm.let_go(from);
        let make = self.w.stored(self.vm, "rectList");
        self.vm.call(make, Value::Undefined, &[list.into()])
    }
}
pub fn element_inner_html(cx: &mut Cx, me: NodeId) -> String {
    let html = cx.w.is_html(me);
    let doc = cx.doc();
    if html { crate::markup::inner(&doc, me) } else { crate::markup::inner_xml(&doc, me) }
}
pub fn set_element_inner_html(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    set_html(cx, me, v, false)
}
fn set_html(cx: &mut Cx, me: NodeId, v: Value, declares: bool) -> Res<()> {
    let text = if v == Value::Null { String::new() } else { cx.trusted(v)? };
    let at = { let doc = cx.doc(); doc.shadow(me).map_or(me, |s| s.host) };
    let new = cx.parse_markup(&text, Some(at), me, declares)?;
    let to = cx.doc().el(me).and_then(|e| e.contents).unwrap_or(me);
    cx.replace_all(to, Some(new));
    Ok(())
}
pub fn element_set_html_unsafe(cx: &mut Cx, me: NodeId, v: Value, _: Value) -> Res<()> {
    set_html(cx, me, v, true)
}
pub fn element_get_html(cx: &mut Cx, me: NodeId, options: Value) -> Res<String> {
    let all = if options.is_undefined() { false } else { let v = cx.member(options, "serializableShadowRoots")?; cx.truth(v)? };
    let roots: Vec<NodeId> = if options.is_undefined() { vec![] } else {
        let v = cx.member(options, "shadowRoots")?;
        if v.is_undefined() { vec![] } else { cx.vm.list_of(v)?.into_iter().filter_map(|v| cx.node_of(v)).collect() }
    };
    let doc = cx.doc();
    Ok(crate::markup::inner_with(&doc, me, &|n| doc.shadow(n).is_some_and(|s| all && s.serializable) || roots.contains(&n)))
}
pub fn element_outer_html(cx: &mut Cx, me: NodeId) -> String {
    let html = cx.w.is_html(me);
    let doc = cx.doc();
    if html { crate::markup::outer(&doc, me) } else { crate::markup::outer_xml(&doc, me) }
}
pub fn set_element_outer_html(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    let text = if v == Value::Null { String::new() } else { cx.trusted(v)? };
    let Some(parent) = cx.doc().parent(me) else { return Ok(()) };
    if matches!(cx.doc().kind(parent), Kind::Document) {
        return cx.fail("NoModificationAllowedError", "this is the whole document");
    }
    let at = cx.doc().el(parent).is_some().then_some(parent);
    let new = cx.parse_fragment(&text, at, me)?;
    cx.replace_child(parent, new, me)
}
/// Where `insertAdjacent…` puts something: the parent, and what it goes before.
fn beside(cx: &mut Cx, me: NodeId, place: &str) -> Res<Option<(NodeId, Option<NodeId>)>> {
    let doc = cx.doc();
    let found = match &*place.to_ascii_lowercase() {
        "beforebegin" => Ok(doc.parent(me).map(|p| (p, Some(me)))),
        "afterbegin" => Ok(Some((me, doc.first(me)))),
        "beforeend" => Ok(Some((me, None))),
        "afterend" => Ok(doc.parent(me).map(|p| (p, doc.next(me)))),
        _ => Err(()),
    };
    drop(doc);
    match found {
        Ok(at) => Ok(at),
        Err(()) => cx.fail("SyntaxError", &format!("{place:?} is no place beside an element")),
    }
}
pub fn element_insert_adjacent_html(cx: &mut Cx, me: NodeId, place: String, v: Value) -> Res<()> {
    let text = cx.trusted(v)?;
    let at = beside(cx, me, &place)?;
    let Some((parent, before)) = at.filter(|(p, _)| !matches!(cx.doc().kind(*p), Kind::Document)) else {
        return cx.fail("NoModificationAllowedError", "the element has no parent");
    };
    let around = { let doc = cx.doc(); doc.el(parent).filter(|e| e.name != a::HTML).is_some().then_some(parent) };
    let new = cx.parse_fragment(&text, around, me)?;
    cx.pre_insert(parent, new, before)
}
pub fn element_insert_adjacent_element(cx: &mut Cx, me: NodeId, place: String, n: NodeId) -> Res<Option<NodeId>> {
    let Some((parent, before)) = beside(cx, me, &place)? else { return Ok(None) };
    cx.pre_insert(parent, n, before)?;
    Ok(Some(n))
}
pub fn element_insert_adjacent_text(cx: &mut Cx, me: NodeId, place: String, text: String) -> Res<()> {
    let n = cx.new_node(Kind::Text(text), me);
    if let Some((parent, before)) = beside(cx, me, &place)? {
        cx.pre_insert(parent, n, before)?;
    }
    Ok(())
}

// Places.

pub fn around(all: &[Box4]) -> Box4 {
    let some: Vec<&Box4> = all.iter().filter(|b| b[2] != 0.0 || b[3] != 0.0).collect();
    let Some(first) = some.first().copied().or(all.first()) else { return [0.0; 4] };
    let mut out = [first[0], first[1], first[0] + first[2], first[1] + first[3]];
    for b in some {
        out = [out[0].min(b[0]), out[1].min(b[1]), out[2].max(b[0] + b[2]), out[3].max(b[1] + b[3])];
    }
    [out[0], out[1], out[2] - out[0], out[3] - out[1]]
}
fn places(cx: &Cx, me: NodeId) -> Vec<Box4> {
    let Some(show) = cx.w.show() else { return vec![] };
    let (x, y) = show.scroll();
    show.boxes(me).into_iter().map(|b| [b[0] - x, b[1] - y, b[2], b[3]]).collect()
}
pub fn sizes(cx: &Cx, me: NodeId) -> Option<Sizes> {
    cx.w.show()?.sizes(me)
}
pub fn element_get_client_rects(cx: &mut Cx, me: NodeId) -> Res {
    let all = places(cx, me);
    cx.rects(&all)
}
pub fn element_get_bounding_client_rect(cx: &mut Cx, me: NodeId) -> Res {
    let all = places(cx, me);
    cx.rect(around(&all))
}
pub fn element_check_visibility(cx: &mut Cx, me: NodeId, options: Value) -> Res<bool> {
    let Some(show) = cx.w.show() else { return Ok(false) };
    if show.sizes(me).is_none() && show.computed(me, "", "display").is_none_or(|d| d == "none" || d == "contents") {
        return Ok(false);
    }
    let truth = |cx: &mut Cx, name: &str| { let v = cx.member(options, name)?; cx.truth(v) };
    if (truth(cx, "checkVisibilityCSS")? || truth(cx, "visibilityProperty")?) && show.computed(me, "", "visibility").is_some_and(|v| v != "visible") {
        return Ok(false);
    }
    if truth(cx, "checkOpacity")? || truth(cx, "opacityProperty")? {
        let up: Vec<NodeId> = { let doc = cx.doc(); std::iter::once(me).chain(doc.ancestors(me)).collect() };
        return Ok(!up.iter().any(|&n| show.computed(n, "", "opacity").is_some_and(|v| v == "0")));
    }
    Ok(true)
}
/// The element that the page scrolls by.
pub fn is_scroller(cx: &Cx, me: NodeId) -> bool {
    let doc = cx.doc();
    me == doc.html().unwrap_or(doc.root()) && doc.quirks != Quirks::Yes || Some(me) == doc.body() && doc.quirks == Quirks::Yes
}
pub fn element_client_width(cx: &mut Cx, me: NodeId) -> i32 {
    client(cx, me).0.round() as i32
}
pub fn element_client_height(cx: &mut Cx, me: NodeId) -> i32 {
    client(cx, me).1.round() as i32
}
fn client(cx: &Cx, me: NodeId) -> (f32, f32) {
    if is_scroller(cx, me) {
        return cx.w.show().map_or((0.0, 0.0), |s| { let w = s.window(); (w.0, w.1) });
    }
    sizes(cx, me).filter(|s| !s.is_inline).map_or((0.0, 0.0), |s| (s.at[2] - s.border[1] - s.border[3], s.at[3] - s.border[0] - s.border[2]))
}
pub fn element_client_top(cx: &mut Cx, me: NodeId) -> i32 {
    sizes(cx, me).filter(|s| !s.is_inline).map_or(0, |s| s.border[0].round() as i32)
}
pub fn element_client_left(cx: &mut Cx, me: NodeId) -> i32 {
    sizes(cx, me).filter(|s| !s.is_inline).map_or(0, |s| s.border[3].round() as i32)
}
pub fn element_scroll_width(cx: &mut Cx, me: NodeId) -> i32 {
    inside(cx, me).0.round() as i32
}
pub fn element_scroll_height(cx: &mut Cx, me: NodeId) -> i32 {
    inside(cx, me).1.round() as i32
}
fn inside(cx: &Cx, me: NodeId) -> (f32, f32) {
    let c = client(cx, me);
    if is_scroller(cx, me) {
        return cx.w.show().map_or(c, |s| { let p = s.page(); (p.0.max(c.0), p.1.max(c.1)) });
    }
    sizes(cx, me).filter(|s| !s.is_inline).map_or((0.0, 0.0), |s| (s.inside.0.max(c.0), s.inside.1.max(c.1)))
}
pub fn element_scroll_top(cx: &mut Cx, me: NodeId) -> f32 {
    scrolled(cx, me).1
}
pub fn element_scroll_left(cx: &mut Cx, me: NodeId) -> f32 {
    scrolled(cx, me).0
}
fn scrolled(cx: &Cx, me: NodeId) -> (f32, f32) {
    if is_scroller(cx, me) {
        return cx.w.show().map_or((0.0, 0.0), |s| s.scroll());
    }
    sizes(cx, me).map_or((0.0, 0.0), |s| s.scrolled)
}
pub fn set_element_scroll_top(cx: &mut Cx, me: NodeId, v: f64) {
    let x = scrolled(cx, me).0;
    scroll_to(cx, me, x, if v.is_finite() { v as f32 } else { 0.0 });
}
pub fn set_element_scroll_left(cx: &mut Cx, me: NodeId, v: f64) {
    let y = scrolled(cx, me).1;
    scroll_to(cx, me, if v.is_finite() { v as f32 } else { 0.0 }, y);
}
pub fn scroll_to(cx: &mut Cx, me: NodeId, x: f32, y: f32) {
    let (all, own) = (inside(cx, me), client(cx, me));
    let (x, y) = (x.clamp(0.0, (all.0 - own.0).max(0.0)), y.clamp(0.0, (all.1 - own.1).max(0.0)));
    if scrolled(cx, me) == (x, y) {
        return;
    }
    if is_scroller(cx, me) {
        cx.w.ask(Ask::ScrollTo { x, y });
        if let Some(s) = cx.w.show() {
            s.scroll_page(x, y);
        }
        return cx.soon_scrolled(None);
    }
    if let Some(s) = cx.w.show() {
        s.scroll_part(me, x, y);
        cx.w.ask(Ask::ScrollPart { node: me, x, y });
        cx.soon_scrolled(Some(me));
    }
}
/// The place that `scroll(x, y)` and `scroll({left, top})` say.
pub fn scroll_place(cx: &mut Cx, all: &[Value], now: (f32, f32), by: bool) -> Res<(f32, f32)> {
    let number = |cx: &mut Cx, v: Value| cx.any_number(v).map(|n| if n.is_finite() { n as f32 } else { 0.0 });
    let base = if by { now } else { (0.0, 0.0) };
    match all {
        [] => Ok(now),
        [o] => {
            if !o.is_nullish() && !o.is_object() {
                return cx.type_error("the options are no object");
            }
            let (x, y) = (cx.member(*o, "left")?, cx.member(*o, "top")?);
            Ok((if x.is_undefined() { now.0 } else { base.0 + number(cx, x)? }, if y.is_undefined() { now.1 } else { base.1 + number(cx, y)? }))
        }
        [x, y, ..] => Ok((base.0 + number(cx, *x)?, base.1 + number(cx, *y)?)),
    }
}
pub fn element_scroll(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    element_scroll_to(cx, me, all)
}
pub fn element_scroll_to(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let now = scrolled(cx, me);
    let (x, y) = scroll_place(cx, &all, now, false)?;
    scroll_to(cx, me, x, y);
    Ok(())
}
pub fn element_scroll_by(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let now = scrolled(cx, me);
    let (x, y) = scroll_place(cx, &all, now, true)?;
    scroll_to(cx, me, x, y);
    Ok(())
}
pub fn element_scroll_into_view(cx: &mut Cx, me: NodeId, how: Value) -> Res<()> {
    let (mut block, mut line) = ("start".to_owned(), "nearest".to_owned());
    if how == Value::Bool(false) {
        block = "end".into();
    } else if how.is_object() {
        for (name, to) in [("block", &mut block), ("inline", &mut line)] {
            let v = cx.member(how, name)?;
            if !v.is_undefined() {
                *to = cx.text(v)?;
            }
        }
    }
    let Some(show) = cx.w.show() else { return Ok(()) };
    let up: Vec<NodeId> = { let doc = cx.doc(); doc.ancestors(me).filter(|&n| doc.el(n).is_some()).collect() };
    for p in up {
        let at = around(&show.boxes(me));
        let (sx, sy) = scrolled(cx, p);
        let (all, own) = (inside(cx, p), client(cx, p));
        if all.0 <= own.0 && all.1 <= own.1 {
            continue;
        }
        let corner = if is_scroller(cx, p) {
            (sx, sy)
        } else {
            match show.sizes(p) {
                Some(s) if show.computed(p, "", "overflow-y").is_some_and(|o| o != "visible") => (s.at[0] + s.border[3], s.at[1] + s.border[0]),
                _ => continue,
            }
        };
        // Where the box is in the part that shows, and where it ought to be.
        let to = |how: &str, at: f32, size: f32, room: f32| match how {
            "start" => at,
            "end" => at + size - room,
            "center" => at + size / 2.0 - room / 2.0,
            _ => if at >= 0.0 && at + size <= room { 0.0 } else if (at < 0.0) == (size <= room) { at } else { at + size - room },
        };
        let (dx, dy) = (to(&line, at[0] - corner.0, at[2], own.0), to(&block, at[1] - corner.1, at[3], own.1));
        scroll_to(cx, p, sx + dx, sy + dy);
    }
    Ok(())
}
pub fn element_set_pointer_capture(_: &mut Cx, _: NodeId, _: i32) {}
pub fn element_release_pointer_capture(_: &mut Cx, _: NodeId, _: i32) {}
pub fn element_has_pointer_capture(_: &mut Cx, _: NodeId, _: i32) -> bool {
    false
}
pub fn element_current_csszoom(_: &mut Cx, _: NodeId) -> f64 {
    1.0
}
