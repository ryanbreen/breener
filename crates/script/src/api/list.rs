//! Lists, and all that answers for properties with names and numbers of its own.

use crate::bind::{class, Cx};
use crate::glue::i;
use crate::style::Styled;
use crate::world::{words, List};
use breener_dom::{a, Atom, Attr, NodeId, Ns};
use bu_js::{Answer, Answers, Key, ObjId, Res, Value, Vm};
use std::rc::Rc;

// NodeList and its like.

pub fn node_list_length(cx: &mut Cx, me: u64) -> usize {
    cx.w.nodes(me).len()
}
pub fn node_list_item(cx: &mut Cx, me: u64, n: u32) -> Option<NodeId> {
    cx.w.nodes(me).get(n as usize).copied()
}
pub fn html_collection_length(cx: &mut Cx, me: u64) -> usize {
    cx.w.nodes(me).len()
}
pub fn html_collection_item(cx: &mut Cx, me: u64, n: u32) -> Option<NodeId> {
    cx.w.nodes(me).get(n as usize).copied()
}
fn named(cx: &Cx, all: &[NodeId], name: &str) -> Vec<NodeId> {
    let doc = cx.doc();
    all.iter().copied().filter(|&n| !name.is_empty() && doc.el(n).is_some_and(|e| e.attr(a::ID) == Some(name) || e.ns == Ns::Html && e.attr(a::NAME) == Some(name))).collect()
}
pub fn html_collection_named_item(cx: &mut Cx, me: u64, name: String) -> Option<NodeId> {
    let all = cx.w.nodes(me);
    named(cx, &all, &name).first().copied()
}
pub fn html_form_controls_collection_named_item(cx: &mut Cx, me: u64, name: String) -> Value {
    let all = cx.w.nodes(me);
    let found = named(cx, &all, &name);
    match found[..] {
        [] => Value::Null,
        [one] => cx.wrap(one),
        _ => {
            let form = cx.w.lists.borrow().get(me).and_then(List::of);
            form.map_or(Value::Null, |form| cx.list(List::Radio(form, name.into())))
        }
    }
}
pub fn radio_node_list_value(cx: &mut Cx, me: u64) -> String {
    let all = cx.w.nodes(me);
    let doc = cx.doc();
    let found = all.iter().find(|&&n| doc.el(n).is_some_and(|e| crate::forms::kind_of(e) == "radio" && e.is_checked()));
    found.map_or(String::new(), |&n| crate::forms::value(&doc, n))
}
pub fn set_radio_node_list_value(cx: &mut Cx, me: u64, v: String) {
    let all = cx.w.nodes(me);
    let found = { let doc = cx.doc(); all.iter().copied().find(|&n| doc.el(n).is_some_and(|e| crate::forms::kind_of(e) == "radio") && crate::forms::value(&doc, n) == v) };
    if let Some(n) = found {
        crate::forms::set_checked(cx, n, true);
    }
}
fn select_of(cx: &Cx, me: u64) -> Option<NodeId> {
    cx.w.lists.borrow().get(me).and_then(List::of)
}
pub fn html_options_collection_length(cx: &mut Cx, me: u64) -> usize {
    cx.w.nodes(me).len()
}
pub fn set_html_options_collection_length(cx: &mut Cx, me: u64, v: u32) {
    if let Some(s) = select_of(cx, me) {
        super::html::set_html_select_element_length(cx, s, v);
    }
}
pub fn html_options_collection_add(cx: &mut Cx, me: u64, o: Value, before: Value) -> Res<()> {
    match select_of(cx, me) { Some(s) => super::html::html_select_element_add(cx, s, o, before), None => Ok(()) }
}
pub fn html_options_collection_remove(cx: &mut Cx, me: u64, n: i32) -> Res<()> {
    match select_of(cx, me) { Some(s) => super::html::html_select_element_remove(cx, s, vec![f64::from(n).into()]), None => Ok(()) }
}
pub fn html_options_collection_selected_index(cx: &mut Cx, me: u64) -> i32 {
    select_of(cx, me).map_or(-1, |s| super::html::html_select_element_selected_index(cx, s))
}
pub fn set_html_options_collection_selected_index(cx: &mut Cx, me: u64, v: i32) {
    if let Some(s) = select_of(cx, me) {
        super::html::set_html_select_element_selected_index(cx, s, v);
    }
}

// Attributes.

