//! What the glue of an interface stands on: what `this` is, what an argument becomes (Web IDL, section 3), and what a
//! function of api/ gives back.

use crate::events::{Mark, Target};
use crate::glue::{d, i, DICTIONARIES, INTERFACES};
use crate::world::{List, World};
use breener_dom::{a, Atom, Document, Element, Kind, NodeId, Ns};
use bu_js::{Call, Def, ErrorKind, ObjId, Res, Value, Vm};
use std::cell::{Ref, RefMut};
use std::rc::Rc;

/// What the numbers inside of objects are numbers of.
pub mod class {
    pub const NODE: u16 = 1;
    /// A node that answers for names of its own: a form, a list to choose from, and the document.
    pub const NAMED: u16 = 2;
    pub const EVENT: u16 = 3;
    /// What only hears events, or belongs to the part that is written in JavaScript.
    pub const TARGET: u16 = 4;
    pub const LIST: u16 = 5;
    pub const ATTRS: u16 = 6;
    pub const DATASET: u16 = 7;
    pub const STYLE: u16 = 8;
    pub const ATTR: u16 = 9;
    pub const WINDOW: u16 = 10;
    pub const OBSERVER: u16 = 11;
    pub const RECORD: u16 = 12;
    pub const IMPLEMENTATION: u16 = 13;
    pub const RANGE: u16 = 14;
    pub const HISTORY: u16 = 15;
    pub const INTERNALS: u16 = 16;
    pub const VALIDITY: u16 = 17;
    pub const TOKENS: u16 = 18;
    pub const OTHER: u16 = 19;
    /// The object above a window that answers for the names of elements.
    pub const GLOBALS: u16 = 20;
}
/// The places that a wrapper keeps for the objects that it always gives back. Callbacks come behind them.
pub mod slot {
    pub const CHILD_NODES: usize = 0;
    pub const CHILDREN: usize = 1;
    pub const STYLE: usize = 2;
    pub const DATASET: usize = 3;
    pub const ATTRS: usize = 4;
    pub const TOKENS: usize = 5;
    pub const LISTS: usize = 6;
    pub const INTERNALS: usize = 9;
    pub const SHEET: usize = 10;
    /// What an event was made with.
    pub const INIT: usize = 0;
    pub const FREE: usize = 12;
}

pub struct Interface {
    pub name: &'static str,
    pub def: Def,
    pub parent: Option<u16>,
    /// 1 for a list whose `length` and places can be walked, and 2 if it also has `forEach` and the like.
    pub iterates: u8,
    pub members: &'static [Def],
    pub statics: &'static [Def],
    pub constants: &'static [(&'static str, f64)],
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldKind { Text, Truth, Whole, Number, Target, List, Any }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Usual { Nothing, Needed, Null, Truth(bool), Number(f64), Text(&'static str) }
pub struct Field {
    pub name: &'static str,
    pub kind: FieldKind,
    pub null: bool,
    pub usual: Usual,
}
/// Which numbers an attribute can have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Rule { Any, NotNegative, Positive, PositiveOr }
pub struct Number {
    pub rule: Rule,
    pub usual: i64,
    pub cut: Option<(i64, i64)>,
    pub signed: bool,
}

pub fn illegal(vm: &mut Vm, _: &Call) -> Res {
    vm.type_error("Illegal constructor")
}

pub struct Cx<'a> {
    pub vm: &'a mut Vm,
    pub w: Rc<World>,
}

/// What a function of api/ can give back.
pub trait Give {
    fn give(self, cx: &mut Cx) -> Res;
}
impl Give for () {
    fn give(self, _: &mut Cx) -> Res {
        Ok(Value::Undefined)
    }
}
impl Give for Value {
    fn give(self, _: &mut Cx) -> Res {
        Ok(self)
    }
}
impl Give for bool {
    fn give(self, _: &mut Cx) -> Res {
        Ok(self.into())
    }
}
impl Give for String {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.vm.text(self))
    }
}
impl Give for &str {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.vm.text(self))
    }
}
impl Give for Atom {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.vm.name(self.as_str()))
    }
}
impl Give for f64 {
    fn give(self, _: &mut Cx) -> Res {
        Ok(number(self))
    }
}
impl Give for f32 {
    fn give(self, _: &mut Cx) -> Res {
        Ok(number(f64::from(self)))
    }
}
impl Give for i32 {
    fn give(self, _: &mut Cx) -> Res {
        Ok(number(f64::from(self)))
    }
}
impl Give for u32 {
    fn give(self, _: &mut Cx) -> Res {
        Ok(number(f64::from(self)))
    }
}
impl Give for usize {
    fn give(self, _: &mut Cx) -> Res {
        Ok(number(self as f64))
    }
}
impl Give for NodeId {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.wrap(self))
    }
}
impl Give for List {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.list(self))
    }
}
impl Give for Target {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.target_value(self))
    }
}
impl Give for Vec<Value> {
    fn give(self, cx: &mut Cx) -> Res {
        Ok(cx.vm.new_array(self).into())
    }
}
impl<T: Give> Give for Option<T> {
    fn give(self, cx: &mut Cx) -> Res {
        match self {
            Some(own) => own.give(cx),
            None => Ok(Value::Null),
        }
    }
}
impl<T: Give> Give for Res<T> {
    fn give(self, cx: &mut Cx) -> Res {
        self?.give(cx)
    }
}

