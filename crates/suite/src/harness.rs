//! Pages that test themselves: those of web-platform-tests that use testharness.js. Each is a page in a thread, with
//! Breener's own network between it and a server on this computer (scripts/wpt-server.py), so that what the network
//! refuses is refused here too. The page writes its result to the console.

use crate::reftest::font;
use breener_net::{For, FromNet, How, Mode, Places, Space, ToNet, Who};
use breener_page::scene::{FromPage, ToPage, View, Want};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const HOST: &str = "http://localhost:8000";
const SHORT: Duration = Duration::from_secs(12);
const LONG: Duration = Duration::from_secs(40);

enum Event {
    Page(FromPage),
    /// What came for a request of the page, by the page's own number.
    Net(u32, FromNet),
}
type Waiting = Arc<Mutex<HashMap<u32, (u32, Sender<Event>)>>>;
#[derive(Clone)]
struct Net {
    to: Arc<Mutex<std::io::PipeWriter>>,
    waiting: Waiting,
    last: Arc<AtomicU32>,
    pages: Arc<AtomicU64>,
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Net {
    fn new() -> std::io::Result<Self> {
        let (from, to) = std::io::pipe()?;
        let (mut back, out) = std::io::pipe()?;
        std::thread::spawn(move || breener_net::serve(from, out, Places::default()));
        let own = Self { to: Arc::new(Mutex::new(to)), waiting: Arc::default(), last: Arc::default(), pages: Arc::default() };
        let (net, waiting) = (own.clone(), own.waiting.clone());
        std::thread::spawn(move || while let Ok(Some(m)) = breener_wire::receive::<FromNet>(&mut back) {
            let (id, size) = match &m {
                FromNet::Body { id, part } => (*id, Some(part.0.len() as u32)),
                FromNet::Head { id, .. } | FromNet::End { id, .. } => (*id, None),
            };
            let end = matches!(m, FromNet::End { .. });
            let who = lock(&waiting).get(&id).cloned();
            if let Some((own, to)) = who {
                let _ = to.send(Event::Net(own, m));
            }
            if let Some(bytes) = size {
                net.say(&ToNet::More { id, bytes });
            }
            if end {
                lock(&waiting).remove(&id);
            }
        });
        Ok(own)
    }
    fn say(&self, m: &ToNet) {
        let _ = breener_wire::send(&mut *lock(&self.to), m);
    }
}

/// How one page went: the harness's word, and each test's status, name, and message.
struct Outcome {
    word: String,
    tests: Vec<(u8, String, String)>,
    console: Vec<String>,
}

fn run_one(net: &Net, path: &str, patience: Duration) -> Outcome {
    let (events, hear) = channel();
    let (to, from_us) = channel();
    let out = events.clone();
    let made = std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
        breener_page::run(from_us, Box::new(move |m| drop(out.send(Event::Page(m)))), breener_page::Options::default());
    });
    let mut outcome = Outcome { word: "does not end".into(), tests: vec![], console: vec![] };
    let Ok(page) = made else { return outcome };
    let page_number = net.pages.fetch_add(1, Relaxed) + 1;
    let url = format!("{HOST}/{path}");
    let _ = to.send(ToPage::Open { url: url.clone(), view: View { w: 800.0, h: 600.0, scale: 1.0, dark: false } });
    let _ = to.send(ToPage::Seen { shown: true, focus: true });
    let end = Instant::now() + patience;
    let mut asked: HashMap<u32, u32> = HashMap::new();
    let mut top = url;
    while Instant::now() < end {
        let m = match hear.recv_timeout(end.saturating_duration_since(Instant::now()).min(Duration::from_millis(500))) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => {
                if page.is_finished() {
                    outcome.word = "ends by itself".into();
                    break;
                }
                continue;
            }
            Err(_) => break,
        };
        match m {
            Event::Page(FromPage::Fetch { id, url, what, how }) => {
                let plain = |mode: &str| How { method: "GET".into(), headers: vec![], body: None, mode: mode.into(), credentials: "same-origin".into(), redirect: "follow".into(), referrer: String::new(), policy: String::new() };
                let how = match (how, &what) {
                    (_, Want::Document) => plain("navigate"),
                    (Some(h), Want::Script | Want::Data) => How { method: h.method, headers: h.headers, body: h.body, mode: h.mode, credentials: h.credentials, redirect: h.redirect, referrer: h.referrer, policy: h.policy },
                    (h, Want::Font) => How { policy: h.map_or_else(String::new, |h| h.policy), ..plain("cors") },
                    (h, _) => How { policy: h.map_or_else(String::new, |h| h.policy), ..plain("no-cors") },
                };
                let by = For { page: page_number, url: top.clone(), opens: matches!(what, Want::Document), runs: matches!(what, Want::Script), reads: matches!(what, Want::Data) };
                let ask = net.last.fetch_add(1, Relaxed) + 1;
                asked.insert(id, ask);
                lock(&net.waiting).insert(ask, (id, events.clone()));
                let who = if matches!(what, Want::Document) { Who::Person } else { Who::Page { space: Space::Own } };
                net.say(&ToNet::Get { id: ask, url, by, how, rank: 1, mode: Mode::Usual, tab: page_number as u32, who });
            }
            Event::Page(FromPage::Stop { id }) => {
                if let Some(id) = asked.remove(&id) {
                    net.say(&ToNet::Stop { id });
                }
            }
            Event::Page(FromPage::Font { number, part }) => drop(to.send(ToPage::Font { number, bytes: font(number).filter(|_| part.is_none()) })),
            Event::Page(FromPage::Address { url, .. }) => top = url,
            Event::Page(FromPage::Say { text }) => {
                if let Some(t) = text.strip_prefix("log: WPT!") {
                    let mut parts = t.split('\x02').map(|p| p.split('\x01').map(str::to_owned).collect::<Vec<_>>());
                    let head = parts.next().unwrap_or_default();
                    outcome.word = match head.first().map(String::as_str) {
                        Some("0") => String::new(),
                        Some("1") => format!("error: {}", head.get(1).map_or("", |t| t)),
                        Some("2") => "timeout".into(),
                        _ => "precondition".into(),
                    };
                    outcome.tests = parts.map(|mut p| {
                        p.resize(3, String::new());
                        let m = p.pop().unwrap_or_default();
                        (p[0].parse().unwrap_or(9), std::mem::take(&mut p[1]), m)
                    }).collect();
                    break;
                }
                if outcome.console.len() < 20 {
                    outcome.console.push(text);
                }
            }
            Event::Page(_) => {}
            Event::Net(id, FromNet::Head { url, status, kind, headers, .. }) => drop(to.send(ToPage::Head { id, url, status, kind, headers })),
            Event::Net(id, FromNet::Body { part, .. }) => drop(to.send(ToPage::Body { id, part })),
            Event::Net(id, FromNet::End { error, .. }) => {
                asked.remove(&id);
                let _ = to.send(ToPage::End { id, error });
            }
        }
    }
    net.say(&ToNet::Gone { page: page_number });
    drop(to);
    outcome
}