fn attrs(cx: &Cx, me: u64) -> Vec<Attr> {
    let doc = cx.doc();
    doc.alive(NodeId::from_number(me)).and_then(|n| doc.el(n)).map(|e| e.attrs.clone()).unwrap_or_default()
}
pub fn named_node_map_length(cx: &mut Cx, me: u64) -> usize {
    attrs(cx, me).len()
}
pub fn named_node_map_item(cx: &mut Cx, me: u64, n: u32) -> Value {
    match attrs(cx, me).get(n as usize) {
        Some(at) => cx.attr_object(NodeId::from_number(me), at.ns, at.name),
        None => Value::Null,
    }
}
pub fn named_node_map_get_named_item(cx: &mut Cx, me: u64, name: String) -> Value {
    super::element::element_get_attribute_node(cx, NodeId::from_number(me), name)
}
pub fn named_node_map_get_named_item_ns(cx: &mut Cx, me: u64, ns: Option<String>, name: String) -> Value {
    super::element::element_get_attribute_node_ns(cx, NodeId::from_number(me), ns, name)
}
pub fn named_node_map_set_named_item(cx: &mut Cx, me: u64, attr: u64) -> Res {
    cx.take_attr(NodeId::from_number(me), attr)
}
pub fn named_node_map_set_named_item_ns(cx: &mut Cx, me: u64, attr: u64) -> Res {
    cx.take_attr(NodeId::from_number(me), attr)
}
fn take(cx: &mut Cx, me: u64, own: Value) -> Res {
    match cx.vm.name_of(own) {
        Some((_, id)) => super::element::element_remove_attribute_node(cx, NodeId::from_number(me), id),
        None => cx.fail("NotFoundError", "the element has no such attribute"),
    }
}
pub fn named_node_map_remove_named_item(cx: &mut Cx, me: u64, name: String) -> Res {
    let own = named_node_map_get_named_item(cx, me, name);
    take(cx, me, own)
}
pub fn named_node_map_remove_named_item_ns(cx: &mut Cx, me: u64, ns: Option<String>, name: String) -> Res {
    let own = named_node_map_get_named_item_ns(cx, me, ns, name);
    take(cx, me, own)
}

// Words of an attribute (DOM, section 7.1).

