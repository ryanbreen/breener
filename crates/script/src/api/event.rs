//! Event and its like, EventTarget, MutationObserver, and their records (DOM, sections 2 and 4.3).

use crate::bind::{class, slot, Cx};
use crate::events::{Event, Mark, Target};
use crate::glue::i;
use crate::observe::{Observer, Watch, What};
use crate::world::List;
use breener_dom::{Atom, NodeId};
use bu_js::{Call, Res, Value, Vm};

fn with<T>(cx: &Cx, me: u64, f: impl FnOnce(&Event) -> T, or: T) -> T {
    match cx.w.events.borrow().get(me) {
        Some(e) => f(e),
        None => or,
    }
}
fn change(cx: &Cx, me: u64, f: impl FnOnce(&mut Event)) {
    if let Some(e) = cx.w.events.borrow_mut().get_mut(me) {
        f(e);
    }
}
pub fn event_type(cx: &mut Cx, me: u64) -> String {
    with(cx, me, |e| e.kind.as_str().to_owned(), String::new())
}
pub fn event_target(cx: &mut Cx, me: u64) -> Option<Target> {
    with(cx, me, |e| e.target, None)
}
pub fn event_src_element(cx: &mut Cx, me: u64) -> Option<Target> {
    event_target(cx, me)
}
pub fn event_current_target(cx: &mut Cx, me: u64) -> Option<Target> {
    with(cx, me, |e| e.current, None)
}
pub fn event_event_phase(cx: &mut Cx, me: u64) -> u32 {
    with(cx, me, |e| u32::from(e.phase), 0)
}
pub fn event_composed_path(cx: &mut Cx, me: u64) -> Vec<Value> {
    let (path, current) = with(cx, me, |e| (e.path.clone(), e.current), (vec![], None));
    let Some(current) = current else { return vec![] };
    // What is in a closed tree, only that tree itself is told.
    let all: Vec<Target> = path.iter().map(|s| s.at).filter(|at| {
        let (Some(n), doc) = (at.node(), cx.doc()) else { return true };
        let mut top = doc.top(n);
        while let Some(s) = doc.shadow(top) {
            let sees = current.node().is_some_and(|c| {
                let mut at = doc.top(c);
                loop {
                    if at == top {
                        break true;
                    }
                    match doc.shadow(at) { Some(s) => at = doc.top(s.host), None => break false }
                }
            });
            if !s.open && !sees {
                return false;
            }
            top = doc.top(s.host);
        }
        true
    }).collect();
    all.into_iter().map(|t| cx.target_value(t)).collect()
}
pub fn event_stop_propagation(cx: &mut Cx, me: u64) {
    change(cx, me, |e| e.stopped = true);
}
pub fn event_cancel_bubble(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| e.stopped, false)
}
pub fn set_event_cancel_bubble(cx: &mut Cx, me: u64, v: bool) {
    if v {
        event_stop_propagation(cx, me);
    }
}
pub fn event_stop_immediate_propagation(cx: &mut Cx, me: u64) {
    change(cx, me, |e| (e.stopped, e.stopped_now) = (true, true));
}
pub fn event_bubbles(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| e.mark.bubbles, false)
}
pub fn event_cancelable(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| e.mark.cancelable, false)
}
pub fn event_composed(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| e.mark.composed, false)
}
pub fn event_return_value(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| !e.canceled, true)
}
pub fn set_event_return_value(cx: &mut Cx, me: u64, v: bool) {
    if !v {
        cx.cancel(me);
    }
}
pub fn before_unload_event_return_value(_: &mut Cx, _: u64) -> &'static str {
    ""
}
pub fn set_before_unload_event_return_value(cx: &mut Cx, me: u64, _: String) {
    cx.cancel(me);
}
pub fn event_prevent_default(cx: &mut Cx, me: u64) {
    cx.cancel(me);
}
pub fn event_default_prevented(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| e.canceled, false)
}
pub fn event_is_trusted(cx: &mut Cx, me: u64) -> bool {
    with(cx, me, |e| e.mark.trusted, false)
}
pub fn event_time_stamp(cx: &mut Cx, me: u64) -> f64 {
    with(cx, me, |e| e.time, 0.0)
}
fn again(cx: &Cx, me: u64, kind: &str, bubbles: bool, cancelable: bool) -> bool {
    let going = with(cx, me, |e| e.going, true);
    if !going {
        change(cx, me, |e| {
            e.kind = Atom::new(kind);
            e.mark = Mark { bubbles, cancelable, ..e.mark };
            (e.ready, e.stopped, e.stopped_now, e.canceled, e.target) = (true, false, false, false, None);
            e.mark.trusted = false;
        });
    }
    !going
}
pub fn event_init_event(cx: &mut Cx, me: u64, kind: String, bubbles: bool, cancelable: bool) {
    again(cx, me, &kind, bubbles, cancelable);
}
/// The same for the events that have more, whose further arguments go into what the event was made with.
fn init(cx: &mut Cx, me: u64, all: &[Value], names: &[&str], numbers: bool) -> Res<()> {
    let arg = |n: usize| all.get(n).copied().unwrap_or(Value::Undefined);
    let kind = cx.text(arg(0))?;
    let (bubbles, cancelable) = (cx.truth(arg(1))?, cx.truth(arg(2))?);
    if !again(cx, me, &kind, bubbles, cancelable) {
        return Ok(());
    }
    let Some(o) = cx.vm.outside(class::EVENT, me) else { return Ok(()) };
    let Some(to) = cx.vm.held_by(o, slot::INIT).obj() else { return Ok(()) };
    for (n, name) in names.iter().enumerate() {
        let v = arg(n + 3);
        let v = if *name == "relatedTarget" {
            let t = cx.target_of(v);
            change(cx, me, |e| e.related = t);
            continue;
        } else if name.ends_with("Key") {
            cx.truth(v)?.into()
        } else if numbers && *name != "view" {
            f64::from(cx.whole::<i32>(v)?).into()
        } else if v.is_undefined() && *name != "detail" {
            Value::Null
        } else {
            v
        };
        cx.vm.define_visible(to, name, v);
    }
    Ok(())
}
pub fn custom_event_init_custom_event(cx: &mut Cx, me: u64, kind: String, bubbles: bool, cancelable: bool, detail: Value) -> Res<()> {
    let kind = cx.vm.text(kind);
    let detail = if detail.is_undefined() { Value::Null } else { detail };
    init(cx, me, &[kind, bubbles.into(), cancelable.into(), detail], &["detail"], false)
}
pub fn ui_event_init_ui_event(cx: &mut Cx, me: u64, kind: String, bubbles: bool, cancelable: bool, view: Value, detail: i32) -> Res<()> {
    let kind = cx.vm.text(kind);
    init(cx, me, &[kind, bubbles.into(), cancelable.into(), view, f64::from(detail).into()], &["view", "detail"], true)
}
#[allow(clippy::too_many_arguments)]
pub fn keyboard_event_init_keyboard_event(cx: &mut Cx, me: u64, kind: String, bubbles: bool, cancelable: bool, view: Value, key: String, location: u32, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Res<()> {
    let (kind, key) = (cx.vm.text(kind), cx.vm.text(key));
    let all = [kind, bubbles.into(), cancelable.into(), view, key, f64::from(location).into(), ctrl.into(), alt.into(), shift.into(), meta.into()];
    init(cx, me, &all, &["view", "key", "location", "ctrlKey", "altKey", "shiftKey", "metaKey"], false)
}
#[allow(clippy::too_many_arguments)]
pub fn mouse_event_init_mouse_event(
    cx: &mut Cx, me: u64, kind: String, bubbles: bool, cancelable: bool, view: Value, detail: i32, sx: i32, sy: i32, x: i32, y: i32,
    ctrl: bool, alt: bool, shift: bool, meta: bool, button: i32, related: Value,
) -> Res<()> {
    let kind = cx.vm.text(kind);
    let n = |n: i32| f64::from(n).into();
    let all = [kind, bubbles.into(), cancelable.into(), view, n(detail), n(sx), n(sy), n(x), n(y), ctrl.into(), alt.into(), shift.into(), meta.into(), n(button), related];
    init(cx, me, &all, &["view", "detail", "screenX", "screenY", "clientX", "clientY", "ctrlKey", "altKey", "shiftKey", "metaKey", "button", "relatedTarget"], true)
}

// Where the pointer is.

fn mouse(cx: &mut Cx, me: u64, name: &str) -> Res<f64> {
    let v = cx.event_member(me, name)?;
    cx.any_number(v)
}
fn scroll(cx: &Cx) -> (f32, f32) {
    cx.w.show().map_or((0.0, 0.0), |s| s.scroll())
}
pub fn mouse_event_page_x(cx: &mut Cx, me: u64) -> Res<f64> {
    Ok(mouse(cx, me, "clientX")? + f64::from(scroll(cx).0))
}
pub fn mouse_event_page_y(cx: &mut Cx, me: u64) -> Res<f64> {
    Ok(mouse(cx, me, "clientY")? + f64::from(scroll(cx).1))
}
pub fn mouse_event_x(cx: &mut Cx, me: u64) -> Res<f64> {
    mouse(cx, me, "clientX")
}
pub fn mouse_event_y(cx: &mut Cx, me: u64) -> Res<f64> {
    mouse(cx, me, "clientY")
}
fn corner(cx: &mut Cx, me: u64) -> (f32, f32) {
    let Some(n) = event_target(cx, me).and_then(Target::node) else { return (0.0, 0.0) };
    super::element::sizes(cx, n).map_or((0.0, 0.0), |s| (s.at[0] + s.border[3], s.at[1] + s.border[0]))
}
pub fn mouse_event_offset_x(cx: &mut Cx, me: u64) -> Res<f64> {
    Ok(mouse_event_page_x(cx, me)? - f64::from(corner(cx, me).0))
}
pub fn mouse_event_offset_y(cx: &mut Cx, me: u64) -> Res<f64> {
    Ok(mouse_event_page_y(cx, me)? - f64::from(corner(cx, me).1))
}
pub fn mouse_event_layer_x(cx: &mut Cx, me: u64) -> Res<f64> {
    mouse_event_page_x(cx, me)
}
pub fn mouse_event_layer_y(cx: &mut Cx, me: u64) -> Res<f64> {
    mouse_event_page_y(cx, me)
}
fn modifier(cx: &mut Cx, me: u64, name: &str) -> Res<bool> {
    let key = match name {
        "Alt" => "altKey",
        "Control" => "ctrlKey",
        "Meta" => "metaKey",
        "Shift" => "shiftKey",
        other => return { let v = cx.event_member(me, &format!("modifier{other}"))?; cx.truth(v) },
    };
    let v = cx.event_member(me, key)?;
    cx.truth(v)
}
pub fn mouse_event_get_modifier_state(cx: &mut Cx, me: u64, name: String) -> Res<bool> {
    modifier(cx, me, &name)
}
pub fn keyboard_event_get_modifier_state(cx: &mut Cx, me: u64, name: String) -> Res<bool> {
    modifier(cx, me, &name)
}
pub fn pointer_event_get_coalesced_events(_: &mut Cx, _: u64) -> Vec<Value> {
    vec![]
}
pub fn pointer_event_get_predicted_events(_: &mut Cx, _: u64) -> Vec<Value> {
    vec![]
}
pub fn input_event_get_target_ranges(_: &mut Cx, _: u64) -> Vec<Value> {
    vec![]
}

// Targets.

pub fn event_target_constructor(vm: &mut bu_js::Vm, c: &bu_js::Call) -> Res {
    let cx = &mut Cx::new(vm);
    cx.by_new(c, "EventTarget")?;
    let usual = cx.proto(i::EVENT_TARGET);
    let proto = cx.vm.wanted_proto(c, usual)?;
    cx.w.plain.set(cx.w.plain.get() + 1);
    let id = cx.w.plain.get();
    Ok(cx.vm.new_outside(class::TARGET, id, proto).into())
}
pub fn event_target_add_event_listener(cx: &mut Cx, me: Target, kind: String, f: Value, options: Value) -> Res<()> {
    let capture;
    let (mut once, mut passive, mut signal) = (false, None, Value::Undefined);
    if options.is_object() {
        let v = cx.member(options, "capture")?;
        capture = cx.truth(v)?;
        let v = cx.member(options, "once")?;
        once = cx.truth(v)?;
        let v = cx.member(options, "passive")?;
        if !v.is_undefined() {
            passive = Some(cx.truth(v)?);
        }
        signal = cx.member(options, "signal")?;
        if !signal.is_undefined() && !signal.is_object() {
            return cx.type_error("the signal is no AbortSignal");
        }
    } else {
        capture = cx.truth(options)?;
    }
    if !f.is_nullish() && !f.is_object() {
        return cx.type_error("the listener is neither a function nor an object");
    }
    if signal.is_object() {
        let v = cx.member(signal, "aborted")?;
        if cx.truth(v)? {
            return Ok(());
        }
    }
    if f.is_nullish() {
        return Ok(());
    }
    let added = cx.add_listener(me, &kind, f, capture, once, passive);
    if let (Some(number), true) = (added, signal.is_object()) {
        let stop = cx.vm.host_function("", 0, move |vm, _| {
            Cx::new(vm).drop_listener(me, number);
            Ok(Value::Undefined)
        });
        let tie = cx.w.stored(cx.vm, "onAbort");
        cx.vm.call(tie, Value::Undefined, &[signal, stop.into()])?;
    }
    Ok(())
}
pub fn event_target_remove_event_listener(cx: &mut Cx, me: Target, kind: String, f: Value, options: Value) -> Res<()> {
    let v = if options.is_object() { cx.member(options, "capture")? } else { options };
    let capture = cx.truth(v)?;
    if !f.is_nullish() && !f.is_object() {
        return cx.type_error("the listener is neither a function nor an object");
    }
    cx.remove_listener(me, &kind, f, capture);
    Ok(())
}
pub fn event_target_dispatch_event(cx: &mut Cx, me: Target, event: u64) -> Res<bool> {
    let (going, ready) = with(cx, event, |e| (e.going, e.ready), (true, false));
    if going || !ready {
        return cx.fail("InvalidStateError", "the event is not ready, or happens already");
    }
    let Some(o) = cx.vm.outside(class::EVENT, event) else { return Ok(true) };
    change(cx, event, |e| e.mark.trusted = false);
    Ok(cx.dispatch(o, me, false))
}

// Observers.

pub fn mutation_observer_constructor(vm: &mut Vm, c: &Call) -> Res {
    let cx = &mut Cx::new(vm);
    cx.by_new(c, "MutationObserver")?;
    let f = c.arg(cx.vm, 0);
    if !cx.vm.is_callable(f) {
        return cx.type_error("an observer needs a function");
    }
    let usual = cx.proto(i::MUTATION_OBSERVER);
    let proto = cx.vm.wanted_proto(c, usual)?;
    let id = cx.w.observers.borrow_mut().add(Observer { watches: vec![], records: vec![] });
    let o = cx.vm.new_outside(class::OBSERVER, id, proto);
    cx.vm.hold_in(o, 0, f);
    Ok(o.into())
}
pub fn mutation_observer_observe(cx: &mut Cx, me: u64, n: NodeId, options: Value) -> Res<()> {
    let some = |cx: &mut Cx, name: &str| { let v = cx.member(options, name)?; if v.is_undefined() { Ok(None) } else { cx.truth(v).map(Some) } };
    let old_attribute = some(cx, "attributeOldValue")?;
    let (attributes, old_text, text) = (some(cx, "attributes")?, some(cx, "characterDataOldValue")?, some(cx, "characterData")?);
    let (children, below) = (some(cx, "childList")?.unwrap_or(false), some(cx, "subtree")?.unwrap_or(false));
    let v = cx.member(options, "attributeFilter")?;
    let names = if v.is_undefined() {
        None
    } else {
        let all = cx.vm.list_of(v)?;
        let mut out = vec![];
        for v in all {
            out.push(cx.text(v)?);
        }
        Some(out)
    };
    let attributes_ = attributes.unwrap_or(old_attribute.is_some() || names.is_some());
    let text_ = text.unwrap_or(old_text.is_some());
    if !children && !attributes_ && !text_ {
        return cx.type_error("there is nothing to watch for");
    }
    if !attributes_ && (old_attribute == Some(true) || names.is_some()) || !text_ && old_text == Some(true) {
        return cx.type_error("the options do not go together");
    }
    let new = Watch { node: n, children, attributes: attributes_, text: text_, below, old_attribute: old_attribute.unwrap_or(false), old_text: old_text.unwrap_or(false), names, follows: None };
    if let Some(o) = cx.w.observers.borrow_mut().get_mut(me) {
        o.watches.retain(|w| w.follows != Some(n) && w.node != n);
        o.watches.push(new);
    }
    Ok(())
}
pub fn mutation_observer_disconnect(cx: &mut Cx, me: u64) {
    if let Some(o) = cx.w.observers.borrow_mut().get_mut(me) {
        o.watches.clear();
        o.records.clear();
    }
}
pub fn mutation_observer_take_records(cx: &mut Cx, me: u64) -> Value {
    let all = cx.w.observers.borrow_mut().get_mut(me).map(|o| std::mem::take(&mut o.records)).unwrap_or_default();
    cx.record_list(all)
}
macro_rules! of_record {
    ($cx:ident, $me:ident, $r:ident, $($body:tt)*) => {{
        let all = $cx.w.records.borrow();
        let Some($r) = all.get($me) else { return Default::default() };
        $($body)*
    }};
}
pub fn mutation_record_type(cx: &mut Cx, me: u64) -> &'static str {
    of_record!(cx, me, r, match r.what { What::Attributes => "attributes", What::Text => "characterData", What::Children => "childList" })
}
pub fn mutation_record_target(cx: &mut Cx, me: u64) -> Option<NodeId> {
    of_record!(cx, me, r, Some(r.target))
}
pub fn mutation_record_added_nodes(cx: &mut Cx, me: u64) -> Value {
    nodes_of(cx, me, 0)
}
pub fn mutation_record_removed_nodes(cx: &mut Cx, me: u64) -> Value {
    nodes_of(cx, me, 1)
}
fn nodes_of(cx: &mut Cx, me: u64, place: usize) -> Value {
    let Some(own) = cx.record_object(me) else { return Value::Null };
    let known = cx.vm.held_by(own, place);
    if known.is_object() {
        return known;
    }
    let all = cx.w.records.borrow().get(me).map(|r| if place == 0 { r.added.clone() } else { r.removed.clone() }).unwrap_or_default();
    let list = cx.list(List::Fixed(all));
    cx.vm.hold_in(own, place, list);
    list
}
pub fn mutation_record_previous_sibling(cx: &mut Cx, me: u64) -> Option<NodeId> {
    of_record!(cx, me, r, r.prev)
}
pub fn mutation_record_next_sibling(cx: &mut Cx, me: u64) -> Option<NodeId> {
    of_record!(cx, me, r, r.next)
}
pub fn mutation_record_attribute_name(cx: &mut Cx, me: u64) -> Option<String> {
    of_record!(cx, me, r, r.name.map(|n| n.as_str().to_owned()))
}
pub fn mutation_record_attribute_namespace(cx: &mut Cx, me: u64) -> Option<&'static str> {
    of_record!(cx, me, r, r.ns.url())
}
pub fn mutation_record_old_value(cx: &mut Cx, me: u64) -> Option<String> {
    of_record!(cx, me, r, r.old.clone())
}
