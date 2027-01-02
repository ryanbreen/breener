//! What the pointer and the keys do in a page with scripts, or with fields (UI Events, Pointer Events, and HTML,
//! sections 4.10.18 and 6.6). First the page hears of it, and what nobody refuses happens then.

use crate::hit;
use crate::scene::{FromPage, Held, Item, Move, ToPage};
use crate::sight::Look;
use crate::{Page, World};
use breener_css::style::Cursor;
use breener_dom::{a, Atom, Document, NodeId};
use breener_script::bind::Cx;
use breener_script::events::{Mark, Target};
use breener_script::glue::i;
use breener_script::{forms, Show};
use bu_js::Value;

#[derive(Default)]
pub struct Hand {
    /// Whether scripts run in this page, or anything else that needs the engine.
    pub scripts: bool,
    at: (f32, f32),
    over: Option<NodeId>,
    /// Where each button went down.
    down: [Option<NodeId>; 3],
    buttons: u8,
    cursor: String,
    /// The end of the chosen part of a field that stays where it is.
    fixed: u32,
    /// The pointer chooses in this field.
    chooses: Option<NodeId>,
    /// The list whose options the window shows.
    list: Option<NodeId>,
}

const CANCELS: Mark = Mark { bubbles: true, cancelable: true, composed: true, trusted: true };
const TELLS: Mark = Mark { bubbles: true, cancelable: false, composed: true, trusted: true };
const QUIET: Mark = Mark { bubbles: false, cancelable: false, composed: false, trusted: true };

/// One event of the pointer.
struct Point {
    at: (f32, f32),
    button: i32,
    buttons: u8,
    many: u8,
    held: Held,
}
fn held(h: &Held) -> [(&'static str, Value); 4] {
    [("shiftKey", h.shift.into()), ("ctrlKey", h.ctrl.into()), ("altKey", h.alt.into()), ("metaKey", h.logo.into())]
}
fn fire(cx: &mut Cx, t: NodeId, kind: &str, p: &Point, related: Option<NodeId>, mark: Mark) -> bool {
    let target = Target::Node(t);
    if cx.doc().alive(t).is_none() {
        return true;
    }
    if !cx.is_heard(kind, target) && !matches!(kind, "click" | "auxclick") {
        return true;
    }
    let pointer = kind.starts_with("pointer") || matches!(kind, "click" | "auxclick" | "contextmenu");
    let window: Value = cx.vm.global().into();
    let mouse = cx.vm.text("mouse");
    let (x, y) = (f64::from(p.at.0), f64::from(p.at.1));
    let (x, y) = if pointer { (x, y) } else { (x.floor(), y.floor()) };
    let mut own: Vec<(&str, Value)> = vec![
        ("view", window), ("clientX", x.into()), ("clientY", y.into()), ("screenX", x.into()), ("screenY", y.into()),
        ("button", f64::from(p.button).into()), ("buttons", f64::from(p.buttons).into()), ("detail", f64::from(p.many).into()),
    ];
    own.extend(held(&p.held));
    if pointer {
        own.extend([("pointerId", 1.0.into()), ("pointerType", mouse), ("isPrimary", true.into()), ("pressure", (if p.buttons != 0 { 0.5 } else { 0.0 }).into())]);
    }
    let from = cx.vm.hold_from();
    let o = cx.make_event(if pointer { i::POINTER_EVENT } else { i::MOUSE_EVENT }, kind, mark, related.map(Target::Node), &own);
    cx.vm.hold_on(o.into());
    let good = cx.dispatch(o, target, false);
    cx.vm.let_go(from);
    good
}
/// The element and those around it, in the tree as it is shown.
fn line(doc: &Document, n: Option<NodeId>) -> Vec<NodeId> {
    std::iter::successors(n.filter(|n| doc.alive(*n).is_some()), |n| doc.shown_parent(*n)).filter(|n| doc.el(*n).is_some()).collect()
}

/// The chosen part of a field, from its start to its end, and its text.
fn field(doc: &Document, n: NodeId) -> (Vec<char>, u32, u32) {
    let text: Vec<char> = forms::value(doc, n).chars().collect();
    let all = text.len() as u32;
    let (from, to) = doc.el(n).and_then(|e| e.state.as_ref()?.chosen).unwrap_or((all, all));
    (text, from.min(all), to.min(all))
}
fn choose(cx: &mut Cx, n: NodeId, from: u32, to: u32) {
    forms::set_state(cx, n, |s| s.chosen = Some((from.min(to), from.max(to))));
}
fn is_fixed(doc: &Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| e.attr(Atom::new("readonly")).is_some() || e.attr(a::DISABLED).is_some())
}
/// Put TEXT in the place of a part of the field, as a person does it.
fn write(cx: &mut Cx, n: NodeId, from: u32, to: u32, text: &str, kind: &str) {
    if is_fixed(&cx.doc(), n) {
        return;
    }
    let data = if kind.starts_with("insert") { cx.vm.text(text) } else { Value::Null };
    let what = cx.vm.text(kind);
    if !cx.fire(Target::Node(n), i::INPUT_EVENT, "beforeinput", CANCELS, &[("inputType", what), ("data", data)]) {
        return;
    }
    let (own, ..) = field(&cx.doc(), n);
    let single = !cx.doc().is(n, a::TEXTAREA);
    let mut text: String = if single { text.replace(['\n', '\r'], "") } else { text.replace("\r\n", "\n") };
    let most = cx.attr(n, Atom::new("maxlength")).and_then(|m| m.trim().parse::<usize>().ok());
    if let Some(most) = most {
        let rest = own.len() - (to - from) as usize;
        text = text.chars().take(most.saturating_sub(rest)).collect();
    }
    let (a, z) = ((from as usize).min(own.len()), (to as usize).min(own.len()));
    let new: String = own[..a].iter().collect::<String>() + &text + &own[z..].iter().collect::<String>();
    let at = a as u32 + text.chars().count() as u32;
    forms::set_state(cx, n, |s| (s.value, s.chosen) = (Some(new.into()), Some((at, at))));
    cx.fire(Target::Node(n), i::INPUT_EVENT, "input", TELLS, &[("inputType", what), ("data", data)]);
}
fn word(text: &[char], at: u32, forward: bool) -> u32 {
    let mut n = (at as usize).min(text.len());
    let is = |c: char| c.is_alphanumeric() || c == '_';
    if forward {
        while n < text.len() && !is(text[n]) { n += 1 }
        while n < text.len() && is(text[n]) { n += 1 }
    } else {
        while n > 0 && !is(text[n - 1]) { n -= 1 }
        while n > 0 && is(text[n - 1]) { n -= 1 }
    }
    n as u32
}