fn of(cx: &Cx, me: u64) -> Option<(NodeId, Atom)> {
    cx.w.tokens.borrow().get(me).copied()
}
fn set_of(cx: &Cx, me: u64) -> Vec<String> {
    let text = of(cx, me).and_then(|(n, name)| cx.attr(n, name)).unwrap_or_default();
    let mut out: Vec<String> = vec![];
    for w in words(&text) {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_owned());
        }
    }
    out
}
fn write(cx: &mut Cx, me: u64, all: &[String]) {
    let Some((n, name)) = of(cx, me) else { return };
    if all.is_empty() && cx.attr(n, name).is_none() {
        return;
    }
    cx.put_attr(n, name, &all.join(" "));
}
fn good(cx: &mut Cx, all: &[String]) -> Res<()> {
    if all.iter().any(String::is_empty) {
        return cx.fail("SyntaxError", "a word is empty");
    }
    if all.iter().any(|t| t.contains(breener_dom::is_space)) {
        return cx.fail("InvalidCharacterError", "a word has a blank in it");
    }
    Ok(())
}
fn texts(cx: &mut Cx, all: Vec<Value>) -> Res<Vec<String>> {
    all.into_iter().map(|v| cx.text(v)).collect()
}
pub fn dom_token_list_length(cx: &mut Cx, me: u64) -> usize {
    set_of(cx, me).len()
}
pub fn dom_token_list_item(cx: &mut Cx, me: u64, n: u32) -> Option<String> {
    set_of(cx, me).into_iter().nth(n as usize)
}
pub fn dom_token_list_contains(cx: &mut Cx, me: u64, t: String) -> bool {
    of(cx, me).is_some_and(|(n, name)| cx.doc().el(n).and_then(|e| e.attr(name)).is_some_and(|v| words(v).any(|w| w == t)))
}
pub fn dom_token_list_add(cx: &mut Cx, me: u64, all: Vec<Value>) -> Res<()> {
    let all = texts(cx, all)?;
    good(cx, &all)?;
    let mut set = set_of(cx, me);
    for t in all {
        if !set.contains(&t) {
            set.push(t);
        }
    }
    write(cx, me, &set);
    Ok(())
}
pub fn dom_token_list_remove(cx: &mut Cx, me: u64, all: Vec<Value>) -> Res<()> {
    let all = texts(cx, all)?;
    good(cx, &all)?;
    let mut set = set_of(cx, me);
    set.retain(|t| !all.contains(t));
    write(cx, me, &set);
    Ok(())
}
pub fn dom_token_list_toggle(cx: &mut Cx, me: u64, t: String, force: Option<bool>) -> Res<bool> {
    good(cx, std::slice::from_ref(&t))?;
    let mut set = set_of(cx, me);
    let is = set.contains(&t);
    match (is, force) {
        (true, Some(true)) => return Ok(true),
        (false, Some(false)) => return Ok(false),
        (true, _) => set.retain(|o| *o != t),
        (false, _) => set.push(t),
    }
    write(cx, me, &set);
    Ok(!is)
}
pub fn dom_token_list_replace(cx: &mut Cx, me: u64, t: String, new: String) -> Res<bool> {
    good(cx, &[t.clone(), new.clone()])?;
    let set = set_of(cx, me);
    if !set.contains(&t) {
        return Ok(false);
    }
    let mut out: Vec<String> = vec![];
    for o in set {
        let o = if o == t { new.clone() } else { o };
        if !out.contains(&o) {
            out.push(o);
        }
    }
    write(cx, me, &out);
    Ok(true)
}
pub fn dom_token_list_supports(cx: &mut Cx, me: u64, t: String) -> Res<bool> {
    let t = t.to_ascii_lowercase();
    match of(cx, me).map(|o| o.1.as_str().to_owned()).as_deref() {
        Some("rel") => Ok(matches!(&*t, "stylesheet" | "noopener" | "noreferrer" | "nofollow" | "icon" | "alternate" | "canonical")),
        Some("sandbox") => Ok(true),
        _ => cx.type_error("nobody says which words this knows"),
    }
}
pub fn dom_token_list_value(cx: &mut Cx, me: u64) -> String {
    of(cx, me).and_then(|(n, name)| cx.attr(n, name)).unwrap_or_default()
}
pub fn set_dom_token_list_value(cx: &mut Cx, me: u64, v: String) {
    if let Some((n, name)) = of(cx, me) {
        cx.put_attr(n, name, &v);
    }
}

// Who answers for what.

fn seen(value: Value, writable: bool, visible: bool) -> Res<Option<Answer>> {
    Ok(Some(Answer { value, writable, visible }))
}
fn place(key: Key) -> Option<usize> {
    if let Key::Idx(n) = key { Some(n as usize) } else { None }
}
fn numbers(count: usize) -> Vec<Key> {
    (0..count as u32).map(Key::Idx).collect()
}