/// The pages of a file, with each of its variants, and whether it takes long. None if it is none of ours.
fn pages(root: &Path, path: &str) -> Result<Vec<(String, bool)>, &'static str> {
    let text = String::from_utf8_lossy(&std::fs::read(root.join(path)).unwrap_or_default()).into_owned();
    let name = path.rsplit('/').next().unwrap_or("");
    let script = name.ends_with(".any.js") || name.ends_with(".window.js");
    if script {
        let metas: Vec<(&str, &str)> = text.lines().filter_map(|l| l.trim_start_matches("//").trim().strip_prefix("META:")?.trim().split_once('=')).collect();
        let global = metas.iter().find(|m| m.0 == "global").map(|m| m.1);
        if name.ends_with(".any.js") && global.is_some_and(|g| !g.split(',').any(|g| g.trim() == "window")) {
            return Err("for workers alone");
        }
        if text.contains("testdriver.js") {
            return Err("needs a driver");
        }
        let long = metas.contains(&("timeout", "long"));
        let base = format!("{}html", &path[..path.len() - 2]);
        let all: Vec<_> = metas.iter().filter(|m| m.0 == "variant").map(|m| (format!("{base}{}", m.1), long)).collect();
        return Ok(if all.is_empty() { vec![(base, long)] } else { all });
    }
    if !text.contains("testharness.js") || name.contains("-manual.") {
        return Ok(vec![]);
    }
    if text.contains("testdriver.js") {
        return Err("needs a driver");
    }
    if name.contains(".https.") {
        return Err("needs a certificate");
    }
    let meta = |what: &str| text.match_indices("<meta").filter_map(|(n, _)| {
        let tag = text[n..].split('>').next()?;
        let word = |name: &str| {
            let at = tag.find(&format!("{name}="))? + name.len() + 1;
            let rest = &tag[at..];
            let end = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
            Some(match end { Some(q) => rest[1..].split(q).next()?, None => rest.split([' ', '/']).next()? }.to_owned())
        };
        (word("name").as_deref() == Some(what)).then(|| word("content"))?
    }).collect::<Vec<_>>();
    let long = meta("timeout").iter().any(|t| t == "long");
    let all: Vec<_> = meta("variant").into_iter().map(|v| (format!("{path}{}", v.replace("&amp;", "&")), long)).collect();
    Ok(if all.is_empty() { vec![(path.to_owned(), long)] } else { all })
}
fn files(at: &Path, root: &Path, out: &mut Vec<String>) {
    if at.is_file() {
        out.extend(at.strip_prefix(root).ok().and_then(Path::to_str).map(str::to_owned));
        return;
    }
    let Ok(all) = std::fs::read_dir(at) else { return };
    let mut all: Vec<PathBuf> = all.flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
        if p.is_dir() {
            if !matches!(&*name, "support" | "reference" | "resources" | "tools" | "crashtests") {
                files(&p, root, out);
            }
        } else if name.ends_with(".any.js") || name.ends_with(".window.js") || matches!(name.rsplit('.').next(), Some("html" | "htm" | "xht" | "xhtml" | "svg")) {
            out.extend(p.strip_prefix(root).ok().and_then(Path::to_str).map(str::to_owned));
        }
    }
}