impl Hand {
    /// Whether the keyboard writes into the page.
    fn field(w: &World) -> Option<NodeId> {
        let doc = w.doc.borrow();
        w.focus.get().filter(|n| doc.alive(*n).is_some() && forms::is_text(&doc, *n))
    }
    /// The bar where the next letter goes, and what is chosen.
    pub fn caret(&self, w: &World, look: &Look, doc: &Document) -> Option<Item> {
        let n = w.focus.get().filter(|n| doc.alive(*n).is_some() && forms::is_text(doc, *n))?;
        let (_, from, to) = field(doc, n);
        let start = hit::caret(look, doc, n, from)?;
        if from == to {
            let style = look.style(n)?;
            let color = style.color;
            return Some(Item::Rect { at: [start[0], start[1], 1.0, start[3]], color: color.0 });
        }
        let end = hit::caret(look, doc, n, to)?;
        let w = if end[1] > start[1] { start[2] } else { end[0] - start[0] };
        Some(Item::Rect { at: [start[0], start[1], w.max(1.0), start[3].max(end[1] + end[3] - start[1])], color: [70, 130, 246, 90] })
    }
}

impl Page {
    /// Tell the window who the pointer and the keys are for.
    pub fn tell_hears(&mut self) {
        let wheel = self.hand.scripts && self.w.has_active_wheel();
        let field = Hand::field(&self.w).is_some();
        let pointer = !self.options.quiet && (self.hand.scripts || self.has_fields());
        let menu = self.hand.scripts && self.w.hears_menus();
        let now = (pointer, field, wheel, menu);
        if self.told != Some(now) {
            self.told = Some(now);
            self.say(FromPage::Hears { pointer, field, wheel, menu });
        }
    }
    /// A page whose only programs are its fields has an engine when somebody uses them.
    fn has_fields(&self) -> bool {
        self.sight.look.borrow().laid.as_ref().is_some_and(|(t, _)| t.has_fields())
    }
    pub fn resized(&mut self) {
        if let Some(e) = self.running() {
            e.task(|cx| cx.soon_resized());
        }
    }
    /// Where the pointer is, and what it is over.
    fn under(&self, at: (f32, f32)) -> Option<NodeId> {
        self.sight.at(at.0, at.1).first().copied()
    }