struct Lists;
impl Answers for Lists {
    fn get(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<Answer>> {
        let cx = &mut Cx::new(vm);
        let all = cx.w.nodes(id);
        if let Some(n) = place(key) {
            return match all.get(n) {
                Some(&n) => { let v = cx.wrap(n); seen(v, false, true) }
                None => Ok(None),
            };
        }
        let face = cx.w.lists.borrow().get(id).map_or(i::NODE_LIST, List::face);
        if matches!(face, i::NODE_LIST | i::RADIO_NODE_LIST) {
            return Ok(None);
        }
        let Some(name) = cx.vm.key_name(key) else { return Ok(None) };
        let v = if face == i::HTML_FORM_CONTROLS_COLLECTION {
            html_form_controls_collection_named_item(cx, id, name)
        } else {
            named(cx, &all, &name).first().map_or(Value::Null, |&n| cx.wrap(n))
        };
        if v == Value::Null { Ok(None) } else { seen(v, false, false) }
    }
    fn set(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key, v: Value) -> Res<Option<bool>> {
        let Some(n) = place(key) else { return Ok(None) };
        let cx = &mut Cx::new(vm);
        let select = { let l = cx.w.lists.borrow(); match l.get(id) { Some(List::Options(s)) => Some(*s), _ => None } };
        let Some(s) = select else { return Ok(Some(false)) };
        let old = cx.w.nodes(id).get(n).copied();
        if v.is_nullish() {
            if let Some(o) = old {
                cx.remove(o);
            }
            return Ok(Some(true));
        }
        let Some(new) = cx.node_of(v) else { return cx.type_error("this is no option") };
        match old {
            Some(o) => { let p = cx.doc().parent(o).unwrap_or(s); cx.replace_child(p, new, o)? }
            None => {
                super::html::set_html_select_element_length(cx, s, n as u32);
                cx.pre_insert(s, new, None)?;
            }
        }
        Ok(Some(true))
    }
    fn keys(&self, vm: &mut Vm, _: ObjId, id: u64) -> Vec<Key> {
        let cx = &mut Cx::new(vm);
        let all = cx.w.nodes(id);
        let mut out = numbers(all.len());
        let face = cx.w.lists.borrow().get(id).map_or(i::NODE_LIST, List::face);
        if !matches!(face, i::NODE_LIST | i::RADIO_NODE_LIST) {
            let mut names: Vec<String> = vec![];
            {
                let doc = cx.doc();
                for e in all.iter().filter_map(|&n| doc.el(n)) {
                    for t in [e.attr(a::ID), e.attr(a::NAME).filter(|_| e.ns == Ns::Html)].into_iter().flatten().filter(|t| !t.is_empty()) {
                        if !names.iter().any(|n| n == t) {
                            names.push(t.to_owned());
                        }
                    }
                }
            }
            out.extend(names.iter().map(|n| cx.vm.key_for(n)));
        }
        out
    }
}

struct Attrs;
impl Answers for Attrs {
    fn get(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<Answer>> {
        let cx = &mut Cx::new(vm);
        let v = match place(key) {
            Some(n) => named_node_map_item(cx, id, n as u32),
            None => match cx.vm.key_name(key) { Some(name) => named_node_map_get_named_item(cx, id, name), None => Value::Null },
        };
        if v == Value::Null { Ok(None) } else { seen(v, false, place(key).is_some()) }
    }
    fn keys(&self, vm: &mut Vm, _: ObjId, id: u64) -> Vec<Key> {
        let cx = &mut Cx::new(vm);
        let all = attrs(cx, id);
        let mut out = numbers(all.len());
        out.extend(all.iter().map(|at| cx.vm.key_for(&at.full_name())));
        out
    }
}

struct Tokens;
impl Answers for Tokens {
    fn get(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<Answer>> {
        let Some(n) = place(key) else { return Ok(None) };
        let cx = &mut Cx::new(vm);
        match set_of(cx, id).into_iter().nth(n) {
            Some(t) => { let v = cx.vm.text(t); seen(v, false, true) }
            None => Ok(None),
        }
    }
    fn keys(&self, vm: &mut Vm, _: ObjId, id: u64) -> Vec<Key> {
        let cx = &mut Cx::new(vm);
        numbers(set_of(cx, id).len())
    }
}

/// `data-some-name` is `dataset.someName`.
struct Data;
fn data_name(name: &str) -> Option<String> {
    let mut out = String::from("data-");
    let mut dash = false;
    for c in name.chars() {
        if dash && c.is_ascii_lowercase() {
            return None;
        }
        dash = c == '-';
        if c.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    Some(out)
}
fn script_name(attr: &str) -> Option<String> {
    let rest = attr.strip_prefix("data-").filter(|r| !r.bytes().any(|b| b.is_ascii_uppercase()))?;
    let mut out = String::new();
    let mut all = rest.chars().peekable();
    while let Some(c) = all.next() {
        match all.peek() {
            Some(n) if c == '-' && n.is_ascii_lowercase() => {
                out.push(n.to_ascii_uppercase());
                all.next();
            }
            _ => out.push(c),
        }
    }
    Some(out)
}
impl Answers for Data {
    fn get(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<Answer>> {
        let cx = &mut Cx::new(vm);
        let Some(name) = cx.vm.key_name(key).and_then(|n| data_name(&n)) else { return Ok(None) };
        let Some(known) = Atom::known(&name) else { return Ok(None) };
        match cx.attr(NodeId::from_number(id), known) {
            Some(t) => { let v = cx.vm.text(t); seen(v, true, true) }
            None => Ok(None),
        }
    }
    fn set(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key, v: Value) -> Res<Option<bool>> {
        let cx = &mut Cx::new(vm);
        let Some(own) = cx.vm.key_name(key) else { return Ok(None) };
        let Some(name) = data_name(&own) else { return cx.fail("SyntaxError", "a dash stands before a small letter") };
        if !super::node::is_attr_name(&name) {
            return cx.fail("InvalidCharacterError", "this is no name of an attribute");
        }
        let text = cx.text(v)?;
        let was = cx.react();
        cx.put_attr(NodeId::from_number(id), Atom::new(&name), &text);
        cx.reacted(was)?;
        Ok(Some(true))
    }
    fn delete(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<bool>> {
        let cx = &mut Cx::new(vm);
        let Some(name) = cx.vm.key_name(key).and_then(|n| data_name(&n)) else { return Ok(None) };
        let was = cx.react();
        cx.drop_attr(NodeId::from_number(id), Atom::new(&name));
        cx.reacted(was)?;
        Ok(Some(true))
    }
    fn keys(&self, vm: &mut Vm, _: ObjId, id: u64) -> Vec<Key> {
        let cx = &mut Cx::new(vm);
        let all: Vec<String> = attrs(cx, id).iter().filter_map(|at| script_name(at.name.as_str())).collect();
        all.iter().map(|n| cx.vm.key_for(n)).collect()
    }
    fn overrides(&self) -> bool {
        true
    }
}

struct Styles;
/// `backgroundColor` is `background-color`, and so are `cssFloat` and the names with a maker's letters.
pub fn style_name(name: &str) -> Option<String> {
    if name == "cssFloat" {
        return Some("float".into());
    }
    if name.contains('-') {
        return breener_css::computed::is_known(name).then(|| name.to_owned());
    }
    let mut out = String::new();
    if name.starts_with("webkit") || name.starts_with("moz") && name.chars().nth(3).is_some_and(char::is_uppercase) {
        out.push('-');
    }
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    breener_css::computed::is_known(&out).then_some(out)
}
impl Answers for Styles {
    fn get(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<Answer>> {
        let cx = &mut Cx::new(vm);
        if let Some(n) = place(key) {
            return match cx.style_names(id).get(n) {
                Some(t) => { let v = cx.vm.name(t); seen(v, false, true) }
                None => Ok(None),
            };
        }
        let Some(name) = cx.vm.key_name(key).and_then(|n| style_name(&n)) else { return Ok(None) };
        let text = cx.style_value(id, &name);
        let v = cx.vm.text(text);
        seen(v, true, true)
    }
    fn set(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key, v: Value) -> Res<Option<bool>> {
        let cx = &mut Cx::new(vm);
        let Some(name) = cx.vm.key_name(key).and_then(|n| style_name(&n)) else { return Ok(None) };
        let text = cx.text_or_empty(v)?;
        if matches!(cx.w.styled.borrow().get(id), Some(Styled::Computed(..))) {
            return cx.fail("NoModificationAllowedError", "what came out in the end cannot be written");
        }
        cx.set_style(id, &name, &text, false);
        Ok(Some(true))
    }
    fn keys(&self, vm: &mut Vm, _: ObjId, id: u64) -> Vec<Key> {
        let cx = &mut Cx::new(vm);
        numbers(cx.style_names(id).len())
    }
}

/// A form answers for its fields, and a list to choose from for its options.
struct Named;
impl Answers for Named {
    fn get(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key) -> Res<Option<Answer>> {
        let cx = &mut Cx::new(vm);
        let n = NodeId::from_number(id);
        let (is_form, is_select) = { let doc = cx.doc(); if doc.alive(n).is_none() { return Ok(None) } (doc.is(n, a::FORM), doc.is(n, a::SELECT)) };
        if let Some(at) = place(key) {
            let all = { let doc = cx.doc(); if is_form { cx.w.evaluate(&doc, &List::Fields(n)) } else if is_select { crate::world::options(&doc, n) } else { vec![] } };
            return match all.get(at) { Some(&n) => { let v = cx.wrap(n); seen(v, false, true) } None => Ok(None) };
        }
        if is_select {
            return Ok(None);
        }
        let Some(name) = cx.vm.key_name(key).filter(|n| !n.is_empty()) else { return Ok(None) };
        let found = {
            let doc = cx.doc();
            if is_form {
                let mut all = cx.w.evaluate(&doc, &List::Fields(n));
                if named(cx, &all, &name).is_empty() {
                    all = doc.all(n).filter(|&c| doc.is(c, a::IMG)).collect();
                }
                named(cx, &all, &name)
            } else {
                if Atom::known(&name).is_none() && !cx.w.has_name(&doc, &name) {
                    return Ok(None);
                }
                doc.all(n).filter(|&c| doc.el(c).is_some_and(|e| {
                    let by_name = e.attr(a::NAME) == Some(&name);
                    let by_id = e.attr(a::ID) == Some(&name);
                    match e.name {
                        a::IMG => by_name || by_id && e.attr(a::NAME).is_some_and(|n| !n.is_empty()),
                        a::FORM | a::EMBED | a::IFRAME => by_name,
                        a::OBJECT => by_name || by_id,
                        _ => false,
                    }
                })).collect()
            }
        };
        match found[..] {
            [] => Ok(None),
            [one] => { let v = cx.wrap(one); seen(v, false, false) }
            _ => { let v = if is_form { cx.list(List::Radio(n, name.into())) } else { cx.list(List::Same(found)) }; seen(v, false, false) }
        }
    }
    fn set(&self, vm: &mut Vm, _: ObjId, id: u64, key: Key, v: Value) -> Res<Option<bool>> {
        let Some(at) = place(key) else { return Ok(None) };
        let cx = &mut Cx::new(vm);
        let n = NodeId::from_number(id);
        if !cx.doc().is(n, a::SELECT) {
            return Ok(None);
        }
        let list = super::html::html_select_element_options(cx, n);
        match list.obj() {
            Some(o) => cx.vm.put(o, Key::Idx(at as u32), v).map(|()| Some(true)),
            None => Ok(None),
        }
    }
    fn keys(&self, vm: &mut Vm, _: ObjId, id: u64) -> Vec<Key> {
        let cx = &mut Cx::new(vm);
        let n = NodeId::from_number(id);
        let doc = cx.doc();
        if doc.is(n, a::SELECT) {
            return numbers(crate::world::options(&doc, n).len());
        }
        if doc.is(n, a::FORM) {
            return numbers(cx.w.evaluate(&doc, &List::Fields(n)).len());
        }
        vec![]
    }
}

/// An element with an ID is a variable of the page, unless there is another one with its name (HTML, section 7.2.2.3).
struct Globals;
impl Answers for Globals {
    fn get(&self, vm: &mut Vm, _: ObjId, _: u64, key: Key) -> Res<Option<Answer>> {
        let cx = &mut Cx::new(vm);
        if let Some(n) = place(key) {
            if n >= super::window::window_length(cx, ()) {
                return Ok(None);
            }
            let f = cx.w.stored(cx.vm, "frameAt");
            let v = cx.vm.call(f, Value::Undefined, &[crate::bind::number(n as f64)])?;
            return seen(v, false, false);
        }
        let Some(name) = cx.vm.key_name(key).filter(|n| !n.is_empty()) else { return Ok(None) };
        let found: Vec<NodeId> = {
            let doc = cx.doc();
            if !cx.w.has_name(&doc, &name) {
                return Ok(None);
            }
            doc.all(doc.root()).filter(|&n| doc.el(n).is_some_and(|e| {
                e.attr(a::ID) == Some(&name) || e.attr(a::NAME) == Some(&name) && matches!(e.name, a::EMBED | a::FORM | a::IMG | a::OBJECT | a::IFRAME)
            })).collect()
        };
        let frame = { let doc = cx.doc(); found.iter().copied().find(|&n| doc.is(n, a::IFRAME) && doc.el(n).is_some_and(|e| e.attr(a::NAME) == Some(&name))) };
        if let Some(n) = frame {
            let own = cx.wrap(n).obj();
            if let Some(o) = own {
                let v = cx.member(o.into(), "contentWindow")?;
                return seen(v, true, false);
            }
        }
        match found[..] {
            [] => Ok(None),
            [one] => { let v = cx.wrap(one); seen(v, true, false) }
            _ => { let v = cx.list(List::Same(found)); seen(v, true, false) }
        }
    }
    fn keys(&self, _: &mut Vm, _: ObjId, _: u64) -> Vec<Key> {
        vec![]
    }
}

pub fn answer(vm: &mut Vm) {
    vm.answer_for(class::LIST, Rc::new(Lists));
    vm.answer_for(class::ATTRS, Rc::new(Attrs));
    vm.answer_for(class::TOKENS, Rc::new(Tokens));
    vm.answer_for(class::DATASET, Rc::new(Data));
    vm.answer_for(class::STYLE, Rc::new(Styles));
    vm.answer_for(class::NAMED, Rc::new(Named));
    vm.answer_for(class::GLOBALS, Rc::new(Globals));
}
