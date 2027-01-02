//! Node and what comes from it, but for elements and documents (DOM, sections 4.4 to 4.13), and attributes.

use crate::bind::{class, slot, Cx};
use crate::events::Target;
use crate::glue::i;
use crate::ops::{byte_at, index, length, units};
use crate::ranges::{follows, Range};
use crate::world::{List, Loose};
use breener_dom::{a, Atom, Attr, AttrNs, Document, Kind, NodeId, Ns};
use bu_js::{Res, Value};

pub fn node_node_type(cx: &mut Cx, me: NodeId) -> u32 {
    match cx.doc().kind(me) {
        Kind::Element(_) => 1,
        Kind::Text(_) => if cx.w.is_cdata(me) { 4 } else { 3 },
        Kind::Instruction { .. } => 7,
        Kind::Comment(_) => 8,
        Kind::Document => 9,
        Kind::Doctype { .. } => 10,
        Kind::Fragment => 11,
    }
}
pub fn node_node_name(cx: &mut Cx, me: NodeId) -> String {
    if cx.doc().el(me).is_some() {
        return super::element::element_tag_name(cx, me);
    }
    match cx.doc().kind(me) {
        Kind::Text(_) => if cx.w.is_cdata(me) { "#cdata-section" } else { "#text" }.into(),
        Kind::Comment(_) => "#comment".into(),
        Kind::Document => "#document".into(),
        Kind::Fragment => "#document-fragment".into(),
        Kind::Doctype { name, .. } => name.to_string(),
        Kind::Instruction { target, .. } => target.to_string(),
        Kind::Element(_) => String::new(),
    }
}
pub fn node_base_uri(cx: &mut Cx, me: NodeId) -> String {
    cx.w.base_of(me).to_string()
}
pub fn node_is_connected(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().is_connected(me)
}
pub fn node_owner_document(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    (!matches!(doc.kind(me), Kind::Document)).then(|| doc.owner(me))
}
pub fn node_get_root_node(cx: &mut Cx, me: NodeId, options: Value) -> Res<NodeId> {
    let out = { let v = cx.member(options, "composed")?; cx.truth(v)? };
    let doc = cx.doc();
    Ok(if out { doc.outer_top(me) } else { doc.top(me) })
}
pub fn node_parent_node(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().parent(me)
}
pub fn node_parent_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    doc.parent(me).filter(|&p| doc.el(p).is_some())
}
pub fn node_has_child_nodes(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().first(me).is_some()
}
pub fn node_child_nodes(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::CHILD_NODES, List::ChildNodes(me))
}
pub fn node_first_child(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().first(me)
}
pub fn node_last_child(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().last(me)
}
pub fn node_previous_sibling(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().prev(me)
}
pub fn node_next_sibling(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().next(me)
}
pub fn node_node_value(cx: &mut Cx, me: NodeId) -> Option<String> {
    cx.doc().data(me).map(str::to_owned)
}
pub fn set_node_node_value(cx: &mut Cx, me: NodeId, v: Option<String>) {
    if cx.doc().data(me).is_some() {
        cx.set_data(me, v.as_deref().unwrap_or(""));
    }
}
pub fn node_text_content(cx: &mut Cx, me: NodeId) -> Option<String> {
    let doc = cx.doc();
    match doc.kind(me) {
        Kind::Document | Kind::Doctype { .. } => None,
        Kind::Element(_) | Kind::Fragment => Some(doc.text(me)),
        _ => doc.data(me).map(str::to_owned),
    }
}
pub fn set_node_text_content(cx: &mut Cx, me: NodeId, v: Option<String>) {
    let text = v.unwrap_or_default();
    let is_parent = matches!(cx.doc().kind(me), Kind::Element(_) | Kind::Fragment);
    if is_parent {
        cx.set_text(me, &text);
    } else if cx.doc().data(me).is_some() {
        cx.set_data(me, &text);
    }
}
pub fn node_normalize(cx: &mut Cx, me: NodeId) -> Res<()> {
    let texts: Vec<NodeId> = { let doc = cx.doc(); doc.all(me).skip(1).filter(|&n| matches!(doc.kind(n), Kind::Text(_))).collect() };
    for n in texts {
        if cx.doc().alive(n).is_none() || cx.doc().parent(n).is_none() || cx.w.is_cdata(n) {
            continue;
        }
        let len = length(&cx.doc(), n);
        if len == 0 {
            cx.remove(n);
            continue;
        }
        let mut rest = vec![];
        let mut text = String::new();
        {
            let doc = cx.doc();
            let mut at = doc.next(n);
            while let Some(s) = at.filter(|&s| matches!(doc.kind(s), Kind::Text(_)) && !cx.w.is_cdata(s)) {
                text += doc.data(s).unwrap_or("");
                rest.push(s);
                at = doc.next(s);
            }
        }
        if rest.is_empty() {
            continue;
        }
        cx.replace_data(n, len, 0, &text)?;
        // Ends of ranges in the texts that go are in the one that stays.
        let mut before = len;
        for s in rest {
            let (parent, at, own) = { let doc = cx.doc(); (doc.parent(s), index(&doc, s), length(&doc, s)) };
            for (_, r) in cx.w.ranges.borrow_mut().iter_mut().filter(|r| !r.1.still) {
                for e in [&mut r.start, &mut r.end] {
                    if e.0 == s {
                        *e = (n, e.1 + before);
                    } else if Some(e.0) == parent && e.1 == at {
                        *e = (n, before);
                    }
                }
            }
            before += own;
            cx.remove(s);
        }
    }
    Ok(())
}
pub fn node_clone_node(cx: &mut Cx, me: NodeId, deep: bool) -> Res<NodeId> {
    if cx.doc().shadow(me).is_some() {
        return cx.fail("NotSupportedError", "a shadow tree has no copy");
    }
    let owner = cx.doc().owner(me);
    Ok(cx.copy_node(me, deep, owner))
}
pub fn node_is_equal_node(cx: &mut Cx, me: NodeId, other: Option<NodeId>) -> bool {
    let doc = cx.doc();
    other.is_some_and(|o| is_equal(&doc, me, o))
}
fn is_equal(doc: &Document, x: NodeId, y: NodeId) -> bool {
    let mut left = vec![(x, y)];
    while let Some((x, y)) = left.pop() {
        let same = match (doc.kind(x), doc.kind(y)) {
            (Kind::Element(p), Kind::Element(q)) => {
                p.ns == q.ns && p.name == q.name && p.prefix == q.prefix && p.attrs.len() == q.attrs.len()
                    && p.attrs.iter().all(|m| q.attrs.iter().any(|n| m.ns == n.ns && m.name == n.name && m.value == n.value))
            }
            (p, q) => p == q,
        };
        let (c, d): (Vec<_>, Vec<_>) = (doc.children(x).collect(), doc.children(y).collect());
        if !same || c.len() != d.len() {
            return false;
        }
        left.extend(c.into_iter().zip(d));
    }
    true
}
pub fn node_is_same_node(_: &mut Cx, me: NodeId, other: Option<NodeId>) -> bool {
    other == Some(me)
}
pub fn node_compare_document_position(cx: &mut Cx, me: NodeId, other: NodeId) -> u32 {
    let doc = cx.doc();
    if me == other {
        return 0;
    }
    if doc.top(me) != doc.top(other) {
        return 1 | 32 | if other < me { 2 } else { 4 };
    }
    if doc.holds(other, me) {
        return 8 | 2;
    }
    if doc.holds(me, other) {
        return 16 | 4;
    }
    if follows(&doc, me, other) { 2 } else { 4 }
}
pub fn node_contains(cx: &mut Cx, me: NodeId, other: Option<NodeId>) -> bool {
    other.is_some_and(|o| cx.doc().holds(me, o))
}
/// The element at which looking for a name of a namespace begins.
fn space_from(doc: &Document, n: NodeId) -> Option<NodeId> {
    match doc.kind(n) {
        Kind::Element(_) => Some(n),
        Kind::Document => doc.children(n).find(|&c| doc.el(c).is_some()),
        Kind::Doctype { .. } | Kind::Fragment => None,
        _ => doc.parent(n).filter(|&p| doc.el(p).is_some()),
    }
}
fn space_of(doc: &Document, n: NodeId, prefix: Option<&str>) -> Option<String> {
    match prefix {
        Some("xml") => return Some("http://www.w3.org/XML/1998/namespace".into()),
        Some("xmlns") => return Some("http://www.w3.org/2000/xmlns/".into()),
        _ => {}
    }
    for n in std::iter::once(n).chain(doc.ancestors(n)) {
        let e = doc.el(n)?;
        if e.ns.url().is_some() && e.prefix.as_str() == prefix.unwrap_or("") {
            return e.ns.url().map(str::to_owned);
        }
        let found = e.attrs.iter().find(|at| at.ns == AttrNs::Xmlns && match prefix {
            Some(p) => at.prefix.as_str() == "xmlns" && at.name.as_str() == p,
            None => at.prefix == a::EMPTY && at.name.as_str() == "xmlns",
        });
        if let Some(at) = found {
            return Some(at.value.to_string()).filter(|v| !v.is_empty());
        }
    }
    None
}
pub fn node_lookup_prefix(cx: &mut Cx, me: NodeId, ns: Option<String>) -> Option<String> {
    let ns = ns.filter(|n| !n.is_empty())?;
    let doc = cx.doc();
    let from = space_from(&doc, me)?;
    for n in std::iter::once(from).chain(doc.ancestors(from)) {
        let e = doc.el(n)?;
        if e.ns.url() == Some(&*ns) && e.prefix != a::EMPTY {
            return Some(e.prefix.as_str().to_owned());
        }
        if let Some(at) = e.attrs.iter().find(|at| at.ns == AttrNs::Xmlns && at.prefix.as_str() == "xmlns" && *at.value == *ns) {
            return Some(at.name.as_str().to_owned());
        }
    }
    None
}
pub fn node_lookup_namespace_uri(cx: &mut Cx, me: NodeId, prefix: Option<String>) -> Option<String> {
    let doc = cx.doc();
    let from = space_from(&doc, me)?;
    space_of(&doc, from, prefix.as_deref().filter(|p| !p.is_empty()))
}
pub fn node_is_default_namespace(cx: &mut Cx, me: NodeId, ns: Option<String>) -> bool {
    let doc = cx.doc();
    space_from(&doc, me).and_then(|n| space_of(&doc, n, None)) == ns.filter(|n| !n.is_empty())
}
pub fn node_insert_before(cx: &mut Cx, me: NodeId, node: NodeId, child: Option<NodeId>) -> Res<NodeId> {
    cx.pre_insert(me, node, child)?;
    Ok(node)
}
pub fn node_append_child(cx: &mut Cx, me: NodeId, node: NodeId) -> Res<NodeId> {
    cx.pre_insert(me, node, None)?;
    Ok(node)
}
pub fn node_replace_child(cx: &mut Cx, me: NodeId, node: NodeId, child: NodeId) -> Res<NodeId> {
    cx.replace_child(me, node, child)?;
    Ok(child)
}
pub fn node_remove_child(cx: &mut Cx, me: NodeId, child: NodeId) -> Res<NodeId> {
    if cx.doc().parent(child) != Some(me) {
        return cx.fail("NotFoundError", "the node is no child of this one");
    }
    cx.remove(child);
    Ok(child)
}