    pub fn input(&mut self, m: ToPage) {
        if self.options.quiet {
            return;
        }
        match m {
            ToPage::Pointer { what, at, button, buttons, many, held } => {
                self.hand.scripts = true;
                let p = Point { at, button: i32::from(button), buttons, many, held };
                self.pointer(&what, p);
            }
            ToPage::Wheel { at, by, held: keys } => {
                let n = self.under(at);
                let good = self.running().is_none_or(|e| e.task(|cx| {
                    let Some(n) = n.filter(|n| cx.is_heard("wheel", Target::Node(*n))) else { return true };
                    let window: Value = cx.vm.global().into();
                    let f = |v: f32| Value::from(f64::from(v));
                    let mut own = vec![("view", window), ("clientX", f(at.0)), ("clientY", f(at.1)), ("screenX", f(at.0)), ("screenY", f(at.1)), ("deltaX", f(by.0)), ("deltaY", f(by.1))];
                    own.extend(held(&keys));
                    cx.fire(Target::Node(n), i::WHEEL_EVENT, "wheel", CANCELS, &own)
                }));
                self.say(FromPage::Taken { key: false, taken: !good });
            }
            ToPage::Key { down, key, code, held, again } => {
                let taken = self.key(down, &key, &code, held, again);
                if down {
                    self.say(FromPage::Taken { key: true, taken });
                }
            }
            ToPage::Insert { text } => {
                let Some(n) = Hand::field(&self.w) else { return };
                if let Some(e) = self.running() {
                    e.task(|cx| {
                        let (_, from, to) = field(&cx.doc(), n);
                        write(cx, n, from, to, &text, "insertFromPaste");
                    });
                }
            }
            ToPage::Seen { shown, focus } => {
                let was = (self.w.hidden.replace(!shown), self.w.away.replace(!focus));
                if let Some(e) = self.running() {
                    if was.0 == shown {
                        e.task(|cx| {
                            let doc = cx.doc().root();
                            cx.fire(Target::Node(doc), i::EVENT, "visibilitychange", Mark { bubbles: true, ..QUIET }, &[]);
                        });
                    }
                    if was.1 == focus {
                        e.task(|cx| cx.fire(Target::Window, i::FOCUS_EVENT, if focus { "focus" } else { "blur" }, QUIET, &[]));
                    }
                }
            }
            ToPage::Part { id, to } => {
                let n = self.w.doc.borrow().with_index(id);
                if let Some(n) = n {
                    self.sight.look.borrow_mut().scrolled.insert(n, to);
                    if let Some(e) = self.running() {
                        e.task(|cx| cx.soon_scrolled(Some(n)));
                    }
                }
            }
            ToPage::Step { at } => {
                if let Some(e) = self.running() {
                    e.task(|cx| cx.go_to_step(at as usize));
                }
                self.url = self.w.url();
            }
            ToPage::History { before } => self.w.history.borrow_mut().before = before as usize,
            ToPage::Chose { option } => {
                let list = self.hand.list.take();
                if let (Some(n), Some(option), Some(e)) = (list, option, self.running()) {
                    e.task(|cx| choose_option(cx, n, option as usize));
                }
            }
            _ => {}
        }
    }

