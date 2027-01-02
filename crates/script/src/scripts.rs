//! Which scripts run, and when (HTML, sections 4.12.1 and 8.1): those of the parser, those that scripts add, modules,
//! timers, tasks, and what comes before a picture.

use crate::bind::{class, Cx, Give, Made};
use crate::events::{Mark, Target};
use crate::glue::{i, INTERFACES};
use crate::policy::{Inline, Policy};
use crate::world::{Ask, World};
use breener_dom::{a, Atom, Document, Kind, NodeId, Ns};
use breener_url::Url;
use bu_js::{Call, Handle, Host, Limits, ObjId, Res, Value, Vm};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What the page's process has to get for a script.
#[derive(Clone, Debug)]
pub struct Load {
    pub id: u32,
    pub url: String,
    pub what: LoadKind,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// `cors`, `no-cors`, `same-origin`, or `navigate`.
    pub mode: String,
    /// Whether what identifies a person goes along: `omit`, `same-origin`, or `include`.
    pub credentials: String,
    /// `follow`, `error`, or `manual`.
    pub redirect: String,
    /// The address that asks, or nothing for the page's own, and how much of it is told.
    pub referrer: String,
    pub policy: String,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoadKind { Script, Module, Fetch }

/// What came for it.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub url: String,
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// `basic`, `cors`, `opaque`, or `opaqueredirect`.
    pub kind: String,
    pub error: Option<String>,
}

enum Waits {
    /// A script of the page, by its element.
    Script(NodeId),
    Module(Rc<str>),
    /// The function that the part in JavaScript gave along.
    Fetch(Handle),
}
/// A script that is ready, or waits for its text.
enum Text {
    Waiting,
    Failed,
    Here(Rc<str>, String),
    Module(Rc<str>),
}
/// A module by its address: its text, and what it asks for.
enum Module {
    Loading,
    Failed(String),
    Here { text: Rc<str>, needs: Vec<Rc<str>> },
}
/// What waits until a module has all that it needs.
struct Graph {
    top: Rc<str>,
    then: Then,
}
#[derive(Clone, Copy)]
enum Then {
    Run(NodeId),
    Import(ObjId),
}
struct Timer {
    f: Handle,
    every: Option<Duration>,
    depth: u32,
}

/// What a page may use up. A script that wants more ends, and the page stays as it is.
pub const MEMORY: usize = 1 << 30;
pub const TIME: Duration = Duration::from_secs(10);
/// As many nodes as the document may have before a script can add no more. They are not on the engine's heap.
pub const NODES: usize = 1_000_000;

#[derive(Default)]
pub struct Scripts {
    stored: HashMap<String, Handle>,
    pub current_event: Value0,
    pub current: Option<NodeId>,
    pub policy: Policy,
    pub reporting: bool,
    pub errors: u32,
    started: HashSet<NodeId>,
    /// Scripts of other origins that do not say that their errors may be told.
    strangers: HashSet<String>,
    /// Elements that the parser did not make, whose scripts do not wait for one another unless they say so.
    pub by_script: HashSet<NodeId>,
    texts: HashMap<NodeId, Text>,
    ordered: VecDeque<NodeId>,
    deferred: VecDeque<NodeId>,
    /// The one that the parser waits for.
    blocking: Option<NodeId>,
    waits: HashMap<u32, Waits>,
    last: u32,
    pub loads: Vec<Load>,
    pub stops: Vec<u32>,
    modules: HashMap<Rc<str>, Module>,
    graphs: Vec<Graph>,
    graph_handles: Vec<Handle>,
    map: Option<ImportMap>,
    timers: BTreeMap<(Instant, u32), u32>,
    by_number: HashMap<u32, Timer>,
    depth: u32,
    timer: u32,
    tasks: VecDeque<Handle>,
    frames: Vec<(u32, Handle)>,
    soon: HashSet<&'static str>,
    pub parsing: bool,
    /// How much of a frame is still under way.
    pub holding: u32,
    /// The parser puts something in right now.
    pub in_parser: bool,
    /// The field that has the focus, and what it said when it got it.
    pub typed: Option<(NodeId, String)>,
    /// What comes before the next picture, besides the functions.
    pub before_frame: Vec<Waiting>,
    /// Texts that `document.write` gave while a script of the parser runs.
    pub written: String,
    pub opened: bool,
    /// Resources that `load` of the window waits for, by scripts.
    pub templates: HashMap<NodeId, NodeId>,
    pub slots: Vec<NodeId>,
    pub sheets_wait: bool,
    pub loaded: bool,
}
/// A value that is undefined at first.
#[derive(Clone, Copy)]
pub struct Value0(pub Value);
impl Default for Value0 {
    fn default() -> Self {
        Self(Value::Undefined)
    }
}
impl Value0 {
    pub fn replace(&mut self, v: Value) -> Value {
        std::mem::replace(&mut self.0, v)
    }
}
impl From<Value> for Value0 {
    fn from(v: Value) -> Self {
        Self(v)
    }
}

#[derive(Default)]
struct ImportMap {
    imports: Vec<(String, String)>,
    scopes: Vec<(String, Vec<(String, String)>)>,
}

impl Scripts {
    pub fn stored(&self, vm: &mut Vm, name: &str) -> Value {
        self.stored.get(name).map_or(Value::Undefined, |h| vm.kept(h))
    }
    pub fn store(&mut self, vm: &mut Vm, name: &str, v: Value) {
        let h = vm.keep(v);
        if let Some(old) = self.stored.insert(name.to_owned(), h) {
            vm.release(old);
        }
    }
    /// The template whose contents this is.
    pub fn template_of(&self, doc: &Document, top: NodeId) -> Option<NodeId> {
        if !matches!(doc.kind(top), Kind::Fragment) {
            return None;
        }
        self.templates.get(&top).copied()
    }
    pub fn start(&mut self, n: NodeId) {
        self.started.insert(n);
    }
    pub fn unstart(&mut self, n: NodeId) {
        self.started.remove(&n);
    }
    pub fn is_started(&self, n: NodeId) -> bool {
        self.started.contains(&n)
    }
    /// Whether anything is on its way that the page's `load` waits for.
    pub fn is_busy(&self) -> bool {
        self.blocking.is_some() || !self.ordered.is_empty() || !self.deferred.is_empty() || self.texts.values().any(|t| !matches!(t, Text::Failed))
    }
}

