//! What the elements of HTML have besides what their markup says (HTML, sections 3.2 and 4).

use super::element::{around, sizes};
use crate::bind::{class, real_number, slot, Cx};
use crate::events::{Mark, Target};
use crate::href::Record;
use crate::forms;
use crate::glue::i;
use crate::ops::{byte_at, units};
use crate::world::{form_of, is_disabled, is_selected, options, Ask, Kinds, List};
use breener_dom::{a, Atom, Attr, Kind, NodeId, Ns};
use bu_js::{Res, Value};

// Of every element.

/// The box that the places of an element are measured from.
pub fn html_element_offset_parent(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let show = cx.w.show()?;
    let own = show.sizes(me)?;
    if own.fixed || cx.doc().body() == Some(me) {
        return None;
    }
    let up: Vec<NodeId> = { let doc = cx.doc(); std::iter::successors(doc.shown_parent(me), |&n| doc.shown_parent(n)).collect() };
    for n in up {
        let doc = cx.doc();
        let Some(e) = doc.el(n) else { continue };
        let is_cell = !own.positioned && matches!(e.name, a::TD | a::TH | a::TABLE) && e.ns == Ns::Html;
        if doc.body() == Some(n) || is_cell || show.sizes(n).is_some_and(|s| s.positioned) {
            return Some(n);
        }
    }
    None
}
fn offset(cx: &mut Cx, me: NodeId) -> (f32, f32) {
    let parent = html_element_offset_parent(cx, me);
    let Some(show) = cx.w.show() else { return (0.0, 0.0) };
    let own = show.boxes(me).first().copied().unwrap_or([0.0; 4]);
    match parent.and_then(|p| show.sizes(p).map(|s| (p, s))) {
        Some((p, s)) if cx.doc().body() != Some(p) || s.positioned => (own[0] - s.at[0] - s.border[3], own[1] - s.at[1] - s.border[0]),
        _ => (own[0], own[1]),
    }
}
pub fn html_element_offset_top(cx: &mut Cx, me: NodeId) -> i32 {
    offset(cx, me).1.round() as i32
}
pub fn html_element_offset_left(cx: &mut Cx, me: NodeId) -> i32 {
    offset(cx, me).0.round() as i32
}
pub fn html_element_offset_width(cx: &mut Cx, me: NodeId) -> i32 {
    cx.w.show().map_or(0, |s| around(&s.boxes(me))[2].round() as i32)
}
pub fn html_element_offset_height(cx: &mut Cx, me: NodeId) -> i32 {
    cx.w.show().map_or(0, |s| around(&s.boxes(me))[3].round() as i32)
}
pub fn html_element_hidden(cx: &mut Cx, me: NodeId) -> Value {
    match cx.attr(me, a::HIDDEN) {
        None => false.into(),
        Some(v) if v.eq_ignore_ascii_case("until-found") => cx.vm.name("until-found"),
        Some(_) => true.into(),
    }
}
pub fn set_html_element_hidden(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    let to = if let Value::Str(_) = v { cx.text(v)? } else { String::new() };
    if to.eq_ignore_ascii_case("until-found") {
        cx.put_attr(me, a::HIDDEN, "until-found");
    } else if cx.truth(v)? {
        cx.put_attr(me, a::HIDDEN, "");
    } else {
        cx.drop_attr(me, a::HIDDEN);
    }
    Ok(())
}
fn inherited(cx: &Cx, me: NodeId, name: &str) -> Option<String> {
    let doc = cx.doc();
    let name = Atom::new(name);
    let found = std::iter::once(me).chain(doc.ancestors(me)).find_map(|n| doc.el(n).and_then(|e| e.attr(name)).map(str::to_ascii_lowercase));
    found
}
pub fn html_element_translate(cx: &mut Cx, me: NodeId) -> bool {
    inherited(cx, me, "translate").is_none_or(|v| v != "no")
}
pub fn set_html_element_translate(cx: &mut Cx, me: NodeId, v: bool) {
    cx.put_attr(me, Atom::new("translate"), if v { "yes" } else { "no" });
}
pub fn html_element_spellcheck(cx: &mut Cx, me: NodeId) -> bool {
    inherited(cx, me, "spellcheck").is_none_or(|v| v != "false")
}
pub fn set_html_element_spellcheck(cx: &mut Cx, me: NodeId, v: bool) {
    cx.put_attr(me, Atom::new("spellcheck"), if v { "true" } else { "false" });
}
pub fn html_element_draggable(cx: &mut Cx, me: NodeId) -> bool {
    match cx.attr(me, Atom::new("draggable")).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => { let doc = cx.doc(); doc.el(me).is_some_and(|e| e.name == a::IMG || e.name == a::A && e.attr(a::HREF).is_some()) }
    }
}
pub fn set_html_element_draggable(cx: &mut Cx, me: NodeId, v: bool) {
    cx.put_attr(me, Atom::new("draggable"), if v { "true" } else { "false" });
}
pub fn html_element_access_key_label(_: &mut Cx, _: NodeId) -> &'static str {
    ""
}
pub fn element_content_editable_content_editable(cx: &mut Cx, me: NodeId) -> &'static str {
    match cx.attr(me, Atom::new("contenteditable")).map(|v| v.to_ascii_lowercase()).as_deref() {
        Some("" | "true") => "true",
        Some("false") => "false",
        Some("plaintext-only") => "plaintext-only",
        _ => "inherit",
    }
}
pub fn set_element_content_editable_content_editable(cx: &mut Cx, me: NodeId, v: String) -> Res<()> {
    match &*v.to_ascii_lowercase() {
        "inherit" => cx.drop_attr(me, Atom::new("contenteditable")),
        own @ ("true" | "false" | "plaintext-only") => cx.put_attr(me, Atom::new("contenteditable"), own),
        _ => return cx.fail("SyntaxError", "this is no state of editing"),
    }
    Ok(())
}
pub fn element_content_editable_is_content_editable(cx: &mut Cx, me: NodeId) -> bool {
    let doc = cx.doc();
    let name = Atom::new("contenteditable");
    let found = std::iter::once(me).chain(doc.ancestors(me)).find_map(|n| doc.el(n).and_then(|e| e.attr(name)).filter(|v| !v.eq_ignore_ascii_case("inherit")).map(|v| !v.eq_ignore_ascii_case("false")));
    found.unwrap_or(false)
}
pub fn html_element_click(cx: &mut Cx, me: NodeId) {
    forms::click(cx, me);
}
pub fn html_or_svg_or_math_ml_element_focus(cx: &mut Cx, me: NodeId, options: Value) -> Res<()> {
    let still = { let v = cx.member(options, "preventScroll")?; cx.truth(v)? };
    // A host that gives the focus away gives it to the first in its tree.
    let to = {
        let doc = cx.doc();
        let root = doc.shadow_of(me).filter(|&r| doc.shadow(r).is_some_and(|s| s.delegates));
        root.and_then(|r| doc.all(r).find(|&n| forms::tab_index(&doc, n).is_some())).unwrap_or(me)
    };
    if forms::tab_index(&cx.doc(), to).is_none() {
        return Ok(());
    }
    forms::focus(cx, Some(to));
    if !still {
        let how = cx.vm.new_object();
        cx.vm.hold_on(how.into());
        let nearest = cx.vm.name("nearest");
        cx.vm.define_visible(how, "block", nearest);
        super::element::element_scroll_into_view(cx, to, how.into())?;
    }
    Ok(())
}
pub fn html_or_svg_or_math_ml_element_blur(cx: &mut Cx, me: NodeId) {
    if cx.w.focus.get() == Some(me) {
        forms::focus(cx, None);
    }
}
pub fn html_or_svg_or_math_ml_element_tab_index(cx: &mut Cx, me: NodeId) -> i32 {
    let doc = cx.doc();
    let own = doc.el(me).and_then(|e| e.attr(Atom::new("tabindex"))).and_then(crate::bind::whole_number);
    let usual = || doc.el(me).is_some_and(|e| matches!(e.name, a::A | a::AREA | a::BUTTON | a::INPUT | a::SELECT | a::TEXTAREA | a::IFRAME | a::SUMMARY));
    own.map_or_else(|| if usual() { 0 } else { -1 }, |n| n as i32)
}
pub fn set_html_or_svg_or_math_ml_element_tab_index(cx: &mut Cx, me: NodeId, v: i32) {
    cx.put_attr(me, Atom::new("tabindex"), &v.to_string());
}
pub fn html_or_svg_or_math_ml_element_nonce(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark(me, Atom::new("nonce"))
}
pub fn set_html_or_svg_or_math_ml_element_nonce(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, Atom::new("nonce"), &v);
}
pub fn html_or_svg_or_math_ml_element_dataset(cx: &mut Cx, me: NodeId) -> Value {
    let proto = cx.proto(i::DOM_STRING_MAP);
    cx.same(me, slot::DATASET, |cx| cx.vm.new_outside(class::DATASET, me.number(), proto))
}
pub fn element_css_inline_style_style(cx: &mut Cx, me: NodeId) -> Value {
    let proto = cx.proto(i::CSS_STYLE_DECLARATION);
    cx.same(me, slot::STYLE, |cx| {
        let id = cx.w.styled.borrow_mut().add(crate::style::Styled::Inline(me));
        cx.vm.new_outside(class::STYLE, id, proto)
    })
}
/// The text as it is shown (HTML, section 3.2.7).
pub fn html_element_inner_text(cx: &mut Cx, me: NodeId) -> String {
    let Some(show) = cx.w.show() else { return cx.doc().text(me) };
    if show.computed(me, "", "display").is_none_or(|d| d == "none") {
        return cx.doc().text(me);
    }
    let (all, own) = { let doc = cx.doc(); (doc.children(me).collect::<Vec<_>>(), doc.el(me).is_some_and(|e| is_closed(e.name))) };
    let mut shown = Shown::default();
    if cx.doc().el(me).is_some_and(|e| e.is(a::SELECT)) {
        shown.choices(cx, me);
    } else if !own {
        all.into_iter().for_each(|c| shown.walk(cx, &*show, c, 0));
    }
    shown.out
}
/// Elements that show something else than what stands in them.
fn is_closed(name: Atom) -> bool {
    matches!(name, a::TEXTAREA | a::IFRAME | a::VIDEO | a::AUDIO | a::CANVAS | a::IMG | a::INPUT | a::OBJECT | a::EMBED | a::NOSCRIPT)
}
/// The text of an element as it is put together: a blank is written once something comes after it on its line, and
/// lines once something comes after them at all.
#[derive(Default)]
struct Shown { out: String, blank: bool, lines: usize, inside: bool }
impl Shown {
    fn put(&mut self, text: &str) {
        if self.lines > 0 && !self.out.is_empty() {
            (0..self.lines).for_each(|_| self.out.push('\n'));
        }
        if std::mem::take(&mut self.blank) {
            self.out.push(' ');
        }
        self.out += text;
        (self.lines, self.inside) = (0, true);
    }
    fn end_line(&mut self, lines: usize) {
        (self.blank, self.inside, self.lines) = (false, false, self.lines.max(lines));
    }
    fn hard_break(&mut self) {
        self.blank = false;
        self.put("\n");
        self.inside = false;
    }
    fn choices(&mut self, cx: &Cx, n: NodeId) {
        let doc = cx.doc();
        for o in doc.children(n).filter(|&o| doc.el(o).is_some_and(|e| matches!(e.name, a::OPTION | a::OPTGROUP))) {
            self.end_line(1);
            if doc.el(o).is_some_and(|e| e.is(a::OPTGROUP)) {
                self.choices(cx, o);
            } else {
                let text = doc.text(o);
                let words: Vec<&str> = text.split_ascii_whitespace().collect();
                if !words.is_empty() {
                    self.put(&words.join(" "));
                }
            }
            self.end_line(1);
        }
    }
    fn walk(&mut self, cx: &Cx, show: &dyn crate::show::Show, n: NodeId, depth: usize) {
        let doc = cx.doc();
        if depth > 1000 {
            return;
        }
        match doc.kind(n) {
            Kind::Text(t) => {
                let p = doc.parent(n);
                let of = |name: &str| p.and_then(|p| show.computed(p, "", name)).unwrap_or_default();
                if of("visibility") != "visible" || of("display") == "none" {
                    return;
                }
                let text = match &*of("text-transform") {
                    "uppercase" => t.to_uppercase(),
                    "lowercase" => t.to_lowercase(),
                    _ => t.to_string(),
                };
                let space = of("white-space");
                if matches!(&*space, "pre" | "pre-wrap" | "break-spaces") {
                    if !text.is_empty() {
                        self.put(&text);
                    }
                    return;
                }
                let keeps = space == "pre-line";
                let mut rest = &*text;
                while let Some(c) = rest.chars().next() {
                    if c == '\n' && keeps {
                        self.hard_break();
                        rest = &rest[1..];
                    } else if breener_dom::is_space(c) {
                        self.blank |= self.inside;
                        rest = &rest[1..];
                    } else {
                        let end = rest.find(breener_dom::is_space).unwrap_or(rest.len());
                        self.put(&rest[..end]);
                        rest = &rest[end..];
                    }
                }
            }
            Kind::Element(e) => {
                let display = show.computed(n, "", "display").unwrap_or_default();
                if display == "none" {
                    return;
                }
                if e.name == a::BR {
                    return self.hard_break();
                }
                let lines = if e.name == a::P { 2 } else if matches!(&*display, "block" | "flex" | "grid" | "list-item" | "flow-root" | "table" | "table-caption") { 1 } else { 0 };
                // Something in the line that is no text: blanks before and after it stay.
                let single = lines == 0 && (is_closed(e.name) || display.starts_with("inline-"));
                if lines > 0 {
                    self.end_line(lines);
                }
                if single {
                    if self.blank {
                        self.put("");
                    }
                    self.inside = false;
                }
                if e.name == a::SELECT {
                    self.choices(cx, n);
                } else if !is_closed(e.name) {
                    let closed = e.name == a::DETAILS && e.attr(Atom::new("open")).is_none();
                    let mut first = true;
                    for c in doc.shown_children(n) {
                        let is_summary = doc.el(c).is_some_and(|e| e.is(a::SUMMARY));
                        if !closed || is_summary && std::mem::take(&mut first) {
                            self.walk(cx, show, c, depth + 1);
                        }
                    }
                }
                if single {
                    (self.blank, self.inside) = (false, true);
                }
                let more = |want: &str| std::iter::successors(doc.next(n), |&s| doc.next(s)).any(|s| show.computed(s, "", "display").is_some_and(|d| d == want));
                if display == "table-cell" {
                    self.blank = false;
                    if more("table-cell") {
                        self.put("\t");
                    }
                    self.inside = false;
                }
                if display == "table-row" {
                    self.end_line(1);
                }
                if lines > 0 {
                    self.end_line(lines);
                }
            }
            _ => {}
        }
    }
}
fn lines(cx: &mut Cx, me: NodeId, text: &str) -> NodeId {
    let top = cx.new_node(Kind::Fragment, me);
    for (n, line) in text.replace("\r\n", "\n").split(['\n', '\r']).enumerate() {
        if n > 0 {
            let br = cx.make_element(Ns::Html, a::EMPTY, a::BR, me, None, false);
            cx.w.doc.borrow_mut().append(top, br);
        }
        if !line.is_empty() {
            let t = cx.new_node(Kind::Text(line.into()), me);
            cx.w.doc.borrow_mut().append(top, t);
        }
    }
    top
}
pub fn set_html_element_inner_text(cx: &mut Cx, me: NodeId, v: String) {
    let top = lines(cx, me, &v);
    cx.replace_all(me, Some(top));
}
pub fn html_element_outer_text(cx: &mut Cx, me: NodeId) -> String {
    html_element_inner_text(cx, me)
}
pub fn set_html_element_outer_text(cx: &mut Cx, me: NodeId, v: String) -> Res<()> {
    let Some(parent) = cx.doc().parent(me) else { return cx.fail("NoModificationAllowedError", "the element has no parent") };
    let mut top = lines(cx, me, &v);
    if cx.doc().first(top).is_none() {
        top = cx.new_node(Kind::Text(String::new()), me);
    }
    cx.replace_child(parent, top, me)
}
pub fn html_element_attach_internals(cx: &mut Cx, me: NodeId) -> Res {
    let fits = { let doc = cx.doc(); doc.el(me).is_some_and(|e| e.name.as_str().contains('-') && !matches!(e.custom, breener_dom::Custom::No | breener_dom::Custom::Undefined)) };
    if !fits {
        return cx.fail("NotSupportedError", "only a custom element has internals");
    }
    let own = cx.wrap(me);
    if own.obj().is_some_and(|o| cx.vm.held_by(o, slot::INTERNALS).is_object()) {
        return cx.fail("NotSupportedError", "somebody has them already");
    }
    let proto = cx.proto(i::ELEMENT_INTERNALS);
    Ok(cx.same(me, slot::INTERNALS, |cx| cx.vm.new_outside(class::INTERNALS, me.number(), proto)))
}
pub fn element_internals_shadow_root(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    cx.doc().shadow_of(me)
}
pub fn element_internals_form(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    form_of(&cx.doc(), me)
}
pub fn element_internals_set_form_value(cx: &mut Cx, n: NodeId, v: Value, _: Value) -> Res<()> {
    let text = if v.is_nullish() { None } else { Some(cx.text(v)?) };
    forms::set_state(cx, n, |s| s.value = text.map(Into::into));
    Ok(())
}

