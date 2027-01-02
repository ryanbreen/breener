//! Window, as far as it is not written in JavaScript (HTML, sections 7 and 8; CSSOM View, section 4), and History.

use crate::policy::Inline;
use super::element::{scroll_place, scroll_to};
use crate::bind::{class, slot, Cx};
use crate::events::{Mark, Target};
use crate::glue::i;
use crate::scripts::Waiting;
use crate::world::Ask;
use breener_dom::{a, NodeId};
use breener_url::Url;
use bu_js::{Call, Handle, Res, Value, Vm};
use std::io::Read;

/// The places that `history` goes through inside one page.
#[derive(Default)]
pub struct Steps {
    /// Each with its address and its state.
    pub all: Vec<(String, Option<Handle>)>,
    pub at: usize,
    /// How many there were in the window before this page.
    pub before: usize,
    pub restoration: bool,
}

fn view(cx: &Cx) -> (f32, f32, f32) {
    cx.w.show().map_or((1000.0, 800.0, 1.0), |s| s.window())
}
pub fn window_inner_width(cx: &mut Cx, _: ()) -> i32 {
    view(cx).0.round() as i32
}
pub fn window_inner_height(cx: &mut Cx, _: ()) -> i32 {
    view(cx).1.round() as i32
}
pub fn window_outer_width(cx: &mut Cx, _: ()) -> i32 {
    view(cx).0.round() as i32
}
pub fn window_outer_height(cx: &mut Cx, _: ()) -> i32 {
    view(cx).1.round() as i32 + 60
}
pub fn window_device_pixel_ratio(cx: &mut Cx, _: ()) -> f32 {
    view(cx).2
}
pub fn window_screen_x(_: &mut Cx, _: ()) -> i32 {
    0
}
pub fn window_screen_y(_: &mut Cx, _: ()) -> i32 {
    0
}
pub fn window_screen_left(_: &mut Cx, _: ()) -> i32 {
    0
}
pub fn window_screen_top(_: &mut Cx, _: ()) -> i32 {
    0
}
fn scrolled(cx: &Cx) -> (f32, f32) {
    cx.w.show().map_or((0.0, 0.0), |s| s.scroll())
}
pub fn window_scroll_x(cx: &mut Cx, _: ()) -> f32 {
    scrolled(cx).0
}
pub fn window_page_x_offset(cx: &mut Cx, _: ()) -> f32 {
    scrolled(cx).0
}
pub fn window_scroll_y(cx: &mut Cx, _: ()) -> f32 {
    scrolled(cx).1
}
pub fn window_page_y_offset(cx: &mut Cx, _: ()) -> f32 {
    scrolled(cx).1
}
fn scroll(cx: &mut Cx, all: &[Value], by: bool) -> Res<()> {
    let now = scrolled(cx);
    let (x, y) = scroll_place(cx, all, now, by)?;
    let root = cx.doc().root();
    let to = super::document::document_scrolling_element(cx, root);
    if let Some(n) = to {
        scroll_to(cx, n, x, y);
    }
    Ok(())
}
pub fn window_scroll(cx: &mut Cx, _: (), all: Vec<Value>) -> Res<()> {
    scroll(cx, &all, false)
}
pub fn window_scroll_to(cx: &mut Cx, _: (), all: Vec<Value>) -> Res<()> {
    scroll(cx, &all, false)
}
pub fn window_scroll_by(cx: &mut Cx, _: (), all: Vec<Value>) -> Res<()> {
    scroll(cx, &all, true)
}
pub fn window_get_computed_style(cx: &mut Cx, _: (), n: NodeId, pseudo: Option<String>) -> Value {
    let pseudo = pseudo.unwrap_or_default();
    let name = pseudo.trim_start_matches(':').to_ascii_lowercase();
    let id = cx.w.styled.borrow_mut().add(crate::style::Styled::Computed(n, name.into()));
    let proto = cx.proto(i::CSS_STYLE_DECLARATION);
    let o = cx.vm.new_outside(class::STYLE, id, proto);
    let own = cx.wrap(n);
    cx.vm.hold_in(o, slot::INIT, own);
    o.into()
}
pub fn window_event(cx: &mut Cx, _: ()) -> Value {
    cx.w.scripts.borrow().current_event.0
}
pub fn window_document(cx: &mut Cx, _: ()) -> NodeId {
    cx.doc().root()
}
pub fn window_name(cx: &mut Cx, _: ()) -> String {
    cx.w.name.borrow().clone()
}
pub fn set_window_name(cx: &mut Cx, _: (), v: String) {
    *cx.w.name.borrow_mut() = v;
}
pub fn window_status(_: &mut Cx, _: ()) -> &'static str {
    ""
}
pub fn set_window_status(_: &mut Cx, _: (), _: String) {}
pub fn window_closed(_: &mut Cx, _: ()) -> bool {
    false
}
pub fn window_close(_: &mut Cx, _: ()) {}
pub fn window_stop(_: &mut Cx, _: ()) {}
pub fn window_focus(_: &mut Cx, _: ()) {}
pub fn window_blur(_: &mut Cx, _: ()) {}
pub fn window_print(_: &mut Cx, _: ()) {}
pub fn window_length(cx: &mut Cx, _: ()) -> usize {
    let doc = cx.doc();
    let n = doc.all(doc.root()).filter(|&n| doc.is(n, a::IFRAME)).count();
    n
}
pub fn window_opener(_: &mut Cx, _: ()) -> Value {
    Value::Null
}
pub fn set_window_opener(cx: &mut Cx, _: (), v: Value) {
    let global = cx.vm.global();
    cx.vm.define_visible(global, "opener", v);
}
pub fn window_frame_element(_: &mut Cx, _: ()) -> Value {
    Value::Null
}
pub fn window_open(cx: &mut Cx, _: (), url: String, name: String, _: String) -> Res {
    let base = cx.w.base.borrow().clone();
    let Some(u) = base.join(&url) else { return cx.fail("SyntaxError", "this is no address") };
    if !url.is_empty() && matches!(&*u.scheme, "http" | "https") {
        let here = matches!(&*name.to_ascii_lowercase(), "_self" | "_top" | "_parent");
        cx.w.ask(Ask::Go { url: u.to_string(), replace: false, post: None, aside: !here });
    }
    // The other page is a process of its own, and nothing here can reach it.
    Ok(Value::Null)
}
pub fn window_history(cx: &mut Cx, _: ()) -> Value {
    if let Some(o) = cx.vm.outside(class::HISTORY, 0) {
        return o.into();
    }
    let proto = cx.proto(i::HISTORY);
    let o = cx.vm.new_outside(class::HISTORY, 0, proto);
    let global = cx.vm.global();
    cx.vm.hold_in(global, slot::CHILD_NODES, o.into());
    o.into()
}
pub fn window_or_worker_global_scope_origin(cx: &mut Cx, _: ()) -> String {
    cx.w.origin().to_string()
}
pub fn window_or_worker_global_scope_is_secure_context(cx: &mut Cx, _: ()) -> bool {
    let u = cx.w.url();
    matches!(&*u.scheme, "https" | "file") || matches!(&*u.host, "localhost" | "127.0.0.1" | "[::1]") || u.host.ends_with(".localhost")
}
pub fn window_or_worker_global_scope_cross_origin_isolated(_: &mut Cx, _: ()) -> bool {
    false
}
pub fn window_or_worker_global_scope_report_error(cx: &mut Cx, _: (), e: Value) {
    cx.report(e);
}
/// A function that calls another one with arguments of its own.
fn with_args(cx: &mut Cx, f: Value, args: Vec<Value>) -> Res {
    if cx.vm.is_callable(f) {
        if args.is_empty() {
            return Ok(f);
        }
        let mut all = vec![f];
        all.extend(args);
        return Ok(cx.vm.function_with(call_with, 0, all).into());
    }
    // A text instead of a function.
    let text = cx.trusted(f)?;
    if !cx.w.scripts.borrow().policy.allows_eval() {
        cx.w.say("The policy of the page refuses a timer with a text".into());
        return Ok(Value::Undefined);
    }
    Ok(cx.vm.host_function("", 0, move |vm, _| vm.run_text_inside("timer", &text)).into())
}
fn call_with(vm: &mut Vm, c: &Call) -> Res {
    let f = vm.remembered(c, 0);
    let args: Vec<Value> = (1..vm.memories(c)).map(|n| vm.remembered(c, n)).collect();
    vm.call(f, c.this, &args)
}
pub fn window_or_worker_global_scope_set_timeout(cx: &mut Cx, _: (), f: Value, wait: i32, args: Vec<Value>) -> Res<u32> {
    let f = with_args(cx, f, args)?;
    Ok(cx.add_timer(f, f64::from(wait), false))
}
pub fn window_or_worker_global_scope_set_interval(cx: &mut Cx, _: (), f: Value, wait: i32, args: Vec<Value>) -> Res<u32> {
    let f = with_args(cx, f, args)?;
    Ok(cx.add_timer(f, f64::from(wait), true))
}
pub fn window_or_worker_global_scope_clear_timeout(cx: &mut Cx, _: (), n: i32) {
    cx.clear_timer(n as u32);
}
pub fn window_or_worker_global_scope_clear_interval(cx: &mut Cx, _: (), n: i32) {
    cx.clear_timer(n as u32);
}
pub fn window_or_worker_global_scope_queue_microtask(cx: &mut Cx, _: (), f: Value) -> Res<()> {
    if !cx.vm.is_callable(f) {
        return cx.type_error("this is no function");
    }
    let o = cx.vm.function_with(run_job, 0, vec![f]);
    cx.vm.add_job(o);
    Ok(())
}
fn run_job(vm: &mut Vm, c: &Call) -> Res {
    let f = vm.remembered(c, 0);
    let cx = &mut Cx::new(vm);
    cx.call_out(f, &[]);
    Ok(Value::Undefined)
}
pub fn animation_frame_provider_request_animation_frame(cx: &mut Cx, _: (), f: Value) -> Res<u32> {
    if !cx.vm.is_callable(f) {
        return cx.type_error("this is no function");
    }
    Ok(cx.add_frame(f))
}
pub fn animation_frame_provider_cancel_animation_frame(cx: &mut Cx, _: (), n: u32) {
    cx.clear_frame(n);
}