    fn pointer(&mut self, what: &Move, p: Point) {
        if self.engine().is_none() {
            return;
        }
        self.hand.buttons = p.buttons;
        let moved = std::mem::replace(&mut self.hand.at, p.at) != p.at;
        let n = if matches!(what, Move::Leave) { None } else { self.under(p.at) };
        self.over(n, &p);
        let Some(n) = n else { return };
        match what {
            Move::Move => {
                if moved {
                    let none = Point { button: -1, many: 0, held: p.held.clone(), ..p };
                    let plain = Point { button: 0, many: 0, held: p.held.clone(), ..p };
                    self.with(|cx| {
                        fire(cx, n, "pointermove", &none, None, CANCELS);
                        fire(cx, n, "mousemove", &plain, None, CANCELS);
                    });
                }
                if let Some(f) = self.hand.chooses.filter(|_| p.buttons & 1 != 0) {
                    let fixed = self.hand.fixed;
                    let to = self.offset(f, p.at);
                    self.with(|cx| choose(cx, f, fixed, to));
                }
                self.point(n);
            }
            Move::Down => self.down(n, &p),
            Move::Up => self.up(n, &p),
            Move::Leave => {}
        }
    }
    fn with<T>(&mut self, f: impl FnOnce(&mut Cx) -> T) -> Option<T> {
        self.engine.as_mut().map(|e| e.task(f))
    }
    fn offset(&self, n: NodeId, at: (f32, f32)) -> u32 {
        self.sight.settle();
        let look = self.sight.look.borrow();
        let scroll = look.scroll;
        hit::offset(&look, &self.w.doc.borrow(), n, (at.0 + scroll.0, at.1 + scroll.1))
    }
    /// The pointer is over another element than before.
    fn over(&mut self, n: Option<NodeId>, p: &Point) {
        let was = self.hand.over;
        if was == n {
            return;
        }
        self.hand.over = n;
        let (old, new) = { let doc = self.w.doc.borrow(); (line(&doc, was), line(&doc, n)) };
        self.w.hover.set(n);
        if self.sight.look.borrow().uses_hover() {
            let mut doc = self.w.doc.borrow_mut();
            for n in old.iter().filter(|n| !new.contains(n)).chain(new.iter().filter(|n| !old.contains(n))) {
                doc.note(breener_dom::Change::State(*n));
            }
        }
        let none = Point { button: -1, many: 0, held: p.held.clone(), ..*p };
        let plain = Point { button: 0, many: 0, held: p.held.clone(), ..*p };
        self.with(|cx| {
            for (kinds, p) in [(["pointerout", "pointerleave", "pointerover", "pointerenter"], &none), (["mouseout", "mouseleave", "mouseover", "mouseenter"], &plain)] {
                if let Some(w) = was {
                    fire(cx, w, kinds[0], p, n, CANCELS);
                    for &o in old.iter().filter(|n| !new.contains(n)) {
                        fire(cx, o, kinds[1], p, n, QUIET);
                    }
                }
                if let Some(t) = n {
                    fire(cx, t, kinds[2], p, was, CANCELS);
                    for &o in new.iter().filter(|n| !old.contains(n)).rev() {
                        fire(cx, o, kinds[3], p, was, QUIET);
                    }
                }
            }
        });
    }
    /// Show the shape that the pointer has here.
    fn point(&mut self, n: NodeId) {
        let name = {
            let look = self.sight.look.borrow();
            hit::cursor(&look, n).map_or("auto", Cursor::word)
        };
        let text = name == "auto" && forms::is_text(&self.w.doc.borrow(), n);
        let name = if text { "text" } else { name };
        if self.hand.cursor != name {
            self.hand.cursor = name.to_owned();
            self.say(FromPage::Cursor { name: name.to_owned() });
        }
    }