// Links (HTML, section 4.6.3).

fn link(cx: &Cx, me: NodeId) -> Option<Record> {
    let href = cx.doc().el(me)?.attr(a::HREF)?.to_owned();
    Record::parse(&href, Record::parse(&cx.w.base_of(me).to_string(), None).as_ref())
}
pub fn html_hyperlink_element_utils_href(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark_url(me, a::HREF)
}
pub fn set_html_hyperlink_element_utils_href(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::HREF, &v);
}
pub fn hyperlink_element_utils_href(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark_url(me, a::HREF)
}
pub fn set_hyperlink_element_utils_href(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::HREF, &v);
}
pub fn hyperlink_element_utils_origin(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).map_or(String::new(), |u| u.origin())
}
pub fn hyperlink_element_utils_protocol(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).map_or(":".into(), |u| format!("{}:", u.scheme))
}
pub fn hyperlink_element_utils_username(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).map_or(String::new(), |u| u.username)
}
pub fn hyperlink_element_utils_password(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).map_or(String::new(), |u| u.password)
}
pub fn hyperlink_element_utils_host(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).map_or(String::new(), |u| u.host_text())
}
pub fn hyperlink_element_utils_hostname(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).and_then(|u| u.host).unwrap_or_default()
}
pub fn hyperlink_element_utils_port(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).and_then(|u| u.port).map_or(String::new(), |p| p.to_string())
}
pub fn hyperlink_element_utils_pathname(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).map_or(String::new(), |u| u.path_text())
}
pub fn hyperlink_element_utils_search(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).and_then(|u| u.query).filter(|q| !q.is_empty()).map_or(String::new(), |q| format!("?{q}"))
}
pub fn hyperlink_element_utils_hash(cx: &mut Cx, me: NodeId) -> String {
    link(cx, me).and_then(|u| u.fragment).filter(|q| !q.is_empty()).map_or(String::new(), |q| format!("#{q}"))
}
pub fn html_anchor_element_text(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().text(me)
}
pub fn set_html_anchor_element_text(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_text(me, &v);
}
pub fn html_title_element_text(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().own_text(me)
}
pub fn set_html_title_element_text(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_text(me, &v);
}
pub fn html_base_element_href(cx: &mut Cx, me: NodeId) -> String {
    let own = cx.attr(me, a::HREF).unwrap_or_default();
    cx.w.url().join(&own).map_or(own, |u| u.to_string())
}
pub fn set_html_base_element_href(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::HREF, &v);
}

