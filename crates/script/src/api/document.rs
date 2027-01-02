//! Document, and what makes documents (DOM, sections 4.5 and 4.5.1; HTML, section 3.1).

use super::node::{is_element_name, split_name};
use crate::bind::{class, slot, Cx};
use crate::glue::i;
use crate::ranges::Range;
use crate::world::{Info, Kinds, List};
use breener_dom::{a, Atom, Attr, AttrNs, Document, Kind, NodeId, Ns, Quirks};
use breener_url::Url;
use bu_js::{Res, Value};

pub fn new_document(cx: &mut Cx) -> Res<(u16, u64)> {
    let n = cx.make_document(false, "application/xml");
    cx.name_blank(n);
    Ok((class::NAMED, n.number()))
}
impl Cx<'_> {
    pub fn make_document(&mut self, html: bool, kind: &str) -> NodeId {
        let n = { let mut doc = self.w.doc.borrow_mut(); let n = doc.create(Kind::Document); doc.adopt(n, n); n };
        let url = self.w.url();
        self.w.infos.borrow_mut().insert(n, Info { url, html, kind: kind.into(), quirks: Quirks::No });
        self.w.loose.borrow_mut().insert(n);
        n
    }
    /// A document that no address stands for.
    fn name_blank(&mut self, n: NodeId) {
        if let (Some(i), Some(u)) = (self.w.infos.borrow_mut().get_mut(&n), Url::parse("about:blank")) {
            i.url = u;
        }
    }
    /// A document of a text, for DOMParser and for what a request gets.
    pub fn read_document(&mut self, text: &str, kind: &str) -> NodeId {
        let n = self.make_document(kind == "text/html", kind);
        let from = if kind == "text/html" {
            breener_html::parse(text)
        } else {
            let (doc, bad) = breener_html::xml::parse(text);
            let has = doc.children(doc.root()).any(|n| doc.el(n).is_some());
            if bad.is_some() || !has {
                let mut doc = Document::new();
                let root = doc.root();
                let e = doc.element(Ns::of("http://www.mozilla.org/newlayout/xml/parsererror.xml"), Atom::new("parsererror"), vec![]);
                doc.append(root, e);
                doc.insert_text(e, "This is no XML", None);
                doc
            } else {
                doc
            }
        };
        let quirks = from.quirks;
        self.w.doc.borrow_mut().import(&from, from.root(), n);
        if let Some(i) = self.w.infos.borrow_mut().get_mut(&n) {
            i.quirks = quirks;
        }
        self.note_templates(n);
        let w = self.w.clone();
        let doc = w.doc.borrow();
        let mut s = w.scripts.borrow_mut();
        for s2 in doc.all(n).filter(|&n| doc.is(n, a::SCRIPT)).collect::<Vec<_>>() {
            s.start(s2);
        }
        n
    }
    fn child(&self, me: NodeId, f: impl Fn(&Kind) -> bool) -> Option<NodeId> {
        let doc = self.doc();
        let found = doc.children(me).find(|&n| f(doc.kind(n)));
        found
    }
    fn is_page(&self, me: NodeId) -> bool {
        me == self.doc().root()
    }
}
pub fn document_implementation(cx: &mut Cx, me: NodeId) -> Value {
    let proto = cx.proto(i::DOM_IMPLEMENTATION);
    cx.same(me, slot::STYLE, |cx| cx.vm.new_outside(class::IMPLEMENTATION, me.number(), proto))
}
pub fn dom_implementation_has_feature(_: &mut Cx, _: u64) -> bool {
    true
}
pub fn dom_implementation_create_document_type(cx: &mut Cx, me: u64, name: String, public: String, system: String) -> Res<NodeId> {
    if name.contains(['\0', '>', '\t', '\n', '\x0c', '\r', ' ']) {
        return cx.fail("InvalidCharacterError", "this is no name");
    }
    let doc = NodeId::from_number(me);
    Ok(cx.new_node(Kind::Doctype { name: name.into(), public: public.into(), system: system.into() }, doc))
}
pub fn dom_implementation_create_document(cx: &mut Cx, _: u64, ns: Option<String>, name: String, doctype: Option<NodeId>) -> Res<NodeId> {
    let kind = match ns.as_deref() {
        Some("http://www.w3.org/1999/xhtml") => "application/xhtml+xml",
        Some("http://www.w3.org/2000/svg") => "image/svg+xml",
        _ => "application/xml",
    };
    let n = cx.make_document(false, kind);
    cx.name_blank(n);
    if let Some(t) = doctype {
        cx.pre_insert(n, t, None)?;
    }
    if !name.is_empty() {
        let e = document_create_element_ns(cx, n, ns, name, Value::Undefined)?;
        cx.pre_insert(n, e, None)?;
    }
    Ok(n)
}
pub fn dom_implementation_create_html_document(cx: &mut Cx, _: u64, title: Option<String>) -> Res<NodeId> {
    let text = format!("<!DOCTYPE html><html><head>{}</head><body></body></html>", if title.is_some() { "<title></title>" } else { "" });
    let n = cx.read_document(&text, "text/html");
    cx.name_blank(n);
    if let Some(t) = title.filter(|t| !t.is_empty()) {
        let at = { let doc = cx.doc(); let found = doc.all(n).find(|&e| doc.is(e, a::TITLE)); found };
        if let Some(e) = at {
            cx.set_text(e, &t);
        }
    }
    Ok(n)
}
pub fn document_url(cx: &mut Cx, me: NodeId) -> String {
    cx.w.info(me).url.to_string()
}
pub fn document_document_uri(cx: &mut Cx, me: NodeId) -> String {
    document_url(cx, me)
}
pub fn document_compat_mode(cx: &mut Cx, me: NodeId) -> &'static str {
    let quirks = if cx.is_page(me) { cx.doc().quirks } else { cx.w.info(me).quirks };
    if quirks == Quirks::Yes { "BackCompat" } else { "CSS1Compat" }
}
pub fn document_character_set(cx: &mut Cx, me: NodeId) -> &'static str {
    if cx.is_page(me) { cx.w.encoding.get() } else { "UTF-8" }
}
pub fn document_charset(cx: &mut Cx, me: NodeId) -> &'static str {
    document_character_set(cx, me)
}
pub fn document_input_encoding(cx: &mut Cx, me: NodeId) -> &'static str {
    document_character_set(cx, me)
}
pub fn document_content_type(cx: &mut Cx, me: NodeId) -> String {
    cx.w.info(me).kind.to_string()
}
pub fn document_doctype(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.child(me, |k| matches!(k, Kind::Doctype { .. }))
}
pub fn document_document_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.child(me, |k| matches!(k, Kind::Element(_)))
}
pub fn document_scrolling_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    if document_compat_mode(cx, me) == "BackCompat" { document_body(cx, me) } else { document_document_element(cx, me) }
}
pub fn document_get_elements_by_tag_name(cx: &mut Cx, me: NodeId, name: String) -> List {
    super::element::element_get_elements_by_tag_name(cx, me, name)
}
pub fn document_get_elements_by_tag_name_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String) -> List {
    super::element::element_get_elements_by_tag_name_ns(cx, me, ns, name)
}
pub fn document_get_elements_by_class_name(cx: &mut Cx, me: NodeId, names: String) -> List {
    super::element::element_get_elements_by_class_name(cx, me, names)
}
pub fn document_get_elements_by_name(_: &mut Cx, me: NodeId, name: String) -> List {
    List::Named(me, name.into())
}
/// What `{is: name}` says.
fn is_option(cx: &mut Cx, options: Value) -> Res<Option<String>> {
    let v = cx.member(options, "is")?;
    if v.is_undefined() { Ok(None) } else { cx.text(v).map(Some) }
}
pub fn document_create_element(cx: &mut Cx, me: NodeId, name: String, options: Value) -> Res<NodeId> {
    if !is_element_name(&name) {
        return cx.fail("InvalidCharacterError", &format!("{name:?} is no name of an element"));
    }
    let is = is_option(cx, options)?;
    let info = cx.w.info(me);
    let name = if info.html { name.to_ascii_lowercase() } else { name };
    let ns = if info.html || &*info.kind == "application/xhtml+xml" { Ns::Html } else { Ns::of("") };
    let n = cx.make_element(ns, a::EMPTY, Atom::new(&name), me, is.as_deref(), true);
    if name == "script" {
        cx.w.scripts.borrow_mut().by_script.insert(n);
    }
    Ok(n)
}
pub fn document_create_element_ns(cx: &mut Cx, me: NodeId, ns: Option<String>, name: String, options: Value) -> Res<NodeId> {
    let ns = ns.filter(|n| !n.is_empty());
    let (prefix, local) = split_name(cx, ns.as_deref(), &name, false)?;
    let is = is_option(cx, options)?;
    let n = cx.make_element(Ns::of(ns.as_deref().unwrap_or("")), Atom::new(&prefix), Atom::new(&local), me, is.as_deref(), true);
    if local == "script" {
        cx.w.scripts.borrow_mut().by_script.insert(n);
    }
    Ok(n)
}
pub fn document_create_document_fragment(cx: &mut Cx, me: NodeId) -> NodeId {
    cx.new_node(Kind::Fragment, me)
}
pub fn document_create_text_node(cx: &mut Cx, me: NodeId, text: String) -> NodeId {
    cx.new_node(Kind::Text(text), me)
}
pub fn document_create_comment(cx: &mut Cx, me: NodeId, text: String) -> NodeId {
    cx.new_node(Kind::Comment(text.into()), me)
}
pub fn document_create_cdata_section(cx: &mut Cx, me: NodeId, text: String) -> Res<NodeId> {
    if cx.w.is_html(me) {
        return cx.fail("NotSupportedError", "HTML has no such thing");
    }
    if text.contains("]]>") {
        return cx.fail("InvalidCharacterError", "the text has its own end in it");
    }
    let n = cx.new_node(Kind::Text(text), me);
    cx.w.cdata.borrow_mut().insert(n);
    Ok(n)
}
pub fn document_create_processing_instruction(cx: &mut Cx, me: NodeId, target: String, data: String) -> Res<NodeId> {
    let good = target.chars().next().is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | ':') || c >= '\u{c0}')
        && target.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '-' | '.' | '\u{b7}') || c >= '\u{c0}' && c != '\u{d7}' && c != '\u{f7}');
    if !good || data.contains("?>") {
        return cx.fail("InvalidCharacterError", "this is no instruction");
    }
    Ok(cx.new_node(Kind::Instruction { target: target.into(), data: data.into() }, me))
}
pub fn document_import_node(cx: &mut Cx, me: NodeId, n: NodeId, options: Value) -> Res<NodeId> {
    if matches!(cx.doc().kind(n), Kind::Document) || cx.doc().shadow(n).is_some() {
        return cx.fail("NotSupportedError", "such a node has no copy here");
    }
    let deep = if options.is_object() { let v = cx.member(options, "selfOnly")?; !cx.truth(v)? } else { cx.truth(options)? };
    Ok(cx.copy_node(n, deep, me))
}
pub fn document_adopt_node(cx: &mut Cx, me: NodeId, n: NodeId) -> Res<NodeId> {
    if matches!(cx.doc().kind(n), Kind::Document) {
        return cx.fail("NotSupportedError", "a document belongs to nobody");
    }
    if cx.doc().shadow(n).is_some() {
        return cx.fail("HierarchyRequestError", "a shadow tree stays where it is");
    }
    if cx.doc().parent(n).is_some() {
        cx.remove(n);
    }
    let was = cx.doc().owner(n);
    if was != me {
        cx.w.doc.borrow_mut().adopt(n, me);
        if cx.w.custom.borrow().is_used() {
            cx.adopted(n, was, me);
        }
    }
    Ok(n)
}
pub fn document_create_attribute(cx: &mut Cx, me: NodeId, name: String) -> Res {
    if !super::node::is_attr_name(&name) {
        return cx.fail("InvalidCharacterError", "this is no name of an attribute");
    }
    let name = if cx.w.is_html(me) { name.to_ascii_lowercase() } else { name };
    Ok(cx.new_attr(None, Attr::plain(Atom::new(&name), "")))
}
pub fn document_create_attribute_ns(cx: &mut Cx, _: NodeId, ns: Option<String>, name: String) -> Res {
    let ns = ns.filter(|n| !n.is_empty());
    let (prefix, local) = split_name(cx, ns.as_deref(), &name, true)?;
    let ns = ns.map_or(AttrNs::None, |n| AttrNs::of(&n));
    Ok(cx.new_attr(None, Attr { ns, prefix: Atom::new(&prefix), name: Atom::new(&local), value: "".into() }))
}
pub fn document_create_event(cx: &mut Cx, _: NodeId, name: String) -> Res {
    let face = match &*name.to_ascii_lowercase() {
        "event" | "events" | "htmlevents" | "svgevents" => i::EVENT,
        "customevent" => i::CUSTOM_EVENT,
        "uievent" | "uievents" => i::UI_EVENT,
        "mouseevent" | "mouseevents" => i::MOUSE_EVENT,
        "keyboardevent" => i::KEYBOARD_EVENT,
        "focusevent" => i::FOCUS_EVENT,
        "compositionevent" | "textevent" => i::COMPOSITION_EVENT,
        "messageevent" => i::MESSAGE_EVENT,
        "hashchangeevent" => i::HASH_CHANGE_EVENT,
        "beforeunloadevent" => i::BEFORE_UNLOAD_EVENT,
        "storageevent" => i::STORAGE_EVENT,
        "dragevent" => i::DRAG_EVENT,
        "touchevent" => i::TOUCH_EVENT,
        _ => return cx.fail("NotSupportedError", &format!("there is no event {name:?}")),
    };
    let o = cx.make_event(face, "", crate::events::Mark::default(), None, &[]);
    if let Some(e) = cx.event_id(o).and_then(|id| cx.w.events.borrow_mut().get_mut(id).map(|e| e as *mut _)) {
        let _: *mut crate::events::Event = e;
    }
    if let Some(id) = cx.event_id(o) {
        if let Some(e) = cx.w.events.borrow_mut().get_mut(id) {
            e.ready = false;
        }
    }
    Ok(o.into())
}
pub fn document_create_range(cx: &mut Cx, me: NodeId) -> Value {
    cx.range_object(Range { start: (me, 0), end: (me, 0), still: false })
}

