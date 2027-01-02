//! Events: who hears them, and the way that one goes through the tree (DOM, section 2).

use crate::policy::Inline;
use crate::bind::{class, init_of, slot, Cx};
use crate::forms;
use crate::glue::i;
use breener_dom::{a, Atom, Kind, NodeId, Ns};
use bu_js::{Call, Name, ObjId, Res, Value, Vm};
use std::rc::Rc;

/// What an event can happen to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Target {
    Node(NodeId),
    Window,
    Plain(u64),
}

pub struct Event {
    pub kind: Atom,
    pub target: Option<Target>,
    pub current: Option<Target>,
    pub related: Option<Target>,
    pub path: Vec<Step>,
    pub phase: u8,
    pub mark: Mark,
    pub stopped: bool,
    pub stopped_now: bool,
    pub canceled: bool,
    pub passive: bool,
    pub going: bool,
    /// `createEvent` makes one that `initEvent` has to finish.
    pub ready: bool,
    pub time: f64,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mark {
    pub bubbles: bool,
    pub cancelable: bool,
    pub composed: bool,
    pub trusted: bool,
}
#[derive(Clone, Debug)]
pub struct Step {
    pub at: Target,
    /// What the event happened to, as this place sees it. None where that is the same as for the place before.
    pub target: Option<Target>,
    pub related: Option<Target>,
    pub is_closed: bool,
    pub slot_in_closed: bool,
}
#[derive(Clone)]
pub struct Listener {
    pub kind: Atom,
    /// Where the wrapper keeps the function.
    pub slot: usize,
    pub capture: bool,
    pub once: bool,
    pub passive: Option<bool>,
    /// It is the value of `onclick` and the like.
    pub handler: bool,
    /// The text of such a one, until somebody needs the function.
    pub text: Option<Rc<str>>,
    pub number: u64,
}

impl Target {
    pub fn name(self) -> Name {
        match self {
            Target::Node(n) => (0, n.number()),
            Target::Window => (class::WINDOW, 0),
            Target::Plain(id) => (class::TARGET, id),
        }
    }
    pub fn node(self) -> Option<NodeId> {
        if let Target::Node(n) = self { Some(n) } else { None }
    }
}

/// Handlers of the body that are those of the window.
const WINDOWS: &[&str] = &[
    "blur", "error", "focus", "load", "resize", "scroll", "afterprint", "beforeprint", "beforeunload", "hashchange", "languagechange", "message",
    "messageerror", "offline", "online", "pagehide", "pageshow", "popstate", "rejectionhandled", "storage", "unhandledrejection", "unload",
];

impl Cx<'_> {
    pub fn add_listener(&mut self, t: Target, kind: &str, callback: Value, capture: bool, once: bool, passive: Option<bool>) -> Option<u64> {
        let kind = Atom::new(kind);
        let own = self.target_value(t).obj()?;
        let name = t.name();
        let known = self.w.listeners.borrow().get(&name).cloned().unwrap_or_default();
        for l in &known {
            if l.kind == kind && l.capture == capture && !l.handler && self.vm.held_by(own, l.slot) == callback {
                return None;
            }
        }
        Some(self.push_listener(t, own, callback, Listener { kind, slot: 0, capture, once, passive, handler: false, text: None, number: 0 }, false))
    }
    fn push_listener(&mut self, t: Target, own: ObjId, callback: Value, mut l: Listener, first: bool) -> u64 {
        let w = self.w.clone();
        let mut all = w.listeners.borrow_mut();
        let list = all.entry(t.name()).or_default();
        l.slot = (slot::FREE..).find(|s| !list.iter().any(|o| o.slot == *s)).unwrap_or(slot::FREE);
        l.number = { w.plain.set(w.plain.get() + 1); w.plain.get() };
        let number = l.number;
        *w.heard.borrow_mut().entry(l.kind).or_default() += 1;
        self.vm.hold_in(own, l.slot, callback);
        if first { list.insert(0, l) } else { list.push(l) }
        number
    }
    pub fn remove_listener(&mut self, t: Target, kind: &str, callback: Value, capture: bool) {
        let Some(own) = self.target_value(t).obj() else { return };
        let known = self.w.listeners.borrow().get(&t.name()).cloned().unwrap_or_default();
        let found = known.iter().find(|l| l.kind.as_str() == kind && l.capture == capture && !l.handler && self.vm.held_by(own, l.slot) == callback);
        if let Some(l) = found {
            self.drop_listener(t, l.number);
        }
    }
    pub fn drop_listener(&mut self, t: Target, number: u64) {
        let w = self.w.clone();
        let mut all = w.listeners.borrow_mut();
        let Some(list) = all.get_mut(&t.name()) else { return };
        let Some(at) = list.iter().position(|l| l.number == number) else { return };
        let l = list.remove(at);
        if list.is_empty() {
            all.remove(&t.name());
        }
        if let Some(n) = w.heard.borrow_mut().get_mut(&l.kind) {
            *n = n.saturating_sub(1);
        }
        drop(all);
        if let Some(own) = self.target_value(t).obj() {
            self.vm.hold_in(own, l.slot, Value::Undefined);
        }
    }