// Scripts, templates, and slots.

pub fn html_script_element_text(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().own_text(me)
}
pub fn set_html_script_element_text(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    let v = cx.trusted(v)?;
    cx.set_text(me, &v);
    Ok(())
}
pub fn html_script_element_src(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark_url(me, a::SRC)
}
pub fn set_html_script_element_src(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    let v = cx.trusted(v)?;
    cx.put_attr(me, a::SRC, &v);
    Ok(())
}
pub fn html_script_element_async(cx: &mut Cx, me: NodeId) -> bool {
    cx.w.scripts.borrow().by_script.contains(&me) || cx.attr(me, Atom::new("async")).is_some()
}
pub fn set_html_script_element_async(cx: &mut Cx, me: NodeId, v: bool) {
    cx.w.scripts.borrow_mut().by_script.remove(&me);
    if v { cx.put_attr(me, Atom::new("async"), "") } else { cx.drop_attr(me, Atom::new("async")) }
}
pub fn html_script_element_supports(_: &mut Cx, kind: String) -> bool {
    matches!(&*kind, "classic" | "module" | "importmap")
}
pub fn html_template_element_content(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let known = cx.doc().el(me).and_then(|e| e.contents);
    if known.is_some() {
        return known;
    }
    let top = cx.new_node(Kind::Fragment, me);
    if let Some(e) = cx.w.doc.borrow_mut().el_mut(me) {
        e.contents = Some(top);
    }
    cx.w.scripts.borrow_mut().templates.insert(top, me);
    Some(top)
}
pub fn html_slot_element_assigned_nodes(cx: &mut Cx, me: NodeId, options: Value) -> Res<Vec<Value>> {
    let flat = { let v = cx.member(options, "flatten")?; cx.truth(v)? };
    let all = { let doc = cx.doc(); let all = doc.assigned(me); if flat { flatten(&doc, me) } else { all } };
    Ok(all.into_iter().map(|n| cx.wrap(n)).collect())
}
fn flatten(doc: &breener_dom::Document, slot: NodeId) -> Vec<NodeId> {
    if doc.shadow(doc.top(slot)).is_none() {
        return vec![];
    }
    let given = doc.assigned(slot);
    let all = if given.is_empty() { doc.children(slot).filter(|&n| matches!(doc.kind(n), Kind::Element(_) | Kind::Text(_))).collect() } else { given };
    all.into_iter().flat_map(|n| if doc.is(n, a::SLOT) && doc.shadow(doc.top(n)).is_some() { flatten(doc, n) } else { vec![n] }).collect()
}
pub fn html_slot_element_assigned_elements(cx: &mut Cx, me: NodeId, options: Value) -> Res<Vec<Value>> {
    let all = html_slot_element_assigned_nodes(cx, me, options)?;
    Ok(all.into_iter().filter(|v| cx.node_of(*v).is_some_and(|n| cx.doc().el(n).is_some())).collect())
}
pub fn html_slot_element_assign(cx: &mut Cx, me: NodeId, all: Vec<Value>) {
    let nodes: Vec<NodeId> = all.iter().filter_map(|v| cx.node_of(*v)).collect();
    let root = cx.doc().top(me);
    let mut told = vec![me];
    {
        let mut doc = cx.w.doc.borrow_mut();
        let Some(s) = doc.shadow_mut(root) else { return };
        for g in &mut s.given {
            let had = g.1.len();
            g.1.retain(|n| !nodes.contains(n));
            if had != g.1.len() {
                told.push(g.0);
            }
        }
        s.given.retain(|g| g.0 != me);
        s.given.push((me, nodes));
        doc.note(breener_dom::Change::State(me));
    }
    cx.signal_slots(told);
}