pub fn number(n: f64) -> Value {
    n.into()
}

/// A whole number of a kind, as the operator that the language has for it makes one.
pub trait Whole {
    fn of(n: f64) -> Self;
}
fn modulo(n: f64, size: f64) -> f64 {
    if n.is_finite() { n.trunc().rem_euclid(size) } else { 0.0 }
}
impl Whole for i32 {
    fn of(n: f64) -> Self {
        let m = modulo(n, 4_294_967_296.0);
        (if m >= 2_147_483_648.0 { m - 4_294_967_296.0 } else { m }) as i32
    }
}
impl Whole for u32 {
    fn of(n: f64) -> Self {
        modulo(n, 4_294_967_296.0) as u32
    }
}
impl Whole for u16 {
    fn of(n: f64) -> Self {
        modulo(n, 65536.0) as u16
    }
}
impl Whole for u8 {
    fn of(n: f64) -> Self {
        modulo(n, 256.0) as u8
    }
}
impl Whole for i64 {
    fn of(n: f64) -> Self {
        if n.is_finite() { n.trunc() as i64 } else { 0 }
    }
}

impl<'a> Cx<'a> {
    pub fn new(vm: &'a mut Vm) -> Self {
        let w = vm.data::<World>().unwrap_or_else(|| unreachable!("an engine of a page has its world"));
        Self { vm, w }
    }
    pub fn doc(&self) -> Ref<'_, Document> {
        self.w.doc.borrow()
    }
    pub fn doc_mut(&self) -> RefMut<'_, Document> {
        self.w.doc.borrow_mut()
    }

    // What `this` is.

    pub fn node_of(&self, v: Value) -> Option<NodeId> {
        match self.vm.name_of(v)? {
            (class::NODE | class::NAMED, id) => Some(NodeId::from_number(id)),
            _ => None,
        }
    }
    pub fn this_node(&mut self, c: &Call, face: u16) -> Res<NodeId> {
        match self.node_of(c.this) {
            Some(n) if self.is(n, face) => Ok(n),
            _ => self.vm.type_error(format_args!("Illegal invocation: this is no {}", INTERFACES[face as usize].name)),
        }
    }
    pub fn this(&mut self, c: &Call, class: u16, name: &str) -> Res<u64> {
        match self.vm.name_of(c.this) {
            Some((own, id)) if own == class => Ok(id),
            _ => self.vm.type_error(format_args!("Illegal invocation: this is no {name}")),
        }
    }
    pub fn this_target(&mut self, c: &Call) -> Res<Target> {
        if c.this.is_nullish() {
            return Ok(Target::Window);
        }
        match self.target_of(c.this) {
            Some(t) => Ok(t),
            None => self.vm.type_error("Illegal invocation: this is no EventTarget"),
        }
    }
    pub fn this_window(&mut self, c: &Call) -> Res<()> {
        if c.this.is_nullish() || matches!(self.vm.name_of(c.this), Some((class::WINDOW, _))) {
            return Ok(());
        }
        self.vm.type_error("Illegal invocation: this is no Window")
    }
    pub fn target_of(&self, v: Value) -> Option<Target> {
        Some(match self.vm.name_of(v)? {
            (class::NODE | class::NAMED, id) => Target::Node(NodeId::from_number(id)),
            (class::WINDOW, _) => Target::Window,
            (class::TARGET, id) => Target::Plain(id),
            _ => return None,
        })
    }
    pub fn target_value(&mut self, t: Target) -> Value {
        match t {
            Target::Node(n) => self.wrap(n),
            Target::Window => self.vm.global().into(),
            Target::Plain(id) => self.vm.outside(class::TARGET, id).map_or(Value::Null, Into::into),
        }
    }

    // Arguments.

    pub fn need(&mut self, c: &Call, n: usize, name: &str) -> Res<()> {
        if c.argc as usize >= n {
            return Ok(());
        }
        self.vm.type_error(format_args!("{name} needs {n} argument{}, and {} came", if n == 1 { "" } else { "s" }, c.argc))
    }
    pub fn by_new(&mut self, c: &Call, name: &str) -> Res<()> {
        if c.new_target.is_undefined() {
            return self.vm.type_error(format_args!("{name} needs new"));
        }
        Ok(())
    }
    pub fn text(&mut self, v: Value) -> Res<String> {
        self.vm.to_text(v)
    }
    pub fn text_or_empty(&mut self, v: Value) -> Res<String> {
        if v == Value::Null { Ok(String::new()) } else { self.vm.to_text(v) }
    }
    pub fn truth(&mut self, v: Value) -> Res<bool> {
        Ok(self.vm.truthy(v))
    }
    pub fn whole<T: Whole>(&mut self, v: Value) -> Res<T> {
        Ok(T::of(self.vm.to_number(v)?))
    }
    /// A whole number that is refused when it does not fit.
    pub fn exact(&mut self, v: Value) -> Res<f64> {
        let n = self.vm.to_number(v)?;
        if !n.is_finite() || n.trunc() < 0.0 || n.trunc() > 9_007_199_254_740_991.0 {
            return self.vm.type_error("the number is out of range");
        }
        Ok(n.trunc())
    }
    pub fn any_number(&mut self, v: Value) -> Res<f64> {
        self.vm.to_number(v)
    }
    pub fn number(&mut self, v: Value) -> Res<f64> {
        let n = self.vm.to_number(v)?;
        if n.is_finite() { Ok(n) } else { self.vm.type_error("the number is not finite") }
    }
    pub fn node(&mut self, v: Value, face: u16) -> Res<NodeId> {
        match self.node_of(v) {
            Some(n) if self.is(n, face) => Ok(n),
            _ => self.vm.type_error(format_args!("the argument is no {}", INTERFACES[face as usize].name)),
        }
    }
    pub fn inside(&mut self, v: Value, class: u16, name: &str) -> Res<u64> {
        match self.vm.name_of(v) {
            Some((own, id)) if own == class => Ok(id),
            _ => self.vm.type_error(format_args!("the argument is no {name}")),
        }
    }
    pub fn nullable<T>(&mut self, v: Value, f: impl FnOnce(&mut Self, Value) -> Res<T>) -> Res<Option<T>> {
        if v.is_nullish() { Ok(None) } else { f(self, v).map(Some) }
    }
    pub fn optional<T>(&mut self, v: Value, f: impl FnOnce(&mut Self, Value) -> Res<T>) -> Res<Option<T>> {
        if v.is_undefined() { Ok(None) } else { f(self, v).map(Some) }
    }
    /// A member of an object, or undefined where there is no object.
    pub fn member(&mut self, o: Value, name: &str) -> Res {
        let Some(own) = o.obj() else { return Ok(Value::Undefined) };
        let key = self.vm.key_for(name);
        self.vm.get(own, key)
    }
    /// A dictionary as an object that has each of its members, after the types of the description.
    pub fn dictionary(&mut self, v: Value, which: usize) -> Res<ObjId> {
        if !v.is_nullish() && !v.is_object() {
            return self.vm.type_error("the options are no object");
        }
        let out = self.vm.new_object();
        let from = self.vm.hold_from();
        self.vm.hold_on(out.into());
        let done = self.fill(v, which, out);
        self.vm.let_go(from);
        done.map(|()| out)
    }
    fn fill(&mut self, v: Value, which: usize, out: ObjId) -> Res<()> {
        for f in DICTIONARIES[which] {
            let own = self.member(v, f.name)?;
            let own = if own.is_undefined() {
                match f.usual {
                    Usual::Needed => return self.vm.type_error(format_args!("{} is missing", f.name)),
                    Usual::Nothing => continue,
                    Usual::Null => Value::Null,
                    Usual::Truth(b) => b.into(),
                    Usual::Number(n) => number(n),
                    Usual::Text(t) => self.vm.name(t),
                }
            } else if f.null && own.is_nullish() {
                Value::Null
            } else {
                match f.kind {
                    FieldKind::Text => { let t = self.vm.to_text(own)?; self.vm.text(t) }
                    FieldKind::Truth => self.vm.truthy(own).into(),
                    FieldKind::Whole => { let n = self.vm.to_number(own)?; number(i64::of(n) as f64) }
                    FieldKind::Number => number(self.number(own)?),
                    FieldKind::Target if self.target_of(own).is_none() => return self.vm.type_error(format_args!("{} is of another type", f.name)),
                    FieldKind::List => { let all = self.vm.list_of(own)?; self.vm.new_array(all).into() }
                    _ => own,
                }
            };
            self.vm.define_visible(out, f.name, own);
        }
        Ok(())
    }

    // Objects for what Breener has.

    /// Which interface a node has.
    pub fn face(&self, n: NodeId) -> u16 {
        self.w.face(&self.doc(), n)
    }
    /// Whether a node has an interface, or one that comes from it.
    pub fn is(&self, n: NodeId, face: u16) -> bool {
        let doc = self.doc();
        if doc.alive(n).is_none() {
            return false;
        }
        match (face, doc.kind(n)) {
            (i::NODE, _) => return true,
            (i::ELEMENT, Kind::Element(_)) => return true,
            (i::ELEMENT, _) => return false,
            _ => {}
        }
        let mut at = Some(self.w.face(&doc, n));
        while let Some(own) = at {
            if own == face {
                return true;
            }
            at = INTERFACES[own as usize].parent;
        }
        false
    }
    pub fn proto(&self, face: u16) -> ObjId {
        self.w.faces.borrow()[face as usize].1
    }
    /// The object of a node, always the same one while anybody has it.
    pub fn wrap(&mut self, n: NodeId) -> Value {
        let class = class_of(&self.doc(), n);
        if let Some(o) = self.vm.outside(class, n.number()) {
            return o.into();
        }
        let proto = self.proto(self.face(n));
        self.vm.new_outside(class, n.number(), proto).into()
    }
    pub fn wrapper(&self, n: NodeId) -> Option<ObjId> {
        self.vm.outside(class_of(&self.doc(), n), n.number())
    }
    /// An object that stays with another one: the same one each time.
    pub fn same(&mut self, of: NodeId, slot: usize, make: impl FnOnce(&mut Self) -> ObjId) -> Value {
        let Some(own) = self.wrap(of).obj() else { return Value::Null };
        let known = self.vm.held_by(own, slot);
        if known.is_object() {
            return known;
        }
        let from = self.vm.hold_from();
        self.vm.hold_on(own.into());
        let new = make(self);
        self.vm.hold_in(own, slot, new.into());
        self.vm.let_go(from);
        new.into()
    }
    pub fn list(&mut self, list: List) -> Value {
        let face = list.face();
        let id = self.w.lists.borrow_mut().add(list);
        let proto = self.proto(face);
        self.vm.new_outside(class::LIST, id, proto).into()
    }
    pub fn nodes(&mut self, all: Vec<NodeId>) -> Value {
        self.list(List::Fixed(all))
    }
    /// What a constructor gives back.
    pub fn made<T: Made>(&mut self, c: &Call, face: u16, made: Res<T>) -> Res {
        let (mut class, id) = made?.name();
        if class == class::NODE {
            class = class_of(&self.doc(), NodeId::from_number(id));
        }
        let usual = self.proto(face);
        let proto = self.vm.wanted_proto(c, usual)?;
        Ok(self.vm.new_outside(class, id, proto).into())
    }

    // Exceptions.

    /// An exception of the DOM by its name.
    pub fn exception(&mut self, name: &str, message: &str) -> Value {
        let make = self.w.stored(self.vm, "DOMException");
        let args = [self.vm.text(message), self.vm.text(name)];
        match self.vm.new_of(make, &args) {
            Ok(o) => o.into(),
            Err(e) => e,
        }
    }
    pub fn fail<T>(&mut self, name: &str, message: &str) -> Res<T> {
        Err(self.exception(name, message))
    }
    pub fn type_error<T>(&mut self, message: &str) -> Res<T> {
        self.vm.throw(ErrorKind::Type, message)
    }

    // Attributes that say what the markup says (HTML, section 2.6.1).

    fn el<T>(&self, n: NodeId, f: impl FnOnce(&Element) -> T) -> Option<T> {
        self.doc().el(n).map(f)
    }
    pub fn attr(&self, n: NodeId, name: Atom) -> Option<String> {
        self.el(n, |e| e.attr(name).map(str::to_owned)).flatten()
    }
    pub fn mark(&mut self, n: NodeId, name: Atom) -> Res {
        let own = self.attr(n, name).unwrap_or_default();
        Ok(self.vm.text(own))
    }
    pub fn mark_or_null(&mut self, n: NodeId, name: Atom) -> Res {
        self.attr(n, name).give(self)
    }
    pub fn mark_url(&mut self, n: NodeId, name: Atom) -> Res {
        let Some(own) = self.attr(n, name) else { return Ok(self.vm.name("")) };
        let base = crate::href::Record::parse(&self.w.base_of(n).to_string(), None);
        let whole = crate::href::Record::parse(&own, base.as_ref()).map_or(own, |u| u.to_string());
        Ok(self.vm.text(whole))
    }
    pub fn mark_word(&mut self, n: NodeId, name: Atom, words: &[&'static str], without: Option<&'static str>, other: Option<&'static str>) -> Res {
        let word = match self.attr(n, name) {
            None => without,
            Some(own) => words.iter().find(|w| w.eq_ignore_ascii_case(&own)).copied().or(other),
        };
        Ok(word.map_or(Value::Null, |w| self.vm.name(w)))
    }
    pub fn has_mark(&mut self, n: NodeId, name: Atom) -> Res {
        Ok(self.attr(n, name).is_some().into())
    }
    pub fn mark_number(&mut self, n: NodeId, name: Atom, rule: &Number) -> Res {
        let own = self.attr(n, name).and_then(|t| whole_number(&t));
        let fits = |v: &i64| {
            let most = i64::from(i32::MAX);
            let least = match rule.rule {
                Rule::Any if rule.signed => i64::from(i32::MIN),
                Rule::Any | Rule::NotNegative => 0,
                Rule::Positive | Rule::PositiveOr => 1,
            };
            (least..=most).contains(v)
        };
        let v = match rule.cut {
            Some((low, high)) => own.filter(|v| *v >= 0).map_or(rule.usual, |v| v.clamp(low, high)),
            None => own.filter(fits).unwrap_or(rule.usual),
        };
        Ok(number(v as f64))
    }
    pub fn mark_double(&mut self, n: NodeId, name: Atom, usual: f64, positive: bool) -> Res {
        Ok(number(self.attr(n, name).and_then(|t| real_number(&t)).filter(|v| !positive || *v > 0.0).unwrap_or(usual)))
    }
    pub fn mark_element(&mut self, n: NodeId, name: Atom) -> Res {
        let Some(id) = self.attr(n, name).filter(|i| !i.is_empty()) else { return Ok(Value::Null) };
        let found = self.w.by_id(self.doc().top(n), &id);
        found.give(self)
    }
    pub fn set_mark(&mut self, n: NodeId, name: Atom, v: Value) -> Res {
        let text = self.vm.to_text(v)?;
        self.put_attr(n, name, &text);
        Ok(Value::Undefined)
    }
    pub fn set_mark_or_empty(&mut self, n: NodeId, name: Atom, v: Value) -> Res {
        let text = self.text_or_empty(v)?;
        self.put_attr(n, name, &text);
        Ok(Value::Undefined)
    }
    pub fn set_mark_or_null(&mut self, n: NodeId, name: Atom, v: Value) -> Res {
        if v.is_nullish() {
            self.drop_attr(n, name);
            return Ok(Value::Undefined);
        }
        self.set_mark(n, name, v)
    }
    pub fn set_has_mark(&mut self, n: NodeId, name: Atom, v: Value) -> Res {
        if self.vm.truthy(v) {
            if self.attr(n, name).is_none() {
                self.put_attr(n, name, "");
            }
        } else {
            self.drop_attr(n, name);
        }
        Ok(Value::Undefined)
    }
    pub fn set_mark_number(&mut self, n: NodeId, name: Atom, rule: &Number, v: Value) -> Res {
        let v = self.vm.to_number(v)?;
        let v = if rule.signed { i64::from(i32::of(v)) } else { i64::from(u32::of(v)) };
        let v = match rule.rule {
            Rule::NotNegative if v < 0 => return self.fail("IndexSizeError", "the number is negative"),
            Rule::Positive if v == 0 => return self.fail("IndexSizeError", "the number is zero"),
            Rule::PositiveOr if v == 0 => rule.usual,
            _ => v,
        };
        let v = if v > i64::from(i32::MAX) { rule.usual } else { v };
        self.put_attr(n, name, &v.to_string());
        Ok(Value::Undefined)
    }
    pub fn set_mark_double(&mut self, n: NodeId, name: Atom, v: Value) -> Res {
        let v = self.number(v)?;
        let text = self.vm.to_text(number(v))?;
        self.put_attr(n, name, &text);
        Ok(Value::Undefined)
    }
    pub fn set_mark_element(&mut self, n: NodeId, name: Atom, v: Value) -> Res {
        match self.node_of(v) {
            None => self.drop_attr(n, name),
            Some(to) => {
                let id = self.attr(to, a::ID).unwrap_or_default();
                self.put_attr(n, name, &id);
            }
        }
        Ok(Value::Undefined)
    }
    pub fn tokens(&mut self, n: NodeId, name: Atom) -> Res {
        let proto = self.proto(i::DOM_TOKEN_LIST);
        let slot = if name == a::CLASS { slot::TOKENS } else { slot::LISTS + 2 };
        // The name of the attribute is in the upper part, as two lists of one element are two things.
        Ok(self.same(n, slot, |cx| {
            let id = cx.w.tokens.borrow_mut().add((n, name));
            cx.vm.new_outside(class::TOKENS, id, proto)
        }))
    }
    /// `a.style = text` is `a.style.cssText = text`.
    pub fn put_through(&mut self, object: Res, name: &str, v: Value) -> Res {
        let o = object?;
        let key = self.vm.key_for(name);
        if let Some(o) = o.obj() {
            self.vm.put(o, key, v)?;
        }
        Ok(Value::Undefined)
    }
    /// A property that becomes an ordinary one when somebody writes to it.
    pub fn replace(&mut self, c: &Call, name: &str) -> Res {
        let to = if let Some(o) = c.this.obj() { o } else { self.vm.global() };
        let v = c.arg(self.vm, 0);
        self.vm.define_visible(to, name, v);
        Ok(Value::Undefined)
    }
    pub fn event_member(&mut self, id: u64, name: &str) -> Res {
        let Some(o) = self.vm.outside(class::EVENT, id) else { return Ok(Value::Null) };
        let init = self.vm.held_by(o, slot::INIT);
        let own = self.member(init, name)?;
        // Of what it is about, only what this place may see is told.
        if name == "relatedTarget" {
            let related = self.w.events.borrow().get(id).and_then(|e| e.related);
            return related.give(self);
        }
        Ok(own)
    }
    pub fn new_event(&mut self, c: &Call, face: u16, init: usize) -> Res {
        self.by_new(c, INTERFACES[face as usize].name)?;
        self.need(c, 1, INTERFACES[face as usize].name)?;
        let type_ = { let v = c.arg(self.vm, 0); self.text(v)? };
        let given = c.arg(self.vm, 1);
        let init = self.dictionary(given, init)?;
        let from = self.vm.hold_from();
        self.vm.hold_on(init.into());
        let usual = self.proto(face);
        let proto = self.vm.wanted_proto(c, usual);
        let made = proto.and_then(|proto| self.event_with(&type_, init, proto));
        self.vm.let_go(from);
        made.map(Into::into)
    }
    fn event_with(&mut self, type_: &str, init: ObjId, proto: ObjId) -> Res<ObjId> {
        let truth = |cx: &mut Self, name: &str| cx.member(init.into(), name).map(|v| cx.vm.truthy(v));
        let flags = (truth(self, "bubbles")?, truth(self, "cancelable")?, truth(self, "composed")?);
        let related = self.member(init.into(), "relatedTarget")?;
        let related = self.target_of(related);
        Ok(self.event_object(type_, Mark { bubbles: flags.0, cancelable: flags.1, composed: flags.2, trusted: false }, related, init, proto))
    }
    /// A dictionary of an event that Breener makes, in which what is not said has its usual value.
    pub fn init(&mut self, which: usize, own: &[(&str, Value)]) -> ObjId {
        let out = self.vm.new_object();
        for f in DICTIONARIES[which] {
            let v = own.iter().find(|o| o.0 == f.name).map(|o| o.1).unwrap_or(match f.usual {
                Usual::Truth(b) => b.into(),
                Usual::Number(n) => number(n),
                Usual::Text(t) => self.vm.name(t),
                _ => Value::Null,
            });
            self.vm.define_visible(out, f.name, v);
        }
        out
    }
}