    fn set_active(&mut self, n: Option<NodeId>) {
        let was = self.w.active.replace(n);
        let mut doc = self.w.doc.borrow_mut();
        for n in line(&doc, was).into_iter().chain(line(&doc, n)) {
            doc.note(breener_dom::Change::State(n));
        }
    }
    fn down(&mut self, n: NodeId, p: &Point) {
        self.w.keys.set(false);
        let b = (p.button as usize).min(2);
        self.hand.down[b] = Some(n);
        if b == 0 && self.sight.look.borrow().uses_active() {
            self.set_active(Some(n));
        }
        let first = p.buttons.count_ones() <= 1;
        let good = self.with(|cx| {
            let pointer = Point { many: 0, held: p.held.clone(), ..*p };
            if !fire(cx, n, if first { "pointerdown" } else { "pointermove" }, &pointer, None, CANCELS) {
                return false;
            }
            fire(cx, n, "mousedown", p, None, CANCELS)
        });
        if b == 2 {
            let free = self.with(|cx| fire(cx, n, "contextmenu", p, None, CANCELS));
            self.say(FromPage::Menu { taken: free == Some(false) });
        }
        // A press elsewhere closes the popovers that close by themselves.
        self.with(|cx| cx.hide_popovers(Some(n)));
        if good != Some(true) || b != 0 {
            return;
        }
        let (to, list) = {
            let doc = self.w.doc.borrow();
            let to = line(&doc, Some(n)).into_iter().find(|n| forms::tab_index(&doc, *n).is_some());
            (to, to.filter(|t| doc.is(*t, a::SELECT) && !is_fixed(&doc, *t)))
        };
        self.with(|cx| forms::focus(cx, to));
        self.hand.chooses = to.filter(|t| forms::is_text(&self.w.doc.borrow(), *t));
        if let Some(f) = self.hand.chooses {
            let at = self.offset(f, p.at);
            let (text, from, _) = field(&self.w.doc.borrow(), f);
            let (from, to) = match p.many {
                2 => (word(&text, word(&text, at, true), false), word(&text, at, true)),
                3.. => (0, text.len() as u32),
                _ if p.held.shift => (from, at),
                _ => (at, at),
            };
            self.hand.fixed = from;
            self.with(|cx| choose(cx, f, from, to));
        }
        if let Some(l) = list {
            self.open_list(l);
        }
    }
    /// The window shows the options of a list, since it can go over the edge of the page.
    fn open_list(&mut self, n: NodeId) {
        self.sight.settle();
        let (at, options) = {
            let look = self.sight.look.borrow();
            let doc = self.w.doc.borrow();
            let Some(at) = hit::places(&look, &doc, n).first().map(|p| p.at) else { return };
            let all = breener_script::world::options(&doc, n);
            let options = all.into_iter().map(|o| (forms::option_text(&doc, o), (breener_script::world::is_selected(&doc, n, o), !breener_script::world::is_disabled(&doc, o)))).collect();
            ([at[0] - look.scroll.0, at[1] - look.scroll.1, at[2], at[3]], options)
        };
        self.hand.list = Some(n);
        self.say(FromPage::Choose { at, options });
    }
    fn up(&mut self, n: NodeId, p: &Point) {
        let b = (p.button as usize).min(2);
        let from = self.hand.down[b].take();
        self.hand.chooses = None;
        if b == 0 && self.w.active.get().is_some() {
            self.set_active(None);
        }
        let both = {
            let doc = self.w.doc.borrow();
            let other = line(&doc, from);
            line(&doc, Some(n)).into_iter().find(|n| other.contains(n))
        };
        self.with(|cx| {
            let pointer = Point { many: 0, held: p.held.clone(), ..*p };
            fire(cx, n, if p.buttons == 0 { "pointerup" } else { "pointermove" }, &pointer, None, CANCELS);
            fire(cx, n, "mouseup", p, None, CANCELS);
        });
        let Some(t) = both else { return };
        self.with(|cx| fire(cx, t, if b == 0 { "click" } else { "auxclick" }, p, None, CANCELS));
        if b == 0 && p.many == 2 {
            self.with(|cx| fire(cx, t, "dblclick", p, None, CANCELS));
        }
        if b == 1 {
            // The middle button opens a link aside.
            let href = { let doc = self.w.doc.borrow(); line(&doc, Some(t)).into_iter().find_map(|n| doc.el(n).filter(|e| e.name == a::A).and_then(|e| e.attr(a::HREF)).map(str::to_owned)) };
            if let Some(h) = href {
                self.with(|cx| forms::follow(cx, &h, true));
            }
        }
    }