struct Machine {
    w: Rc<World>,
    start: Instant,
    seed: Cell<u64>,
}
impl Host for Machine {
    fn now(&self) -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| (d.as_secs_f64() * 1000.0).floor())
    }
    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }
    fn random(&self) -> u64 {
        self.seed.get()
    }
    fn module(&self, name: &str, from: &str, kind: Option<&str>) -> Result<bu_js::Module, String> {
        let _ = kind;
        let url = self.w.resolve_module(name, from).ok_or_else(|| format!("there is no module {name}"))?;
        let text = self.w.module_for(&url).ok_or_else(|| format!("the module {url} did not come"))?;
        Ok(bu_js::Module { name: url, text: text.as_bytes().into() })
    }
    fn offset(&self, utc: f64) -> f64 {
        crate::clock::offset(utc)
    }
    fn zone(&self, utc: f64) -> String {
        crate::clock::zone(utc)
    }
}

/// How a script of the parser ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pause { Go, Wait }

/// The engine with a page in it.
pub struct Engine {
    pub vm: Vm,
    pub w: Rc<World>,
    pub(crate) workers: crate::worker::Workers,
}

fn random() -> u64 {
    crate::api::window::random_bytes(8).iter().fold(0, |a, b| a << 8 | u64::from(*b))
}