// Forms. Functions of `field_…` belong to every element that has such a member.

pub fn field_form(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    if doc.is(me, a::OPTION) {
        return doc.ancestors(me).find(|&n| doc.is(n, a::SELECT)).and_then(|s| form_of(&doc, s));
    }
    if doc.is(me, a::LEGEND) {
        return doc.parent(me).filter(|&p| doc.is(p, a::FIELDSET)).and_then(|p| form_of(&doc, p));
    }
    if doc.is(me, a::LABEL) {
        return forms::label_target(&doc, me).and_then(|t| form_of(&doc, t));
    }
    form_of(&doc, me)
}
pub fn html_label_element_control(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    forms::label_target(&cx.doc(), me)
}
pub fn field_labels(cx: &mut Cx, me: NodeId) -> Value {
    if cx.doc().el(me).is_some_and(|e| e.name == a::INPUT && forms::kind_of(e) == "hidden") {
        return Value::Null;
    }
    cx.kept_list(me, slot::LISTS, List::Kinds(me, Kinds::Labels))
}
pub fn field_will_validate(cx: &mut Cx, me: NodeId) -> bool {
    let doc = cx.doc();
    let Some(e) = doc.el(me) else { return false };
    let kind = if matches!(e.name, a::INPUT | a::BUTTON) { forms::kind_of(e) } else { String::new() };
    !is_disabled(&doc, me) && !matches!(&*kind, "hidden" | "reset" | "button") && matches!(e.name, a::INPUT | a::BUTTON | a::SELECT | a::TEXTAREA)
        && e.attr(Atom::new("readonly")).is_none() && !doc.ancestors(me).any(|n| doc.is(n, a::DATALIST))
}
pub fn field_check_validity(cx: &mut Cx, me: NodeId) -> bool {
    !field_will_validate(cx, me) || forms::check(cx, me, false)
}
pub fn field_report_validity(cx: &mut Cx, me: NodeId) -> bool {
    !field_will_validate(cx, me) || forms::check(cx, me, true)
}
pub fn html_form_element_check_validity(cx: &mut Cx, me: NodeId) -> bool {
    forms::check(cx, me, false)
}
pub fn html_form_element_report_validity(cx: &mut Cx, me: NodeId) -> bool {
    forms::check(cx, me, true)
}
pub fn field_type(cx: &mut Cx, me: NodeId) -> &'static str {
    let doc = cx.doc();
    let Some(e) = doc.el(me) else { return "" };
    match e.name {
        a::SELECT => if e.attr(Atom::new("multiple")).is_some() { "select-multiple" } else { "select-one" },
        a::TEXTAREA => "textarea",
        a::FIELDSET => "fieldset",
        _ => "output",
    }
}
pub fn html_form_element_elements(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS, List::Fields(me))
}
pub fn html_field_set_element_elements(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS + 1, List::Fields(me))
}
pub fn html_form_element_length(cx: &mut Cx, me: NodeId) -> usize {
    let doc = cx.doc();
    cx.w.evaluate(&doc, &List::Fields(me)).len()
}
pub fn html_form_element_submit(cx: &mut Cx, me: NodeId) {
    forms::submit(cx, me, None, false);
}
pub fn html_form_element_request_submit(cx: &mut Cx, me: NodeId, by: Option<NodeId>) -> Res<()> {
    if let Some(b) = by {
        let good = cx.doc().el(b).is_some_and(|e| matches!(e.name, a::BUTTON | a::INPUT) && matches!(&*forms::kind_of(e), "submit" | "image"));
        if !good {
            return cx.type_error("this is no button that sends a form");
        }
        if form_of(&cx.doc(), b) != Some(me) {
            return cx.fail("NotFoundError", "the button belongs to another form");
        }
    }
    forms::submit(cx, me, by, true);
    Ok(())
}
pub fn html_form_element_reset(cx: &mut Cx, me: NodeId) {
    forms::reset(cx, me);
}
pub fn html_form_element_action(cx: &mut Cx, me: NodeId) -> Res {
    match cx.attr(me, Atom::new("action")).filter(|t| !t.is_empty()) {
        Some(_) => cx.mark_url(me, Atom::new("action")),
        None => { let u = cx.w.url().to_string(); Ok(cx.vm.text(u)) }
    }
}
pub fn set_html_form_element_action(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, Atom::new("action"), &v);
}
fn form_action(cx: &mut Cx, me: NodeId) -> Res {
    match cx.attr(me, Atom::new("formaction")).filter(|t| !t.is_empty()) {
        Some(_) => cx.mark_url(me, Atom::new("formaction")),
        None => { let u = cx.w.url().to_string(); Ok(cx.vm.text(u)) }
    }
}
pub fn field_form_action(cx: &mut Cx, me: NodeId) -> Res {
    form_action(cx, me)
}
pub fn set_field_form_action(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, Atom::new("formaction"), &v);
}