/// What a constructor made: its class, and its number there.
pub trait Made {
    fn name(self) -> (u16, u64);
}
impl Made for NodeId {
    fn name(self) -> (u16, u64) {
        (class::NODE, self.number())
    }
}
impl Made for (u16, u64) {
    fn name(self) -> (u16, u64) {
        self
    }
}

pub fn class_of(doc: &Document, n: NodeId) -> u16 {
    match doc.kind(n) {
        Kind::Document => class::NAMED,
        Kind::Element(e) if e.ns == Ns::Html && matches!(e.name, a::FORM | a::SELECT) => class::NAMED,
        _ => class::NODE,
    }
}

/// The rules for parsing integers (HTML, section 2.3.4.1).
pub fn whole_number(text: &str) -> Option<i64> {
    let t = text.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
    let (minus, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let n = t[..end.min(18)].parse::<i64>().ok()?;
    Some(if minus { -n } else { n })
}
/// The rules for parsing floating-point number values.
pub fn real_number(text: &str) -> Option<f64> {
    let t = text.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
    let b = t.as_bytes();
    let mut n = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let digits = |n: &mut usize| {
        let from = *n;
        while b.get(*n).is_some_and(u8::is_ascii_digit) {
            *n += 1;
        }
        *n > from
    };
    let mut any = digits(&mut n);
    if b.get(n) == Some(&b'.') && b.get(n + 1).is_some_and(u8::is_ascii_digit) {
        n += 1;
        any |= digits(&mut n);
    }
    if !any {
        return None;
    }
    if matches!(b.get(n), Some(b'e' | b'E')) {
        let mut m = n + 1;
        m += usize::from(matches!(b.get(m), Some(b'-' | b'+')));
        if digits(&mut m) {
            n = m;
        }
    }
    t[..n].strip_prefix('+').unwrap_or(&t[..n]).parse().ok().filter(|v: &f64| v.is_finite())
}

/// The dictionary that events of an interface are made with.
pub fn init_of(face: u16) -> usize {
    match face {
        i::MOUSE_EVENT | i::DRAG_EVENT => d::MOUSE_EVENT_INIT,
        i::POINTER_EVENT => d::POINTER_EVENT_INIT,
        i::WHEEL_EVENT => d::WHEEL_EVENT_INIT,
        i::KEYBOARD_EVENT => d::KEYBOARD_EVENT_INIT,
        i::FOCUS_EVENT => d::FOCUS_EVENT_INIT,
        i::INPUT_EVENT => d::INPUT_EVENT_INIT,
        i::UI_EVENT => d::UI_EVENT_INIT,
        i::SUBMIT_EVENT => d::SUBMIT_EVENT_INIT,
        i::ERROR_EVENT => d::ERROR_EVENT_INIT,
        i::MESSAGE_EVENT => d::MESSAGE_EVENT_INIT,
        i::POP_STATE_EVENT => d::POP_STATE_EVENT_INIT,
        i::HASH_CHANGE_EVENT => d::HASH_CHANGE_EVENT_INIT,
        i::PAGE_TRANSITION_EVENT => d::PAGE_TRANSITION_EVENT_INIT,
        i::PROGRESS_EVENT => d::PROGRESS_EVENT_INIT,
        i::PROMISE_REJECTION_EVENT => d::PROMISE_REJECTION_EVENT_INIT,
        i::TOGGLE_EVENT => d::TOGGLE_EVENT_INIT,
        i::CUSTOM_EVENT => d::CUSTOM_EVENT_INIT,
        _ => d::EVENT_INIT,
    }
}