    // Handlers: `onclick` and the like.

    fn handler_target(&self, t: Target, kind: &str) -> Target {
        match t {
            Target::Node(n) if WINDOWS.contains(&kind) && self.doc().el(n).is_some_and(|e| matches!(e.name, a::BODY | a::FRAMESET) && e.ns == Ns::Html) => Target::Window,
            _ => t,
        }
    }
    pub fn handler(&mut self, t: Target, kind: &str) -> Res {
        let t = self.handler_target(t, kind);
        self.note_handler(t, kind);
        let found = self.w.listeners.borrow().get(&t.name()).and_then(|l| l.iter().find(|l| l.handler && l.kind.as_str() == kind).cloned());
        let Some(l) = found else { return Ok(Value::Null) };
        Ok(self.callback(t, &l))
    }
    pub fn set_handler(&mut self, t: Target, kind: &str, v: Value) -> Res {
        let t = self.handler_target(t, kind);
        self.note_handler(t, kind);
        let found = self.w.listeners.borrow().get(&t.name()).and_then(|l| l.iter().find(|l| l.handler && l.kind.as_str() == kind).cloned());
        let v = if v.is_object() { v } else { Value::Null };
        let Some(own) = self.target_value(t).obj() else { return Ok(Value::Undefined) };
        if let Some(l) = found {
            self.vm.hold_in(own, l.slot, v);
            if let Some(l) = self.w.listeners.borrow_mut().get_mut(&t.name()).and_then(|all| all.iter_mut().find(|o| o.number == l.number)) {
                l.text = None;
            }
        } else if v != Value::Null {
            self.push_listener(t, own, v, Listener { kind: Atom::new(kind), slot: 0, capture: false, once: false, passive: None, handler: true, text: None, number: 0 }, false);
        }
        if let Some(n) = t.node() {
            self.w.handlers.borrow_mut().insert(((0, n.number()), Atom::new(kind)), 1);
        }
        Ok(Value::Undefined)
    }
    /// The markup of an element changed what one of its handlers says.
    pub fn handler_text(&mut self, n: NodeId, kind: &str, text: Option<&str>) {
        let t = self.handler_target(Target::Node(n), kind);
        let found = self.w.listeners.borrow().get(&t.name()).and_then(|l| l.iter().find(|l| l.handler && l.kind.as_str() == kind).cloned());
        let Some(own) = self.target_value(t).obj() else { return };
        self.w.handlers.borrow_mut().insert(((0, n.number()), Atom::new(kind)), 1);
        match (found, text) {
            (Some(l), None) => self.drop_listener(t, l.number),
            (Some(l), Some(text)) => {
                self.vm.hold_in(own, l.slot, Value::Undefined);
                if let Some(l) = self.w.listeners.borrow_mut().get_mut(&t.name()).and_then(|all| all.iter_mut().find(|o| o.number == l.number)) {
                    l.text = Some(text.into());
                }
            }
            (None, Some(text)) => {
                self.push_listener(t, own, Value::Undefined, Listener { kind: Atom::new(kind), slot: 0, capture: false, once: false, passive: None, handler: true, text: Some(text.into()), number: 0 }, false);
            }
            (None, None) => {}
        }
    }
    /// The markup as it came may have a handler that nobody looked at yet.
    fn note_handler(&mut self, t: Target, kind: &str) {
        let from = match t {
            Target::Node(n) => n,
            Target::Window => {
                let Some(body) = self.doc().body() else { return };
                if !WINDOWS.contains(&kind) {
                    return;
                }
                body
            }
            Target::Plain(_) => return,
        };
        let Some(text) = self.doc().el(from).and_then(|e| e.attrs.iter().find(|at| at.name.as_str().strip_prefix("on") == Some(kind)).map(|at| at.value.clone())) else { return };
        let key = ((0, from.number()), Atom::new(kind));
        if self.w.handlers.borrow_mut().insert(key, 1).is_some() {
            return;
        }
        let Some(own) = self.target_value(t).obj() else { return };
        self.push_listener(t, own, Value::Undefined, Listener { kind: Atom::new(kind), slot: 0, capture: false, once: false, passive: None, handler: true, text: Some((&*text).into()), number: 0 }, true);
    }
    /// The function of a listener. The text of a handler becomes one the first time.
    fn callback(&mut self, t: Target, l: &Listener) -> Value {
        let Some(own) = self.target_value(t).obj() else { return Value::Null };
        let known = self.vm.held_by(own, l.slot);
        let Some(text) = l.text.clone().filter(|_| known.is_undefined()) else { return known };
        let made = if self.w.scripts.borrow().policy.allows_inline_handler(&text) {
            let make = self.w.stored(self.vm, "handler");
            let node = self.target_value(t);
            let form = t.node().and_then(|n| crate::world::form_of(&self.doc(), n)).map_or(Value::Null, |f| self.wrap(f));
            let args = [self.vm.text(l.kind.as_str()), self.vm.text(&*text), node, form, (t == Target::Window).into()];
            match self.vm.call(make, Value::Undefined, &args) {
                Ok(f) => f,
                Err(e) => {
                    self.report(e);
                    Value::Null
                }
            }
        } else {
            self.w.say(format!("The policy of the page refuses the handler on{}", l.kind));
            Value::Null
        };
        self.vm.hold_in(own, l.slot, made);
        made
    }

