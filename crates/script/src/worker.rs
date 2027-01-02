//! Dedicated workers: engines of their own in the page's process, which take turns with the page. A worker that
//! computes holds its page up for as long as its task lasts, and the limit of time for a task holds for it too.

use crate::bind::Cx;
use breener_url::Url;
use crate::scripts::{Engine, Load, Loaded};
use crate::world::World;
use crate::policy::Policy;
use bu_js::Value;
use std::rc::Rc;
use std::time::Duration;

/// How many a page may have at a time.
const MOST: usize = 12;
/// Numbers of requests have that of the worker in front, so that an answer finds the one that asked.
pub const SHARE: u32 = 22;

pub struct Start {
    pub id: u32,
    pub url: String,
    pub text: String,
    pub name: String,
    pub module: bool,
}
/// What one of them wants of another. Worker 0 is the page.
pub enum Errand {
    Start(Start),
    Send { to: u32, text: String, buffers: Vec<Vec<u8>> },
    End(u32),
    Failed { message: String, file: String, line: u32, column: u32 },
}
/// What a worker's world knows of itself.
pub struct Role {
    pub id: u32,
    pub name: String,
    pub module: bool,
    pub origin: crate::policy::Origin,
}
#[derive(Default)]
pub struct Workers {
    all: Vec<(u32, Engine)>,
}

impl World {
    /// A new worker, or 0 if there are too many.
    pub fn start_worker(&self, url: String, text: String, name: String, module: bool) -> u32 {
        if self.workers.get().1 >= MOST {
            return 0;
        }
        let (last, now) = self.workers.get();
        self.workers.set((last + 1, now + 1));
        self.errands.borrow_mut().push(Errand::Start(Start { id: last + 1, url, text, name, module }));
        last + 1
    }
}

impl Engine {
    fn begin(&self, s: Start) -> Engine {
        let w = World::new();
        if let Some(url) = Url::parse(&s.url) {
            w.set_url(url);
        }
        *w.role.borrow_mut() = Some(Role { id: s.id, name: s.name, module: s.module, origin: self.w.origin() });
        *w.waiter.borrow_mut() = self.w.waiter.borrow().clone();
        w.hear_policy(&self.w.referrer_policy());
        w.ready.set(2);
        {
            let mut own = w.scripts.borrow_mut();
            own.begin_at(s.id << SHARE);
            own.policy = Policy::clone(&self.w.scripts.borrow().policy);
            (own.opened, own.loaded) = (true, true);
        }
        let mut e = Engine::new(Rc::new(w));
        if s.module {
            e.task(|cx| cx.start_module(&s.url, s.text));
        } else {
            e.task(|cx| {
                if let Err(wrong) = cx.vm.run_script(&s.url, &*s.text) {
                    cx.report(wrong);
                }
            });
        }
        e
    }
    /// Carry what the page and its workers want of one another, once around.
    pub(crate) fn serve(&mut self) {
        // What a worker says waits for the page to fetch it.
        if self.w.role.borrow().is_some() {
            return;
        }
        let all = std::mem::take(&mut *self.w.errands.borrow_mut());
        for e in all {
            match e {
                Errand::Start(s) => {
                    let id = s.id;
                    let new = self.begin(s);
                    self.workers.all.push((id, new));
                }
                Errand::Send { to, text, buffers } => {
                    if let Some((_, e)) = self.workers.all.iter_mut().find(|e| e.0 == to) {
                        e.task(|cx| cx.take_mail(0, &text, buffers));
                    }
                }
                Errand::End(id) => self.end(id),
                Errand::Failed { .. } => {}
            }
        }
        let mut each = std::mem::take(&mut self.workers.all);
        for (_, e) in &mut each {
            e.go();
        }
        self.workers.all = each;
        self.hear();
    }
    /// What the workers said since.
    fn hear(&mut self) {
        let mut said = vec![];
        for (id, e) in &self.workers.all {
            said.extend(std::mem::take(&mut *e.w.errands.borrow_mut()).into_iter().map(|m| (*id, m)));
            self.w.console.borrow_mut().append(&mut e.w.console.borrow_mut());
            self.w.scripts.borrow_mut().stops.append(&mut e.w.scripts.borrow_mut().stops);
        }
        for (from, m) in said {
            match m {
                Errand::Send { text, buffers, .. } => self.task(|cx| cx.take_mail(from, &text, buffers)),
                Errand::Failed { message, file, line, column } => self.task(|cx| {
                    let args = [f64::from(from).into(), cx.vm.text(message), cx.vm.text(file), f64::from(line).into(), f64::from(column).into()];
                    let f = cx.w.stored(cx.vm, "workerFailed");
                    cx.call_out(f, &args);
                }),
                Errand::End(_) => {
                    self.end(from);
                    self.task(|cx| {
                        let f = cx.w.stored(cx.vm, "workerOver");
                        cx.call_out(f, &[f64::from(from).into()]);
                    });
                }
                Errand::Start(_) => {}
            }
        }
    }
    fn end(&mut self, id: u32) {
        let Some(at) = self.workers.all.iter().position(|e| e.0 == id) else { return };
        let (_, e) = self.workers.all.remove(at);
        let (last, now) = self.w.workers.get();
        self.w.workers.set((last, now - 1));
        // Nobody waits for its answers any more.
        self.w.scripts.borrow_mut().stops.extend(e.w.scripts.borrow().waiting());
    }
    pub(crate) fn workers_due(&self) -> Option<Duration> {
        if !self.w.errands.borrow().is_empty() || self.workers.all.iter().any(|e| !e.1.w.errands.borrow().is_empty()) {
            return Some(Duration::ZERO);
        }
        self.workers.all.iter().filter_map(|e| e.1.due()).min()
    }
    pub(crate) fn run_worker_timers(&mut self) {
        for (_, e) in &mut self.workers.all {
            e.run_timers();
        }
    }
    pub(crate) fn worker_loads(&self) -> Vec<Load> {
        self.workers.all.iter().flat_map(|e| e.1.loads()).collect()
    }
    /// Whether this answer is for a worker. It gets it then.
    pub(crate) fn worker_loaded(&mut self, id: u32, r: &Loaded) -> bool {
        if id >> SHARE == 0 || self.w.role.borrow().is_some() {
            return false;
        }
        if let Some((_, e)) = self.workers.all.iter_mut().find(|e| e.0 == id >> SHARE) {
            e.loaded(id, r.clone());
        }
        self.hear();
        true
    }
}

impl Cx<'_> {
    fn take_mail(&mut self, from: u32, text: &str, buffers: Vec<Vec<u8>>) {
        let buffers: Vec<Value> = buffers.into_iter().map(|b| self.vm.new_array_buffer(b).into()).collect();
        let buffers = self.vm.new_array(buffers);
        let args = [f64::from(from).into(), self.vm.text(text), buffers.into()];
        let f = self.w.stored(self.vm, "mail");
        self.call_out(f, &args);
    }
}