pub fn html_input_element_checked(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().el(me).is_some_and(breener_dom::Element::is_checked)
}
pub fn set_html_input_element_checked(cx: &mut Cx, me: NodeId, v: bool) {
    forms::set_checked(cx, me, v);
}
pub fn html_input_element_indeterminate(cx: &mut Cx, me: NodeId) -> bool {
    cx.doc().el(me).is_some_and(|e| e.state.as_ref().is_some_and(|s| s.indeterminate))
}
pub fn set_html_input_element_indeterminate(cx: &mut Cx, me: NodeId, v: bool) {
    forms::set_half(cx, me, v);
}
pub fn html_input_element_value(cx: &mut Cx, me: NodeId) -> String {
    forms::value(&cx.doc(), me)
}
pub fn set_html_input_element_value(cx: &mut Cx, me: NodeId, v: String) -> Res<()> {
    let is_file = cx.doc().el(me).is_some_and(|e| forms::kind_of(e) == "file");
    if is_file && !v.is_empty() {
        return cx.fail("InvalidStateError", "no script names a file");
    }
    forms::set_value(cx, me, &v);
    Ok(())
}
pub fn html_input_element_value_as_number(cx: &mut Cx, me: NodeId) -> f64 {
    let doc = cx.doc();
    let fits = doc.el(me).is_some_and(|e| matches!(&*forms::kind_of(e), "number" | "range"));
    if fits { real_number(&forms::value(&doc, me)).unwrap_or(f64::NAN) } else { f64::NAN }
}
pub fn set_html_input_element_value_as_number(cx: &mut Cx, me: NodeId, v: f64) -> Res<()> {
    let fits = cx.doc().el(me).is_some_and(|e| matches!(&*forms::kind_of(e), "number" | "range"));
    if !fits {
        return cx.fail("InvalidStateError", "the field has no number");
    }
    let text = if v.is_nan() { String::new() } else { cx.text(v.into())? };
    forms::set_value(cx, me, &text);
    Ok(())
}
fn step(cx: &mut Cx, me: NodeId, by: f64) -> Res<()> {
    let (fits, now, step, low, high) = {
        let doc = cx.doc();
        let Some(e) = doc.el(me) else { return Ok(()) };
        let number = |n: &str| e.attr(Atom::new(n)).and_then(real_number);
        let any = e.attr(Atom::new("step")).is_some_and(|s| s.eq_ignore_ascii_case("any"));
        (matches!(&*forms::kind_of(e), "number" | "range") && !any, real_number(&forms::value(&doc, me)).unwrap_or(0.0), number("step").filter(|s| *s > 0.0).unwrap_or(1.0), number("min"), number("max"))
    };
    if !fits {
        return cx.fail("InvalidStateError", "the field has no steps");
    }
    let base = low.unwrap_or(0.0);
    let at = (now - base) / step;
    let at = if (at - at.round()).abs() > 1e-9 { if by > 0.0 { at.floor() } else { at.ceil() } } else { at.round() };
    let v = (base + (at + by) * step).max(low.unwrap_or(f64::MIN)).min(high.unwrap_or(f64::MAX));
    let text = cx.text(((v * 1e10).round() / 1e10).into())?;
    forms::set_value(cx, me, &text);
    Ok(())
}
pub fn html_input_element_step_up(cx: &mut Cx, me: NodeId, n: i32) -> Res<()> {
    step(cx, me, f64::from(n))
}
pub fn html_input_element_step_down(cx: &mut Cx, me: NodeId, n: i32) -> Res<()> {
    step(cx, me, -f64::from(n))
}
pub fn html_input_element_list(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let id = cx.attr(me, Atom::new("list"))?;
    let top = cx.doc().top(me);
    cx.w.by_id(top, &id).filter(|&n| cx.doc().is(n, a::DATALIST))
}
pub fn html_input_element_files(_: &mut Cx, _: NodeId) -> Value {
    Value::Null
}
pub fn html_data_list_element_options(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS, List::Kinds(me, Kinds::Data))
}
pub fn html_text_area_element_value(cx: &mut Cx, me: NodeId) -> String {
    forms::value(&cx.doc(), me)
}
pub fn set_html_text_area_element_value(cx: &mut Cx, me: NodeId, v: String) {
    forms::set_value(cx, me, &v);
}
pub fn html_text_area_element_default_value(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().own_text(me)
}
pub fn set_html_text_area_element_default_value(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_text(me, &v);
}
pub fn html_text_area_element_text_length(cx: &mut Cx, me: NodeId) -> usize {
    units(&forms::value(&cx.doc(), me))
}

// What is chosen of the text of a field.

fn has_choice(cx: &Cx, me: NodeId) -> bool {
    let doc = cx.doc();
    doc.el(me).is_some_and(|e| e.name == a::TEXTAREA || matches!(&*forms::kind_of(e), "text" | "search" | "tel" | "url" | "password"))
}
fn choice(cx: &Cx, me: NodeId) -> (u32, u32) {
    let doc = cx.doc();
    let text = forms::value(&doc, me);
    let all = text.chars().count() as u32;
    let (s, e) = doc.el(me).and_then(|e| e.state.as_ref()).and_then(|s| s.chosen).unwrap_or((0, 0));
    let to = |n: u32| text.chars().take(n.min(all) as usize).map(char::len_utf16).sum::<usize>() as u32;
    (to(s), to(e))
}
fn choose(cx: &mut Cx, me: NodeId, start: u32, end: u32) {
    let text = forms::value(&cx.doc(), me);
    let end_ = text[..byte_at(&text, end as usize)].chars().count() as u32;
    let start_ = text[..byte_at(&text, start as usize)].chars().count() as u32;
    forms::set_state(cx, me, |s| s.chosen = Some((start_.min(end_), end_)));
}
pub fn field_selection_start(cx: &mut Cx, me: NodeId) -> Option<u32> {
    has_choice(cx, me).then(|| choice(cx, me).0)
}
pub fn field_selection_end(cx: &mut Cx, me: NodeId) -> Option<u32> {
    has_choice(cx, me).then(|| choice(cx, me).1)
}
pub fn field_selection_direction(cx: &mut Cx, me: NodeId) -> Option<&'static str> {
    has_choice(cx, me).then_some("none")
}
pub fn set_field_selection_direction(_: &mut Cx, _: NodeId, _: impl Into<Option<String>>) {}
pub fn set_field_selection_start(cx: &mut Cx, me: NodeId, v: impl Into<Option<u32>>) -> Res<()> {
    let to = v.into().unwrap_or(0);
    let end = choice(cx, me).1.max(to);
    field_set_selection_range(cx, me, to, end, None)
}
pub fn set_field_selection_end(cx: &mut Cx, me: NodeId, v: impl Into<Option<u32>>) -> Res<()> {
    let to = v.into().unwrap_or(0);
    let start = choice(cx, me).0;
    field_set_selection_range(cx, me, start, to, None)
}
pub fn field_set_selection_range(cx: &mut Cx, me: NodeId, start: u32, end: u32, _: Option<String>) -> Res<()> {
    if !has_choice(cx, me) {
        return cx.fail("InvalidStateError", "the field has no text to choose from");
    }
    choose(cx, me, start, end);
    Ok(())
}
pub fn field_select(cx: &mut Cx, me: NodeId) {
    let all = units(&forms::value(&cx.doc(), me)) as u32;
    choose(cx, me, 0, all);
    cx.fire(Target::Node(me), i::EVENT, "select", Mark { bubbles: true, ..Mark::default() }, &[]);
}
pub fn field_set_range_text(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    if !has_choice(cx, me) {
        return cx.fail("InvalidStateError", "the field has no text to choose from");
    }
    let new = { let v = all.first().copied().unwrap_or(Value::Undefined); cx.text(v)? };
    let (s, e) = match all[..] {
        [_, s, e, ..] => (cx.whole::<u32>(s)?, cx.whole::<u32>(e)?),
        _ => choice(cx, me),
    };
    if s > e {
        return cx.fail("IndexSizeError", "the start is behind the end");
    }
    let text = forms::value(&cx.doc(), me);
    let (from, to) = (byte_at(&text, s as usize), byte_at(&text, e as usize));
    let whole = format!("{}{new}{}", &text[..from], &text[to..]);
    forms::set_state(cx, me, |st| st.value = Some(whole.into()));
    let end = s + units(&new) as u32;
    let how = match all.get(3) { Some(v) => cx.text(*v)?, None => "preserve".into() };
    match &*how {
        "select" => choose(cx, me, s, end),
        "start" => choose(cx, me, s, s),
        _ => choose(cx, me, end, end),
    }
    Ok(())
}

// Lists to choose from.

