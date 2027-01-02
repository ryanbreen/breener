//! What a click does by itself, and what the fields of a form say and send (HTML, sections 4.10 and 6.4).

use crate::bind::Cx;
use crate::events::{Mark, Target};
use crate::glue::i;
use crate::world::{fields, form_of, is_disabled, is_selected, labeled, options, Ask};
use breener_dom::{a, Atom, Document, Element, NodeId, Ns};
use bu_js::{ObjId, Value};

pub fn kind_of(e: &Element) -> String {
    let t = e.attr(a::TYPE).unwrap_or("").to_ascii_lowercase();
    match (e.name, &*t) {
        (a::BUTTON, "reset" | "button") => t,
        (a::BUTTON, _) => "submit".into(),
        (_, "hidden" | "search" | "tel" | "url" | "email" | "password" | "date" | "month" | "week" | "time" | "datetime-local" | "number" | "range" | "color"
        | "checkbox" | "radio" | "file" | "submit" | "image" | "reset" | "button") => t,
        _ => "text".into(),
    }
}
pub fn is_checkable(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| e.is(a::INPUT) && matches!(&*kind_of(e), "checkbox" | "radio"))
}
/// Whether a person can write into it.
pub fn is_text(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| e.is(a::TEXTAREA) || e.is(a::INPUT) && matches!(&*kind_of(e), "text" | "search" | "tel" | "url" | "email" | "password" | "number" | "date" | "month" | "week" | "time" | "datetime-local"))
}

pub fn has_activation(cx: &Cx, n: NodeId) -> bool {
    let doc = cx.doc();
    let Some(e) = doc.el(n) else { return false };
    if e.ns == Ns::Svg {
        return e.name == a::A && e.attr(a::HREF).is_some();
    }
    match e.name {
        a::A | a::AREA => e.attr(a::HREF).is_some(),
        a::BUTTON | a::INPUT => !is_disabled(&doc, n),
        a::SUMMARY => summary_of(&doc, n).is_some(),
        a::LABEL => true,
        _ => false,
    }
}
fn summary_of(doc: &Document, n: NodeId) -> Option<NodeId> {
    doc.parent(n).filter(|p| doc.is(*p, a::DETAILS) && doc.children(*p).find(|c| doc.is(*c, a::SUMMARY)) == Some(n))
}