    /// A key. Whether the page did something with it is given back.
    fn key(&mut self, down: bool, key: &str, code: &str, keys: Held, again: bool) -> bool {
        self.w.keys.set(true);
        if Hand::field(&self.w).is_some() {
            self.hand.scripts = true;
        }
        if !self.hand.scripts || self.engine().is_none() {
            return false;
        }
        let to = { let doc = self.w.doc.borrow(); self.w.focus.get().filter(|n| doc.alive(*n).is_some()).or_else(|| doc.body()).or_else(|| doc.html()) };
        let Some(n) = to else { return false };
        let number = number_of(key, code);
        let single = key.chars().count() == 1;
        let good = self.with(|cx| {
            let window: Value = cx.vm.global().into();
            let (name, place) = (cx.vm.text(key), cx.vm.text(code));
            let mut own = vec![("view", window), ("key", name), ("code", place), ("repeat", again.into()), ("keyCode", number.into()), ("which", number.into())];
            own.extend(held(&keys));
            if !down {
                cx.fire(Target::Node(n), i::KEYBOARD_EVENT, "keyup", CANCELS, &own);
                return true;
            }
            if !cx.fire(Target::Node(n), i::KEYBOARD_EVENT, "keydown", CANCELS, &own) {
                return false;
            }
            if (single || key == "Enter") && !keys.ctrl && !keys.logo {
                let letter: Value = f64::from(if key == "Enter" { 13 } else { key.chars().next().map_or(0, |c| c as u32) }).into();
                own.retain(|o| !matches!(o.0, "keyCode" | "which"));
                own.extend([("keyCode", letter), ("which", letter), ("charCode", letter)]);
                return cx.fire(Target::Node(n), i::KEYBOARD_EVENT, "keypress", CANCELS, &own);
            }
            true
        });
        if good != Some(true) {
            return true;
        }
        self.key_does(down, key, &keys)
    }
    fn key_does(&mut self, down: bool, key: &str, keys: &Held) -> bool {
        let focus = { let doc = self.w.doc.borrow(); self.w.focus.get().filter(|n| doc.alive(*n).is_some()) };
        let (text, name, kind) = {
            let doc = self.w.doc.borrow();
            let e = focus.and_then(|n| doc.el(n));
            (focus.is_some_and(|n| forms::is_text(&doc, n)), e.map(|e| e.name), e.filter(|e| matches!(e.name, a::INPUT | a::BUTTON)).map(forms::kind_of).unwrap_or_default())
        };
        if !down {
            let presses = matches!(name, Some(a::BUTTON | a::SUMMARY)) || matches!(&*kind, "checkbox" | "radio" | "submit" | "button" | "reset");
            if let (Some(n), " ", true) = (focus, key, presses) {
                self.with(|cx| forms::click(cx, n));
            }
            return false;
        }
        if key == "Escape" && self.with(|cx| cx.escape()) == Some(true) {
            return true;
        }
        if key == "Tab" && !keys.ctrl && !keys.alt && !keys.logo {
            return self.tab(keys.shift);
        }
        let Some(n) = focus else { return false };
        if text {
            return self.edit(n, key, keys);
        }
        let presses = matches!(name, Some(a::BUTTON | a::SUMMARY)) || matches!(&*kind, "checkbox" | "radio" | "submit" | "button" | "reset");
        match key {
            "Enter" if presses || matches!(name, Some(a::A | a::AREA)) => {
                self.with(|cx| forms::click(cx, n));
                true
            }
            " " => presses || name == Some(a::SELECT) && { self.open_list(n); true },
            "ArrowDown" | "ArrowUp" if name == Some(a::SELECT) => {
                let by = if key == "ArrowDown" { 1isize } else { -1 };
                self.with(|cx| {
                    let (all, now) = {
                        let doc = cx.doc();
                        let all = breener_script::world::options(&doc, n);
                        let now = all.iter().position(|o| breener_script::world::is_selected(&doc, n, *o)).unwrap_or(0);
                        (all.len(), now)
                    };
                    if let Some(to) = now.checked_add_signed(by).filter(|t| *t < all) {
                        choose_option(cx, n, to);
                    }
                });
                true
            }
            "ArrowDown" | "ArrowUp" | "ArrowLeft" | "ArrowRight" if kind == "radio" => {
                let by = if matches!(key, "ArrowDown" | "ArrowRight") { 1isize } else { -1 };
                let all = forms::group(&self.w.doc.borrow(), n);
                let at = all.iter().position(|o| *o == n).unwrap_or(0) as isize;
                let to = all[(at + by).rem_euclid(all.len() as isize) as usize];
                self.with(|cx| {
                    forms::focus(cx, Some(to));
                    forms::click(cx, to);
                });
                true
            }
            _ => false,
        }
    }
    fn tab(&mut self, back: bool) -> bool {
        self.sight.settle();
        let to = {
            let look = self.sight.look.borrow();
            let doc = self.w.doc.borrow();
            let mut all: Vec<(i32, NodeId)> = doc.all(doc.root()).filter_map(|n| Some((forms::tab_index(&doc, n).filter(|t| *t >= 0)?, n))).filter(|(_, n)| !hit::places(&look, &doc, *n).is_empty()).collect();
            all.sort_by_key(|(t, _)| if *t == 0 { i32::MAX } else { *t });
            let at = self.w.focus.get().and_then(|f| all.iter().position(|(_, n)| *n == f));
            let next = match (at, back) {
                (Some(at), false) => at + 1,
                (Some(at), true) => at.wrapping_sub(1),
                (None, false) => 0,
                (None, true) => all.len().wrapping_sub(1),
            };
            all.get(next).map(|a| a.1)
        };
        let was = self.w.focus.get();
        self.with(|cx| forms::focus(cx, to));
        if let Some(n) = to {
            let whole = forms::value(&self.w.doc.borrow(), n).chars().count() as u32;
            if forms::is_text(&self.w.doc.borrow(), n) {
                self.hand.fixed = 0;
                self.with(|cx| choose(cx, n, 0, whole));
            }
            let look = self.sight.look.borrow();
            let at = hit::places(&look, &self.w.doc.borrow(), n).first().map(|p| p.at);
            let (top, h) = (look.scroll.1, look.view.h);
            drop(look);
            if let Some(at) = at.filter(|a| a[1] < top || a[1] + a[3] > top + h) {
                self.say(FromPage::ScrollTo { x: None, y: (at[1] - h / 3.0).max(0.0) });
            }
        }
        to.is_some() || was.is_some()
    }
    /// What a key does in a field.
    fn edit(&mut self, n: NodeId, key: &str, keys: &Held) -> bool {
        let (text, from, to) = field(&self.w.doc.borrow(), n);
        let all = text.len() as u32;
        let long = self.w.doc.borrow().is(n, a::TEXTAREA);
        let fixed = self.hand.fixed;
        // The end that moves.
        let moves = if from == to { from } else if fixed == to { from } else { to };
        let by_word = keys.alt || keys.ctrl;
        let line_start = |at: u32| text[..at as usize].iter().rposition(|c| *c == '\n').map_or(0, |p| p as u32 + 1);
        let line_end = |at: u32| text[at as usize..].iter().position(|c| *c == '\n').map_or(all, |p| at + p as u32);
        let goes = match key {
            "ArrowLeft" if keys.logo => Some(line_start(moves)),
            "ArrowRight" if keys.logo => Some(line_end(moves)),
            "ArrowLeft" if by_word => Some(word(&text, moves, false)),
            "ArrowRight" if by_word => Some(word(&text, moves, true)),
            "ArrowLeft" if from != to && !keys.shift => Some(from),
            "ArrowRight" if from != to && !keys.shift => Some(to),
            "ArrowLeft" => Some(moves.saturating_sub(1)),
            "ArrowRight" => Some((moves + 1).min(all)),
            "Home" => Some(line_start(moves)),
            "End" => Some(line_end(moves)),
            "ArrowUp" | "ArrowDown" if !long => Some(if key == "ArrowUp" { 0 } else { all }),
            "ArrowUp" | "ArrowDown" => {
                self.sight.settle();
                let look = self.sight.look.borrow();
                let doc = self.w.doc.borrow();
                let Some(c) = hit::caret(&look, &doc, n, moves) else { return true };
                let y = if key == "ArrowUp" { c[1] - c[3] * 0.5 } else { c[1] + c[3] * 1.5 };
                Some(hit::offset(&look, &doc, n, (c[0], y)))
            }
            _ => None,
        };
        if let Some(to) = goes {
            self.hand.fixed = if keys.shift { if from == to { moves } else if fixed == from || fixed == to { fixed } else { moves } } else { to };
            if keys.shift && from == to {
                self.hand.fixed = moves;
            }
            let fixed = self.hand.fixed;
            self.with(|cx| choose(cx, n, fixed, to));
            return true;
        }
        let picks = from != to;
        match key {
            "Backspace" | "Delete" => {
                let back = key == "Backspace";
                let (a, z) = match () {
                    () if picks => (from, to),
                    () if back && keys.logo => (line_start(from), from),
                    () if back => (if by_word { word(&text, from, false) } else { from.saturating_sub(1) }, from),
                    () => (from, if by_word { word(&text, from, true) } else { (from + 1).min(all) }),
                };
                if a != z {
                    self.with(|cx| write(cx, n, a, z, "", if back { "deleteContentBackward" } else { "deleteContentForward" }));
                }
                true
            }
            "Enter" if long => {
                self.with(|cx| write(cx, n, from, to, "\n", "insertLineBreak"));
                true
            }
            "Enter" => {
                self.with(|cx| {
                    forms::tell_change(cx, n);
                    forms::submit_by_key(cx, n);
                });
                true
            }
            "a" if keys.logo || keys.ctrl => {
                self.hand.fixed = 0;
                self.with(|cx| choose(cx, n, 0, all));
                true
            }
            "c" | "x" if keys.logo || keys.ctrl => {
                if picks && self.w.doc.borrow().el(n).is_some_and(|e| e.name == a::TEXTAREA || forms::kind_of(e) != "password") {
                    self.say(FromPage::Copy { text: text[from as usize..to as usize].iter().collect() });
                    if key == "x" {
                        self.with(|cx| write(cx, n, from, to, "", "deleteByCut"));
                    }
                }
                true
            }
            _ if key.chars().count() == 1 && !keys.ctrl && !keys.logo => {
                self.with(|cx| write(cx, n, from, to, key, "insertText"));
                true
            }
            _ => false,
        }
    }
}