pub fn html_select_element_options(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS + 1, List::Options(me))
}
pub fn html_select_element_selected_options(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS + 2, List::Kinds(me, Kinds::Selected))
}
pub fn html_select_element_length(cx: &mut Cx, me: NodeId) -> usize {
    options(&cx.doc(), me).len()
}
pub fn set_html_select_element_length(cx: &mut Cx, me: NodeId, v: u32) {
    let all = options(&cx.doc(), me);
    for &o in all.iter().skip(v as usize) {
        cx.remove(o);
    }
    for _ in all.len()..(v as usize).min(100_000) {
        let o = cx.make_element(Ns::Html, a::EMPTY, a::OPTION, me, None, false);
        let _ = cx.pre_insert(me, o, None);
    }
}
pub fn html_select_element_item(cx: &mut Cx, me: NodeId, n: u32) -> Option<NodeId> {
    options(&cx.doc(), me).get(n as usize).copied()
}
pub fn html_select_element_named_item(cx: &mut Cx, me: NodeId, name: String) -> Option<NodeId> {
    let doc = cx.doc();
    let all = options(&doc, me);
    all.into_iter().find(|&o| !name.is_empty() && doc.el(o).is_some_and(|e| e.attr(a::ID) == Some(&name) || e.attr(a::NAME) == Some(&name)))
}
pub fn html_select_element_selected_index(cx: &mut Cx, me: NodeId) -> i32 {
    let doc = cx.doc();
    options(&doc, me).into_iter().position(|o| is_selected(&doc, me, o)).map_or(-1, |n| n as i32)
}
pub fn set_html_select_element_selected_index(cx: &mut Cx, me: NodeId, v: i32) {
    let o = usize::try_from(v).ok().and_then(|n| options(&cx.doc(), me).get(n).copied());
    forms::select(cx, me, o);
}
pub fn html_select_element_value(cx: &mut Cx, me: NodeId) -> String {
    forms::value(&cx.doc(), me)
}
pub fn set_html_select_element_value(cx: &mut Cx, me: NodeId, v: String) {
    forms::set_value(cx, me, &v);
}
pub fn html_select_element_add(cx: &mut Cx, me: NodeId, o: Value, before: Value) -> Res<()> {
    let Some(o) = cx.node_of(o) else { return cx.type_error("this is no option") };
    let before = match cx.node_of(before) {
        Some(n) => Some(n),
        None if before.is_nullish() => None,
        None => { let n = cx.whole::<i32>(before)?; usize::try_from(n).ok().and_then(|n| options(&cx.doc(), me).get(n).copied()) }
    };
    if cx.doc().holds(o, me) {
        return cx.fail("HierarchyRequestError", "the option holds the list");
    }
    let parent = match before {
        Some(b) if !cx.doc().holds(me, b) => return cx.fail("NotFoundError", "the other option is in another list"),
        Some(b) => cx.doc().parent(b).unwrap_or(me),
        None => me,
    };
    if before == Some(o) {
        return Ok(());
    }
    cx.pre_insert(parent, o, before)
}
pub fn html_select_element_remove(cx: &mut Cx, me: NodeId, all: Vec<Value>) -> Res<()> {
    match all.first() {
        None => cx.remove(me),
        Some(v) => {
            let n = cx.whole::<i32>(*v)?;
            let o = usize::try_from(n).ok().and_then(|n| options(&cx.doc(), me).get(n).copied());
            if let Some(o) = o {
                cx.remove(o);
            }
        }
    }
    Ok(())
}
fn select_of(cx: &Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    let found = doc.ancestors(me).take(2).find(|&n| doc.is(n, a::SELECT));
    found
}
pub fn html_option_element_selected(cx: &mut Cx, me: NodeId) -> bool {
    let select = select_of(cx, me);
    let doc = cx.doc();
    match select {
        Some(s) => is_selected(&doc, s, me),
        None => doc.el(me).is_some_and(|e| e.state.as_ref().and_then(|s| s.checked).unwrap_or_else(|| e.attr(a::SELECTED).is_some())),
    }
}
pub fn set_html_option_element_selected(cx: &mut Cx, me: NodeId, v: bool) {
    match select_of(cx, me) {
        Some(s) if cx.attr(s, Atom::new("multiple")).is_none() => {
            if v {
                forms::select(cx, s, Some(me));
            } else {
                forms::set_state(cx, me, |s| (s.checked, s.indeterminate) = (Some(false), false));
            }
        }
        _ => forms::set_state(cx, me, |s| s.checked = Some(v)),
    }
}
pub fn html_option_element_value(cx: &mut Cx, me: NodeId) -> String {
    forms::option_value(&cx.doc(), me)
}
pub fn set_html_option_element_value(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, a::VALUE, &v);
}
pub fn html_option_element_text(cx: &mut Cx, me: NodeId) -> String {
    forms::option_text(&cx.doc(), me)
}
pub fn set_html_option_element_text(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_text(me, &v);
}
pub fn html_option_element_label(cx: &mut Cx, me: NodeId) -> String {
    cx.attr(me, Atom::new("label")).filter(|l| !l.is_empty()).unwrap_or_else(|| forms::option_text(&cx.doc(), me))
}
pub fn set_html_option_element_label(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, Atom::new("label"), &v);
}
pub fn html_option_element_index(cx: &mut Cx, me: NodeId) -> usize {
    let Some(s) = select_of(cx, me) else { return 0 };
    options(&cx.doc(), s).iter().position(|&o| o == me).unwrap_or(0)
}
pub fn html_output_element_value(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().text(me)
}
pub fn set_html_output_element_value(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_text(me, &v);
}
pub fn html_output_element_default_value(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().text(me)
}
pub fn set_html_output_element_default_value(cx: &mut Cx, me: NodeId, v: String) {
    cx.set_text(me, &v);
}
fn gauge(cx: &Cx, me: NodeId, name: &str) -> Option<f64> {
    cx.attr(me, Atom::new(name)).and_then(|t| real_number(&t))
}
pub fn html_progress_element_value(cx: &mut Cx, me: NodeId) -> f64 {
    let max = gauge(cx, me, "max").filter(|m| *m > 0.0).unwrap_or(1.0);
    gauge(cx, me, "value").unwrap_or(0.0).clamp(0.0, max)
}
pub fn set_html_progress_element_value(cx: &mut Cx, me: NodeId, v: f64) -> Res<()> {
    cx.set_mark_double(me, a::VALUE, v.into()).map(|_| ())
}
pub fn html_progress_element_position(cx: &mut Cx, me: NodeId) -> f64 {
    if cx.attr(me, a::VALUE).is_none() {
        return -1.0;
    }
    html_progress_element_value(cx, me) / gauge(cx, me, "max").filter(|m| *m > 0.0).unwrap_or(1.0)
}
pub fn html_meter_element_min(cx: &mut Cx, me: NodeId) -> f64 {
    gauge(cx, me, "min").unwrap_or(0.0)
}
pub fn html_meter_element_max(cx: &mut Cx, me: NodeId) -> f64 {
    gauge(cx, me, "max").unwrap_or(1.0).max(html_meter_element_min(cx, me))
}
pub fn html_meter_element_value(cx: &mut Cx, me: NodeId) -> f64 {
    let (low, high) = (html_meter_element_min(cx, me), html_meter_element_max(cx, me));
    gauge(cx, me, "value").unwrap_or(0.0).clamp(low, high)
}
pub fn set_html_meter_element_value(cx: &mut Cx, me: NodeId, v: f64) -> Res<()> {
    cx.set_mark_double(me, a::VALUE, v.into()).map(|_| ())
}

// Tables.