/// What a click changed before anybody heard of it: whether the box was ticked, half ticked, and which one was chosen.
pub struct Before {
    checked: Option<bool>,
    half: bool,
    other: Option<NodeId>,
}
pub fn before_click(cx: &mut Cx, n: NodeId) -> Before {
    let mut out = Before { checked: None, half: false, other: None };
    let (is_box, radio, was, half) = {
        let doc = cx.doc();
        let Some(e) = doc.el(n).filter(|_| is_checkable(&doc, n)) else { return out };
        (true, kind_of(e) == "radio", e.is_checked(), e.state.as_ref().is_some_and(|s| s.indeterminate))
    };
    if is_box {
        (out.checked, out.half) = (Some(was), half);
        if radio {
            out.other = group(&cx.doc(), n).into_iter().find(|&o| o != n && cx.doc().el(o).is_some_and(Element::is_checked));
            set_checked(cx, n, true);
        } else {
            set_checked(cx, n, !was);
            set_half(cx, n, false);
        }
    }
    out
}
pub fn undo_click(cx: &mut Cx, n: NodeId, b: Before) {
    if let Some(was) = b.checked {
        set_checked(cx, n, was);
        set_half(cx, n, b.half);
        if let Some(o) = b.other {
            set_checked(cx, o, true);
        }
    }
}
pub fn after_click(cx: &mut Cx, n: NodeId, event: ObjId) {
    let (name, kind, html) = {
        let doc = cx.doc();
        let Some(e) = doc.el(n) else { return };
        (e.name, if matches!(e.name, a::INPUT | a::BUTTON) { kind_of(e) } else { String::new() }, e.ns == Ns::Html)
    };
    match name {
        a::A | a::AREA => {
            let (href, target) = { let doc = cx.doc(); let e = doc.el(n); (e.and_then(|e| e.attr(a::HREF)).map(str::to_owned), e.and_then(|e| e.attr(Atom::new("target"))).map(str::to_owned)) };
            let Some(href) = href else { return };
            if !cx.doc().is_connected(n) && !html {
                return;
            }
            let aside = target.is_some_and(|t| !t.is_empty() && !matches!(&*t.to_ascii_lowercase(), "_self" | "_top" | "_parent")) || ["metaKey", "ctrlKey"].iter().any(|k| {
                let init = cx.vm.held_by(event, crate::bind::slot::INIT);
                let v = cx.member(init, k);
                v.is_ok_and(|v| v == Value::Bool(true))
            });
            follow(cx, &href, aside);
        }
        a::SUMMARY => {
            let details = summary_of(&cx.doc(), n);
            if let Some(d) = details {
                if cx.attr(d, a::OPEN).is_some() { cx.drop_attr(d, a::OPEN) } else { cx.put_attr(d, a::OPEN, "") }
            }
        }
        a::LABEL => {
            let to = label_target(&cx.doc(), n);
            let from = cx.event_id(event).and_then(|id| cx.w.events.borrow().get(id).and_then(|e| e.target));
            // A click on the field itself comes up here too.
            if let Some(to) = to.filter(|&t| !from.and_then(Target::node).is_some_and(|f| cx.doc().holds(t, f) || cx.doc().ancestors(f).take_while(|&u| u != n).any(|u| is_interactive(&cx.doc(), u)) || is_interactive(&cx.doc(), f) && f != n)) {
                if is_text(&cx.doc(), to) {
                    focus(cx, Some(to));
                }
                click(cx, to);
            }
        }
        _ => match &*kind {
            "checkbox" | "radio" => {
                if cx.doc().is_connected(n) {
                    cx.fire(Target::Node(n), i::EVENT, "input", Mark { bubbles: true, composed: true, ..Mark::default() }, &[]);
                    cx.fire(Target::Node(n), i::EVENT, "change", Mark { bubbles: true, ..Mark::default() }, &[]);
                }
            }
            "submit" | "image" | "reset" | "button" if cx.press_for(n) => {}
            "submit" | "image" => {
                let form = form_of(&cx.doc(), n);
                if let Some(f) = form {
                    submit(cx, f, Some(n), true);
                }
            }
            "reset" => {
                let form = form_of(&cx.doc(), n);
                if let Some(f) = form {
                    reset(cx, f);
                }
            }
            _ => {}
        },
    }
}
fn is_interactive(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| matches!(e.name, a::BUTTON | a::SELECT | a::TEXTAREA | a::DETAILS | a::IFRAME) || e.name == a::INPUT || e.name == a::A && e.attr(a::HREF).is_some())
}
pub fn label_target(doc: &Document, n: NodeId) -> Option<NodeId> {
    match doc.el(n)?.attr(Atom::new("for")) {
        Some(id) => doc.all(doc.top(n)).find(|&t| doc.el(t).is_some_and(|e| e.attr(a::ID) == Some(id))).filter(|&t| labeled(doc, t) == Some(t)),
        None => labeled(doc, n),
    }
}
pub fn follow(cx: &mut Cx, href: &str, aside: bool) {
    let base = cx.w.base.borrow().clone();
    let Some(u) = base.join(href) else { return };
    if u.scheme == "javascript" {
        return cx.navigate(href, false);
    }
    cx.w.ask(Ask::Go { url: u.to_string(), replace: false, post: None, aside });
}
/// A click that a script or the keyboard makes.
pub fn click(cx: &mut Cx, n: NodeId) {
    if is_disabled(&cx.doc(), n) && cx.doc().el(n).is_some_and(|e| matches!(e.name, a::BUTTON | a::INPUT | a::SELECT | a::TEXTAREA)) {
        return;
    }
    let window = cx.vm.global().into();
    let o = cx.make_event(i::POINTER_EVENT, "click", Mark { bubbles: true, cancelable: true, composed: true, trusted: false }, None, &[("view", window), ("pointerId", (-1.0).into())]);
    cx.vm.hold_on(o.into());
    cx.dispatch(o, Target::Node(n), false);
}