    // Events.

    pub fn event_object(&mut self, kind: &str, mark: Mark, related: Option<Target>, init: ObjId, proto: ObjId) -> ObjId {
        let id = self.w.events.borrow_mut().add(Event {
            kind: Atom::new(kind), target: None, current: None, related, path: Vec::new(), phase: 0, mark, stopped: false, stopped_now: false,
            canceled: false, passive: false, going: false, ready: true, time: self.w.now(),
        });
        let o = self.vm.new_outside(class::EVENT, id, proto);
        self.vm.hold_in(o, slot::INIT, init.into());
        o
    }
    /// An event that Breener makes.
    pub fn make_event(&mut self, face: u16, kind: &str, mark: Mark, related: Option<Target>, own: &[(&str, Value)]) -> ObjId {
        let init = self.init(init_of(face), own);
        let proto = self.proto(face);
        self.event_object(kind, mark, related, init, proto)
    }
    pub fn event_id(&self, o: ObjId) -> Option<u64> {
        self.vm.name_of(o.into()).filter(|n| n.0 == class::EVENT).map(|n| n.1)
    }
    /// Whether anybody could hear this. A handler in the markup counts.
    pub fn is_heard(&self, kind: &str, t: Target) -> bool {
        if Atom::known(kind).is_some_and(|k| self.w.heard.borrow().get(&k).is_some_and(|n| *n > 0)) {
            return true;
        }
        let on = |e: &breener_dom::Element| e.attrs.iter().any(|at| at.name.as_str().strip_prefix("on") == Some(kind));
        let doc = self.doc();
        let above = t.node().is_some_and(|n| doc.alive(n).is_some() && (doc.el(n).is_some_and(on) || doc.ancestors(n).any(|n| doc.el(n).is_some_and(on))));
        above || doc.body().and_then(|b| doc.el(b)).is_some_and(on)
    }
    /// Make an event and let it happen. Whether nobody refused what follows from it is given back.
    pub fn fire(&mut self, t: Target, face: u16, kind: &str, mark: Mark, own: &[(&str, Value)]) -> bool {
        if !self.is_heard(kind, t) && !matches!(kind, "click" | "submit") {
            return true;
        }
        let from = self.vm.hold_from();
        let o = self.make_event(face, kind, Mark { trusted: true, ..mark }, None, own);
        self.vm.hold_on(o.into());
        let good = self.dispatch(o, t, false);
        self.vm.let_go(from);
        good
    }
    pub fn fire_plain(&mut self, t: Target, kind: &str) -> bool {
        self.fire(t, i::EVENT, kind, Mark::default(), &[])
    }