fn part(cx: &Cx, me: NodeId, name: Atom) -> Option<NodeId> {
    let doc = cx.doc();
    let found = doc.children(me).find(|&n| doc.is(n, name));
    found
}
/// Where a new part of a table goes.
fn part_place(cx: &Cx, me: NodeId, name: Atom) -> Option<NodeId> {
    let doc = cx.doc();
    let found = match name {
        a::CAPTION => doc.first(me),
        a::THEAD => doc.children(me).find(|&n| doc.el(n).is_some_and(|e| !matches!(e.name, a::CAPTION | a::COLGROUP))),
        _ => None,
    };
    found
}
fn make_part(cx: &mut Cx, me: NodeId, name: Atom) -> Res<NodeId> {
    if let Some(n) = part(cx, me, name) {
        return Ok(n);
    }
    let n = cx.make_element(Ns::Html, a::EMPTY, name, me, None, false);
    let at = part_place(cx, me, name);
    cx.pre_insert(me, n, at)?;
    Ok(n)
}
fn set_part(cx: &mut Cx, me: NodeId, v: Option<NodeId>, name: Atom) -> Res<()> {
    if v.is_some_and(|n| !cx.doc().is(n, name)) {
        return cx.fail("HierarchyRequestError", "this is another part of a table");
    }
    drop_part(cx, me, name);
    if let Some(n) = v {
        let at = part_place(cx, me, name);
        cx.pre_insert(me, n, at)?;
    }
    Ok(())
}
fn drop_part(cx: &mut Cx, me: NodeId, name: Atom) {
    if let Some(n) = part(cx, me, name) {
        cx.remove(n);
    }
}
pub fn html_table_element_caption(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    part(cx, me, a::CAPTION)
}
pub fn set_html_table_element_caption(cx: &mut Cx, me: NodeId, v: Option<NodeId>) -> Res<()> {
    set_part(cx, me, v, a::CAPTION)
}
pub fn html_table_element_create_caption(cx: &mut Cx, me: NodeId) -> Res<NodeId> {
    make_part(cx, me, a::CAPTION)
}
pub fn html_table_element_delete_caption(cx: &mut Cx, me: NodeId) {
    drop_part(cx, me, a::CAPTION);
}
pub fn html_table_element_t_head(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    part(cx, me, a::THEAD)
}
pub fn set_html_table_element_t_head(cx: &mut Cx, me: NodeId, v: Option<NodeId>) -> Res<()> {
    set_part(cx, me, v, a::THEAD)
}
pub fn html_table_element_create_t_head(cx: &mut Cx, me: NodeId) -> Res<NodeId> {
    make_part(cx, me, a::THEAD)
}
pub fn html_table_element_delete_t_head(cx: &mut Cx, me: NodeId) {
    drop_part(cx, me, a::THEAD);
}
pub fn html_table_element_t_foot(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    part(cx, me, a::TFOOT)
}
pub fn set_html_table_element_t_foot(cx: &mut Cx, me: NodeId, v: Option<NodeId>) -> Res<()> {
    set_part(cx, me, v, a::TFOOT)
}
pub fn html_table_element_create_t_foot(cx: &mut Cx, me: NodeId) -> Res<NodeId> {
    make_part(cx, me, a::TFOOT)
}
pub fn html_table_element_delete_t_foot(cx: &mut Cx, me: NodeId) {
    drop_part(cx, me, a::TFOOT);
}
pub fn html_table_element_t_bodies(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS + 1, List::Kinds(me, Kinds::Bodies))
}
pub fn html_table_element_create_t_body(cx: &mut Cx, me: NodeId) -> Res<NodeId> {
    let n = cx.make_element(Ns::Html, a::EMPTY, a::TBODY, me, None, false);
    let last = { let doc = cx.doc(); let all: Vec<NodeId> = doc.children(me).filter(|&n| doc.is(n, a::TBODY)).collect(); all.last().and_then(|&n| doc.next(n)) };
    cx.pre_insert(me, n, last)?;
    Ok(n)
}
fn rows(cx: &Cx, me: NodeId, kind: Kinds) -> Vec<NodeId> {
    let doc = cx.doc();
    cx.w.evaluate(&doc, &List::Kinds(me, kind))
}
pub fn html_table_element_rows(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS, List::Kinds(me, Kinds::Rows))
}
pub fn html_table_section_element_rows(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS, List::Kinds(me, Kinds::Rows))
}
pub fn html_table_row_element_cells(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS, List::Kinds(me, Kinds::Cells))
}
pub fn html_table_element_insert_row(cx: &mut Cx, me: NodeId, at: i32) -> Res<NodeId> {
    let all = rows(cx, me, Kinds::Rows);
    if at < -1 || at > all.len() as i32 {
        return cx.fail("IndexSizeError", "there is no such row");
    }
    let n = cx.make_element(Ns::Html, a::EMPTY, a::TR, me, None, false);
    let (parent, before) = if all.is_empty() {
        let body = { let doc = cx.doc(); let all: Vec<NodeId> = doc.children(me).filter(|&n| doc.is(n, a::TBODY)).collect(); all.last().copied() };
        (match body { Some(b) => b, None => html_table_element_create_t_body(cx, me)? }, None)
    } else if let Some(&b) = usize::try_from(at).ok().and_then(|n| all.get(n)) {
        (cx.doc().parent(b).unwrap_or(me), Some(b))
    } else {
        (all.last().and_then(|&l| cx.doc().parent(l)).unwrap_or(me), None)
    };
    cx.pre_insert(parent, n, before)?;
    Ok(n)
}
fn insert_child(cx: &mut Cx, me: NodeId, at: i32, kind: Kinds, name: Atom) -> Res<NodeId> {
    let all = rows(cx, me, kind);
    if at < -1 || at > all.len() as i32 {
        return cx.fail("IndexSizeError", "there is no such place");
    }
    let n = cx.make_element(Ns::Html, a::EMPTY, name, me, None, false);
    let before = usize::try_from(at).ok().and_then(|n| all.get(n)).copied();
    cx.pre_insert(me, n, before)?;
    Ok(n)
}
fn delete_child(cx: &mut Cx, me: NodeId, at: i32, kind: Kinds) -> Res<()> {
    let all = rows(cx, me, kind);
    if at == -1 {
        if let Some(&l) = all.last() {
            cx.remove(l);
        }
        return Ok(());
    }
    match usize::try_from(at).ok().and_then(|n| all.get(n)) {
        Some(&n) => cx.remove(n),
        None => return cx.fail("IndexSizeError", "there is no such place"),
    }
    Ok(())
}
pub fn html_table_element_delete_row(cx: &mut Cx, me: NodeId, at: i32) -> Res<()> {
    delete_child(cx, me, at, Kinds::Rows)
}
pub fn html_table_section_element_insert_row(cx: &mut Cx, me: NodeId, at: i32) -> Res<NodeId> {
    insert_child(cx, me, at, Kinds::Rows, a::TR)
}
pub fn html_table_section_element_delete_row(cx: &mut Cx, me: NodeId, at: i32) -> Res<()> {
    delete_child(cx, me, at, Kinds::Rows)
}
pub fn html_table_row_element_insert_cell(cx: &mut Cx, me: NodeId, at: i32) -> Res<NodeId> {
    insert_child(cx, me, at, Kinds::Cells, a::TD)
}
pub fn html_table_row_element_delete_cell(cx: &mut Cx, me: NodeId, at: i32) -> Res<()> {
    delete_child(cx, me, at, Kinds::Cells)
}
fn place_in(cx: &Cx, me: NodeId, of: Option<NodeId>, kind: Kinds) -> i32 {
    of.and_then(|t| rows(cx, t, kind).iter().position(|&r| r == me)).map_or(-1, |n| n as i32)
}
pub fn html_table_row_element_row_index(cx: &mut Cx, me: NodeId) -> i32 {
    let t = { let doc = cx.doc(); let found = doc.ancestors(me).take(2).find(|&n| doc.is(n, a::TABLE)); found };
    place_in(cx, me, t, Kinds::Rows)
}
pub fn html_table_row_element_section_row_index(cx: &mut Cx, me: NodeId) -> i32 {
    let p = cx.doc().parent(me);
    place_in(cx, me, p, Kinds::Rows)
}
pub fn html_table_cell_element_cell_index(cx: &mut Cx, me: NodeId) -> i32 {
    let p = { let doc = cx.doc(); doc.parent(me).filter(|&p| doc.is(p, a::TR)) };
    place_in(cx, me, p, Kinds::Cells)
}
pub fn html_map_element_areas(cx: &mut Cx, me: NodeId) -> Value {
    cx.kept_list(me, slot::LISTS, List::Kinds(me, Kinds::Areas))
}