/// Tell that a field says something else than when it got the focus.
pub fn tell_change(cx: &mut Cx, n: NodeId) {
    let now = value(&cx.doc(), n);
    let changed = {
        let mut s = cx.w.scripts.borrow_mut();
        s.typed.as_mut().is_some_and(|t| t.0 == n && std::mem::replace(&mut t.1, now.clone()) != now)
    };
    if changed {
        cx.fire(Target::Node(n), i::EVENT, "change", Mark { bubbles: true, ..Mark::default() }, &[]);
    }
}
/// The enter key in a field sends the form (HTML, section 4.10.22.2).
pub fn submit_by_key(cx: &mut Cx, n: NodeId) {
    let (form, button, others) = {
        let doc = cx.doc();
        let Some(form) = form_of(&doc, n) else { return };
        let all = fields(&doc, form);
        let button = all.iter().copied().find(|&n| doc.el(n).is_some_and(|e| matches!(e.name, a::BUTTON | a::INPUT) && matches!(&*kind_of(e), "submit" | "image")));
        (form, button, all.iter().filter(|&&n| is_text(&doc, n) && doc.is(n, a::INPUT)).count())
    };
    match button {
        Some(b) => click(cx, b),
        None if others <= 1 => submit(cx, form, None, true),
        None => {}
    }
}

/// The round buttons of which only one is chosen.
pub fn group(doc: &Document, n: NodeId) -> Vec<NodeId> {
    let Some(name) = doc.el(n).and_then(|e| e.attr(a::NAME)).filter(|n| !n.is_empty()) else { return vec![n] };
    let (top, form) = (doc.top(n), form_of(doc, n));
    doc.all(top).filter(|&o| doc.el(o).is_some_and(|e| e.is(a::INPUT) && e.attr(a::NAME) == Some(name) && kind_of(e) == "radio") && form_of(doc, o) == form).collect()
}
pub fn set_checked(cx: &mut Cx, n: NodeId, to: bool) {
    let others = { let doc = cx.doc(); if to && doc.el(n).is_some_and(|e| kind_of(e) == "radio") { group(&doc, n) } else { vec![] } };
    for o in others.into_iter().filter(|&o| o != n) {
        set_state(cx, o, |s| s.checked = Some(false));
    }
    set_state(cx, n, |s| s.checked = Some(to));
}
pub fn set_half(cx: &mut Cx, n: NodeId, to: bool) {
    if cx.doc().el(n).is_some_and(|e| e.state.as_ref().is_some_and(|s| s.indeterminate) != to) {
        set_state(cx, n, |s| s.indeterminate = to);
    }
}
pub fn set_state(cx: &mut Cx, n: NodeId, f: impl FnOnce(&mut breener_dom::State)) {
    let mut doc = cx.w.doc.borrow_mut();
    if let Some(e) = doc.el_mut(n) {
        f(e.state());
    }
    doc.note(breener_dom::Change::State(n));
}

