//! `element.style`, computed styles, and the declarations of a rule (CSSOM, sections 6.6 and 6.7).

use crate::bind::{class, slot, Cx};
use crate::world::World;
use breener_css::computed::{self, Said};
use breener_dom::{a, NodeId};
use bu_js::{Res, Value};
use std::rc::Rc;

/// The declarations of a text, in their order.
#[derive(Clone, Default, Debug)]
pub struct Declared(pub Vec<Said>);

pub enum Styled {
    Inline(NodeId),
    Computed(NodeId, Box<str>),
    /// Those of a rule, which the part in JavaScript keeps.
    Rule(Declared),
}

/// Short properties, in the order in which a text is made shorter with them.
const SHORT: &[&str] = &[
    "margin", "padding", "border", "border-width", "border-style", "border-color", "border-radius", "border-top", "border-right", "border-bottom", "border-left",
    "overflow", "inset", "flex", "flex-flow", "gap", "outline", "list-style", "background", "font", "text-decoration", "place-content", "place-items", "place-self", "columns", "grid-area",
    "grid-row", "grid-column",
];

impl Declared {
    pub fn read(text: &str) -> Self {
        Self(computed::read(text))
    }
    fn find(&self, name: &str) -> Option<&Said> {
        self.0.iter().find(|s| &*s.name == name)
    }
    pub fn value(&self, name: &str) -> String {
        let name = if name.starts_with("--") { name } else { computed::now_called(name) };
        if let Some(s) = self.find(name) {
            return s.value.clone();
        }
        self.short(name).map_or(String::new(), |s| s.0)
    }
    /// A short property, if all that it stands for is there and has the same weight.
    fn short(&self, name: &str) -> Option<(String, bool)> {
        let parts = computed::parts_of(name)?;
        let all: Vec<&Said> = parts.iter().map(|p| self.find(p)).collect::<Option<_>>()?;
        if all.iter().any(|s| s.important != all[0].important) {
            return None;
        }
        const WORDS: &[&str] = &["inherit", "initial", "unset", "revert", "revert-layer"];
        if WORDS.contains(&&*all[0].value) && all.iter().all(|s| s.value == all[0].value) {
            return Some((all[0].value.clone(), all[0].important));
        }
        let values: Vec<String> = all.iter().map(|s| s.value.clone()).collect();
        let usual = |v: &str| matches!(v, "initial" | "");
        if values.iter().any(|v| matches!(&**v, "inherit" | "unset" | "revert" | "revert-layer")) {
            return None;
        }
        let values: Vec<String> = if matches!(name, "margin" | "padding" | "inset" | "overflow" | "gap") || !values.iter().any(|v| usual(v)) { values } else {
            // What nobody said of a short one has its first value, which the text leaves out.
            return Some((values.into_iter().filter(|v| !usual(v)).collect::<Vec<_>>().join(" "), all[0].important)).filter(|v| !v.0.is_empty());
        };
        let text = computed::join(name, &values);
        (!text.is_empty()).then_some((text, all[0].important))
    }
    pub fn is_important(&self, name: &str) -> bool {
        match computed::parts_of(name) {
            Some(parts) => parts.iter().all(|p| self.find(p).is_some_and(|s| s.important)),
            None => self.find(name).is_some_and(|s| s.important),
        }
    }
    /// Say something else. Whether that changed anything.
    pub fn set(&mut self, name: &str, value: &str, important: bool) -> bool {
        let t = breener_css::syntax::tokens(value);
        let name = if name.starts_with("--") { name } else { computed::now_called(name) };
        let new = computed::said(name, &t, important);
        if new.is_empty() {
            return false;
        }
        for s in new {
            match self.0.iter_mut().find(|o| o.name == s.name) {
                Some(o) => *o = s,
                None => self.0.push(s),
            }
        }
        true
    }
    pub fn remove(&mut self, name: &str) -> String {
        let old = self.value(name);
        let name = if name.starts_with("--") { name } else { computed::now_called(name) };
        match computed::parts_of(name) {
            Some(parts) => self.0.retain(|s| !parts.contains(&&*s.name) && &*s.name != name),
            None => self.0.retain(|s| &*s.name != name),
        }
        old
    }
    pub fn text(&self) -> String {
        let mut out: Vec<String> = vec![];
        let mut done: Vec<&str> = vec![];
        let mut write = |name: &str, value: &str, important: bool| out.push(format!("{name}: {value}{};", if important { " !important" } else { "" }));
        for s in &self.0 {
            if done.contains(&&*s.name) {
                continue;
            }
            let short = if s.name.starts_with("--") { None } else {
                SHORT.iter().find_map(|name| {
                    let parts = computed::parts_of(name)?;
                    if !parts.contains(&&*s.name) || parts.iter().any(|p| done.contains(p)) {
                        return None;
                    }
                    self.short(name).map(|v| (*name, parts, v))
                })
            };
            match short {
                Some((name, parts, (value, important))) => {
                    write(name, &value, important);
                    done.extend(parts);
                }
                None => write(&s.name, &s.value, s.important),
            }
        }
        out.join(" ")
    }
}

impl World {
    /// What an element says for itself, read once for each text.
    pub fn inline_style(&self, n: NodeId) -> Rc<Declared> {
        let doc = self.doc.borrow();
        let text = doc.alive(n).and_then(|n| doc.el(n)).and_then(|e| e.attr(a::STYLE)).unwrap_or("");
        if let Some((t, own)) = self.styles.borrow().get(&n) {
            if **t == *text {
                return own.clone();
            }
        }
        let own = Rc::new(Declared::read(text));
        let mut all = self.styles.borrow_mut();
        if all.len() > 5000 {
            all.clear();
        }
        all.insert(n, (text.into(), own.clone()));
        own
    }
}