// What a parent of elements has, and what a child has.

pub fn parent_node_children(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::CHILDREN, List::Children(me))
}
pub fn parent_node_first_element_child(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    let found = doc.children(me).find(|&c| doc.el(c).is_some());
    found
}
pub fn parent_node_last_element_child(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    std::iter::successors(doc.last(me), |&c| doc.prev(c)).find(|&c| doc.el(c).is_some())
}
pub fn parent_node_child_element_count(cx: &mut Cx, me: NodeId) -> usize {
    let doc = cx.doc();
    let n = doc.children(me).filter(|&c| doc.el(c).is_some()).count();
    n
}
pub fn parent_node_append(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let n = cx.nodes_from(&all, me)?;
    cx.pre_insert(me, n, None)
}
pub fn parent_node_prepend(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let n = cx.nodes_from(&all, me)?;
    let first = cx.doc().first(me);
    cx.pre_insert(me, n, first)
}
pub fn parent_node_replace_children(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let n = cx.nodes_from(&all, me)?;
    cx.may_insert(me, n, None, false)?;
    cx.replace_all(me, Some(n));
    Ok(())
}
pub fn parent_node_move_before(cx: &mut Cx, me: NodeId, node: NodeId, child: Option<NodeId>) -> Res<()> {
    cx.pre_insert(me, node, child)
}
pub fn parent_node_query_selector(cx: &mut Cx, me: NodeId, text: String) -> Res<Option<NodeId>> {
    let Some(list) = cx.w.selector(&text) else { return cx.bad_selector(&text) };
    Ok(cx.w.find(me, &list, true).first().copied())
}
pub fn parent_node_query_selector_all(cx: &mut Cx, me: NodeId, text: String) -> Res<List> {
    let Some(list) = cx.w.selector(&text) else { return cx.bad_selector(&text) };
    Ok(List::Fixed(cx.w.find(me, &list, false)))
}
pub fn non_element_parent_node_get_element_by_id(cx: &mut Cx, me: NodeId, id: String) -> Option<NodeId> {
    cx.w.by_id(me, &id)
}
pub fn child_node_remove(cx: &mut Cx, me: NodeId) {
    cx.remove(me);
}
/// The first neighbor on a side that is not among the arguments.
fn free_neighbor(cx: &Cx, me: NodeId, all: &[Value], back: bool) -> Option<NodeId> {
    let given: Vec<NodeId> = all.iter().filter_map(|v| cx.node_of(*v)).collect();
    let doc = cx.doc();
    let step = |n: &NodeId| if back { doc.prev(*n) } else { doc.next(*n) };
    std::iter::successors(step(&me), step).find(|n| !given.contains(n))
}
pub fn child_node_before(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let Some(parent) = cx.doc().parent(me) else { return Ok(()) };
    let prev = free_neighbor(cx, me, &all, true);
    let n = cx.nodes_from(&all, me)?;
    let at = { let doc = cx.doc(); prev.map_or_else(|| doc.first(parent), |p| doc.next(p)) };
    cx.pre_insert(parent, n, at)
}
pub fn child_node_after(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let Some(parent) = cx.doc().parent(me) else { return Ok(()) };
    let next = free_neighbor(cx, me, &all, false);
    let n = cx.nodes_from(&all, me)?;
    cx.pre_insert(parent, n, next)
}
pub fn child_node_replace_with(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    let Some(parent) = cx.doc().parent(me) else { return Ok(()) };
    let next = free_neighbor(cx, me, &all, false);
    let n = cx.nodes_from(&all, me)?;
    if cx.doc().parent(me) == Some(parent) {
        cx.replace_child(parent, n, me)
    } else {
        cx.pre_insert(parent, n, next)
    }
}
pub fn non_document_type_child_node_previous_element_sibling(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    std::iter::successors(doc.prev(me), |&c| doc.prev(c)).find(|&c| doc.el(c).is_some())
}
pub fn non_document_type_child_node_next_element_sibling(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    std::iter::successors(doc.next(me), |&c| doc.next(c)).find(|&c| doc.el(c).is_some())
}
pub fn slottable_assigned_slot(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    doc.slot_of(me).filter(|&s| doc.shadow(doc.top(s)).is_some_and(|s| s.open))
}