/// What a field says now.
pub fn value(doc: &Document, n: NodeId) -> String {
    let Some(e) = doc.el(n) else { return String::new() };
    let own = e.state.as_ref().and_then(|s| s.value.as_deref());
    match e.name {
        a::TEXTAREA => own.map_or_else(|| doc.own_text(n), str::to_owned),
        a::SELECT => options(doc, n).into_iter().find(|&o| is_selected(doc, n, o)).map_or(String::new(), |o| option_value(doc, o)),
        a::OPTION => option_value(doc, n),
        a::INPUT => match &*kind_of(e) {
            "checkbox" | "radio" => e.attr(a::VALUE).unwrap_or("on").to_owned(),
            "hidden" | "submit" | "image" | "reset" | "button" => e.attr(a::VALUE).unwrap_or("").to_owned(),
            "file" => String::new(),
            kind => sanitize(kind, own.unwrap_or_else(|| e.attr(a::VALUE).unwrap_or("")), e),
        },
        _ => e.attr(a::VALUE).unwrap_or("").to_owned(),
    }
}
fn sanitize(kind: &str, text: &str, e: &Element) -> String {
    let flat = || text.replace(['\n', '\r'], "");
    match kind {
        "email" | "url" => flat().trim().to_owned(),
        "number" => if crate::bind::real_number(text).is_some() && !text.starts_with([' ', '+']) { text.to_owned() } else { String::new() },
        "range" => {
            let number = |name: &str| e.attr(Atom::new(name)).and_then(crate::bind::real_number);
            let (low, high) = (number("min").unwrap_or(0.0), number("max").unwrap_or(100.0));
            let v = crate::bind::real_number(text).unwrap_or(low + (high - low).max(0.0) / 2.0);
            let step = number("step").filter(|s| *s > 0.0).unwrap_or(1.0);
            let v = v.min(high).max(low);
            let v = if e.attr(Atom::new("step")) == Some("any") { v } else { (low + ((v - low) / step).round() * step).min(high.max(low)) };
            format!("{v}")
        }
        "color" => {
            let t = text.trim().to_ascii_lowercase();
            if t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit()) { t } else { "#000000".into() }
        }
        _ => flat(),
    }
}
pub fn option_value(doc: &Document, n: NodeId) -> String {
    doc.el(n).and_then(|e| e.attr(a::VALUE)).map_or_else(|| option_text(doc, n), str::to_owned)
}
pub fn option_text(doc: &Document, n: NodeId) -> String {
    doc.text(n).split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn set_value(cx: &mut Cx, n: NodeId, text: &str) {
    let (name, kind) = { let doc = cx.doc(); let Some(e) = doc.el(n) else { return }; (e.name, if e.name == a::INPUT { kind_of(e) } else { String::new() }) };
    match name {
        a::SELECT => {
            let all = options(&cx.doc(), n);
            let found = all.iter().copied().find(|&o| option_value(&cx.doc(), o) == text);
            select(cx, n, found);
        }
        a::INPUT if matches!(&*kind, "hidden" | "submit" | "image" | "reset" | "button" | "checkbox" | "radio") => cx.put_attr(n, a::VALUE, text),
        a::INPUT if kind == "file" => {}
        _ => {
            let text = text.replace("\r\n", "\n");
            let end = text.chars().count() as u32;
            set_state(cx, n, |s| (s.value, s.chosen) = (Some(text.into()), Some((end, end))));
        }
    }
}
/// Choose one option of a list, or none.
pub fn select(cx: &mut Cx, n: NodeId, option: Option<NodeId>) {
    let all = options(&cx.w.doc.borrow(), n);
    for o in all {
        set_state(cx, o, |s| (s.checked, s.indeterminate) = (Some(Some(o) == option), option.is_none()));
    }
}

/// The names and the values that a form sends.
pub fn entries(cx: &Cx, form: NodeId, button: Option<NodeId>) -> Vec<(String, String)> {
    let doc = cx.doc();
    let mut out = vec![];
    for n in fields(&doc, form) {
        let Some(e) = doc.el(n) else { continue };
        if is_disabled(&doc, n) || doc.ancestors(n).any(|u| doc.is(u, a::DATALIST)) {
            continue;
        }
        let kind = if matches!(e.name, a::INPUT | a::BUTTON) { kind_of(e) } else { String::new() };
        if matches!(&*kind, "submit" | "image" | "reset" | "button") && Some(n) != button || matches!(&*kind, "checkbox" | "radio") && !e.is_checked() {
            continue;
        }
        let name = e.attr(a::NAME).unwrap_or("");
        if name.is_empty() || matches!(e.name, a::OBJECT | a::OUTPUT | a::FIELDSET) {
            continue;
        }
        if e.name == a::SELECT {
            out.extend(options(&doc, n).into_iter().filter(|&o| is_selected(&doc, n, o) && !is_disabled(&doc, o)).map(|o| (name.to_owned(), option_value(&doc, o))));
        } else {
            out.push((name.to_owned(), value(&doc, n)));
        }
    }
    out
}
/// Names and values as an address or a body has them (URL, section 5.2).
pub fn encoded(all: &[(String, String)]) -> String {
    let one = |t: &str| {
        let mut out = String::new();
        for b in t.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    };
    all.iter().map(|(k, v)| format!("{}={}", one(k), one(v))).collect::<Vec<_>>().join("&")
}
pub fn submit(cx: &mut Cx, form: NodeId, button: Option<NodeId>, ask: bool) {
    if !cx.doc().is_connected(form) {
        return;
    }
    if ask {
        let no_check = cx.attr(form, Atom::new("novalidate")).is_some() || button.is_some_and(|b| cx.attr(b, Atom::new("formnovalidate")).is_some());
        if !no_check && !check(cx, form, true) {
            return;
        }
        let by = button.map_or(Value::Null, |b| cx.wrap(b));
        if !cx.fire(Target::Node(form), i::SUBMIT_EVENT, "submit", Mark { bubbles: true, cancelable: true, ..Mark::default() }, &[("submitter", by)]) {
            return;
        }
        if !cx.doc().is_connected(form) {
            return;
        }
    }
    let dialog = { let doc = cx.doc(); let d = doc.ancestors(form).find(|&n| doc.is(n, a::DIALOG)); d };
    let way = button.and_then(|b| cx.attr(b, Atom::new("formmethod"))).or_else(|| cx.attr(form, Atom::new("method")));
    if way.is_some_and(|w| w.eq_ignore_ascii_case("dialog")) {
        if let Some(d) = dialog {
            let said = button.and_then(|b| cx.attr(b, a::VALUE));
            cx.close_dialog(d, said);
        }
        return;
    }
    let own = |cx: &Cx, of_form: &str, of_button: &str| button.and_then(|b| cx.attr(b, Atom::new(of_button))).or_else(|| cx.attr(form, Atom::new(of_form)));
    let action = own(cx, "action", "formaction").filter(|t| !t.is_empty());
    let method = own(cx, "method", "formmethod").unwrap_or_default().to_ascii_lowercase();
    let aside = own(cx, "target", "formtarget").is_some_and(|t| t.eq_ignore_ascii_case("_blank"));
    let base = cx.w.base.borrow().clone();
    let url = match action {
        Some(u) => base.join(&u),
        None => Some(cx.w.url().bare()),
    };
    let Some(mut url) = url.filter(|u| u.scheme != "javascript") else { return };
    let text = encoded(&entries(cx, form, button));
    let post = if method == "post" {
        Some(("application/x-www-form-urlencoded".to_owned(), text.into_bytes()))
    } else {
        url.query = Some(text);
        url.fragment = None;
        None
    };
    cx.w.ask(Ask::Go { url: url.to_string(), replace: false, post, aside });
}
pub fn reset(cx: &mut Cx, form: NodeId) {
    if !cx.fire(Target::Node(form), i::EVENT, "reset", Mark { bubbles: true, cancelable: true, ..Mark::default() }, &[]) {
        return;
    }
    let all = fields(&cx.doc(), form);
    for n in all {
        let below = options(&cx.doc(), n);
        for n in below.into_iter().chain([n]) {
            set_state(cx, n, |s| (s.value, s.checked, s.indeterminate, s.chosen) = (None, None, false, None));
        }
    }
}
/// What is wrong with a field, by the names of ValidityState.
pub fn wrong(doc: &Document, n: NodeId) -> Vec<&'static str> {
    let Some(e) = doc.el(n) else { return vec![] };
    let barred = is_disabled(doc, n) || e.attr(Atom::new("readonly")).is_some() || doc.ancestors(n).any(|u| doc.is(u, a::DATALIST));
    if barred || !matches!(e.name, a::INPUT | a::SELECT | a::TEXTAREA) {
        return vec![];
    }
    let kind = if e.name == a::INPUT { kind_of(e) } else { String::new() };
    if matches!(&*kind, "hidden" | "reset" | "button" | "submit" | "image") {
        return vec![];
    }
    let v = value(doc, n);
    let mut out = vec![];
    let number = |name: &str| e.attr(Atom::new(name)).and_then(crate::bind::real_number);
    if e.attr(Atom::new("required")).is_some() {
        let missing = match &*kind {
            "checkbox" => !e.is_checked(),
            "radio" => !group(doc, n).iter().any(|&o| doc.el(o).is_some_and(Element::is_checked)),
            _ => v.is_empty(),
        };
        if missing {
            out.push("valueMissing");
        }
    }
    if v.is_empty() {
        return out;
    }
    let is_mail = |t: &str| t.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !a.contains(|c: char| c.is_whitespace() || "()<>[],;:\\\"".contains(c)) && b.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !p.starts_with('-') && !p.ends_with('-')));
    if kind == "email" && !is_mail(&v) || kind == "url" && breener_url::Url::parse(&v).is_none() {
        out.push("typeMismatch");
    }
    if matches!(&*kind, "number" | "range") {
        let Some(own) = crate::bind::real_number(&v) else { return out };
        if number("min").is_some_and(|m| own < m) {
            out.push("rangeUnderflow");
        }
        if number("max").is_some_and(|m| own > m) {
            out.push("rangeOverflow");
        }
        let step = number("step").filter(|s| *s > 0.0).unwrap_or(1.0);
        let off = (own - number("min").unwrap_or(0.0)) / step;
        if e.attr(Atom::new("step")) != Some("any") && (off - off.round()).abs() > 1e-7 {
            out.push("stepMismatch");
        }
    }
    let dirty = e.state.as_ref().is_some_and(|s| s.value.is_some());
    let count = v.encode_utf16().count() as f64;
    if dirty && number("maxlength").is_some_and(|m| m >= 0.0 && count > m) {
        out.push("tooLong");
    }
    if dirty && number("minlength").is_some_and(|m| count < m) {
        out.push("tooShort");
    }
    out
}
/// Whether all fields of a form say what they may say. SHOW brings a person to the first that does not.
pub fn check(cx: &mut Cx, form: NodeId, show: bool) -> bool {
    let all = if cx.doc().is(form, a::FORM) { fields(&cx.doc(), form) } else { vec![form] };
    let (mut first, mut bad) = (None, false);
    for n in all {
        if !is_valid(cx, n) {
            bad = true;
            let nobody_minds = cx.fire(Target::Node(n), i::EVENT, "invalid", Mark { cancelable: true, ..Mark::default() }, &[]);
            if nobody_minds && first.is_none() {
                first = Some(n);
            }
        }
    }
    if let (Some(n), true) = (first, show) {
        focus(cx, Some(n));
    }
    !bad
}
pub fn is_valid(cx: &mut Cx, n: NodeId) -> bool {
    let custom = cx.w.scripts.borrow().stored(cx.vm, "validity");
    if !wrong(&cx.w.doc.borrow(), n).is_empty() {
        return false;
    }
    let own = cx.wrap(n);
    let told = cx.vm.call(custom, Value::Undefined, &[own]);
    !matches!(told, Ok(v) if cx.vm.truthy(v))
}