pub fn document_domain(cx: &mut Cx, _: NodeId) -> String {
    cx.w.url().shown_host()
}
pub fn set_document_domain(_: &mut Cx, _: NodeId, _: String) {}
pub fn document_referrer(cx: &mut Cx, _: NodeId) -> String {
    cx.w.referrer.borrow().clone()
}
pub fn document_last_modified(cx: &mut Cx, _: NodeId) -> String {
    cx.w.modified.borrow().clone()
}
pub fn document_ready_state(cx: &mut Cx, me: NodeId) -> &'static str {
    match cx.w.ready.get() {
        _ if !cx.is_page(me) => "complete",
        0 => "loading",
        1 => "interactive",
        _ => "complete",
    }
}
pub fn document_title(cx: &mut Cx, me: NodeId) -> String {
    let doc = cx.doc();
    let svg = doc.children(me).find(|&n| doc.el(n).is_some_and(|e| e.ns == Ns::Svg));
    let found = match svg {
        Some(s) => doc.children(s).find(|&n| doc.el(n).is_some_and(|e| e.name == a::TITLE)),
        None => doc.all(me).find(|&n| doc.is(n, a::TITLE)),
    };
    found.map_or(String::new(), |n| doc.own_text(n).split_ascii_whitespace().collect::<Vec<_>>().join(" "))
}
pub fn set_document_title(cx: &mut Cx, me: NodeId, v: String) {
    let found = { let doc = cx.doc(); let found = doc.all(me).find(|&n| doc.is(n, a::TITLE)); found };
    let n = match found {
        Some(n) => n,
        None => {
            let Some(head) = document_head(cx, me) else { return };
            let n = cx.make_element(Ns::Html, a::EMPTY, a::TITLE, me, None, false);
            let _ = cx.pre_insert(head, n, None);
            n
        }
    };
    cx.set_text(n, &v);
}
pub fn document_dir(cx: &mut Cx, me: NodeId) -> Res {
    match document_document_element(cx, me) {
        Some(n) => cx.mark_word(n, a::DIR, &["ltr", "rtl", "auto"], Some(""), Some("")),
        None => Ok(cx.vm.name("")),
    }
}
pub fn set_document_dir(cx: &mut Cx, me: NodeId, v: String) {
    if let Some(n) = document_document_element(cx, me) {
        cx.put_attr(n, a::DIR, &v);
    }
}
fn below_html(cx: &Cx, me: NodeId, names: &[Atom]) -> Option<NodeId> {
    let doc = cx.doc();
    let html = doc.children(me).find(|&n| doc.is(n, a::HTML))?;
    let found = doc.children(html).find(|&n| names.iter().any(|x| doc.is(n, *x)));
    found
}
pub fn document_body(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    below_html(cx, me, &[a::BODY, a::FRAMESET])
}
pub fn set_document_body(cx: &mut Cx, me: NodeId, v: Option<NodeId>) -> Res<()> {
    let Some(new) = v.filter(|&n| cx.doc().is(n, a::BODY) || cx.doc().is(n, a::FRAMESET)) else {
        return cx.fail("HierarchyRequestError", "this is no body");
    };
    match (document_body(cx, me), document_document_element(cx, me)) {
        (Some(old), _) if old == new => Ok(()),
        (Some(old), _) => {
            let parent = cx.doc().parent(old).unwrap_or(me);
            cx.replace_child(parent, new, old)
        }
        (None, Some(html)) => cx.pre_insert(html, new, None),
        _ => cx.fail("HierarchyRequestError", "the document has no element"),
    }
}
pub fn document_head(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    below_html(cx, me, &[a::HEAD])
}
fn kinds(cx: &mut Cx, me: NodeId, place: usize, kind: Kinds) -> Value {
    cx.kept_list(me, slot::FREE + 1000 + place, List::Kinds(me, kind))
}
pub fn document_images(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 0, Kinds::Images)
}
pub fn document_embeds(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 1, Kinds::Embeds)
}
pub fn document_plugins(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 1, Kinds::Embeds)
}
pub fn document_links(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 2, Kinds::Links)
}
pub fn document_forms(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 3, Kinds::Forms)
}
pub fn document_scripts(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 4, Kinds::Scripts)
}
pub fn document_anchors(cx: &mut Cx, me: NodeId) -> Value {
    kinds(cx, me, 5, Kinds::Anchors)
}
pub fn document_current_script(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.w.scripts.borrow().current.filter(|_| cx.is_page(me))
}
pub fn document_default_view(cx: &mut Cx, me: NodeId) -> Value {
    if cx.is_page(me) { cx.vm.global().into() } else { Value::Null }
}
pub fn document_has_focus(cx: &mut Cx, _: NodeId) -> bool {
    !cx.w.away.get()
}
pub fn document_hidden(cx: &mut Cx, _: NodeId) -> bool {
    cx.w.hidden.get()
}
pub fn document_visibility_state(cx: &mut Cx, _: NodeId) -> &'static str {
    if cx.w.hidden.get() { "hidden" } else { "visible" }
}
pub fn document_design_mode(_: &mut Cx, _: NodeId) -> &'static str {
    "off"
}
pub fn document_root_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    document_document_element(cx, me).filter(|&n| cx.doc().el(n).is_some_and(|e| e.ns == Ns::Svg && e.name == a::SVG))
}
pub fn document_or_shadow_root_active_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let own = cx.w.focus.get().filter(|&n| cx.doc().alive(n).is_some());
    let found = own.and_then(|n| {
        // A tree sees the one of its own, or the host of the tree that has it.
        let doc = cx.doc();
        let mut at = n;
        loop {
            let top = doc.top(at);
            if top == me {
                return Some(at);
            }
            at = doc.shadow(top)?.host;
        }
    });
    found.or_else(|| if cx.is_page(me) { document_body(cx, me).or_else(|| document_document_element(cx, me)) } else { None })
}
pub fn document_element_from_point(cx: &mut Cx, me: NodeId, x: f64, y: f64) -> Option<NodeId> {
    document_elements_from_point(cx, me, x, y).into_iter().find_map(|v| cx.node_of(v))
}
pub fn document_elements_from_point(cx: &mut Cx, me: NodeId, x: f64, y: f64) -> Vec<Value> {
    let page = { let doc = cx.doc(); doc.outer_top(me) };
    let Some(show) = cx.w.show().filter(|_| cx.is_page(page)) else { return vec![] };
    let window = show.window();
    if x < 0.0 || y < 0.0 || x > f64::from(window.0) || y > f64::from(window.1) {
        return vec![];
    }
    let mut out: Vec<NodeId> = vec![];
    for n in show.at(x as f32, y as f32) {
        let crate::events::Target::Node(n) = cx.retarget(crate::events::Target::Node(n), crate::events::Target::Node(me)) else { continue };
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out.into_iter().map(|n| cx.wrap(n)).collect()
}

// Writing into the parser (HTML, section 8.4).

pub fn document_open(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res {
    if !all.is_empty() && all.len() > 2 {
        return Ok(Value::Null);
    }
    if !cx.w.is_html(me) {
        return cx.fail("InvalidStateError", "XML has no such thing");
    }
    // While the parser reads, and once the page is done, nothing is thrown away by this alone.
    if cx.is_page(me) && !cx.w.scripts.borrow().parsing {
        cx.replace_all(me, None);
        cx.w.reopened.set(true);
    }
    Ok(cx.wrap(me))
}
pub fn document_close(cx: &mut Cx, me: NodeId) {
    if cx.is_page(me) && cx.w.reopened.replace(false) {
        let text = std::mem::take(&mut cx.w.scripts.borrow_mut().written);
        cx.rewrite(me, &text);
    }
}
impl Cx<'_> {
    /// A page that a script writes anew once it is done: it is read as a whole when the script closes it.
    fn rewrite(&mut self, me: NodeId, text: &str) {
        let from = breener_html::parse(text);
        let top = self.new_node(Kind::Fragment, me);
        self.w.doc.borrow_mut().import(&from, from.root(), top);
        self.note_templates(top);
        let all: Vec<NodeId> = self.doc().children(top).collect();
        for n in all {
            let _ = self.pre_insert(me, n, None);
        }
    }
}
fn write(cx: &mut Cx, me: NodeId, all: &[Value], end: &str) -> Res<()> {
    let mut text = String::new();
    for v in all {
        text += &cx.trusted(*v)?;
    }
    text += end;
    if !cx.w.is_html(me) {
        return cx.fail("InvalidStateError", "XML has no such thing");
    }
    if !cx.is_page(me) {
        return Ok(());
    }
    let (parsing, by_parser) = { let s = cx.w.scripts.borrow(); (s.parsing, s.in_parser) };
    if parsing && by_parser {
        cx.w.scripts.borrow_mut().written += &text;
        return Ok(());
    }
    if parsing {
        cx.w.say("document.write from a script that the parser does not wait for does nothing".into());
        return Ok(());
    }
    if !cx.w.reopened.get() {
        document_open(cx, me, vec![])?;
        cx.soon_close(me);
    }
    cx.w.scripts.borrow_mut().written += &text;
    Ok(())
}
pub fn document_write(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    write(cx, me, &all, "")
}
pub fn document_writeln(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    write(cx, me, &all, "\n")
}