// Pictures.

fn picture(cx: &Cx, me: NodeId) -> (Option<(f32, f32)>, bool) {
    let Some(url) = picture_url(cx, me) else { return (None, true) };
    cx.w.show().map_or((None, false), |s| s.picture(&url))
}
fn picture_url(cx: &Cx, me: NodeId) -> Option<String> {
    let src = cx.attr(me, a::SRC).filter(|s| !s.trim().is_empty())?;
    cx.w.base_of(me).join(&src).map(|u| u.to_string())
}
pub fn html_image_element_width(cx: &mut Cx, me: NodeId) -> u32 {
    match sizes(cx, me) {
        Some(s) => (s.at[2] - s.border[1] - s.border[3] - s.padding[1] - s.padding[3]).max(0.0).round() as u32,
        None => html_image_element_natural_width(cx, me),
    }
}
pub fn html_image_element_height(cx: &mut Cx, me: NodeId) -> u32 {
    match sizes(cx, me) {
        Some(s) => (s.at[3] - s.border[0] - s.border[2] - s.padding[0] - s.padding[2]).max(0.0).round() as u32,
        None => html_image_element_natural_height(cx, me),
    }
}
pub fn set_html_image_element_width(cx: &mut Cx, me: NodeId, v: u32) {
    side(cx, me, a::WIDTH, v);
}
pub fn set_html_image_element_height(cx: &mut Cx, me: NodeId, v: u32) {
    side(cx, me, a::HEIGHT, v);
}
fn side(cx: &mut Cx, me: NodeId, name: Atom, v: u32) {
    cx.put_attr(me, name, &if v > i32::MAX as u32 { 0 } else { v }.to_string());
}
pub fn html_input_element_width(cx: &mut Cx, me: NodeId) -> u32 {
    if cx.attr(me, a::TYPE).is_some_and(|t| t.eq_ignore_ascii_case("image")) { html_image_element_width(cx, me) } else { 0 }
}
pub fn html_input_element_height(cx: &mut Cx, me: NodeId) -> u32 {
    if cx.attr(me, a::TYPE).is_some_and(|t| t.eq_ignore_ascii_case("image")) { html_image_element_height(cx, me) } else { 0 }
}
pub fn set_html_input_element_width(cx: &mut Cx, me: NodeId, v: u32) {
    side(cx, me, a::WIDTH, v);
}
pub fn set_html_input_element_height(cx: &mut Cx, me: NodeId, v: u32) {
    side(cx, me, a::HEIGHT, v);
}
pub fn html_image_element_natural_width(cx: &mut Cx, me: NodeId) -> u32 {
    picture(cx, me).0.map_or(0, |s| s.0.round() as u32)
}
pub fn html_image_element_natural_height(cx: &mut Cx, me: NodeId) -> u32 {
    picture(cx, me).0.map_or(0, |s| s.1.round() as u32)
}
pub fn html_image_element_complete(cx: &mut Cx, me: NodeId) -> bool {
    let p = picture(cx, me);
    p.0.is_some() || p.1
}
pub fn html_image_element_current_src(cx: &mut Cx, me: NodeId) -> String {
    picture_url(cx, me).unwrap_or_default()
}
pub fn html_image_element_x(cx: &mut Cx, me: NodeId) -> i32 {
    cx.w.show().map_or(0, |s| around(&s.boxes(me))[0].round() as i32)
}
pub fn html_image_element_y(cx: &mut Cx, me: NodeId) -> i32 {
    cx.w.show().map_or(0, |s| around(&s.boxes(me))[1].round() as i32)
}

// A box of its own over the page (HTML, section 4.11.4), without the layer above everything.

pub fn html_dialog_element_show(cx: &mut Cx, me: NodeId) -> Res<()> {
    cx.put_attr(me, a::OPEN, "");
    Ok(())
}
pub fn html_dialog_element_show_modal(cx: &mut Cx, me: NodeId) -> Res<()> {
    if cx.attr(me, a::OPEN).is_some() {
        return cx.fail("InvalidStateError", "the dialog is open already");
    }
    if !cx.doc().is_connected(me) {
        return cx.fail("InvalidStateError", "the dialog is not in the page");
    }
    cx.put_attr(me, a::OPEN, "");
    cx.w.ask(Ask::Modal(me));
    Ok(())
}
pub fn html_dialog_element_close(cx: &mut Cx, me: NodeId, v: Option<String>) {
    if cx.attr(me, a::OPEN).is_none() {
        return;
    }
    cx.drop_attr(me, a::OPEN);
    if let Some(v) = v {
        forms::set_state(cx, me, |s| s.value = Some(v.into()));
    }
    let f = cx.vm.host_function("", 0, move |vm, _| {
        Cx::new(vm).fire_plain(Target::Node(me), "close");
        Ok(Value::Undefined)
    });
    cx.add_task(f.into());
}
pub fn html_dialog_element_request_close(cx: &mut Cx, me: NodeId, v: Option<String>) {
    if cx.fire(Target::Node(me), i::EVENT, "cancel", Mark { cancelable: true, ..Mark::default() }, &[]) {
        html_dialog_element_close(cx, me, v);
    }
}
pub fn html_dialog_element_return_value(cx: &mut Cx, me: NodeId) -> String {
    cx.doc().el(me).and_then(|e| e.state.as_ref()).and_then(|s| s.value.as_deref()).unwrap_or("").to_owned()
}
pub fn set_html_dialog_element_return_value(cx: &mut Cx, me: NodeId, v: String) {
    forms::set_state(cx, me, |s| s.value = Some(v.into()));
}

// Drawings.

pub fn svg_element_owner_svg_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    let doc = cx.doc();
    let found = doc.ancestors(me).take_while(|&n| doc.el(n).is_some_and(|e| e.ns == Ns::Svg)).find(|&n| doc.el(n).is_some_and(|e| e.name == a::SVG));
    found
}
pub fn svg_element_viewport_element(cx: &mut Cx, me: NodeId) -> Option<NodeId> {
    svg_element_owner_svg_element(cx, me)
}
pub fn svgsvg_element_get_element_by_id(cx: &mut Cx, me: NodeId, id: String) -> Option<NodeId> {
    cx.w.by_id(me, &id)
}
/// For `HTMLFrameElement` and the like: nothing is shown in them yet, so nothing is there.
pub fn htmli_frame_element_content_document(_: &mut Cx, _: NodeId) -> Value {
    Value::Null
}
pub fn htmli_frame_element_content_window(_: &mut Cx, _: NodeId) -> Value {
    Value::Null
}
pub fn htmli_frame_element_srcdoc(cx: &mut Cx, me: NodeId) -> Res {
    cx.mark(me, Atom::new("srcdoc"))
}
pub fn set_htmli_frame_element_srcdoc(cx: &mut Cx, me: NodeId, v: Value) -> Res<()> {
    let v = cx.trusted(v)?;
    cx.put(me, Attr::plain(Atom::new("srcdoc"), &v));
    Ok(())
}