impl Engine {
    pub fn new(w: Rc<World>) -> Self {
        let limits = Limits { memory: MEMORY, time: Some(TIME), stack: 3 << 20, ..Limits::default() };
        let mut vm = Vm::new(Rc::new(Machine { w: w.clone(), start: Instant::now(), seed: Cell::new(random()) }), limits);
        vm.set_data(w.clone());
        crate::api::list::answer(&mut vm);
        let world = w.clone();
        vm.on_collect(Rc::new(move |live, waiting| world.reach(live, waiting)));
        // For a worker, which keeps the language and loses what belongs to a document.
        let language = w.role.borrow().is_some().then(|| vm.run_script("", "Object.getOwnPropertyNames(globalThis)").ok()).flatten().map(|v| vm.keep(v));
        let mut faces: Vec<(ObjId, ObjId)> = Vec::new();
        for face in INTERFACES {
            let above = face.parent.map(|p| faces[p as usize]);
            let (f, proto) = vm.interface(&face.def, above, face.statics, face.members);
            vm.set_tag(proto, face.name);
            for (name, v) in face.constants {
                vm.define_constant(f, name, (*v).into());
                vm.define_constant(proto, name, (*v).into());
            }
            if face.iterates > 0 {
                vm.iterate_as_array(proto, face.iterates > 1);
            }
            let global = vm.global();
            vm.define(global, face.name, f.into());
            faces.push((f, proto));
        }
        let window = faces[i::WINDOW as usize].1;
        vm.global_outside(class::WINDOW, 0, window);
        // Elements that are variables are found last of all.
        let above = vm.prototype(window);
        let named = vm.new_outside(class::GLOBALS, 0, above.unwrap_or(window));
        vm.set_prototype(window, named);
        *w.faces.borrow_mut() = faces;
        let mut own = Self { vm, w, workers: crate::worker::Workers::default() };
        own.window_members();
        own.prelude(language);
        own
    }
    /// The members of a window are its own, and functions of it work without it.
    fn window_members(&mut self) {
        let global = self.vm.global();
        self.vm.define_members(global, INTERFACES[i::WINDOW as usize].members);
        let names: &[&str] = if self.w.role.borrow().is_some() { &["self"] } else { &["window", "self", "frames", "parent", "top"] };
        for name in names {
            self.vm.define_visible(global, name, global.into());
        }
    }
    fn prelude(&mut self, language: Option<Handle>) {
        let host = self.vm.new_object();
        let keep = self.vm.keep(host.into());
        if let Some(h) = language {
            let v = self.vm.kept(&h);
            self.vm.define(host, "language", v);
            self.vm.release(h);
        }
        for (name, f) in crate::api::prelude::FUNCTIONS {
            let own = self.vm.function_with(*f, 0, vec![]);
            self.vm.define(host, name, own.into());
        }
        for (name, text) in PRELUDE {
            let made = self.vm.run_script(name, *text).and_then(|f| {
                let host = self.vm.kept(&keep);
                self.vm.call(f, Value::Undefined, &[host])
            });
            if let Err(e) = made {
                let text = self.vm.describe(e);
                self.w.say(format!("error: Breener's own part {name} does not run: {text}"));
            }
        }
        self.vm.release(keep);
        let _ = self.vm.run_jobs();
        self.vm.on_import(|vm, specifier, asker, promise| {
            let cx = &mut Cx::new(vm);
            cx.import(specifier, asker, promise);
        });
    }
    pub fn cx(&mut self) -> Cx<'_> {
        Cx { w: self.w.clone(), vm: &mut self.vm }
    }
    pub fn log_missing(&mut self) {
        self.w.log_missing.set(true);
        let w = self.w.clone();
        self.vm.on_missing(move |(class, id), name| w.note_missing(class, id, name));
    }

    /// The parser has a whole script. Whether it may go on is given back.
    pub fn parser_script(&mut self, n: NodeId) -> Pause {
        self.vm.restart_clock();
        let mut cx = self.cx();
        cx.prepare(n, true);
        cx.go_on_parsing()
    }
    /// What the parser waits for may be there.
    pub fn resume(&mut self) -> Pause {
        self.vm.restart_clock();
        self.cx().go_on_parsing()
    }
    /// The parser is done: what waited for that, and then the events.
    pub fn parsed(&mut self) {
        self.w.scripts.borrow_mut().parsing = false;
        self.w.ready.set(1);
        self.task(|cx| {
            let doc = cx.doc().root();
            cx.fire_plain(Target::Node(doc), "readystatechange");
        });
        self.go();
    }
    /// Everything of the page is there.
    pub fn complete(&mut self) {
        self.w.ready.set(2);
        self.task(|cx| {
            let doc = cx.doc().root();
            cx.fire_plain(Target::Node(doc), "readystatechange");
        });
        self.task(|cx| {
            if cx.is_heard("load", Target::Window) {
                let o = cx.make_event(i::EVENT, "load", Mark { trusted: true, ..Mark::default() }, None, &[]);
                cx.vm.hold_on(o.into());
                cx.dispatch(o, Target::Window, true);
            }
            cx.fire(Target::Window, i::PAGE_TRANSITION_EVENT, "pageshow", Mark::default(), &[("persisted", false.into())]);
        });
        self.w.scripts.borrow_mut().loaded = true;
    }
    /// Something that the page's process does with scripts, as a task of its own.
    pub fn task<T>(&mut self, f: impl FnOnce(&mut Cx) -> T) -> T {
        self.vm.restart_clock();
        let from = self.vm.hold_from();
        let mut cx = self.cx();
        let out = f(&mut cx);
        cx.vm.let_go(from);
        cx.checkpoint();
        out
    }
    /// What can run now of what waited: scripts in their order, and tasks.
    pub fn go(&mut self) {
        loop {
            let next = {
                let mut s = self.w.scripts.borrow_mut();
                let ready = |s: &Scripts, n: &NodeId| !matches!(s.texts.get(n), Some(Text::Waiting));
                if s.ordered.front().is_some_and(|n| ready(&s, n)) {
                    s.ordered.pop_front()
                } else if !s.parsing && self.w.ready.get() == 1 && !s.sheets_wait && s.deferred.front().is_some_and(|n| ready(&s, n)) {
                    s.deferred.pop_front()
                } else {
                    None
                }
            };
            let Some(n) = next else { break };
            self.task(|cx| cx.execute(n));
        }
        // Tasks that these make run the next time.
        let tasks = std::mem::take(&mut self.w.scripts.borrow_mut().tasks);
        for h in tasks {
            let f = self.vm.kept(&h);
            self.task(|cx| cx.call_out(f, &[]));
            self.vm.release(h);
        }
        self.serve();
        let s = self.w.scripts.borrow();
        let fires = !s.parsing && self.w.ready.get() == 1 && s.deferred.is_empty() && !s.opened;
        drop(s);
        if fires {
            self.w.scripts.borrow_mut().opened = true;
            self.task(|cx| {
                let doc = cx.doc().root();
                let has = !cx.frames_below(&[doc]).is_empty();
                if has {
                    let f = cx.w.stored(cx.vm, "frames");
                    cx.call_out(f, &[]);
                }
                cx.fire(Target::Node(doc), i::EVENT, "DOMContentLoaded", Mark { bubbles: true, ..Mark::default() }, &[]);
            });
        }
    }
    /// Whether the document was read and its event about that is over.
    pub fn is_open(&self) -> bool {
        self.w.scripts.borrow().opened
    }
    /// Whether anything waits for the next picture.
    pub fn has_before(&self) -> bool {
        !self.w.scripts.borrow().before_frame.is_empty()
    }
    pub fn is_busy(&self) -> bool {
        let s = self.w.scripts.borrow();
        s.is_busy() || !s.graphs.is_empty() || !s.opened || s.holding > 0
    }
    /// For the log: what the page is not complete for.
    pub fn waits_for(&self) -> String {
        let s = self.w.scripts.borrow();
        let doc = self.w.doc.borrow();
        let of = |n: &NodeId| doc.el(*n).and_then(|e| e.attr(a::SRC)).unwrap_or("a script").to_owned();
        let texts: Vec<String> = s.texts.iter().filter(|t| !matches!(t.1, Text::Failed)).map(|t| of(t.0)).collect();
        let graphs: Vec<&str> = s.graphs.iter().map(|g| &*g.top).collect();
        let modules: Vec<&str> = s.modules.iter().filter(|m| !matches!(m.1, Module::Here { .. } | Module::Failed(_))).map(|m| &**m.0).collect();
        format!("the parser {:?}, in order {}, deferred {}, texts {texts:?}, graphs {graphs:?}, modules {modules:?}, frames {}, opened {}", s.blocking.as_ref().map(of), s.ordered.len(), s.deferred.len(), s.holding, s.opened)
    }
    pub fn has_tasks(&self) -> bool {
        !self.w.scripts.borrow().tasks.is_empty() || !self.w.errands.borrow().is_empty()
    }
    pub fn loads(&self) -> Vec<Load> {
        let mut all = std::mem::take(&mut self.w.scripts.borrow_mut().loads);
        all.extend(self.worker_loads());
        all
    }

    /// How long until something has to run. None for as long as nothing happens.
    pub fn due(&self) -> Option<Duration> {
        let s = self.w.scripts.borrow();
        if !s.tasks.is_empty() {
            return Some(Duration::ZERO);
        }
        let own = s.timers.keys().next().map(|(at, _)| at.saturating_duration_since(Instant::now()));
        own.into_iter().chain(self.workers_due()).min()
    }
    pub fn wants_frame(&self) -> bool {
        !self.w.scripts.borrow().frames.is_empty()
    }
    pub fn run_timers(&mut self) {
        let now = Instant::now();
        self.run_worker_timers();
        // Those that are due when this begins, and no more: between them others want their turn.
        let due: Vec<(Instant, u32)> = self.w.scripts.borrow().timers.keys().take_while(|(at, _)| *at <= now).copied().take(50).collect();
        for key in due {
            let Some(number) = self.w.scripts.borrow_mut().timers.remove(&key) else { continue };
            let (f, every, depth) = {
                let s = self.w.scripts.borrow();
                let Some(t) = s.by_number.get(&number) else { continue };
                (self.vm.kept(&t.f), t.every, t.depth)
            };
            self.w.scripts.borrow_mut().depth = depth;
            self.task(|cx| cx.call_out(f, &[]));
            let mut s = self.w.scripts.borrow_mut();
            s.depth = 0;
            match every {
                Some(every) if s.by_number.contains_key(&number) => {
                    s.timer += 1;
                    let at = (Instant::now() + every.max(Duration::from_millis(4)), s.timer);
                    s.timers.insert(at, number);
                }
                _ => {
                    if let Some(t) = s.by_number.remove(&number) {
                        self.vm.release(t.f);
                    }
                }
            }
        }
    }
    /// What wants to run before the next picture.
    pub fn frame(&mut self) {
        let before = std::mem::take(&mut self.w.scripts.borrow_mut().before_frame);
        for w in before {
            match w {
                Waiting::Resize => {
                    self.task(|cx| cx.fire(Target::Window, i::UI_EVENT, "resize", Mark::default(), &[]));
                }
                Waiting::Scroll(n) => {
                    let root = self.w.doc.borrow().root();
                    let t = Target::Node(n.unwrap_or(root));
                    self.task(|cx| cx.fire(t, i::EVENT, "scroll", Mark { bubbles: n.is_none(), ..Mark::default() }, &[]));
                }
            }
        }
        let all = std::mem::take(&mut self.w.scripts.borrow_mut().frames);
        let now = self.w.now();
        for (_, h) in all {
            let f = self.vm.kept(&h);
            self.task(|cx| cx.call_out(f, &[now.into()]));
            self.vm.release(h);
        }
    }
    /// Run a text in the page, for a link of `javascript:` and for tests.
    pub fn run(&mut self, name: &str, text: &str) -> Result<String, String> {
        self.vm.restart_clock();
        let done = self.vm.run_script(name, text);
        let out = match done {
            Ok(v) => Ok(self.vm.to_text(v).unwrap_or_default()),
            Err(e) => Err(self.vm.describe(e)),
        };
        self.cx().checkpoint();
        out
    }
    pub fn loaded(&mut self, id: u32, r: Loaded) {
        if self.worker_loaded(id, &r) {
            return;
        }
        let Some(wait) = self.w.scripts.borrow_mut().waits.remove(&id) else { return };
        match wait {
            Waits::Script(n) => {
                let good = r.error.is_none() && (200..300).contains(&r.status) && !is_bad_kind(&r);
                let charset = self.w.scripts.borrow().charset(&self.w, n);
                if r.kind == "opaque" {
                    self.w.scripts.borrow_mut().strangers.insert(r.url.clone());
                }
                let text = if good { Text::Here(crate::policy::text_of(&r, charset.as_deref()).into(), r.url.clone()) } else { Text::Failed };
                if !good {
                    self.w.say(format!("error: the script {} did not come: {}", r.url, r.error.clone().unwrap_or_else(|| r.status.to_string())));
                }
                self.w.scripts.borrow_mut().texts.insert(n, text);
                let (blocks, waits) = { let s = self.w.scripts.borrow(); (s.blocking == Some(n), s.ordered.contains(&n) || s.deferred.contains(&n)) };
                if !blocks && !waits {
                    self.task(|cx| cx.execute(n));
                }
            }
            Waits::Module(url) => {
                self.vm.restart_clock();
                self.cx().module_came(&url, &r);
                self.cx().checkpoint();
            }
            Waits::Fetch(h) => {
                let f = self.vm.kept(&h);
                self.task(|cx| {
                    let args = cx.loaded_args(r);
                    cx.call_out(f, &args);
                });
                self.vm.release(h);
            }
        }
        self.go();
    }
}