// Characters.

pub fn character_data_data(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().data(me).unwrap_or("").to_owned()
}
pub fn set_character_data_data(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_data(me, &v);
}
pub fn character_data_length(cx: &mut Cx, me: NodeId) -> usize {
    cx.doc().data(me).map_or(0, units)
}
pub fn character_data_substring_data(cx: &mut Cx, me: NodeId, offset: u32, count: u32) -> Res<String> {
    let text = character_data_data(cx, me);
    let all = units(&text);
    if offset as usize > all {
        return cx.fail("IndexSizeError", "the place is behind the end of the text");
    }
    let end = (offset as usize + count as usize).min(all);
    Ok(text[byte_at(&text, offset as usize)..byte_at(&text, end)].to_owned())
}
pub fn character_data_append_data(cx: &mut Cx, me: NodeId, v: String) -> Res<()> {
    let all = character_data_length(cx, me);
    cx.replace_data(me, all, 0, &v)
}
pub fn character_data_insert_data(cx: &mut Cx, me: NodeId, offset: u32, v: String) -> Res<()> {
    cx.replace_data(me, offset as usize, 0, &v)
}
pub fn character_data_delete_data(cx: &mut Cx, me: NodeId, offset: u32, count: u32) -> Res<()> {
    cx.replace_data(me, offset as usize, count as usize, "")
}
pub fn character_data_replace_data(cx: &mut Cx, me: NodeId, offset: u32, count: u32, v: String) -> Res<()> {
    cx.replace_data(me, offset as usize, count as usize, &v)
}
pub fn new_text(cx: &mut Cx, v: String) -> Res<NodeId> {
    let root = cx.doc().root();
    Ok(cx.new_node(Kind::Text(v), root))
}
pub fn new_comment(cx: &mut Cx, v: String) -> Res<NodeId> {
    let root = cx.doc().root();
    Ok(cx.new_node(Kind::Comment(v.into()), root))
}
pub fn new_document_fragment(cx: &mut Cx) -> Res<NodeId> {
    let root = cx.doc().root();
    Ok(cx.new_node(Kind::Fragment, root))
}
pub fn text_split_text(cx: &mut Cx, me: NodeId, offset: u32) -> Res<NodeId> {
    let text = character_data_data(cx, me);
    let (all, offset) = (units(&text), offset as usize);
    if offset > all {
        return cx.fail("IndexSizeError", "the place is behind the end of the text");
    }
    let new = cx.new_node(Kind::Text(text[byte_at(&text, offset)..].to_owned()), me);
    let parent = cx.doc().parent(me);
    if let Some(p) = parent {
        let next = cx.doc().next(me);
        cx.insert(p, new, next, true);
        let at = index(&cx.doc(), me);
        for (_, r) in cx.w.ranges.borrow_mut().iter_mut().filter(|r| !r.1.still) {
            for e in [&mut r.start, &mut r.end] {
                if e.0 == me && e.1 > offset {
                    *e = (new, e.1 - offset);
                } else if e.0 == p && e.1 == at + 1 {
                    e.1 += 1;
                }
            }
        }
    }
    cx.replace_data(me, offset, all - offset, "")?;
    Ok(new)
}
pub fn text_whole_text(cx: &mut Cx, me: NodeId) -> String {
    let doc = cx.doc();
    let is_text = |n: &NodeId| matches!(doc.kind(*n), Kind::Text(_));
    let first = std::iter::successors(Some(me), |&n| doc.prev(n).filter(is_text)).last().unwrap_or(me);
    std::iter::successors(Some(first), |&n| doc.next(n).filter(is_text)).filter_map(|n| doc.data(n)).collect()
}
pub fn processing_instruction_target(cx: &mut Cx, me: NodeId) -> String {
    node_node_name(cx, me)
}
pub fn document_type_name(cx: &mut Cx, me: NodeId) -> String {
    node_node_name(cx, me)
}
pub fn document_type_public_id(cx: &mut Cx, me: NodeId) -> String {
    match cx.doc().kind(me) { Kind::Doctype { public, .. } => public.to_string(), _ => String::new() }
}
pub fn document_type_system_id(cx: &mut Cx, me: NodeId) -> String {
    match cx.doc().kind(me) { Kind::Doctype { system, .. } => system.to_string(), _ => String::new() }
}