impl Cx<'_> {
    fn declared(&self, id: u64) -> Option<Rc<Declared>> {
        match self.w.styled.borrow().get(id)? {
            Styled::Inline(n) => Some(self.w.inline_style(*n)),
            Styled::Rule(d) => Some(Rc::new(d.clone())),
            Styled::Computed(..) => None,
        }
    }
    fn computed_of(&self, id: u64) -> Option<(NodeId, Box<str>)> {
        match self.w.styled.borrow().get(id)? {
            Styled::Computed(n, p) => Some((*n, p.clone())),
            _ => None,
        }
    }
    pub fn style_names(&self, id: u64) -> Vec<String> {
        match self.declared(id) {
            Some(d) => d.0.iter().map(|s| s.name.to_string()).collect(),
            None => computed::all_names().map(str::to_owned).collect(),
        }
    }
    pub fn style_value(&self, id: u64, name: &str) -> String {
        if let Some(d) = self.declared(id) {
            return d.value(name);
        }
        let Some((n, pseudo)) = self.computed_of(id) else { return String::new() };
        if self.doc().alive(n).is_none_or(|n| !self.doc().is_shown(n)) {
            return String::new();
        }
        self.w.show().and_then(|s| s.computed(n, &pseudo, name)).unwrap_or_default()
    }
    fn change_style(&mut self, id: u64, f: impl FnOnce(&mut Declared) -> bool) {
        let Some(own) = self.declared(id) else { return };
        let mut own = (*own).clone();
        if !f(&mut own) {
            return;
        }
        let inline = match self.w.styled.borrow_mut().get_mut(id) {
            Some(Styled::Inline(n)) => Some(*n),
            Some(Styled::Rule(d)) => {
                *d = own.clone();
                None
            }
            _ => return,
        };
        match inline {
            Some(n) => {
                let text = own.text();
                let was = self.react();
                // What was read of the text that is written now is known already.
                self.w.styles.borrow_mut().insert(n, (text.as_str().into(), Rc::new(own)));
                self.put_attr(n, a::STYLE, &text);
                let _ = self.reacted(was);
            }
            None => {
                let f = self.vm.outside(class::STYLE, id).map_or(Value::Undefined, |o| self.vm.held_by(o, slot::INIT));
                if self.vm.is_callable(f) {
                    if let Err(e) = self.vm.call(f, Value::Undefined, &[]) {
                        self.report(e);
                    }
                }
            }
        }
    }
    pub fn set_style(&mut self, id: u64, name: &str, text: &str, important: bool) {
        if text.trim().is_empty() {
            self.change_style(id, |d| { let had = d.0.len(); d.remove(name); d.0.len() != had });
        } else {
            self.change_style(id, |d| d.set(name, text, important));
        }
    }
}

pub fn css_style_declaration_css_text(cx: &mut Cx, me: u64) -> String {
    cx.declared(me).map_or(String::new(), |d| d.text())
}
pub fn set_css_style_declaration_css_text(cx: &mut Cx, me: u64, v: String) -> Res<()> {
    if cx.computed_of(me).is_some() {
        return cx.fail("NoModificationAllowedError", "what came out in the end cannot be written");
    }
    cx.change_style(me, |d| {
        *d = Declared::read(&v);
        true
    });
    Ok(())
}
pub fn css_style_declaration_length(cx: &mut Cx, me: u64) -> usize {
    cx.style_names(me).len()
}
pub fn css_style_declaration_item(cx: &mut Cx, me: u64, n: u32) -> String {
    cx.style_names(me).into_iter().nth(n as usize).unwrap_or_default()
}
fn named(name: String) -> String {
    if name.starts_with("--") { name } else { name.to_ascii_lowercase() }
}
pub fn css_style_declaration_get_property_value(cx: &mut Cx, me: u64, name: String) -> String {
    cx.style_value(me, &named(name))
}
pub fn css_style_declaration_get_property_priority(cx: &mut Cx, me: u64, name: String) -> &'static str {
    if cx.declared(me).is_some_and(|d| d.is_important(&named(name))) { "important" } else { "" }
}
pub fn css_style_declaration_set_property(cx: &mut Cx, me: u64, name: String, v: String, how: String) -> Res<()> {
    if cx.computed_of(me).is_some() {
        return cx.fail("NoModificationAllowedError", "what came out in the end cannot be written");
    }
    if how.is_empty() || how.eq_ignore_ascii_case("important") {
        cx.set_style(me, &named(name), &v, !how.is_empty());
    }
    Ok(())
}
pub fn css_style_declaration_remove_property(cx: &mut Cx, me: u64, name: String) -> Res<String> {
    if cx.computed_of(me).is_some() {
        return cx.fail("NoModificationAllowedError", "what came out in the end cannot be written");
    }
    let name = named(name);
    let old = cx.style_value(me, &name);
    cx.set_style(me, &name, "", false);
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_style_is_written_as_short_as_it_can_be() {
        let mut d = Declared::read("margin: 1px 2px; color: red");
        assert_eq!(d.text(), "margin: 1px 2px; color: red;");
        assert!(d.set("margin-top", "3px", false));
        assert_eq!(d.value("margin"), "3px 2px 1px");
        assert!(!d.set("width", "green", false));
        assert_eq!(d.remove("margin-left"), "2px");
        assert_eq!(d.value("margin"), "");
        assert_eq!(d.text(), "margin-top: 3px; margin-right: 2px; margin-bottom: 1px; color: red;");
    }
}