fn is_bad_kind(r: &Loaded) -> bool {
    let kind = r.headers.iter().find(|h| h.0.eq_ignore_ascii_case("content-type")).map_or("", |h| &h.1).to_ascii_lowercase();
    let strict = r.headers.iter().any(|h| h.0.eq_ignore_ascii_case("x-content-type-options") && h.1.trim().eq_ignore_ascii_case("nosniff"));
    kind.starts_with("image/") || kind.starts_with("audio/") || kind.starts_with("video/") || kind.starts_with("text/csv") || strict && !is_script_kind(kind.split(';').next().unwrap_or(""))
}
fn is_script_kind(kind: &str) -> bool {
    matches!(
        kind.trim(),
        "application/ecmascript" | "application/javascript" | "application/x-ecmascript" | "application/x-javascript" | "text/ecmascript" | "text/javascript"
            | "text/javascript1.0" | "text/javascript1.1" | "text/javascript1.2" | "text/javascript1.3" | "text/javascript1.4" | "text/javascript1.5" | "text/jscript"
            | "text/livescript" | "text/x-ecmascript" | "text/x-javascript"
    )
}

/// The parts of the page's library that are written in JavaScript. Each is a function that gets what it needs.
const PRELUDE: &[(&str, &str)] = &[
    ("breener:base.js", include_str!("prelude/base.js")),
    ("breener:fetch.js", include_str!("prelude/fetch.js")),
    ("breener:css.js", include_str!("prelude/css.js")),
    ("breener:dom.js", include_str!("prelude/dom.js")),
    ("breener:canvas.js", include_str!("prelude/canvas.js")),
    ("breener:intl.js", include_str!("prelude/intl.js")),
    ("breener:frames.js", include_str!("prelude/frames.js")),
    ("breener:worker.js", include_str!("prelude/worker.js")),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort { Classic, Module, Map }

fn is_frame(doc: &breener_dom::Document, n: NodeId) -> bool {
    doc.el(n).is_some_and(|e| matches!(e.name, a::IFRAME | a::FRAME | a::OBJECT) && e.ns == Ns::Html)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Waiting {
    /// A part of the page scrolled, or the page itself.
    Scroll(Option<NodeId>),
    Resize,
}

impl Scripts {
    fn charset(&self, w: &World, n: NodeId) -> Option<String> {
        w.doc.borrow().el(n).and_then(|e| e.attr(a::CHARSET)).map(str::to_owned)
    }
    pub fn begin_at(&mut self, n: u32) {
        self.last = n;
    }
    /// The requests that are under way.
    pub fn waiting(&self) -> Vec<u32> {
        self.waits.keys().copied().collect()
    }
    fn next(&mut self, wait: Waits) -> u32 {
        self.last += 1;
        self.waits.insert(self.last, wait);
        self.last
    }
}

impl Cx<'_> {
    /// Scripts among these nodes, and in them, which came into the page.
    /// A frame came into the page or left it, or has another address.
    pub fn frame(&mut self, n: NodeId, what: &'static str) {
        if self.w.quiet.get() || self.w.scripts.borrow().parsing && what != "in" {
            return;
        }
        let f = self.w.stored(self.vm, "frame");
        let (own, what) = (self.wrap(n), self.vm.name(what));
        self.call_out(f, &[own, what]);
    }
    pub fn frames_below(&self, nodes: &[NodeId]) -> Vec<NodeId> {
        let doc = self.doc();
        nodes.iter().flat_map(|&n| doc.all(n)).filter(|&n| is_frame(&doc, n)).collect()
    }
    pub fn start_scripts(&mut self, nodes: &[NodeId]) {
        let w = self.w.clone();
        if w.quiet.get() {
            return;
        }
        let found: Vec<NodeId> = {
            let doc = w.doc.borrow();
            let s = w.scripts.borrow();
            nodes.iter().flat_map(|&n| doc.all(n)).filter(|&n| doc.el(n).is_some_and(|e| e.name == a::SCRIPT && matches!(e.ns, Ns::Html | Ns::Svg)) && !s.started.contains(&n)).collect()
        };
        for n in found {
            if self.doc().is_shown(n) {
                self.prepare(n, false);
            }
        }
    }
    fn prepare(&mut self, n: NodeId, by_parser: bool) {
        let w = self.w.clone();
        if w.scripts.borrow().started.contains(&n) || w.quiet.get() {
            return;
        }
        let (text, src, sort, is_async, defers, nonce, no_module, force) = {
            let doc = w.doc.borrow();
            let Some(e) = doc.el(n) else { return };
            let attr = |name: &str| e.attr(Atom::new(name)).map(str::to_owned);
            let src = if e.ns == Ns::Svg { e.attr(a::HREF).map(str::to_owned) } else { attr("src") };
            let text = doc.own_text(n);
            if src.is_none() && text.is_empty() {
                return;
            }
            let kind = match (attr("type"), attr("language")) {
                (Some(t), _) if t.is_empty() => "text/javascript".to_owned(),
                (Some(t), _) => t.trim().to_ascii_lowercase(),
                (None, Some(l)) if !l.is_empty() => format!("text/{}", l.to_ascii_lowercase()),
                _ => "text/javascript".to_owned(),
            };
            let sort = match &*kind {
                "module" => Sort::Module,
                "importmap" => Sort::Map,
                // A word of the old attribute counts only as it stands.
                k if is_script_kind(k) && k.trim_end() == k => Sort::Classic,
                _ => return,
            };
            (text, src, sort, attr("async").is_some(), attr("defer").is_some(), attr("nonce"), attr("nomodule").is_some(), !by_parser && !w.scripts.borrow().by_script.contains(&n))
        };
        w.scripts.borrow_mut().started.insert(n);
        if sort == Sort::Classic && no_module {
            return;
        }
        let allowed = match &src {
            None => w.scripts.borrow().policy.allows_inline_script(&text, nonce.as_deref(), by_parser),
            Some(s) => w.base.borrow().join(s).is_some_and(|u| w.scripts.borrow().policy.allows_script(&u, nonce.as_deref(), by_parser)),
        };
        if !allowed {
            w.say(format!("The policy of the page refuses a script{}", src.map_or(String::new(), |s| format!(": {s}"))));
            self.fail_script(n);
            return;
        }
        let base = w.base.borrow().clone();
        match (sort, src) {
            (Sort::Map, None) => self.import_map(&text),
            (Sort::Map, Some(_)) => self.fail_script(n),
            (Sort::Classic, Some(src)) => {
                let Some(url) = base.join(&src).filter(|_| !src.trim().is_empty()) else { return self.fail_script(n) };
                let mut s = w.scripts.borrow_mut();
                let id = s.next(Waits::Script(n));
                s.texts.insert(n, Text::Waiting);
                let cors = w.doc.borrow().el(n).and_then(|e| e.attr(Atom::new("crossorigin"))).map(str::to_ascii_lowercase);
                let own = w.doc.borrow().el(n).and_then(|e| e.attr(Atom::new("referrerpolicy"))).and_then(crate::world::policy_word);
                let policy = own.map_or_else(|| w.referrer_policy(), str::to_owned);
                let (mode, credentials) = match cors.as_deref() {
                    None => ("no-cors", "include"),
                    Some("use-credentials") => ("cors", "include"),
                    _ => ("cors", "same-origin"),
                };
                s.loads.push(Load { id, url: url.bare().to_string(), what: LoadKind::Script, method: "GET".into(), headers: vec![], body: None, mode: mode.into(), credentials: credentials.into(), redirect: "follow".into(), referrer: String::new(), policy });
                if is_async || force {
                    // It runs as soon as it is there.
                } else if !by_parser {
                    s.ordered.push_back(n);
                } else if defers {
                    s.deferred.push_back(n);
                } else {
                    s.blocking = Some(n);
                }
            }
            (Sort::Classic, None) => {
                let url = w.url().to_string();
                let mut s = w.scripts.borrow_mut();
                s.texts.insert(n, Text::Here(text.into(), url));
                if by_parser && s.sheets_wait {
                    s.blocking = Some(n);
                } else {
                    let was = s.in_parser;
                    s.in_parser |= by_parser;
                    drop(s);
                    self.execute(n);
                    w.scripts.borrow_mut().in_parser = was;
                }
            }
            (Sort::Module, src) => {
                let url: Rc<str> = match &src {
                    Some(src) => match base.join(src) {
                        Some(u) => u.to_string().into(),
                        None => return self.fail_script(n),
                    },
                    None => format!("{}#{}", base.bare(), n.number()).into(),
                };
                {
                    let mut s = w.scripts.borrow_mut();
                    s.texts.insert(n, Text::Waiting);
                    if is_async || force && !by_parser && src.is_some() {
                        // As soon as it is there.
                    } else if by_parser {
                        s.deferred.push_back(n);
                    } else {
                        s.ordered.push_back(n);
                    }
                }
                if src.is_none() {
                    self.module_text(&url, text.into(), None);
                } else {
                    self.want_module(&url, None);
                }
                w.scripts.borrow_mut().graphs.push(Graph { top: url, then: Then::Run(n) });
                self.check_graphs();
            }
        }
    }
    fn fail_script(&mut self, n: NodeId) {
        self.w.scripts.borrow_mut().texts.remove(&n);
        let f = self.vm.host_function("", 0, move |vm, _| {
            let cx = &mut Cx::new(vm);
            cx.fire_plain(Target::Node(n), "error");
            Ok(Value::Undefined)
        });
        self.add_task(f.into());
    }
    /// Run the script that the parser waits for if it can run, and say whether the parser can go on.
    fn go_on_parsing(&mut self) -> Pause {
        let w = self.w.clone();
        let n = {
            let s = w.scripts.borrow();
            let Some(n) = s.blocking else { return Pause::Go };
            if s.sheets_wait || matches!(s.texts.get(&n), Some(Text::Waiting)) {
                return Pause::Wait;
            }
            n
        };
        {
            let mut s = w.scripts.borrow_mut();
            s.blocking = None;
            s.in_parser = true;
        }
        self.execute(n);
        w.scripts.borrow_mut().in_parser = false;
        self.checkpoint();
        Pause::Go
    }
    /// Run a script whose text is there, and then tell its element.
    pub fn execute(&mut self, n: NodeId) {
        let w = self.w.clone();
        let Some(text) = w.scripts.borrow_mut().texts.remove(&n) else { return };
        let has_src = w.doc.borrow().el(n).is_some_and(|e| e.attr(a::SRC).is_some());
        match text {
            Text::Waiting => drop(w.scripts.borrow_mut().texts.insert(n, Text::Waiting)),
            Text::Failed => drop(self.fire_plain(Target::Node(n), "error")),
            Text::Here(text, url) => {
                let in_shadow = { let doc = w.doc.borrow(); doc.shadow(doc.top(n)).is_some() };
                let was = std::mem::replace(&mut w.scripts.borrow_mut().current, Some(n).filter(|_| !in_shadow));
                let done = if self.vm.open_calls() == 0 { self.vm.run_script(&url, &*text) } else { self.vm.run_text_inside(&url, &text) };
                if let Err(e) = done {
                    if w.scripts.borrow_mut().strangers.contains(&*url) {
                        self.report_hidden(e);
                    } else {
                        self.report(e);
                    }
                }
                // What waits for the end of the script still sees that it is the current one.
                self.after_callback();
                w.scripts.borrow_mut().current = was;
                if has_src {
                    self.fire_plain(Target::Node(n), "load");
                }
            }
            Text::Module(url) => {
                let was = w.scripts.borrow_mut().current.take();
                self.run_module(&url);
                w.scripts.borrow_mut().current = was;
                self.after_callback();
                self.fire_plain(Target::Node(n), "load");
            }
        }
    }
    fn run_module(&mut self, url: &Rc<str>) {
        let text = match self.w.scripts.borrow().modules.get(url) {
            Some(Module::Here { text, .. }) => text.clone(),
            _ => return,
        };
        match self.vm.run_module(url, &*text) {
            Ok(promise) => {
                // A module that waits goes on by itself. One that failed has an error that nobody else has.
                if let Some(Err(e)) = self.vm.promise_result(promise) {
                    self.vm.handle_promise(promise);
                    self.report(e);
                }
            }
            Err(e) => self.report(e),
        }
    }

    // Modules.

    fn import_map(&mut self, text: &str) {
        let read = self.w.stored(self.vm, "importMap");
        let arg = self.vm.text(text);
        let base = self.w.base.borrow().clone();
        // It comes back as a flat list: the scope, the name, and the address.
        let list = self.vm.call(read, Value::Undefined, &[arg]).and_then(|v| self.vm.list_of(v));
        let Ok(list) = list else { return self.w.say("error: the map of imports makes no sense".into()) };
        let mut map = ImportMap::default();
        for three in list.chunks(3) {
            let [scope, name, to] = three else { continue };
            let (Ok(scope), Ok(name), Ok(to)) = (self.text(*scope), self.text(*name), self.text(*to)) else { continue };
            let full = |t: &str| if t.starts_with('/') || t.starts_with("./") || t.starts_with("../") || Url::parse(t).is_some() { base.join(t).map(|u| u.to_string()) } else { None };
            let Some(to) = full(&to) else { continue };
            let name = full(&name).unwrap_or(name);
            if scope.is_empty() {
                map.imports.push((name, to));
            } else if let Some(scope) = base.join(&scope).map(|u| u.to_string()) {
                match map.scopes.iter_mut().find(|s| s.0 == scope) {
                    Some(s) => s.1.push((name, to)),
                    None => map.scopes.push((scope, vec![(name, to)])),
                }
            }
        }
        map.scopes.sort_by(|a, b| b.0.cmp(&a.0));
        for all in std::iter::once(&mut map.imports).chain(map.scopes.iter_mut().map(|s| &mut s.1)) {
            all.sort_by(|a, b| b.0.cmp(&a.0));
        }
        self.w.scripts.borrow_mut().map = Some(map);
    }
    pub fn resolve_module(&self, name: &str, asker: &str) -> Option<String> {
        self.w.resolve_module(name, asker)
    }
    fn want_module(&mut self, url: &Rc<str>, kind: Option<String>) {
        let w = self.w.clone();
        let mut s = w.scripts.borrow_mut();
        if s.modules.contains_key(url) {
            return;
        }
        s.modules.insert(url.clone(), Module::Loading);
        let allowed = Url::parse(url).is_some_and(|u| s.policy.allows_script(&u, None, false));
        if !allowed {
            s.modules.insert(url.clone(), Module::Failed("the policy of the page refuses it".into()));
            return;
        }
        let id = s.next(Waits::Module(url.clone()));
        let _ = kind;
        s.loads.push(Load { id, url: url.to_string(), what: LoadKind::Module, method: "GET".into(), headers: vec![], body: None, mode: "cors".into(), credentials: "same-origin".into(), redirect: "follow".into(), referrer: String::new(), policy: w.referrer_policy() });
    }
    fn module_came(&mut self, url: &Rc<str>, r: &Loaded) {
        let good = r.error.is_none() && (200..300).contains(&r.status);
        if good {
            let text = crate::policy::text_of(r, None);
            let is_json = r.headers.iter().any(|h| h.0.eq_ignore_ascii_case("content-type") && h.1.contains("json"));
            self.module_text(url, text.into(), is_json.then(|| "json".into()));
        } else {
            let why = r.error.clone().unwrap_or_else(|| r.status.to_string());
            self.w.say(format!("error: the module {url} did not come: {why}"));
            self.w.scripts.borrow_mut().modules.insert(url.clone(), Module::Failed(why));
        }
        self.check_graphs();
    }
    fn module_text(&mut self, url: &Rc<str>, text: Rc<str>, kind: Option<String>) {
        let mut needs = vec![];
        if kind.is_none() {
            match self.vm.requests(url, &*text) {
                Ok(all) => {
                    for (name, kind) in all {
                        match self.resolve_module(&name, url) {
                            Some(to) => {
                                let to: Rc<str> = to.into();
                                self.want_module(&to, kind);
                                needs.push(to);
                            }
                            None => self.w.say(format!("error: {url} asks for the module {name}, and no map says where that is")),
                        }
                    }
                }
                // Running it says what is wrong.
                Err(_) => {}
            }
        }
        self.w.scripts.borrow_mut().modules.insert(url.clone(), Module::Here { text, needs });
    }
    /// Which graphs have all their modules now.
    fn check_graphs(&mut self) {
        let w = self.w.clone();
        loop {
            let next = {
                let s = w.scripts.borrow();
                s.graphs.iter().enumerate().find_map(|(n, g)| {
                    let (mut left, mut seen) = (vec![g.top.clone()], HashSet::new());
                    let mut failed = None;
                    while let Some(url) = left.pop() {
                        if !seen.insert(url.clone()) {
                            continue;
                        }
                        match s.modules.get(&url) {
                            Some(Module::Here { needs, .. }) => left.extend(needs.iter().cloned()),
                            Some(Module::Failed(why)) => failed = failed.or(Some(format!("{url}: {why}"))),
                            _ => return None,
                        }
                    }
                    Some((n, failed))
                })
            };
            let Some((n, failed)) = next else { return };
            let g = w.scripts.borrow_mut().graphs.remove(n);
            match (g.then, failed) {
                (Then::Run(n), None) => {
                    w.scripts.borrow_mut().texts.insert(n, Text::Module(g.top));
                    let s = w.scripts.borrow();
                    let waits = s.ordered.contains(&n) || s.deferred.contains(&n);
                    drop(s);
                    if !waits {
                        let f = self.vm.host_function("", 0, move |vm, _| {
                            Cx::new(vm).execute(n);
                            Ok(Value::Undefined)
                        });
                        self.add_task(f.into());
                    }
                }
                (Then::Run(n), Some(_)) => drop(w.scripts.borrow_mut().texts.insert(n, Text::Failed)),
                (Then::Import(p), None) => {
                    let from = self.w.url().to_string();
                    self.vm.import_now(&g.top, &from, p);
                }
                (Then::Import(p), Some(why)) => {
                    let e = self.vm.error(bu_js::ErrorKind::Type, &format!("the module did not come: {why}"));
                    self.vm.settle_promise(p, Err(e));
                }
            }
        }
    }
    /// A module whose text is here already, and what it needs is not.
    pub fn start_module(&mut self, url: &str, text: String) {
        let url: Rc<str> = url.into();
        self.module_text(&url, text.into(), None);
        let done = self.vm.new_promise();
        let name = url.to_string();
        self.import(&name, &name, done);
    }
    /// `import(name)`.
    fn import(&mut self, name: &str, asker: &str, promise: ObjId) {
        let Some(url) = self.resolve_module(name, asker) else {
            let e = self.vm.error(bu_js::ErrorKind::Type, &format!("there is no module {name}"));
            return self.vm.settle_promise(promise, Err(e));
        };
        let url: Rc<str> = url.into();
        let keep = self.vm.keep(promise.into());
        self.want_module(&url, None);
        let mut s = self.w.scripts.borrow_mut();
        s.graph_handles.push(keep);
        s.graphs.push(Graph { top: url, then: Then::Import(promise) });
        drop(s);
        self.check_graphs();
    }

    // Jobs, tasks, and timers.

    /// A function of Breener that runs once, after the jobs that wait already.
    pub fn soon(&mut self, what: &'static str) {
        if !self.w.scripts.borrow_mut().soon.insert(what) {
            return;
        }
        let f = self.vm.host_function("", 0, move |vm, _| {
            let cx = &mut Cx::new(vm);
            cx.w.scripts.borrow_mut().soon.remove(what);
            match what {
                "observers" => cx.tell_observers(),
                _ => cx.react_late(),
            }
            Ok(Value::Undefined)
        });
        self.vm.add_job(f);
    }
    /// A callback is over. If it was the outermost one, its jobs run.
    pub fn after_callback(&mut self) {
        if self.vm.open_calls() == 0 {
            self.checkpoint();
        }
    }
    pub fn checkpoint(&mut self) {
        if self.vm.open_calls() > 0 {
            return;
        }
        for _ in 0..1000 {
            if let Err(e) = self.vm.run_jobs() {
                self.report(e);
            }
            if !self.vm.has_jobs() {
                break;
            }
        }
        let all = self.vm.unhandled_promises();
        self.tell_of_promises(all, false);
        let all = self.vm.handled_late();
        self.tell_of_promises(all, true);
        self.sweep();
    }
    /// A task for the promises that failed without anybody who takes care, or for those where somebody did later
    /// (HTML, section 8.1.7.3).
    fn tell_of_promises(&mut self, all: Vec<ObjId>, late: bool) {
        if all.is_empty() {
            return;
        }
        let kept: Vec<_> = all.iter().map(|&p| self.vm.keep(p.into())).collect();
        let f = self.vm.host_function("", 0, move |vm, _| {
            let cx = &mut Cx::new(vm);
            for h in &kept {
                let Some(p) = cx.vm.kept(h).obj() else { continue };
                let Some(Err(e)) = cx.vm.promise_result(p) else { continue };
                if late {
                    cx.fire(Target::Window, i::PROMISE_REJECTION_EVENT, "rejectionhandled", Mark::default(), &[("promise", p.into()), ("reason", e)]);
                } else if !cx.vm.is_handled(p) {
                    let own = [("promise", p.into()), ("reason", e)];
                    if cx.fire(Target::Window, i::PROMISE_REJECTION_EVENT, "unhandledrejection", Mark { cancelable: true, ..Mark::default() }, &own) {
                        let text = cx.vm.describe(e);
                        cx.w.scripts.borrow_mut().errors += 1;
                        cx.w.say(format!("error: a promise failed, and nobody took care of it: {text}"));
                    }
                    cx.vm.told_of(p);
                }
            }
            Ok(Value::Undefined)
        });
        self.add_task(f.into());
    }
    pub fn call_out(&mut self, f: Value, args: &[Value]) {
        let this = self.vm.global();
        if let Err(e) = self.vm.call(f, this.into(), args) {
            self.report(e);
        }
    }
    pub fn add_task(&mut self, f: Value) {
        let h = self.vm.keep(f);
        self.w.scripts.borrow_mut().tasks.push_back(h);
    }
    pub fn add_timer(&mut self, f: Value, wait: f64, again: bool) -> u32 {
        let mut s = self.w.scripts.borrow_mut();
        let depth = s.depth + 1;
        let wait = if wait.is_finite() { wait.clamp(0.0, f64::from(i32::MAX)) } else { 0.0 };
        let wait = if depth > 5 { wait.max(4.0) } else { wait };
        let wait = Duration::from_secs_f64(wait / 1000.0);
        s.timer += 1;
        let number = s.timer;
        let f = self.vm.keep(f);
        s.by_number.insert(number, Timer { f, every: again.then_some(wait), depth });
        s.timers.insert((Instant::now() + wait, number), number);
        number
    }
    pub fn clear_timer(&mut self, number: u32) {
        let mut s = self.w.scripts.borrow_mut();
        if let Some(t) = s.by_number.remove(&number) {
            self.vm.release(t.f);
            s.timers.retain(|_, n| *n != number);
        }
    }
    pub fn add_frame(&mut self, f: Value) -> u32 {
        let h = self.vm.keep(f);
        let mut s = self.w.scripts.borrow_mut();
        s.timer += 1;
        let number = s.timer;
        s.frames.push((number, h));
        number
    }
    pub fn clear_frame(&mut self, number: u32) {
        let mut s = self.w.scripts.borrow_mut();
        if let Some(at) = s.frames.iter().position(|f| f.0 == number) {
            let (_, h) = s.frames.remove(at);
            self.vm.release(h);
        }
    }
    /// A request of the part in JavaScript.
    pub fn load(&mut self, mut load: Load, f: Value) -> u32 {
        let h = self.vm.keep(f);
        let mut s = self.w.scripts.borrow_mut();
        load.id = s.next(Waits::Fetch(h));
        let id = load.id;
        s.loads.push(load);
        id
    }
    /// The same, and nothing else happens until the answer is there.
    pub fn load_now(&mut self, load: &Load, patience: Duration) -> Vec<Value> {
        let wait = self.w.waiter.borrow().clone();
        let r = match wait {
            Some(wait) => wait(load, patience),
            None => Loaded { error: Some("nobody can get this".into()), ..Loaded::default() },
        };
        // The time of the network is not the time of the script.
        self.vm.restart_clock();
        self.loaded_args(r)
    }
    pub fn stop_load(&mut self, id: u32) {
        let mut s = self.w.scripts.borrow_mut();
        if let Some(Waits::Fetch(h)) = s.waits.remove(&id) {
            self.vm.release(h);
            s.loads.retain(|l| l.id != id);
            s.stops.push(id);
        }
    }
    fn loaded_args(&mut self, r: Loaded) -> Vec<Value> {
        let mut headers = vec![];
        for (k, v) in &r.headers {
            let pair = vec![self.vm.text(&**k), self.vm.text(&**v)];
            headers.push(self.vm.new_array(pair).into());
        }
        let error = r.error.give(self).unwrap_or(Value::Null);
        vec![
            error,
            f64::from(r.status).into(),
            self.vm.text(r.status_text),
            self.vm.new_array(headers).into(),
            self.vm.new_array_buffer(r.body).into(),
            self.vm.text(r.url),
            self.vm.text(r.kind),
        ]
    }
    pub fn navigate(&mut self, url: &str, replace: bool) {
        let base = self.w.base.borrow().clone();
        let Some(u) = base.join(url) else { return };
        if u.scheme == "javascript" {
            let text = String::from_utf8_lossy(&breener_url::unescape(u.to_string().trim_start_matches("javascript:"))).into_owned();
            if self.w.scripts.borrow().policy.allows_inline_script(&text, None, false) {
                let f = self.vm.host_function("", 0, move |vm, _| {
                    let done = vm.run_text_inside("javascript:", &text);
                    if let Err(e) = done {
                        Cx::new(vm).report(e);
                    }
                    Ok(Value::Undefined)
                });
                self.add_task(f.into());
            }
            return;
        }
        self.w.ask(Ask::Go { url: u.to_string(), replace, post: None, aside: false });
    }
}

impl World {
    /// The address of a module that another one names.
    pub fn resolve_module(&self, name: &str, asker: &str) -> Option<String> {
        let base = Url::parse(asker).map_or_else(|| self.base.borrow().clone(), |u| u.bare());
        let whole = if name.starts_with('/') || name.starts_with("./") || name.starts_with("../") { base.join(name) } else { Url::parse(name) };
        let whole = whole.map(|u| u.to_string());
        let wanted = whole.clone().unwrap_or_else(|| name.to_owned());
        if let Some(map) = &self.scripts.borrow().map {
            let find = |all: &[(String, String)]| all.iter().find_map(|(from, to)| {
                if *from == wanted { Some(to.clone()) } else if from.ends_with('/') { wanted.strip_prefix(&**from).map(|rest| format!("{to}{rest}")) } else { None }
            });
            let base = base.to_string();
            let scoped = map.scopes.iter().filter(|s| s.0 == base || s.0.ends_with('/') && base.starts_with(&s.0)).find_map(|s| find(&s.1));
            if let Some(found) = scoped.or_else(|| find(&map.imports)) {
                return Some(found);
            }
        }
        whole
    }
    /// The text of a module for the engine, which has all of them by now.
    pub fn module_for(&self, url: &str) -> Option<Rc<str>> {
        match self.scripts.borrow().modules.get(url) {
            Some(Module::Here { text, .. }) => Some(text.clone()),
            _ => None,
        }
    }
    /// Milliseconds since the page began, no finer than a tenth, as a finer clock tells pages of one another.
    pub fn now(&self) -> f64 {
        (self.start.elapsed().as_secs_f64() * 10_000.0).floor() / 10.0
    }
    fn note_missing(&self, class: u16, id: u64, name: &str) {
        if name.parse::<f64>().is_ok() {
            return;
        }
        let of = match class {
            class::NODE | class::NAMED => {
                let doc = self.doc.borrow();
                let n = NodeId::from_number(id);
                if doc.alive(n).is_none() { return }
                INTERFACES[self.face(&doc, n) as usize].name
            }
            class::WINDOW => "Window",
            class::EVENT => "Event",
            class::STYLE => "CSSStyleDeclaration",
            class::TARGET => "EventTarget",
            _ => "other",
        };
        *self.missing.borrow_mut().entry(format!("{of}.{name}")).or_default() += 1;
    }
}

/// So that a node can be what a constructor made.
pub fn made(n: NodeId) -> (u16, u64) {
    n.name()
}
/// An illegal call of the part in JavaScript.
pub fn nothing(_: &mut Vm, _: &Call) -> Res {
    Ok(Value::Undefined)
}