    /// What the root of B's tree can see of A.
    pub fn retarget(&self, a: Target, b: Target) -> Target {
        let (Target::Node(mut n), doc) = (a, self.doc()) else { return a };
        if !doc.has_shadows() {
            return a;
        }
        loop {
            let top = doc.top(n);
            let Some(s) = doc.shadow(top) else { return Target::Node(n) };
            if let Target::Node(b) = b {
                let mut at = Some(b);
                while let Some(own) = at {
                    let up = doc.top(own);
                    if up == top {
                        return Target::Node(n);
                    }
                    at = doc.shadow(up).map(|s| s.host);
                }
            }
            n = s.host;
        }
    }

    fn path(&self, event: &Event, t: Target) -> Vec<Step> {
        let mut out = vec![];
        let related = |cx: &Self, at: Target| event.related.map(|r| cx.retarget(r, at));
        out.push(Step { at: t, target: Some(t), related: related(self, t), is_closed: false, slot_in_closed: false });
        let Target::Node(mut n) = t else { return out };
        let mut target = t;
        let doc = self.doc();
        loop {
            // The place above: the slot, the parent, the host, or the window.
            let (up, in_closed) = if let Some(s) = doc.slot_of(n) {
                let closed = doc.shadow(doc.top(s)).is_some_and(|s| !s.open);
                (Target::Node(s), closed)
            } else if let Some(p) = doc.parent(n) {
                (Target::Node(p), false)
            } else if let Some(s) = doc.shadow(n) {
                if !event.mark.composed && t.node().is_some_and(|t| doc.top(t) == n) {
                    break;
                }
                (Target::Node(s.host), false)
            } else if n == doc.root() && event.kind.as_str() != "load" {
                (Target::Window, false)
            } else {
                break;
            };
            if let Some(last) = out.last_mut() {
                last.is_closed = doc.shadow(n).is_some_and(|s| !s.open);
            }
            let rel = related(self, up);
            let own = match up {
                // It is above the target, and sees it.
                Target::Node(p) if doc.holds_shown(doc.top(target.node().unwrap_or(p)), p) => None,
                Target::Node(_) if Some(up) == rel => break,
                Target::Node(_) => {
                    target = up;
                    Some(up)
                }
                _ => None,
            };
            out.push(Step { at: up, target: own, related: rel, is_closed: false, slot_in_closed: in_closed });
            match up {
                Target::Node(p) => n = p,
                _ => break,
            }
        }
        if let (Some(last), Target::Node(at)) = (out.last_mut(), Target::Node(n)) {
            if last.at == at_target(at) {
                last.is_closed = doc.shadow(at).is_some_and(|s| !s.open);
            }
        }
        out
    }

    /// Let an event happen. AS_DOCUMENT is for `load` of the window, whose target is the document.
    pub fn dispatch(&mut self, o: ObjId, t: Target, as_document: bool) -> bool {
        let Some(id) = self.event_id(o) else { return true };
        let w = self.w.clone();
        let (kind, mark, path) = {
            let events = w.events.borrow();
            let Some(e) = events.get(id) else { return true };
            // An event that leaves one thing for another does not happen where both look the same.
            let same = e.related.is_some_and(|r| self.retarget(r, t) == t && e.related != Some(t));
            (e.kind, e.mark, if same { Vec::new() } else { self.path(e, t) })
        };
        if let Some(e) = w.events.borrow_mut().get_mut(id) {
            (e.going, e.path, e.passive) = (true, path.clone(), false);
        }
        // What a click does to a box that is ticked happens before anybody hears of it.
        let activates = kind.as_str() == "click" && mark_is_mouse(self, o);
        let active = if activates && !path.is_empty() {
            path.iter().enumerate().find_map(|(n, s)| s.at.node().filter(|_| n == 0 || mark.bubbles).filter(|&n| forms::has_activation(self, n)))
        } else {
            None
        };
        let before = active.map(|n| forms::before_click(self, n));
        let seen = |upto: usize| path[..=upto].iter().rev().find_map(|s| s.target);
        for n in (0..path.len()).rev() {
            let at = path[n].target.is_some();
            self.invoke(o, id, &path[n], if at { 2 } else { 1 }, true, if as_document { Some(Target::Node(w.doc.borrow().root())) } else { seen(n) });
        }
        for n in 0..path.len() {
            let at = path[n].target.is_some();
            if at || mark.bubbles {
                self.invoke(o, id, &path[n], if at { 2 } else { 3 }, false, if as_document { Some(Target::Node(w.doc.borrow().root())) } else { seen(n) });
            }
        }
        let doc_shadow = |t: Option<Target>| t.and_then(Target::node).is_some_and(|n| { let doc = w.doc.borrow(); doc.shadow(doc.top(n)).is_some() });
        let good = {
            let mut events = w.events.borrow_mut();
            let Some(e) = events.get_mut(id) else { return true };
            (e.going, e.phase, e.current) = (false, 0, None);
            (e.stopped, e.stopped_now) = (false, false);
            e.path = Vec::new();
            if doc_shadow(path.iter().rev().find_map(|s| s.target)) {
                (e.target, e.related) = (None, None);
            }
            !e.canceled
        };
        if let (Some(n), Some(before)) = (active, before) {
            if good {
                forms::after_click(self, n, o);
            } else {
                forms::undo_click(self, n, before);
            }
        }
        good
    }