pub fn attr_changed(cx: &mut Cx, n: NodeId, name: Atom, new: Option<&str>) {
    if name == a::OPEN && cx.doc().is(n, a::DETAILS) {
        let states = if new.is_some() { ("closed", "open") } else { ("open", "closed") };
        let f = cx.vm.host_function("", 0, move |vm, _| {
            let cx = &mut Cx::new(vm);
            let own = [("oldState", cx.vm.text(states.0)), ("newState", cx.vm.text(states.1))];
            cx.fire(Target::Node(n), i::TOGGLE_EVENT, "toggle", Mark::default(), &own);
            Ok(Value::Undefined)
        });
        cx.add_task(f.into());
    }
}

/// Whether an element can have the focus, and where it stands among those that the tab key goes through.
pub fn tab_index(doc: &Document, n: NodeId) -> Option<i32> {
    let e = doc.el(n)?;
    if let Some(own) = e.attr(Atom::new("tabindex")).and_then(crate::bind::whole_number) {
        return Some(own as i32);
    }
    let usual = match e.name {
        a::A | a::AREA => e.attr(a::HREF).is_some(),
        a::BUTTON | a::SELECT | a::TEXTAREA => !is_disabled(doc, n),
        a::INPUT => !is_disabled(doc, n) && kind_of(e) != "hidden",
        a::SUMMARY => summary_of(doc, n).is_some(),
        a::IFRAME => true,
        _ => e.attr(Atom::new("contenteditable")).is_some_and(|v| !v.eq_ignore_ascii_case("false")),
    };
    usual.then_some(0)
}
/// Move the focus, and tell those who lose and get it.
pub fn focus(cx: &mut Cx, to: Option<NodeId>) {
    let to = to.filter(|&n| { let doc = cx.doc(); doc.alive(n).is_some() && doc.is_shown(n) && tab_index(&doc, n).is_some() });
    let from = cx.w.focus.get();
    if from == to {
        return;
    }
    cx.w.focus.set(to);
    cx.w.by_keys.set(cx.w.keys.get());
    for n in [from, to].into_iter().flatten() {
        if cx.doc().alive(n).is_some() {
            cx.w.doc.borrow_mut().note(breener_dom::Change::State(n));
        }
    }
    let view = cx.vm.global().into();
    let tell = |cx: &mut Cx, n: Option<NodeId>, other: Option<NodeId>, kinds: [(&str, bool); 2]| {
        let Some(n) = n.filter(|n| cx.doc().alive(*n).is_some()) else { return };
        for (kind, bubbles) in kinds {
            if cx.is_heard(kind, Target::Node(n)) {
                let other = other.filter(|o| cx.doc().alive(*o).is_some()).map(Target::Node);
                let o = cx.make_event(i::FOCUS_EVENT, kind, Mark { bubbles, composed: true, trusted: true, cancelable: false }, other, &[("view", view)]);
                cx.vm.hold_on(o.into());
                cx.dispatch(o, Target::Node(n), false);
            }
        }
    };
    if let Some(n) = from {
        let typed = cx.w.scripts.borrow_mut().typed.take();
        if let Some(before) = typed.filter(|t| t.0 == n) {
            if cx.doc().alive(n).is_some() && before.1 != value(&cx.doc(), n) {
                cx.fire(Target::Node(n), i::EVENT, "change", Mark { bubbles: true, ..Mark::default() }, &[]);
            }
        }
    }
    tell(cx, from, to, [("blur", false), ("focusout", true)]);
    if let Some(n) = to {
        let now = value(&cx.doc(), n);
        cx.w.scripts.borrow_mut().typed = Some((n, now));
    }
    tell(cx, to, from, [("focus", false), ("focusin", true)]);
    cx.w.ask(Ask::Focus(to));
}
