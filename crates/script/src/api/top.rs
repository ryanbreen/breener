//! What lies above the page: dialogs that keep the rest from being used (HTML, section 4.11.4), popovers (section 6.12),
//! and the buttons that open and close them.

use crate::bind::Cx;
use crate::events::{Mark, Target};
use crate::forms;
use crate::glue::i;
use breener_dom::{a, Atom, Document, NodeId};
use bu_js::{Res, Value};

fn is_modal(doc: &Document, n: NodeId) -> bool {
    doc.el(n).and_then(|e| e.state.as_ref()).is_some_and(|s| s.modal)
}
pub fn is_popover(doc: &Document, n: NodeId) -> bool {
    doc.el(n).and_then(|e| e.state.as_ref()).is_some_and(|s| s.popover)
}
pub fn is_popover_part(doc: &Document, n: NodeId) -> bool {
    std::iter::once(n).chain(doc.ancestors(n)).any(|u| is_popover(doc, u))
}
/// `auto`, `hint`, or `manual`, if it is one that can be shown at all.
fn kind(doc: &Document, n: NodeId) -> Option<&'static str> {
    Some(match doc.el(n)?.attr(Atom::new("popover"))?.to_ascii_lowercase().as_str() {
        "" | "auto" => "auto",
        "hint" => "hint",
        _ => "manual",
    })
}
/// The dialog that keeps all below it from being used.
pub fn modal(doc: &Document, tops: &[NodeId]) -> Option<NodeId> {
    tops.iter().rev().copied().find(|&n| doc.alive(n).is_some() && doc.is_shown(n) && is_modal(doc, n))
}