// Shadow trees.

pub fn shadow_root_mode(cx: &mut Cx, me: NodeId) -> &'static str {
    if cx.doc().shadow(me).is_some_and(|s| s.open) { "open" } else { "closed" }
}
pub fn shadow_root_host(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().shadow(me).map(|s| s.host)
}
pub fn shadow_root_delegates_focus(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().shadow(me).is_some_and(|s| s.delegates)
}
pub fn shadow_root_serializable(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().shadow(me).is_some_and(|s| s.serializable)
}
pub fn shadow_root_clonable(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().shadow(me).is_some_and(|s| s.clonable)
}
pub fn shadow_root_slot_assignment(cx: &mut Cx, me: NodeId) -> &'static str {
    if cx.doc().shadow(me).is_some_and(|s| s.manual) { "manual" } else { "named" }
}
pub fn shadow_root_inner_html(cx: &mut Cx, me: NodeId) -> String {
    super::element::element_inner_html(cx, me)
}
pub fn set_shadow_root_inner_html(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    super::element::set_element_inner_html(cx, me, v)
}
pub fn shadow_root_get_html(cx: &mut Cx, me: NodeId, o: Value) -> Res<String> {
    super::element::element_get_html(cx, me, o)
}
pub fn shadow_root_set_html_unsafe(cx: &mut Cx, me: NodeId, v: Value, o: Value) -> Res<()> {
    super::element::element_set_html_unsafe(cx, me, v, o)
}

