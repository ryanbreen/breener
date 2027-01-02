//! Breener, Safari, and Chrome, each started, led, and ended in the same steps. Safari is led through `safaridriver` and
//! WebDriver, Chrome through its remote interface, and Breener through `--remote`. Each starts with nothing of anybody in
//! it: Safari's driver gives a session of its own, and the other two get an empty folder.

use crate::wire::{ask, unbase64, Socket};
use crate::{procs, Failed};
use libjson::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const BREENER: usize = 0;
pub const SAFARI: usize = 1;
pub const CHROME: usize = 2;
pub const NAMES: [&str; 3] = ["Breener", "Safari", "Chrome"];

/// Where the programs are, and where they may write.
#[derive(Clone)]
pub struct Programs {
    pub breener: PathBuf,
    /// The application, as `open` takes it. Without one Breener is not measured while it starts.
    pub chrome: PathBuf,
    pub scratch: PathBuf,
    pub size: (u32, u32),
    /// Whether the files that the system keeps in memory may be thrown away before a start.
    pub cold: bool,
    /// Where the lists of places go as each browser gave them, if somebody wants them.
    pub raw: Option<PathBuf>,
}

/// When a page was there, in milliseconds from the moment when the browser began to go to it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    pub first: f64,
    pub largest: f64,
    pub whole: f64,
}