fn choose_option(cx: &mut Cx, n: NodeId, option: usize) {
    let (to, now) = {
        let doc = cx.doc();
        let all = breener_script::world::options(&doc, n);
        (all.get(option).copied(), all.iter().position(|o| breener_script::world::is_selected(&doc, n, *o)))
    };
    if to.is_none() || now == Some(option) {
        return;
    }
    forms::select(cx, n, to);
    cx.fire(Target::Node(n), i::EVENT, "input", TELLS, &[]);
    cx.fire(Target::Node(n), i::EVENT, "change", Mark { bubbles: true, ..QUIET }, &[]);
}

/// The old number of a key (UI Events, appendix on legacy key attributes).
fn number_of(key: &str, code: &str) -> f64 {
    let fixed = match key {
        "Backspace" => 8,
        "Tab" => 9,
        "Enter" => 13,
        "Shift" => 16,
        "Control" => 17,
        "Alt" => 18,
        "CapsLock" => 20,
        "Escape" => 27,
        " " => 32,
        "PageUp" => 33,
        "PageDown" => 34,
        "End" => 35,
        "Home" => 36,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Delete" => 46,
        "Meta" => 91,
        _ => 0,
    };
    if fixed != 0 {
        return f64::from(fixed);
    }
    let of_code = match code {
        "Semicolon" => 186,
        "Equal" => 187,
        "Comma" => 188,
        "Minus" => 189,
        "Period" => 190,
        "Slash" => 191,
        "Backquote" => 192,
        "BracketLeft" => 219,
        "Backslash" => 220,
        "BracketRight" => 221,
        "Quote" => 222,
        _ => 0,
    };
    if of_code != 0 {
        return f64::from(of_code);
    }
    if let Some(f) = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return f64::from(111 + f);
    }
    let c = code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")).unwrap_or(key);
    c.chars().next().filter(|_| c.chars().count() == 1).map_or(0.0, |c| f64::from(c.to_ascii_uppercase() as u32))
}