// Attributes as objects.

impl Cx<'_> {
    /// The object of an attribute that an element has.
    pub fn attr_object(&mut self, n: NodeId, ns: AttrNs, name: Atom) -> Value {
        let known = self.w.attrs.borrow().iter().find(|(_, l)| l.node == Some(n) && l.attr.ns == ns && l.attr.name == name).map(|(id, _)| id);
        if let Some(o) = known.and_then(|id| self.vm.outside(class::ATTR, id)) {
            return o.into();
        }
        let Some(attr) = self.doc().el(n).and_then(|e| e.attrs.iter().find(|at| at.ns == ns && at.name == name)).cloned() else { return Value::Null };
        self.new_attr(Some(n), attr)
    }
    pub fn new_attr(&mut self, node: Option<NodeId>, attr: Attr) -> Value {
        let id = self.w.attrs.borrow_mut().add(Loose { node, attr });
        let proto = self.proto(i::ATTR);
        let o = self.vm.new_outside(class::ATTR, id, proto);
        if let Some(n) = node {
            // Its element stays while it is there.
            let own = self.wrap(n);
            self.vm.hold_in(o, slot::SHEET, own);
        }
        o.into()
    }
    fn loose(&self, id: u64) -> Loose {
        let mut own = self.w.attrs.borrow().get(id).cloned().unwrap_or(Loose { node: None, attr: Attr::plain(a::EMPTY, "") });
        if let Some(n) = own.node {
            let doc = self.doc();
            if let Some(at) = doc.el(n).and_then(|e| e.attrs.iter().find(|at| at.ns == own.attr.ns && at.name == own.attr.name)) {
                own.attr = at.clone();
            }
        }
        own
    }
    /// Give an element an attribute that is an object already.
    pub fn take_attr(&mut self, n: NodeId, id: u64) -> Res {
        let own = self.loose(id);
        if own.node.is_some_and(|m| m != n) {
            return self.fail("InUseAttributeError", "another element has this attribute");
        }
        let (ns, name) = (own.attr.ns, own.attr.name);
        if own.node == Some(n) {
            return Ok(self.attr_object(n, ns, name));
        }
        let old = self.attr_object(n, ns, name);
        if let Some((_, old)) = self.vm.name_of(old) {
            let text = self.loose(old).attr;
            if let Some(l) = self.w.attrs.borrow_mut().get_mut(old) {
                (l.node, l.attr) = (None, text);
            }
        }
        if let Some(l) = self.w.attrs.borrow_mut().get_mut(id) {
            l.node = Some(n);
        }
        self.put(n, own.attr);
        if let Some(o) = self.vm.outside(class::ATTR, id) {
            let own = self.wrap(n);
            self.vm.hold_in(o, slot::SHEET, own);
        }
        Ok(old)
    }
    pub fn bad_selector<T>(&mut self, text: &str) -> Res<T> {
        self.fail("SyntaxError", &format!("{text:?} is no selector"))
    }
    /// A list that an element always gives back as the same object.
    pub fn kept_list(&mut self, n: NodeId, place: usize, list: List) -> Value {
        self.same(n, place, |cx| {
            let v = cx.list(list);
            v.obj().unwrap_or_else(|| cx.vm.new_object())
        })
    }
}
pub fn attr_namespace_uri(cx: &mut Cx, me: u64) -> Option<&'static str> {
    cx.loose(me).attr.ns.url()
}
pub fn attr_prefix(cx: &mut Cx, me: u64) -> Option<String> {
    Some(cx.loose(me).attr.prefix.as_str().to_owned()).filter(|p| !p.is_empty())
}
pub fn attr_local_name(cx: &mut Cx, me: u64) -> String {
    cx.loose(me).attr.name.as_str().to_owned()
}
pub fn attr_name(cx: &mut Cx, me: u64) -> String {
    cx.loose(me).attr.full_name()
}
pub fn attr_value(cx: &mut Cx, me: u64) -> String {
    cx.loose(me).attr.value.to_string()
}
pub fn set_attr_value(cx: &mut Cx, me: u64, v: String) {
    let own = cx.loose(me);
    match own.node {
        Some(n) => cx.put(n, Attr { value: v.into(), ..own.attr }),
        None => if let Some(l) = cx.w.attrs.borrow_mut().get_mut(me) { l.attr.value = v.into() },
    }
}
pub fn attr_owner_element(cx: &mut Cx, me: u64) -> Option<NodeId> {
    cx.loose(me).node
}
pub fn attr_specified(_: &mut Cx, _: u64) -> bool {
    true
}