impl Cx<'_> {
    fn raise(&mut self, n: NodeId) {
        let mut tops = self.w.tops.borrow_mut();
        tops.retain(|t| *t != n);
        tops.push(n);
    }
    fn sink(&mut self, n: NodeId) {
        self.w.tops.borrow_mut().retain(|t| *t != n);
    }
    fn tell_toggle(&mut self, n: NodeId, opens: bool, before: bool, source: Option<NodeId>) -> bool {
        let states = if opens { ("closed", "open") } else { ("open", "closed") };
        let source = source.map_or(Value::Null, |s| self.wrap(s));
        let own = [("oldState", self.vm.text(states.0)), ("newState", self.vm.text(states.1)), ("source", source)];
        let mark = Mark { cancelable: before && opens, ..Mark::default() };
        self.fire(Target::Node(n), i::TOGGLE_EVENT, if before { "beforetoggle" } else { "toggle" }, mark, &own)
    }
    fn toggled(&mut self, n: NodeId, opens: bool, source: Option<NodeId>) {
        let f = self.vm.host_function("", 0, move |vm, _| {
            Cx::new(vm).tell_toggle(n, opens, false, source);
            Ok(Value::Undefined)
        });
        self.add_task(f.into());
    }
    /// The first thing in it that wants the focus gets it, or what it says itself.
    fn focus_in(&mut self, n: NodeId, whole: bool) {
        let to = {
            let doc = self.doc();
            let can = |n: &NodeId| forms::tab_index(&doc, *n).is_some();
            let wants = |n: &NodeId| doc.el(*n).is_some_and(|e| e.attr(Atom::new("autofocus")).is_some());
            let found = doc.all(n).filter(can).find(wants).or_else(|| doc.all(n).skip(1).find(can).filter(|_| whole));
            found
        };
        if let Some(to) = to {
            self.w.before_top.borrow_mut().push((n, self.w.focus.get()));
            forms::focus(self, Some(to));
        } else if whole {
            self.w.before_top.borrow_mut().push((n, self.w.focus.get()));
            forms::focus(self, None);
        }
    }
    fn focus_back(&mut self, n: NodeId) {
        let mut all = self.w.before_top.borrow_mut();
        let Some(at) = all.iter().rposition(|b| b.0 == n) else { return };
        let (_, to) = all.remove(at);
        drop(all);
        let inside = self.w.focus.get().is_none_or(|f| { let doc = self.doc(); doc.alive(f).is_some() && doc.holds(n, f) });
        if inside {
            forms::focus(self, to);
        }
    }

    pub fn open_dialog(&mut self, n: NodeId, modal: bool, source: Option<NodeId>) -> Res<()> {
        if self.attr(n, a::OPEN).is_some() {
            let same = is_modal(&self.doc(), n) == modal;
            return if same { Ok(()) } else { self.fail("InvalidStateError", "the dialog is open already") };
        }
        if modal && !self.doc().is_shown(n) {
            return self.fail("InvalidStateError", "the dialog is not in the page");
        }
        if is_popover(&self.doc(), n) {
            return self.fail("InvalidStateError", "the dialog is shown as a popover already");
        }
        if !self.tell_toggle(n, true, true, source) || self.attr(n, a::OPEN).is_some() {
            return Ok(());
        }
        self.toggled(n, true, source);
        self.put_attr(n, a::OPEN, "");
        if modal {
            forms::set_state(self, n, |s| s.modal = true);
            self.hide_popovers(None);
            self.raise(n);
        }
        self.focus_in(n, true);
        Ok(())
    }
    pub fn close_dialog(&mut self, n: NodeId, v: Option<String>) {
        if self.attr(n, a::OPEN).is_none() {
            return;
        }
        self.tell_toggle(n, false, true, None);
        if self.attr(n, a::OPEN).is_none() {
            return;
        }
        self.toggled(n, false, None);
        self.drop_attr(n, a::OPEN);
        forms::set_state(self, n, |s| {
            s.modal = false;
            if let Some(v) = v {
                s.value = Some(v.into());
            }
        });
        self.sink(n);
        self.focus_back(n);
        let f = self.vm.host_function("", 0, move |vm, _| {
            Cx::new(vm).fire_plain(Target::Node(n), "close");
            Ok(Value::Undefined)
        });
        self.add_task(f.into());
    }

    pub fn show_popover(&mut self, n: NodeId, source: Option<NodeId>) -> Res<()> {
        let Some(own) = kind(&self.doc(), n) else { return self.fail("NotSupportedError", "this is no popover") };
        if is_popover(&self.doc(), n) {
            return Ok(());
        }
        if !self.doc().is_shown(n) || is_modal(&self.doc(), n) {
            return self.fail("InvalidStateError", "the popover is not in the page, or is a dialog that is open");
        }
        if !self.tell_toggle(n, true, true, source) || is_popover(&self.doc(), n) || !self.doc().is_shown(n) {
            return Ok(());
        }
        if own != "manual" {
            self.hide_popovers(Some(source.unwrap_or(n)));
        }
        forms::set_state(self, n, |s| s.popover = true);
        self.raise(n);
        self.focus_in(n, false);
        self.toggled(n, true, source);
        Ok(())
    }
    pub fn hide_popover(&mut self, n: NodeId, tells: bool) {
        if !is_popover(&self.doc(), n) {
            return;
        }
        if tells {
            self.tell_toggle(n, false, true, None);
            self.toggled(n, false, None);
        }
        forms::set_state(self, n, |s| s.popover = false);
        self.sink(n);
        self.focus_back(n);
    }
    /// Close those that close by themselves, but not those that this node is in.
    pub fn hide_popovers(&mut self, but: Option<NodeId>) {
        let all: Vec<NodeId> = {
            let doc = self.doc();
            let tops = self.w.tops.borrow();
            // The button that opens one is as good as a part of it.
            let opens: Vec<String> = but.iter().filter(|b| doc.alive(**b).is_some()).flat_map(|&b| std::iter::once(b).chain(doc.ancestors(b))).filter_map(|n| doc.el(n)).flat_map(|e| ["popovertarget", "commandfor"].map(|a| e.attr(Atom::new(a)).map(str::to_owned))).flatten().collect();
            let opened = |t: NodeId| doc.el(t).and_then(|e| e.attr(a::ID)).is_some_and(|id| opens.iter().any(|o| o == id));
            tops.iter().rev().copied().filter(|&t| doc.alive(t).is_some() && is_popover(&doc, t) && kind(&doc, t) != Some("manual") && !opened(t) && !but.is_some_and(|b| doc.alive(b).is_some() && doc.holds(t, b))).collect()
        };
        for n in all {
            self.hide_popover(n, true);
        }
    }
    /// Escape closes what is uppermost. Whether it did anything.
    pub fn escape(&mut self) -> bool {
        let top = {
            let doc = self.doc();
            let tops = self.w.tops.borrow();
            tops.iter().rev().copied().find(|&t| doc.alive(t).is_some() && (is_modal(&doc, t) || kind(&doc, t).is_some_and(|k| k != "manual")))
        };
        let Some(n) = top else { return false };
        if is_popover(&self.doc(), n) {
            self.hide_popover(n, true);
        } else {
            self.ask_to_close(n, None);
        }
        true
    }
    pub fn ask_to_close(&mut self, n: NodeId, v: Option<String>) {
        if self.attr(n, a::OPEN).is_some() && self.fire(Target::Node(n), i::EVENT, "cancel", Mark { cancelable: true, ..Mark::default() }, &[]) {
            self.close_dialog(n, v);
        }
    }

    /// A button that says what it opens or closes. Whether it does.
    pub fn press_for(&mut self, n: NodeId) -> bool {
        let word = |cx: &Self, name: &str| cx.attr(n, Atom::new(name));
        let to = |cx: &Self, name: &str| word(cx, name).and_then(|id| { let top = cx.doc().top(n); cx.w.by_id(top, &id) });
        if let Some(t) = to(self, "commandfor") {
            let command = word(self, "command").unwrap_or_default().to_ascii_lowercase();
            let (source, text) = (self.wrap(n), self.vm.text(&*command));
            let known = matches!(&*command, "show-modal" | "close" | "request-close" | "toggle-popover" | "show-popover" | "hide-popover");
            if !known && !command.starts_with("--") {
                return true;
            }
            let mark = Mark { cancelable: true, ..Mark::default() };
            if !self.fire(Target::Node(t), i::COMMAND_EVENT, "command", mark, &[("source", source), ("command", text)]) {
                return true;
            }
            let shown = is_popover(&self.doc(), t);
            let dialog = self.doc().is(t, a::DIALOG);
            let value = word(self, "value");
            let done = match &*command {
                "show-modal" if dialog => self.open_dialog(t, true, Some(n)),
                "close" if dialog => { self.close_dialog(t, value); Ok(()) }
                "request-close" if dialog => { self.ask_to_close(t, value); Ok(()) }
                "toggle-popover" | "hide-popover" if shown => { self.hide_popover(t, true); Ok(()) }
                "toggle-popover" | "show-popover" if kind(&self.doc(), t).is_some() => self.show_popover(t, Some(n)),
                _ => Ok(()),
            };
            // What cannot be done is nobody's error here.
            let _ = done;
            return true;
        }
        let Some(t) = to(self, "popovertarget").filter(|&t| kind(&self.doc(), t).is_some()) else { return false };
        let action = word(self, "popovertargetaction").unwrap_or_default().to_ascii_lowercase();
        if is_popover(&self.doc(), t) {
            if action != "show" {
                self.hide_popover(t, true);
            }
        } else if action != "hide" {
            let _ = self.show_popover(t, Some(n));
        }
        true
    }
}