    fn invoke(&mut self, o: ObjId, id: u64, step: &Step, phase: u8, capture: bool, target: Option<Target>) {
        let w = self.w.clone();
        let kind = {
            let mut events = w.events.borrow_mut();
            let Some(e) = events.get_mut(id) else { return };
            if e.stopped {
                return;
            }
            (e.target, e.current, e.phase, e.related) = (target, Some(step.at), phase, step.related.or(e.related));
            e.kind
        };
        self.note_handler(step.at, kind.as_str());
        let mut all: Vec<Listener> = w.listeners.borrow().get(&step.at.name()).map(|l| l.iter().filter(|l| l.kind == kind && l.capture == capture).cloned().collect()).unwrap_or_default();
        if all.is_empty() {
            // Names that some events had before they had one of the standard.
            let old = match kind.as_str() {
                "animationend" => "webkitAnimationEnd",
                "animationiteration" => "webkitAnimationIteration",
                "animationstart" => "webkitAnimationStart",
                "transitionend" => "webkitTransitionEnd",
                _ => return,
            };
            let old = Atom::new(old);
            all = w.listeners.borrow().get(&step.at.name()).map(|l| l.iter().filter(|l| l.kind == old && l.capture == capture).cloned().collect()).unwrap_or_default();
        }
        for l in all {
            let there = w.listeners.borrow().get(&step.at.name()).is_some_and(|now| now.iter().any(|o| o.number == l.number));
            if !there {
                continue;
            }
            let f = self.callback(step.at, &l);
            if l.once {
                self.drop_listener(step.at, l.number);
            }
            if !f.is_object() {
                continue;
            }
            let passive = l.passive.unwrap_or_else(|| matches!(kind.as_str(), "touchstart" | "touchmove" | "wheel" | "mousewheel") && match step.at {
                Target::Window => true,
                Target::Node(n) => { let doc = w.doc.borrow(); n == doc.root() || Some(n) == doc.html() || Some(n) == doc.body() }
                Target::Plain(_) => false,
            });
            if let Some(e) = w.events.borrow_mut().get_mut(id) {
                e.passive = passive;
            }
            let in_shadow = step.at.node().is_some_and(|n| { let doc = w.doc.borrow(); doc.shadow(doc.top(n)).is_some() });
            let was = w.scripts.borrow_mut().current_event.replace(if in_shadow { Value::Undefined } else { o.into() });
            self.call_listener(f, step.at, o, id, l.handler, kind);
            w.scripts.borrow_mut().current_event = was.into();
            if let Some(e) = w.events.borrow_mut().get_mut(id) {
                e.passive = false;
                if e.stopped_now {
                    return;
                }
            }
        }
    }
    fn call_listener(&mut self, f: Value, at: Target, o: ObjId, id: u64, handler: bool, kind: Atom) {
        let this = self.target_value(at);
        let is_error = handler && at == Target::Window && kind.as_str() == "error" && {
            let proto = self.proto(i::ERROR_EVENT);
            self.vm.prototype(o) == Some(proto)
        };
        let done = if is_error {
            let init = self.vm.held_by(o, slot::INIT);
            let args: Vec<Value> = ["message", "filename", "lineno", "colno", "error"].iter().map(|n| self.member(init, n).unwrap_or(Value::Undefined)).collect();
            self.vm.call(f, this, &args)
        } else if self.vm.is_callable(f) {
            self.vm.call(f, this, &[o.into()])
        } else if handler {
            Ok(Value::Undefined)
        } else {
            match self.member(f, "handleEvent") {
                Ok(own) if self.vm.is_callable(own) => self.vm.call(own, f, &[o.into()]),
                Ok(_) => self.vm.type_error("the listener has no function handleEvent"),
                Err(e) => Err(e),
            }
        };
        match done {
            Ok(v) if handler => {
                let cancels = if is_error { v == Value::Bool(true) } else { v == Value::Bool(false) };
                if cancels {
                    self.cancel(id);
                }
            }
            Ok(_) => {}
            Err(e) => self.report(e),
        }
        self.after_callback();
    }
    pub fn cancel(&mut self, id: u64) {
        if let Some(e) = self.w.events.borrow_mut().get_mut(id) {
            if e.mark.cancelable && !e.passive {
                e.canceled = true;
            }
        }
    }