/// Whether a name can be that of an element, as createElement takes one (DOM, section 1.4).
pub fn is_element_name(name: &str) -> bool {
    let Some(first) = name.chars().next() else { return false };
    if first.is_ascii_alphabetic() {
        return !name.contains(['\0', '/', '>', '\t', '\n', '\x0c', '\r', ' ']);
    }
    (matches!(first, ':' | '_') || first >= '\u{80}') && name.chars().skip(1).all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '_') || c >= '\u{80}')
}
pub fn is_attr_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\0', '/', '=', '>', '\t', '\n', '\x0c', '\r', ' '])
}
/// Take a name with its namespace apart (validate and extract).
pub fn split_name(cx: &mut Cx, ns: Option<&str>, name: &str, attr: bool) -> Res<(String, String)> {
    let (prefix, local) = name.split_once(':').unwrap_or(("", name));
    let fits = if attr { is_attr_name(local) } else { is_element_name(local) };
    if !fits || name.starts_with(':') || prefix.contains(['\0', '/', '>', '\t', '\n', '\x0c', '\r', ' ']) {
        return cx.fail("InvalidCharacterError", &format!("{name:?} is no name"));
    }
    let xmlns = ns == Some("http://www.w3.org/2000/xmlns/");
    if !prefix.is_empty() && ns.is_none() || prefix == "xml" && ns != Some("http://www.w3.org/XML/1998/namespace") || (name == "xmlns" || prefix == "xmlns") != xmlns {
        return cx.fail("NamespaceError", "the prefix does not go with the namespace");
    }
    Ok((prefix.to_owned(), local.to_owned()))
}
/// For a part that has to know where an event goes.
pub fn as_target(n: NodeId) -> Target {
    Target::Node(n)
}

// Ranges.