fn write(out: &Path, lines: &BTreeMap<String, String>) {
    let text: String = lines.values().map(String::as_str).collect();
    if let Err(e) = std::fs::write(out, text) {
        eprintln!("{}: {e}", out.display());
    }
}

/// All tests in some folders, without those whose path begins with a word after a minus sign. A line on each page goes
/// to OUT, with those on the tests in it that fail.
pub fn run(root: &Path, out: &Path, folders: &[&str]) {
    let start = Instant::now();
    let say = std::env::var_os("SAYS").is_some();
    if !say {
        std::panic::set_hook(Box::new(|_| {}));
    }
    let Ok(net) = Net::new() else { return eprintln!("there is no pipe") };
    let (mut work, mut skipped) = (Vec::new(), Vec::new());
    let (without, folders): (Vec<&str>, Vec<&str>) = folders.iter().partition(|f| f.starts_with('-'));
    for f in &folders {
        let mut all = Vec::new();
        files(&root.join(f), root, &mut all);
        all.retain(|p| !without.iter().any(|w| p.starts_with(&w[1..])));
        for p in all {
            match pages(root, &p) {
                Ok(own) => work.extend(own.into_iter().map(|(p, long)| ((*f).to_owned(), p, long))),
                Err(why) => skipped.push(((*f).to_owned(), p, why)),
            }
        }
    }
    let total = work.len();
    eprintln!("{total} pages, and {} that cannot run here", skipped.len());
    let work = Arc::new(Mutex::new(work.into_iter()));
    let (done, hear) = channel();
    for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().clamp(4, 10)) {
        let (work, net, done) = (work.clone(), net.clone(), done.clone());
        std::thread::spawn(move || loop {
            let Some((folder, path, long)) = lock(&work).next() else { return };
            let began = Instant::now();
            let own = run_one(&net, &path, if long { LONG } else { SHORT });
            if done.send((folder, path, own, began.elapsed())).is_err() {
                return;
            }
        });
    }
    drop(done);
    let mut lines: BTreeMap<String, String> = BTreeMap::new();
    // Pages, pages that are right in all, tests, and tests that pass.
    let mut table: BTreeMap<String, [u32; 5]> = BTreeMap::new();
    for (n, (folder, path, own, took)) in hear.into_iter().enumerate() {
        let good = own.tests.iter().filter(|t| t.0 == 0).count();
        // A test that says itself that what it needs is not asked for is neither.
        let count = own.tests.iter().filter(|t| t.0 != 4).count();
        let all = good == count && own.word.is_empty();
        let row = table.entry(folder).or_default();
        row[0] += 1;
        row[1] += u32::from(all);
        row[2] += count as u32;
        row[3] += good as u32;
        let mut text = format!("{}\t{path}\t{good}\t{count}\t{}\t{}\n", if all { "pass" } else { "FAIL" }, took.as_millis(), own.word.replace(['\n', '\t'], " "));
        if !all {
            for (s, name, m) in own.tests.iter().filter(|t| t.0 != 0 && t.0 != 4) {
                text += &format!("\t{}\t{}\t{}\n", ["", "fail", "timeout", "not run"].get(usize::from(*s)).unwrap_or(&"?"), name.replace(['\n', '\t'], " "), m.replace(['\n', '\t'], " "));
            }
            for c in own.console.iter().filter(|c| c.starts_with("error")) {
                text += &format!("\tconsole\t{}\n", c.replace(['\n', '\t'], " "));
            }
        }
        if say {
            print!("{text}");
        }
        lines.insert(path, text);
        if (n + 1) % 200 == 0 {
            eprintln!("{} of {total}, {:.0} s", n + 1, start.elapsed().as_secs_f32());
            write(out, &lines);
        }
    }
    for (folder, path, why) in skipped {
        table.entry(folder).or_default()[4] += 1;
        lines.insert(path.clone(), format!("not\t{path}\t\t\t\t{why}\n"));
    }
    write(out, &lines);
    println!("folder\tpages\tall right\ttests\tpass\tshare\tnot here");
    for (folder, [pages, right, tests, good, not]) in &table {
        println!("{folder}\t{pages}\t{right}\t{tests}\t{good}\t{:.1} %\t{not}", 100.0 * f64::from(*good) / f64::from((*tests).max(1)));
    }
}