pub trait Browser {
    /// Go to an address, in the same tab or in a new one, and wait for the whole page.
    fn open(&mut self, url: &str, tab: bool) -> Result<Times, Failed>;
    /// Wait until nothing more comes.
    fn rest(&mut self) -> Result<(), Failed>;
    fn scroll(&mut self, y: f64) -> Result<f64, Failed>;
    /// What is seen of the page, as a PNG file.
    fn picture(&mut self) -> Result<Vec<u8>, Failed>;
    fn places(&mut self) -> Result<String, Failed>;
    /// What the sheets made of some elements, which are named by their way from the root.
    fn looks(&mut self, paths: &[Vec<u32>]) -> Result<Vec<Value>, Failed>;
    /// Scroll by so much in each frame, and say when the frames were.
    fn roll(&mut self, step: u32) -> Result<Vec<f64>, Failed>;
    /// The process that all others of it are found from.
    fn processes(&self) -> Vec<u32>;
    fn version(&self) -> String;
    fn quit(&mut self);
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1e3)
}
fn wait_for<T>(what: &str, seconds: u64, mut ready: impl FnMut() -> Result<Option<T>, Failed>) -> Result<T, Failed> {
    let start = Instant::now();
    loop {
        if let Some(v) = ready()? {
            return Ok(v);
        }
        if start.elapsed() > Duration::from_secs(seconds) {
            return Err(format!("waited {seconds} seconds for {what}").into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn end(child: &mut Child) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}

const PLACES: &str = include_str!("places.js");
const LOOKS: &str = include_str!("looks.js");
const TIMES: &str = include_str!("times.js");
const READY: &str = include_str!("ready.js");
/// Each frame goes on by a step, and says when it was.
const ROLL: &str = "const done = arguments[arguments.length - 1], step = arguments[0], all = [];\
    const go = () => { all.push(performance.now()); const y = scrollY; scrollBy({ top: step, behavior: 'instant' });\
    if (all.length < 301 && scrollY > y) requestAnimationFrame(go); else done(all); }; requestAnimationFrame(go);";

/// What both of the others can do once a script can run in them.
trait Scripts {
    fn eval(&mut self, script: &str, arguments: Value) -> Result<Value, Failed>;
    /// The same for a script that calls its last argument when it is done.
    fn eval_later(&mut self, script: &str, arguments: Value) -> Result<Value, Failed>;

    fn times(&mut self) -> Result<Times, Failed> {
        let all = wait_for("the times of a page", 60, || {
            let v = self.eval(TIMES, json!([]))?;
            Ok(Some(v).filter(|v| v[3].as_f64().is_some()))
        })?;
        // The first frame can come after the page is whole. Zero says that there is none yet.
        let has = |v: &Value| v[1].as_f64().is_some_and(|t| t > 0.0);
        let seen = if has(&all) { all } else { wait_for("the first text", 2, || Ok(Some(self.eval(TIMES, json!([]))?).filter(&has))).unwrap_or(all) };
        let of = |n: usize| seen[n].as_f64().filter(|t| *t > 0.0).unwrap_or(f64::NAN);
        Ok(Times { first: of(1), largest: of(2), whole: of(3) })
    }
    fn settled(&mut self) -> Result<(), Failed> {
        // One that never comes is not waited for for ever.
        let start = Instant::now();
        while self.eval(READY, json!([]))? != Value::Bool(true) && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }
    fn scrolled(&mut self, y: f64) -> Result<f64, Failed> {
        let at = self.eval("scrollTo({ top: arguments[0], behavior: 'instant' }); return scrollY", json!([y]))?;
        self.settled()?;
        Ok(at.as_f64().unwrap_or(0.0))
    }
    fn looked(&mut self, paths: &[Vec<u32>]) -> Result<Vec<Value>, Failed> {
        let paths: Vec<Value> = paths.iter().map(|p| Value::Array(p.iter().map(|n| json!(*n)).collect())).collect();
        match self.eval(LOOKS, json!([paths]))? {
            Value::Array(all) => Ok(all),
            _ => Err("no list of looks".into()),
        }
    }
    fn rolled(&mut self, step: u32) -> Result<Vec<f64>, Failed> {
        let all = self.eval_later(ROLL, json!([step]))?;
        Ok(all.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default())
    }
}
fn text_of(v: Value) -> Result<String, Failed> {
    match v {
        Value::String(s) => Ok(s),
        other => Err(format!("no text but {}", libjson::to_string(&other)).into()),
    }
}

// ---- Safari ----

pub struct Safari {
    driver: Child,
    port: u16,
    session: String,
    pid: u32,
    version: String,
}
impl Safari {
    pub fn start(p: &Programs) -> Result<Self, Failed> {
        if procs::all()?.iter().any(|o| o.command.ends_with("/MacOS/Safari")) {
            return Err("Safari is open already. Close it first: this starts it anew".into());
        }
        let port = 4711;
        let driver = Command::new("/usr/bin/safaridriver").args(["-p", &port.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        let mut own = Self { driver, port, session: String::new(), pid: 0, version: String::new() };
        let made = wait_for("safaridriver", 60, || Ok(ask(port, "POST", "/session", Some(&json!({"capabilities": {"alwaysMatch": {"browserName": "safari"}}}))).ok()))?;
        let value = &made["value"];
        let Some(session) = value["sessionId"].as_str() else {
            own.quit();
            return Err(format!("safaridriver gives no session: {}", value["message"].as_str().unwrap_or("")).into());
        };
        own.session = session.to_owned();
        own.pid = value["capabilities"]["safari:processID"].as_u64().unwrap_or(0) as u32;
        own.version = value["capabilities"]["browserVersion"].as_str().unwrap_or("?").to_owned();
        // The window's own parts take some of its height, which only the page can tell.
        let (w, h) = p.size;
        let mut high = h + 52;
        for _ in 0..3 {
            own.post("window/rect", json!({"x": 0, "y": 30, "width": w, "height": high}))?;
            let has = own.eval("return [innerWidth, innerHeight]", json!([]))?;
            let (iw, ih) = (has[0].as_u64().unwrap_or(0) as u32, has[1].as_u64().unwrap_or(0) as u32);
            if (iw, ih) == (w, h) {
                return Ok(own);
            }
            high = (high + h).saturating_sub(ih);
        }
        own.quit();
        Err("Safari's window does not take the size".into())
    }
    fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Failed> {
        let mut v = ask(self.port, method, &format!("/session/{}{}{path}", self.session, if path.is_empty() { "" } else { "/" }), body.as_ref())?;
        let value = v.get_mut("value").map(std::mem::take).unwrap_or_default();
        match value.get("error").and_then(Value::as_str) {
            Some(e) => Err(format!("Safari: {e}: {}", value["message"].as_str().unwrap_or("")).into()),
            None => Ok(value),
        }
    }
    fn post(&mut self, path: &str, body: Value) -> Result<Value, Failed> {
        self.call("POST", path, Some(body))
    }
}
impl Scripts for Safari {
    fn eval(&mut self, script: &str, arguments: Value) -> Result<Value, Failed> {
        self.post("execute/sync", json!({"script": script, "args": arguments}))
    }
    fn eval_later(&mut self, script: &str, arguments: Value) -> Result<Value, Failed> {
        self.post("execute/async", json!({"script": script, "args": arguments}))
    }
}
impl Browser for Safari {
    fn open(&mut self, url: &str, tab: bool) -> Result<Times, Failed> {
        if tab {
            let new = self.post("window/new", json!({"type": "tab"}))?;
            self.post("window", json!({"handle": new["handle"].clone()}))?;
        }
        self.post("url", json!({"url": url}))?;
        self.times()
    }
    fn rest(&mut self) -> Result<(), Failed> {
        self.settled()
    }
    fn scroll(&mut self, y: f64) -> Result<f64, Failed> {
        self.scrolled(y)
    }
    fn picture(&mut self) -> Result<Vec<u8>, Failed> {
        Ok(unbase64(&text_of(self.call("GET", "screenshot", None)?)?))
    }
    fn places(&mut self) -> Result<String, Failed> {
        text_of(self.eval(PLACES, json!([]))?)
    }
    fn looks(&mut self, paths: &[Vec<u32>]) -> Result<Vec<Value>, Failed> {
        self.looked(paths)
    }
    fn roll(&mut self, step: u32) -> Result<Vec<f64>, Failed> {
        self.rolled(step)
    }
    fn processes(&self) -> Vec<u32> {
        vec![self.pid]
    }
    fn version(&self) -> String {
        self.version.clone()
    }
    fn quit(&mut self) {
        if !self.session.is_empty() {
            let _ = self.call("DELETE", "", None);
            self.session.clear();
        }
        let _ = self.driver.kill();
        let _ = self.driver.wait();
        // The driver leaves the application open. It was not before, so it is this one's to end, also when the driver
        // came to no session with it.
        if self.pid == 0 {
            self.pid = procs::all().ok().and_then(|a| a.iter().find(|o| o.command.ends_with("/MacOS/Safari")).map(|o| o.pid)).unwrap_or(0);
        }
        if self.pid != 0 {
            let _ = Command::new("/bin/kill").arg(self.pid.to_string()).stderr(Stdio::null()).status();
        }
        let gone = wait_for("Safari's end", 20, || Ok(Some(()).filter(|()| self.pid == 0 || procs::all().is_ok_and(|a| a.iter().all(|p| p.pid != self.pid)))));
        if gone.is_err() {
            let _ = Command::new("/bin/kill").args(["-9", &self.pid.to_string()]).stderr(Stdio::null()).status();
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

// ---- Chrome ----

/// What a program that leads Chrome switches off: its first questions, its updates, the computer's keychain, and all that
/// it would ask the network for by itself. The last one keeps pages on this computer.
pub const CHROME_OPTIONS: [&str; 12] = [
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-component-update",
    "--disable-background-networking",
    "--disable-default-apps",
    "--disable-sync",
    "--disable-search-engine-choice-screen",
    "--use-mock-keychain",
    "--password-store=basic",
    "--window-position=0,30",
    "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
    "--remote-debugging-port=0",
];

pub struct Chrome {
    child: Child,
    socket: Socket,
    session: String,
    last: u64,
    version: String,
    size: (u32, u32),
}
/// The program in an application.
pub fn inside(app: &Path, name: &str) -> PathBuf {
    app.join("Contents/MacOS").join(name)
}
impl Chrome {
    pub fn start(p: &Programs) -> Result<Self, Failed> {
        let folder = p.scratch.join("chrome");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let mut child = Command::new(inside(&p.chrome, "Google Chrome"))
            .arg(format!("--user-data-dir={}", folder.display()))
            .arg(format!("--window-size={},{}", p.size.0, p.size.1 + 90))
            .args(CHROME_OPTIONS)
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // It writes down where it listens.
        let file = folder.join("DevToolsActivePort");
        let told = wait_for("Chrome", 60, || Ok(std::fs::read_to_string(&file).ok().filter(|t| t.lines().count() >= 2)));
        let open = told.and_then(|t| {
            let (port, path) = t.trim().split_once('\n').ok_or("no port")?;
            Socket::open(port.parse()?, path)
        });
        let socket = match open {
            Ok(s) => s,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        let mut own = Self { child, socket, session: String::new(), last: 0, version: String::new(), size: p.size };
        let version = own.call("Browser.getVersion", json!({}))?;
        own.version = version["product"].as_str().unwrap_or("?").trim_start_matches("Chrome/").to_owned();
        let pages = own.call("Target.getTargets", json!({}))?;
        let page = pages["targetInfos"].as_array().and_then(|a| a.iter().find(|t| t["type"].as_str() == Some("page"))).and_then(|t| t["targetId"].as_str()).ok_or("Chrome has no page")?.to_owned();
        own.attach(&page)?;
        Ok(own)
    }
    fn attach(&mut self, page: &str) -> Result<(), Failed> {
        self.session.clear();
        let s = self.call("Target.attachToTarget", json!({"targetId": page, "flatten": true}))?;
        self.session = s["sessionId"].as_str().ok_or("Chrome gives no session")?.to_owned();
        self.call("Page.enable", json!({}))?;
        let (w, h) = self.size;
        self.call("Emulation.setDeviceMetricsOverride", json!({"width": w, "height": h, "deviceScaleFactor": 0, "mobile": false}))?;
        Ok(())
    }
    /// A method of the remote interface, and its answer. What else Chrome says meanwhile goes to EACH.
    fn call_with(&mut self, method: &str, params: Value, mut each: impl FnMut(&Value)) -> Result<Value, Failed> {
        self.last += 1;
        let mut m = json!({"id": self.last, "method": method, "params": params});
        if !self.session.is_empty() {
            m["sessionId"] = json!(self.session.clone());
        }
        self.socket.say(&libjson::to_string(&m))?;
        loop {
            let mut v: Value = libjson::from_slice(&self.socket.hear()?)?;
            if v["id"].as_u64() != Some(self.last) {
                each(&v);
                continue;
            }
            if let Some(e) = v.get("error") {
                return Err(format!("Chrome: {method}: {}", e["message"].as_str().unwrap_or("")).into());
            }
            return Ok(v.get_mut("result").map(std::mem::take).unwrap_or_default());
        }
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        self.call_with(method, params, |_| {})
    }
    fn run(&mut self, code: String) -> Result<Value, Failed> {
        let mut v = self.call("Runtime.evaluate", json!({"expression": code, "returnByValue": true, "awaitPromise": true}))?;
        if let Some(e) = v.get("exceptionDetails") {
            return Err(format!("Chrome: {}", libjson::to_string(e)).into());
        }
        Ok(v.get_mut("result").and_then(|r| r.get_mut("value")).map(std::mem::take).unwrap_or_default())
    }
}
impl Scripts for Chrome {
    fn eval(&mut self, script: &str, arguments: Value) -> Result<Value, Failed> {
        self.run(format!("(function(){{{script}\n}}).apply(null,{})", libjson::to_string(&arguments)))
    }
    fn eval_later(&mut self, script: &str, arguments: Value) -> Result<Value, Failed> {
        self.run(format!("new Promise(done=>(function(){{{script}\n}}).apply(null,{}.concat([done])))", libjson::to_string(&arguments)))
    }
}
impl Browser for Chrome {
    fn open(&mut self, url: &str, tab: bool) -> Result<Times, Failed> {
        if tab {
            self.session.clear();
            let t = self.call("Target.createTarget", json!({"url": "about:blank"}))?;
            let page = t["targetId"].as_str().ok_or("no tab")?.to_owned();
            self.attach(&page)?;
        }
        let mut loaded = false;
        let is_load = |v: &Value| v["method"].as_str() == Some("Page.loadEventFired");
        // Of the page before, something may still be on its way.
        self.call("Runtime.evaluate", json!({"expression": "1"}))?;
        let to = self.call_with("Page.navigate", json!({"url": url}), |v| loaded |= is_load(v))?;
        if let Some(e) = to.get("errorText").and_then(Value::as_str) {
            return Err(format!("Chrome: {url}: {e}").into());
        }
        while !loaded {
            loaded = is_load(&libjson::from_slice(&self.socket.hear()?)?);
        }
        self.times()
    }
    fn rest(&mut self) -> Result<(), Failed> {
        self.settled()
    }
    fn scroll(&mut self, y: f64) -> Result<f64, Failed> {
        self.scrolled(y)
    }
    fn picture(&mut self) -> Result<Vec<u8>, Failed> {
        let p = self.call("Page.captureScreenshot", json!({"format": "png", "optimizeForSpeed": true}))?;
        Ok(unbase64(p["data"].as_str().ok_or("no picture")?))
    }
    fn places(&mut self) -> Result<String, Failed> {
        text_of(self.eval(PLACES, json!([]))?)
    }
    fn looks(&mut self, paths: &[Vec<u32>]) -> Result<Vec<Value>, Failed> {
        self.looked(paths)
    }
    fn roll(&mut self, step: u32) -> Result<Vec<f64>, Failed> {
        self.rolled(step)
    }
    fn processes(&self) -> Vec<u32> {
        vec![self.child.id()]
    }
    fn version(&self) -> String {
        self.version.clone()
    }
    fn quit(&mut self) {
        self.session.clear();
        let _ = self.call("Browser.close", json!({}));
        end(&mut self.child);
    }
}

// ---- Breener ----

/// What a program says, which is waited for, but not for ever.
struct Heard {
    from: Receiver<Vec<u8>>,
    left: Vec<u8>,
}
impl Heard {
    fn new(mut from: ChildStdout) -> Self {
        let (to, own) = channel();
        std::thread::spawn(move || {
            let mut some = vec![0; 65536];
            while let Ok(n @ 1..) = from.read(&mut some) {
                if to.send(some[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Self { from: own, left: Vec::new() }
    }
}
impl Read for Heard {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.left.is_empty() {
            self.left = match self.from.recv_timeout(Duration::from_secs(120)) {
                Ok(some) => some,
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
                Err(RecvTimeoutError::Timeout) => return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "nothing was heard for two minutes")),
            };
        }
        let n = into.len().min(self.left.len());
        into[..n].copy_from_slice(&self.left[..n]);
        self.left.drain(..n);
        Ok(n)
    }
}

pub struct Breener {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<Heard>,
    picture: PathBuf,
}
impl Breener {
    pub fn start(p: &Programs) -> Result<Self, Failed> {
        let folder = p.scratch.join("breener");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let mut child = Command::new(&p.breener)
            .args(["--remote", "--size", &format!("{}x{}", p.size.0, p.size.1), "--cache"])
            .arg(folder.join("cache"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (to, from) = (child.stdin.take(), BufReader::new(Heard::new(child.stdout.take().ok_or("no output")?)));
        Ok(Self { child, to, from, picture: folder.join("page.png") })
    }
    fn say(&mut self, line: &str) -> Result<(), Failed> {
        let to = self.to.as_mut().ok_or("Breener was ended")?;
        writeln!(to, "{line}")?;
        Ok(to.flush()?)
    }
    /// The next line that begins with this word, without it. Others are of no use then.
    fn hear(&mut self, word: &str) -> Result<String, Failed> {
        loop {
            let mut line = String::new();
            if self.from.read_line(&mut line)? == 0 {
                return Err("Breener ended".into());
            }
            let (own, rest) = line.trim_end().split_once(' ').unwrap_or((line.trim_end(), ""));
            if own == "bad" {
                return Err(format!("Breener: bad {rest}").into());
            }
            if own == word {
                return Ok(rest.to_owned());
            }
        }
    }
}
impl Browser for Breener {
    fn open(&mut self, url: &str, tab: bool) -> Result<Times, Failed> {
        self.say(&format!("{} {url}", if tab { "tab" } else { "go" }))?;
        let began: f64 = self.hear("began")?.parse()?;
        let mut t = Times { first: f64::NAN, largest: f64::NAN, whole: f64::NAN };
        loop {
            let mut line = String::new();
            if self.from.read_line(&mut line)? == 0 {
                return Err("Breener ended".into());
            }
            let Some((word, time)) = line.trim_end().split_once(' ') else { continue };
            let time = time.parse::<f64>().unwrap_or(f64::NAN) - began;
            match word {
                "first" => t.first = time,
                "largest" => t.largest = time,
                "whole" => {
                    t.whole = time;
                    return Ok(t);
                }
                _ => {}
            }
        }
    }
    fn rest(&mut self) -> Result<(), Failed> {
        self.say("rest")?;
        self.hear("rest").map(drop)
    }
    fn scroll(&mut self, y: f64) -> Result<f64, Failed> {
        self.say(&format!("scroll {y}"))?;
        let at = self.hear("scroll")?.parse()?;
        self.rest()?;
        Ok(at)
    }
    fn picture(&mut self) -> Result<Vec<u8>, Failed> {
        self.say(&format!("picture {}", self.picture.display()))?;
        self.hear("picture")?;
        Ok(std::fs::read(&self.picture)?)
    }
    fn places(&mut self) -> Result<String, Failed> {
        self.say("places")?;
        let long: usize = self.hear("places")?.parse()?;
        let mut bytes = vec![0; long];
        self.from.read_exact(&mut bytes)?;
        Ok(String::from_utf8(bytes)?)
    }
    fn looks(&mut self, paths: &[Vec<u32>]) -> Result<Vec<Value>, Failed> {
        Ok(vec![Value::Null; paths.len()])
    }
    fn roll(&mut self, step: u32) -> Result<Vec<f64>, Failed> {
        self.say(&format!("roll {step}"))?;
        Ok(self.hear("roll")?.split(' ').filter_map(|t| t.parse().ok()).collect())
    }
    fn processes(&self) -> Vec<u32> {
        vec![self.child.id()]
    }
    fn version(&self) -> String {
        String::new()
    }
    fn quit(&mut self) {
        let _ = self.say("quit");
        self.to = None;
        end(&mut self.child);
    }
}

pub fn start(which: usize, p: &Programs) -> Result<Box<dyn Browser + Send>, Failed> {
    Ok(match which {
        BREENER => Box::new(Breener::start(p)?),
        SAFARI => Box::new(Safari::start(p)?),
        _ => Box::new(Chrome::start(p)?),
    })
}