pub fn new_range(cx: &mut Cx) -> Res<(u16, u64)> {
    let root = cx.doc().root();
    Ok((class::RANGE, cx.w.ranges.borrow_mut().add(Range { start: (root, 0), end: (root, 0), still: false })))
}
pub fn new_static_range(cx: &mut Cx, init: Value) -> Res<(u16, u64)> {
    let mut all = vec![];
    for (n, o) in [("startContainer", "startOffset"), ("endContainer", "endOffset")] {
        let v = cx.member(init, n)?;
        let Some(n) = cx.node_of(v) else { return cx.type_error("a range needs its two nodes") };
        if matches!(cx.doc().kind(n), Kind::Doctype { .. }) {
            return cx.fail("InvalidNodeTypeError", "a range does not go there");
        }
        let v = cx.member(init, o)?;
        all.push((n, cx.whole::<u32>(v)? as usize));
    }
    Ok((class::RANGE, cx.w.ranges.borrow_mut().add(Range { start: all[0], end: all[1], still: true })))
}
impl Cx<'_> {
    pub fn range_object(&mut self, r: Range) -> Value {
        let id = self.w.ranges.borrow_mut().add(r);
        let proto = self.proto(if r.still { i::STATIC_RANGE } else { i::RANGE });
        self.vm.new_outside(class::RANGE, id, proto).into()
    }
    fn parent_end(&mut self, n: NodeId, behind: bool) -> Res<(NodeId, usize)> {
        let at = { let doc = self.doc(); doc.parent(n).map(|p| (p, index(&doc, n) + usize::from(behind))) };
        match at {
            Some(e) => Ok(e),
            None => self.fail("InvalidNodeTypeError", "the node has no parent"),
        }
    }
}
pub fn node_range_start_container(cx: &mut Cx, me: u64) -> NodeId {
    cx.range(me).start.0
}
pub fn abstract_range_start_offset(cx: &mut Cx, me: u64) -> usize {
    cx.range(me).start.1
}
pub fn node_range_end_container(cx: &mut Cx, me: u64) -> NodeId {
    cx.range(me).end.0
}
pub fn abstract_range_end_offset(cx: &mut Cx, me: u64) -> usize {
    cx.range(me).end.1
}
pub fn abstract_range_collapsed(cx: &mut Cx, me: u64) -> bool {
    cx.range(me).is_empty()
}
pub fn range_common_ancestor_container(cx: &mut Cx, me: u64) -> NodeId {
    let r = cx.range(me);
    let doc = cx.doc();
    r.common(&doc)
}
pub fn range_set_start(cx: &mut Cx, me: u64, n: NodeId, offset: u32) -> Res<()> {
    cx.check_end((n, offset as usize))?;
    cx.set_range(me, Some((n, offset as usize)), None);
    Ok(())
}
pub fn range_set_end(cx: &mut Cx, me: u64, n: NodeId, offset: u32) -> Res<()> {
    cx.check_end((n, offset as usize))?;
    cx.set_range(me, None, Some((n, offset as usize)));
    Ok(())
}
pub fn range_set_start_before(cx: &mut Cx, me: u64, n: NodeId) -> Res<()> {
    let e = cx.parent_end(n, false)?;
    cx.set_range(me, Some(e), None);
    Ok(())
}
pub fn range_set_start_after(cx: &mut Cx, me: u64, n: NodeId) -> Res<()> {
    let e = cx.parent_end(n, true)?;
    cx.set_range(me, Some(e), None);
    Ok(())
}
pub fn range_set_end_before(cx: &mut Cx, me: u64, n: NodeId) -> Res<()> {
    let e = cx.parent_end(n, false)?;
    cx.set_range(me, None, Some(e));
    Ok(())
}
pub fn range_set_end_after(cx: &mut Cx, me: u64, n: NodeId) -> Res<()> {
    let e = cx.parent_end(n, true)?;
    cx.set_range(me, None, Some(e));
    Ok(())
}
pub fn range_collapse(cx: &mut Cx, me: u64, to_start: bool) {
    let r = cx.range(me);
    let e = if to_start { r.start } else { r.end };
    cx.set_range(me, Some(e), Some(e));
}
pub fn range_select_node(cx: &mut Cx, me: u64, n: NodeId) -> Res<()> {
    let (s, e) = (cx.parent_end(n, false)?, cx.parent_end(n, true)?);
    cx.set_range(me, Some(s), Some(e));
    Ok(())
}
pub fn range_select_node_contents(cx: &mut Cx, me: u64, n: NodeId) -> Res<()> {
    if matches!(cx.doc().kind(n), Kind::Doctype { .. }) {
        return cx.fail("InvalidNodeTypeError", "a doctype has no contents");
    }
    let len = length(&cx.doc(), n);
    cx.set_range(me, Some((n, 0)), Some((n, len)));
    Ok(())
}
pub fn range_compare_boundary_points(cx: &mut Cx, me: u64, how: u16, other: u64) -> Res<i32> {
    let (own, other) = (cx.range(me), cx.range(other));
    if how > 3 {
        return cx.fail("NotSupportedError", "there is no such way to compare");
    }
    let (x, y) = match how {
        0 => (own.start, other.start),
        1 => (own.end, other.start),
        2 => (own.end, other.end),
        _ => (own.start, other.end),
    };
    if cx.doc().top(x.0) != cx.doc().top(y.0) {
        return cx.fail("WrongDocumentError", "the ranges are in two trees");
    }
    let doc = cx.doc();
    Ok(crate::ranges::compare(&doc, x, y) as i32)
}
pub fn range_delete_contents(cx: &mut Cx, me: u64) -> Res<()> {
    range_extract_contents(cx, me).map(|_| ())
}
pub fn range_extract_contents(cx: &mut Cx, me: u64) -> Res<NodeId> {
    let r = cx.range(me);
    let to = cx.after_taking(r);
    let out = cx.contents(r, true)?;
    cx.set_range(me, Some(to), Some(to));
    Ok(out)
}
pub fn range_clone_contents(cx: &mut Cx, me: u64) -> Res<NodeId> {
    let r = cx.range(me);
    cx.contents(r, false)
}
pub fn range_insert_node(cx: &mut Cx, me: u64, node: NodeId) -> Res<()> {
    let r = cx.range(me);
    let (n, offset) = r.start;
    let (bad, is_text) = {
        let doc = cx.doc();
        let text = matches!(doc.kind(n), Kind::Text(_));
        (matches!(doc.kind(n), Kind::Comment(_) | Kind::Instruction { .. }) || text && doc.parent(n).is_none() || n == node, text)
    };
    if bad {
        return cx.fail("HierarchyRequestError", "nothing can be put there");
    }
    let mut before = if is_text { Some(n) } else { let doc = cx.doc(); let c = doc.children(n).nth(offset); c };
    let parent = before.and_then(|b| cx.doc().parent(b)).unwrap_or(n);
    cx.may_insert(parent, node, before, false)?;
    if is_text {
        before = Some(text_split_text(cx, n, offset as u32)?);
    }
    if before == Some(node) {
        before = cx.doc().next(node);
    }
    if cx.doc().parent(node).is_some() {
        cx.remove(node);
    }
    let at = { let doc = cx.doc(); before.map_or_else(|| length(&doc, parent), |b| index(&doc, b)) };
    let count = { let doc = cx.doc(); if matches!(doc.kind(node), Kind::Fragment) { length(&doc, node) } else { 1 } };
    cx.pre_insert(parent, node, before)?;
    if cx.range(me).is_empty() {
        cx.set_range(me, None, Some((parent, at + count)));
    }
    Ok(())
}
pub fn range_surround_contents(cx: &mut Cx, me: u64, node: NodeId) -> Res<()> {
    let r = cx.range(me);
    let (half, bad) = {
        let doc = cx.doc();
        let common = r.common(&doc);
        // No node but a text may be in the range only in part.
        let up = |n: NodeId| std::iter::once(n).chain(doc.ancestors(n)).take_while(|&p| p != common).find(|&p| !matches!(doc.kind(p), Kind::Text(_)));
        (up(r.start.0) != up(r.end.0), matches!(doc.kind(node), Kind::Document | Kind::Doctype { .. } | Kind::Fragment))
    };
    if half {
        return cx.fail("InvalidStateError", "the range has a part of a node");
    }
    if bad {
        return cx.fail("InvalidNodeTypeError", "such a node goes around nothing");
    }
    let all = range_extract_contents(cx, me)?;
    if cx.doc().first(node).is_some() {
        cx.replace_all(node, None);
    }
    range_insert_node(cx, me, node)?;
    cx.pre_insert(node, all, None)?;
    range_select_node(cx, me, node)
}
pub fn range_clone_range(cx: &mut Cx, me: u64) -> Value {
    let r = cx.range(me);
    cx.range_object(Range { still: false, ..r })
}
pub fn range_detach(_: &mut Cx, _: u64) {}
pub fn range_compare_point(cx: &mut Cx, me: u64, n: NodeId, offset: u32) -> Res<i32> {
    let r = cx.range(me);
    if cx.doc().top(n) != cx.doc().top(r.start.0) {
        return cx.fail("WrongDocumentError", "the place is in another tree");
    }
    cx.check_end((n, offset as usize))?;
    let doc = cx.doc();
    let at = (n, offset as usize);
    Ok(if crate::ranges::compare(&doc, at, r.start).is_lt() { -1 } else if crate::ranges::compare(&doc, at, r.end).is_gt() { 1 } else { 0 })
}
pub fn range_is_point_in_range(cx: &mut Cx, me: u64, n: NodeId, offset: u32) -> Res<bool> {
    let r = cx.range(me);
    if cx.doc().top(n) != cx.doc().top(r.start.0) {
        return Ok(false);
    }
    range_compare_point(cx, me, n, offset).map(|c| c == 0)
}
pub fn range_intersects_node(cx: &mut Cx, me: u64, n: NodeId) -> bool {
    let r = cx.range(me);
    let doc = cx.doc();
    if doc.top(n) != doc.top(r.start.0) {
        return false;
    }
    let Some(p) = doc.parent(n) else { return true };
    let at = index(&doc, n);
    crate::ranges::compare(&doc, (p, at), r.end).is_lt() && crate::ranges::compare(&doc, (p, at + 1), r.start).is_gt()
}
pub fn range_to_string(cx: &mut Cx, me: u64) -> String {
    let r = cx.range(me);
    let doc = cx.doc();
    let cut = |n: NodeId, from: usize, to: Option<usize>| {
        let t = doc.data(n).unwrap_or("");
        t[byte_at(t, from)..to.map_or(t.len(), |u| byte_at(t, u))].to_owned()
    };
    let is_text = |n: NodeId| matches!(doc.kind(n), Kind::Text(_));
    if r.start.0 == r.end.0 && is_text(r.start.0) {
        return cut(r.start.0, r.start.1, Some(r.end.1));
    }
    let mut out = if is_text(r.start.0) { cut(r.start.0, r.start.1, None) } else { String::new() };
    let common = r.common(&doc);
    for n in doc.all(common).filter(|&n| is_text(n) && n != r.start.0 && n != r.end.0) {
        if crate::ranges::compare(&doc, (n, 0), r.start).is_gt() && crate::ranges::compare(&doc, (n, length(&doc, n)), r.end).is_lt() {
            out += doc.data(n).unwrap_or("");
        }
    }
    if is_text(r.end.0) {
        out += &cut(r.end.0, 0, Some(r.end.1));
    }
    out
}
/// The places of all that a range has, for the two functions that say them.
pub fn range_places(cx: &mut Cx, r: Range) -> Vec<[f32; 4]> {
    let Some(show) = cx.w.show() else { return vec![] };
    let mut out = vec![];
    let all: Vec<(NodeId, usize, usize)> = {
        let doc = cx.doc();
        let common = r.common(&doc);
        doc.all(common).filter(|&n| {
            let (from, to) = ((n, 0), (n, length(&doc, n)));
            crate::ranges::compare(&doc, to, r.start).is_ge() && crate::ranges::compare(&doc, from, r.end).is_le()
        }).filter_map(|n| match doc.data(n) {
            Some(t) if matches!(doc.kind(n), Kind::Text(_)) => {
                let from = if n == r.start.0 { byte_at(t, r.start.1) } else { 0 };
                let to = if n == r.end.0 { byte_at(t, r.end.1) } else { t.len() };
                Some((n, from, to))
            }
            _ => {
                let p = doc.parent(n)?;
                let at = index(&doc, n);
                let inside = crate::ranges::compare(&doc, (p, at), r.start).is_ge() && crate::ranges::compare(&doc, (p, at + 1), r.end).is_le();
                (doc.el(n).is_some() && inside).then_some((n, usize::MAX, 0))
            }
        }).collect()
    };
    for (n, from, to) in all {
        out.extend(if from == usize::MAX { show.boxes(n) } else { show.text_boxes(n, from, to) });
    }
    let (x, y) = show.scroll();
    out.iter_mut().for_each(|b| (b[0], b[1]) = (b[0] - x, b[1] - y));
    out
}
pub fn range_get_client_rects(cx: &mut Cx, me: u64) -> Res {
    let r = cx.range(me);
    let all = range_places(cx, r);
    cx.rects(&all)
}
pub fn range_get_bounding_client_rect(cx: &mut Cx, me: u64) -> Res {
    let r = cx.range(me);
    let all = range_places(cx, r);
    cx.rect(super::element::around(&all))
}
pub fn range_create_contextual_fragment(cx: &mut Cx, me: u64, v: Value) -> Res<NodeId> {
    let text = cx.trusted(v)?;
    let n = cx.range(me).start.0;
    let at = {
        let doc = cx.doc();
        let e = if doc.el(n).is_some() { Some(n) } else { doc.parent(n).filter(|&p| doc.el(p).is_some()) };
        e.filter(|&e| !(doc.is(e, a::HTML) && doc.el(e).is_some_and(|e| e.ns == Ns::Html)))
    };
    let top = cx.parse_fragment(&text, at, n)?;
    // Unlike those of innerHTML, these scripts run once they are in the page.
    let scripts: Vec<NodeId> = { let doc = cx.doc(); doc.all(top).filter(|&n| doc.is(n, a::SCRIPT)).collect() };
    for s in scripts {
        cx.w.scripts.borrow_mut().unstart(s);
    }
    Ok(top)
}
pub fn shadow_root_element_from_point(cx: &mut Cx, me: NodeId, x: f64, y: f64) -> Option<NodeId> {
    super::document::document_element_from_point(cx, me, x, y)
}
pub fn shadow_root_elements_from_point(cx: &mut Cx, me: NodeId, x: f64, y: f64) -> Vec<Value> {
    super::document::document_elements_from_point(cx, me, x, y)
}