/// Bytes that nobody can foretell, from the system.
pub fn random_bytes(count: usize) -> Vec<u8> {
    let mut out = vec![0; count];
    let good = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut out));
    if good.is_err() {
        // A process that may not open files asks the seeds of the library's own tables, which come from the system.
        use std::hash::{BuildHasher, Hasher};
        for part in out.chunks_mut(8) {
            let n = std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes();
            part.copy_from_slice(&n[..part.len()]);
        }
    }
    out
}

// History (HTML, section 7.2.5).

pub fn history_length(cx: &mut Cx, _: u64) -> usize {
    let s = cx.w.history.borrow();
    s.before + s.all.len().max(1)
}
pub fn history_scroll_restoration(cx: &mut Cx, _: u64) -> &'static str {
    if cx.w.history.borrow().restoration { "manual" } else { "auto" }
}
pub fn set_history_scroll_restoration(cx: &mut Cx, _: u64, v: String) {
    if matches!(&*v, "auto" | "manual") {
        cx.w.history.borrow_mut().restoration = v == "manual";
    }
}
pub fn history_state(cx: &mut Cx, _: u64) -> Value {
    let s = cx.w.history.borrow();
    s.all.get(s.at).and_then(|e| e.1.as_ref()).map_or(Value::Null, |h| cx.vm.kept(h))
}
pub fn history_go(cx: &mut Cx, _: u64, n: i32) {
    if n == 0 {
        cx.w.ask(Ask::Reload);
    } else {
        cx.w.ask(Ask::Back(-n));
    }
}
pub fn history_back(cx: &mut Cx, me: u64) {
    history_go(cx, me, -1);
}
pub fn history_forward(cx: &mut Cx, me: u64) {
    history_go(cx, me, 1);
}
fn change(cx: &mut Cx, data: Value, url: Option<String>, replace: bool) -> Res<()> {
    let copy = cx.w.stored(cx.vm, "clone");
    let data = cx.vm.call(copy, Value::Undefined, &[data])?;
    let old = cx.w.url();
    let to = match url {
        None => old.clone(),
        Some(u) => {
            let base = cx.w.base.borrow().clone();
            let to = base.join(&u);
            // A page can write only an address of its own place.
            let fits = |t: &Url| t.scheme == old.scheme && t.host == old.host && t.port == old.port && (matches!(&*t.scheme, "http" | "https") || t.path == old.path && (t.scheme == "file" || t.query == old.query));
            match to.filter(fits) {
                Some(t) => t,
                None => return cx.fail("SecurityError", "a page cannot write such an address"),
            }
        }
    };
    let h = cx.vm.keep(data);
    cx.add_step(&to, Some(h), replace);
    cx.w.set_url(to);
    cx.find_base();
    Ok(())
}
pub fn history_push_state(cx: &mut Cx, _: u64, data: Value, _: String, url: Option<String>) -> Res<()> {
    change(cx, data, url, false)
}
pub fn history_replace_state(cx: &mut Cx, _: u64, data: Value, _: String, url: Option<String>) -> Res<()> {
    change(cx, data, url, true)
}
impl Cx<'_> {
    pub fn add_step(&mut self, to: &Url, state: Option<Handle>, replace: bool) {
        let old = self.w.url().to_string();
        let mut gone = vec![];
        {
            let mut s = self.w.history.borrow_mut();
            if s.all.is_empty() {
                s.all.push((old, None));
            }
            let at = s.at;
            if replace {
                gone.extend(std::mem::replace(&mut s.all[at], (to.to_string(), state)).1);
            } else {
                gone.extend(s.all.drain(at + 1..).filter_map(|e| e.1));
                s.all.push((to.to_string(), state));
                s.at += 1;
            }
        }
        gone.into_iter().for_each(|h| self.vm.release(h));
        self.w.ask(Ask::Address { url: to.to_string(), replace });
    }
    /// The window went to another step of this page.
    pub fn go_to_step(&mut self, at: usize) {
        let Some((url, state)) = ({
            let mut s = self.w.history.borrow_mut();
            let found = s.all.get(at).map(|e| (e.0.clone(), e.1.as_ref().map(|h| self.vm.kept(h))));
            if found.is_some() {
                s.at = at;
            }
            found
        }) else { return };
        let old = self.w.url();
        let Some(new) = Url::parse(&url) else { return };
        let hash = old.fragment != new.fragment;
        self.w.set_url(new);
        self.find_base();
        self.fire(Target::Window, i::POP_STATE_EVENT, "popstate", Mark::default(), &[("state", state.unwrap_or(Value::Null))]);
        if hash {
            self.tell_hash(&old.to_string(), &url);
        }
    }
    pub fn tell_hash(&mut self, old: &str, new: &str) {
        let own = [("oldURL", self.vm.text(old)), ("newURL", self.vm.text(new))];
        self.fire(Target::Window, i::HASH_CHANGE_EVENT, "hashchange", Mark::default(), &own);
    }
    /// The page moves to a place in itself.
    pub fn to_fragment(&mut self, url: Url, replace: bool) {
        let old = self.w.url();
        if old == url {
            return;
        }
        self.add_step(&url, None, replace);
        self.w.set_url(url.clone());
        self.find_base();
        self.fire(Target::Window, i::POP_STATE_EVENT, "popstate", Mark::default(), &[("state", Value::Null)]);
        let (old, new) = (old.to_string(), url.to_string());
        let f = self.vm.host_function("", 0, move |vm, _| {
            Cx::new(vm).tell_hash(&old, &new);
            Ok(Value::Undefined)
        });
        self.add_task(f.into());
    }
    /// An event of scrolling comes before the next picture, once.
    pub fn soon_scrolled(&mut self, n: Option<NodeId>) {
        let mut s = self.w.scripts.borrow_mut();
        let w = Waiting::Scroll(n);
        if !s.before_frame.contains(&w) {
            s.before_frame.push(w);
        }
    }
    pub fn soon_resized(&mut self) {
        let mut s = self.w.scripts.borrow_mut();
        if !s.before_frame.contains(&Waiting::Resize) {
            s.before_frame.push(Waiting::Resize);
        }
    }
    /// Those who watch sizes look whether any is another one. Whether somebody was told is given back.
    pub fn look_at_sizes(&mut self, round: u32) -> bool {
        let f = self.w.stored(self.vm, "sizes");
        if !self.vm.is_callable(f) {
            return false;
        }
        match self.vm.call(f, Value::Undefined, &[round.into()]) {
            Ok(v) => self.vm.truthy(v),
            Err(e) => {
                self.report(e);
                false
            }
        }
    }
    pub fn soon_close(&mut self, me: NodeId) {
        let f = self.vm.host_function("", 0, move |vm, _| {
            let cx = &mut Cx::new(vm);
            super::document::document_close(cx, me);
            Ok(Value::Undefined)
        });
        self.add_task(f.into());
    }
}