fn source(cx: &mut Cx, options: Value) -> Res<Option<NodeId>> {
    let v = cx.member(options, "source")?;
    Ok(cx.node_of(v))
}
pub fn html_element_show_popover(cx: &mut Cx, me: NodeId, options: Value) -> Res<()> {
    let from = source(cx, options)?;
    cx.show_popover(me, from)
}
pub fn html_element_hide_popover(cx: &mut Cx, me: NodeId) -> Res<()> {
    if kind(&cx.doc(), me).is_none() {
        return cx.fail("NotSupportedError", "this is no popover");
    }
    cx.hide_popover(me, true);
    Ok(())
}
pub fn html_element_toggle_popover(cx: &mut Cx, me: NodeId, options: Value) -> Res<bool> {
    let force = match options {
        Value::Bool(b) => Some(b),
        v if v.obj().is_some() => match cx.member(v, "force")? {
            Value::Undefined => None,
            v => Some(cx.truth(v)?),
        },
        _ => None,
    };
    let from = source(cx, options)?;
    if kind(&cx.doc(), me).is_none() {
        return cx.fail("NotSupportedError", "this is no popover");
    }
    let shown = is_popover(&cx.doc(), me);
    if shown && force != Some(true) {
        cx.hide_popover(me, true);
    } else if !shown && force != Some(false) {
        cx.show_popover(me, from)?;
    }
    let shown = is_popover(&cx.doc(), me);
    Ok(shown)
}
pub fn html_button_element_command(cx: &mut Cx, me: NodeId) -> String {
    let word = cx.attr(me, Atom::new("command")).unwrap_or_default();
    let small = word.to_ascii_lowercase();
    if word.starts_with("--") {
        word
    } else if matches!(&*small, "show-modal" | "close" | "request-close" | "toggle-popover" | "show-popover" | "hide-popover") {
        small
    } else {
        String::new()
    }
}
pub fn set_html_button_element_command(cx: &mut Cx, me: NodeId, v: String) {
    cx.put_attr(me, Atom::new("command"), &v);
}