    /// Tell the page, and then the console, of an exception that nobody caught.
    /// An error of a script from another origin that did not allow us to tell more (HTML, section 8.1.4.6).
    pub fn report_hidden(&mut self, error: Value) {
        let text = self.vm.describe(error);
        let own = [("message", self.vm.text("Script error.")), ("filename", self.vm.text("")), ("error", Value::Null)];
        if self.fire(Target::Window, i::ERROR_EVENT, "error", Mark { cancelable: true, ..Mark::default() }, &own) {
            self.w.scripts.borrow_mut().errors += 1;
            self.w.say(format!("error: {text}"));
        }
    }
    pub fn report(&mut self, error: Value) {
        let w = self.w.clone();
        let text = self.vm.describe(error);
        let at = self.vm.thrown_at().unwrap_or_default();
        let first = text.lines().next().unwrap_or("").to_owned();
        let (file, line, column) = place(&at);
        if !w.scripts.borrow().reporting && !self.vm.is_over() {
            w.scripts.borrow_mut().reporting = true;
            let own = [
                ("message", self.vm.text(format!("Uncaught {first}"))),
                ("filename", self.vm.text(&*file)),
                ("lineno", f64::from(line).into()),
                ("colno", f64::from(column).into()),
                ("error", error),
            ];
            let good = self.fire(Target::Window, i::ERROR_EVENT, "error", Mark { cancelable: true, ..Mark::default() }, &own);
            w.scripts.borrow_mut().reporting = false;
            if !good {
                return;
            }
        }
        w.scripts.borrow_mut().errors += 1;
        if w.role.borrow().is_some() {
            w.errands.borrow_mut().push(crate::worker::Errand::Failed { message: format!("Uncaught {first}"), file, line, column });
            return;
        }
        w.say(format!("error: {text}{}", if text.contains(&at) || at.is_empty() { String::new() } else { format!(" at {at}") }));
    }
}
fn at_target(n: NodeId) -> Target {
    Target::Node(n)
}
/// `file.js:3:12` in its parts.
fn place(at: &str) -> (String, u32, u32) {
    let mut parts = at.rsplitn(3, ':');
    let last = parts.next().and_then(|n| n.parse().ok());
    let middle = parts.next().and_then(|n| n.parse().ok());
    match (parts.next(), middle, last) {
        (Some(file), Some(line), Some(column)) => (file.to_owned(), line, column),
        _ => (at.to_owned(), 0, 0),
    }
}
fn mark_is_mouse(cx: &Cx, o: ObjId) -> bool {
    let mut at = cx.vm.prototype(o);
    let mouse = cx.proto(i::MOUSE_EVENT);
    while let Some(p) = at {
        if p == mouse {
            return true;
        }
        at = cx.vm.prototype(p);
    }
    false
}

/// Whether a node is one that a page can show, for `isConnected` and the like.
pub fn is_document(doc: &breener_dom::Document, n: NodeId) -> bool {
    matches!(doc.kind(n), Kind::Document)
}

// The functions for the part in JavaScript.

/// A new target of events below a prototype: `$.target(proto)`.
pub fn new_target(vm: &mut Vm, c: &Call) -> Res {
    let cx = &mut Cx::new(vm);
    let usual = cx.proto(i::EVENT_TARGET);
    let proto = c.arg(cx.vm, 0).obj().unwrap_or(usual);
    cx.w.plain.set(cx.w.plain.get() + 1);
    let id = cx.w.plain.get();
    Ok(cx.vm.new_outside(class::TARGET, id, proto).into())
}
