//! Pages that shall look like other pages: the reference tests of web-platform-tests. Each page is laid out as in the
//! browser, in a thread in place of a process, and drawn into memory. Two of them are the same when each pixel is, or
//! when what differs is inside what the test itself allows.

use breener::draw::{draw, Brush, Tools};
use breener::list::List;
use breener_dom::{a, Document, Kind};
use breener_page::scene::{Much, FromPage, Scene, ToPage, View};
use breener_wire::Bytes;
use libgfx::surface::{Format, Rect as Area, Surface};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, sync_channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const SIZE: (usize, usize) = (800, 600);
/// A name that no machine has.
const HOST: &str = "http://wpt.test";
const PATIENCE: Duration = Duration::from_secs(10);

/// What a page came to.
struct Rendered {
    scene: Scene,
    pictures: Vec<(u32, u32, u32, Vec<u8>)>,
    fonts: Vec<(u16, Vec<u8>)>,
}

struct Test {
    path: String,
    /// The pages that it is compared with, and whether it shall look like each.
    others: Vec<(String, bool)>,
    /// The least and most difference of a color, and the least and most pixels that may differ.
    fuzzy: Option<([u32; 2], [u32; 2])>,
}

/// A font as the window gives it, but for the pictures in the place of letters.
pub fn font(number: u16, much: &Much) -> Option<Bytes> {
    Some(much).filter(|m| !matches!(m, Much::Part { .. })).and_then(|m| breener::types::answer(number, m)).map(Bytes)
}
fn kind(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" | "htm" => "text/html",
        "xht" | "xhtml" => "application/xhtml+xml",
        "xml" => "text/xml",
        "css" => "text/css",
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ttf" | "otf" | "woff" | "woff2" => "font/ttf",
        _ => "text/plain",
    }
}
/// The file of an address, if the tests have it.
fn file(root: &Path, url: &str) -> Option<(String, Vec<u8>)> {
    let path = url.strip_prefix(HOST)?.split(['?', '#']).next()?.trim_start_matches('/');
    let mut plain = Vec::new();
    let mut rest = path.as_bytes();
    while let Some((&b, after)) = rest.split_first() {
        let code = after.get(..2).filter(|_| b == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        plain.push(code.unwrap_or(b));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    let path = &*String::from_utf8(plain).ok()?;
    if path.split('/').any(|p| p == "..") {
        return None;
    }
    std::fs::read(root.join(path)).ok().map(|b| (path.to_owned(), b))
}

/// A page of the tests. The error says how it went wrong.
fn render(root: &Path, path: &str) -> Result<Rendered, String> {
    let (to, from_us) = channel();
    let (say, hear) = channel();
    let page = std::thread::Builder::new().stack_size(128 << 20).spawn(move || {
        breener_page::run(from_us, Box::new(move |m| drop(say.send(m))));
    }).map_err(|e| e.to_string())?;
    let view = View { w: SIZE.0 as f32, h: SIZE.1 as f32, scale: 1.0, dark: false };
    let _ = to.send(ToPage::Open { url: format!("{HOST}/{path}"), view });
    let mut to = Some(to);
    let mut out = Rendered { scene: Scene { w: 0.0, h: 0.0, canvas: [255; 4], items: Vec::new(), links: Vec::new(), done: false, boxes: 0, nodes: 0 }, pictures: Vec::new(), fonts: Vec::new() };
    let end = Instant::now() + PATIENCE;
    loop {
        let m = match hear.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(m) => m,
            Err(RecvTimeoutError::Disconnected) => break,
            // The thread goes on. Nobody waits for it, and it ends with the process.
            Err(RecvTimeoutError::Timeout) => return Err("does not end".into()),
        };
        match m {
            FromPage::Fetch { id, url, .. } => {
                let Some(to) = &to else { continue };
                match file(root, &url) {
                    Some((path, bytes)) => {
                        // Some files have their type beside them.
                        let own = std::fs::read_to_string(root.join(format!("{path}.headers"))).ok();
                        let own = own.and_then(|h| h.lines().find_map(|l| l.split_once(':').filter(|l| l.0.eq_ignore_ascii_case("content-type")).map(|l| l.1.trim().to_owned())));
                        let _ = to.send(ToPage::Head { id, url, status: 200, kind: own.unwrap_or_else(|| kind(&path).into()) });
                        let _ = to.send(ToPage::Body { id, part: Bytes(bytes) });
                        let _ = to.send(ToPage::End { id, error: None });
                    }
                    None => drop(to.send(ToPage::End { id, error: Some("there is no such file".into()) })),
                }
            }
            FromPage::Font { number, much } => {
                if let Some(to) = &to {
                    let _ = to.send(ToPage::Font { number, bytes: font(number, &much) });
                }
            }
            FromPage::OwnFont { number, bytes } => out.fonts.push((number, bytes.0)),
            FromPage::Picture { id, w, h, pixels, .. } => {
                out.pictures.retain(|p| p.0 != id);
                out.pictures.push((id, w, h, pixels.0));
            }
            FromPage::Forget { id } => out.pictures.retain(|p| p.0 != id),
            FromPage::Scene { scene } => {
                if scene.done {
                    // It says all that is left, and ends.
                    to = None;
                }
                out.scene = scene;
            }
            FromPage::Still { done } => {
                if done {
                    to = None;
                }
                out.scene.done = done;
            }
            FromPage::Title { .. } | FromPage::ScrollTo { .. } | FromPage::Times { .. } | FromPage::Places { .. } => {}
        }
    }
    match page.join() {
        Ok(()) if out.scene.done => Ok(out),
        Ok(()) => Err("ends early".into()),
        Err(e) => Err(format!("panics: {}", e.downcast_ref::<String>().map(String::as_str).or(e.downcast_ref::<&str>().copied()).unwrap_or("?"))),
    }
}

/// Draws one page after the other.
struct Screen {
    surface: Surface,
    tools: Tools,
}
impl Screen {
    fn new() -> Self {
        Self { surface: Surface::new(SIZE.0, SIZE.1, Format::BGRX).unwrap_or_else(|e| panic!("no surface: {e:?}")), tools: Tools::default() }
    }
    fn show(&mut self, r: &Rendered) -> Vec<u8> {
        let mut brush = Brush::default();
        for (id, w, h, pixels) in &r.pictures {
            brush.picture(*id, *w, *h, pixels.to_vec());
        }
        for (number, bytes) in &r.fonts {
            brush.own_font(*number, bytes.clone());
        }
        let area = Area::new(0, 0, SIZE.0 as i32, SIZE.1 as i32);
        let tools = &mut self.tools;
        let list = List::of(r.scene.clone());
        self.surface.batch(|fb| draw(fb, tools, &mut brush, &list, area, 1.0, (0.0, 0.0), &HashMap::new(), &[]));
        let mut pixels = vec![0; SIZE.0 * SIZE.1 * 4];
        if let Err(e) = self.surface.read(&mut pixels, SIZE.0 * 4) {
            panic!("reading back: {e}");
        }
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        pixels
    }
}

/// How many pixels differ, and by how much at most.
fn compare(one: &[u8], other: &[u8]) -> (u32, u32) {
    if one == other {
        return (0, 0);
    }
    let (mut count, mut most) = (0, 0);
    for (p, q) in one.chunks_exact(4).zip(other.chunks_exact(4)).filter(|(p, q)| p != q) {
        count += 1;
        most = most.max((0..3).map(|n| u32::from(p[n].abs_diff(q[n]))).max().unwrap_or(0));
    }
    (count, most)
}

fn join(base: &str, href: &str) -> Option<String> {
    let base = breener_url_of(base)?;
    Some(base.join(href)?.bare().to_string().strip_prefix(HOST)?.trim_start_matches('/').to_owned())
}
fn breener_url_of(path: &str) -> Option<breener_url::Url> {
    breener_url::Url::parse(&format!("{HOST}/{path}"))
}

fn read(root: &Path, path: &str) -> Option<Document> {
    let bytes = std::fs::read(root.join(path)).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(if kind(path) == "application/xhtml+xml" { breener_html::xml::parse(&text).0 } else { breener_html::parse(&text) })
}
/// What a page needs that is not here. None for a page that stands by itself.
fn missing(doc: &Document) -> Option<&'static str> {
    for n in doc.all(doc.root()) {
        let Kind::Element(e) = doc.kind(n) else { continue };
        if e.name == a::SCRIPT || e.attrs.iter().any(|at| at.name.as_str().starts_with("on") && at.name.as_str().len() > 4) {
            return Some("scripts");
        }
        if doc.parent(n) == Some(doc.root()) && e.classes().any(|c| c.starts_with("reftest-wait")) {
            return Some("scripts");
        }
        if e.is(a::META) && e.attr(a::NAME) == Some("flags") {
            let flags = e.attr(a::CONTENT).unwrap_or("");
            if flags.split_whitespace().any(|f| matches!(f, "paged" | "interact" | "userstyle" | "history" | "animated" | "speech" | "nonHTML")) {
                return Some("paper, hands, or settings");
            }
        }
    }
    None
}

enum Found {
    Test(Test),
    /// A test that cannot run here, and why.
    Not(String, &'static str),
}
fn find(root: &Path, path: &str) -> Option<Found> {
    let doc = read(root, path)?;
    let mut t = Test { path: path.to_owned(), others: Vec::new(), fuzzy: None };
    for n in doc.all(doc.root()) {
        let Some(e) = doc.el(n) else { continue };
        if e.is(a::LINK) {
            let rel = e.attr(a::REL).unwrap_or("").trim().to_ascii_lowercase();
            if let (true, Some(u)) = (rel == "match" || rel == "mismatch", e.attr(a::HREF).and_then(|h| join(path, h.trim()))) {
                t.others.push((u, rel == "match"));
            }
        } else if e.is(a::META) && e.attr(a::NAME) == Some("fuzzy") {
            let text = e.attr(a::CONTENT).unwrap_or("");
            let text = text.rsplit_once(':').map_or(text, |p| p.1);
            let parts: Vec<[u32; 2]> = text.split(';').map(|p| {
                let p = p.trim().trim_start_matches("maxDifference=").trim_start_matches("totalPixels=");
                let (low, high) = p.split_once('-').unwrap_or((p, p));
                [low.trim().parse().unwrap_or(0), high.trim().parse().unwrap_or(0)]
            }).collect();
            if let [d, c] = parts[..] {
                t.fuzzy = Some((d, c));
            }
        }
    }
    if t.others.is_empty() {
        return None;
    }
    if path.contains("-print.") || path.contains("/print/") {
        return Some(Found::Not(t.path, "paper, hands, or settings"));
    }
    if let Some(why) = missing(&doc).or_else(|| t.others.iter().find_map(|o| missing(&read(root, &o.0)?))) {
        return Some(Found::Not(t.path, why));
    }
    Some(Found::Test(t))
}

fn files(folder: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(all) = std::fs::read_dir(folder) else { return };
    let mut all: Vec<PathBuf> = all.flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
        if p.is_dir() {
            if !matches!(&*name, "support" | "reference" | "resources" | "tools") {
                files(&p, root, out);
            }
        } else if matches!(name.rsplit('.').next(), Some("html" | "htm" | "xht" | "xhtml")) {
            out.extend(p.strip_prefix(root).ok().and_then(Path::to_str).map(str::to_owned));
        }
    }
}

type Shared = Arc<Result<Rendered, String>>;

pub fn run(root: &Path, out: &Path, folders: &[&str]) {
    std::panic::set_hook(Box::new(|_| {}));
    let start = Instant::now();
    let mut paths = Vec::new();
    folders.iter().for_each(|f| files(&root.join(f), root, &mut paths));
    let (mut tests, mut lines, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    for p in &paths {
        match find(root, p) {
            Some(Found::Test(t)) => tests.push(t),
            Some(Found::Not(path, why)) => skipped.push((path, why)),
            None => {}
        }
    }
    let total = tests.len();
    eprintln!("{total} tests, and {} that cannot run here, found in {:.0} s", skipped.len(), start.elapsed().as_secs_f32());
    let tests = Arc::new(Mutex::new(tests.into_iter()));
    // Many tests have the same reference.
    let known: Arc<Mutex<HashMap<String, Shared>>> = Arc::default();
    let (done, hear) = sync_channel::<(Test, Shared, Vec<Shared>)>(16);
    for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) {
        let (root, tests, known, done) = (root.to_owned(), tests.clone(), known.clone(), done.clone());
        std::thread::spawn(move || loop {
            let Some(t) = tests.lock().unwrap_or_else(PoisonError::into_inner).next() else { return };
            let own = Arc::new(render(&root, &t.path));
            let others = t.others.iter().map(|(path, _)| {
                if let Some(r) = known.lock().unwrap_or_else(PoisonError::into_inner).get(path) {
                    return r.clone();
                }
                let r = Arc::new(render(&root, path));
                let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
                if known.len() > 1000 {
                    known.clear();
                }
                known.insert(path.clone(), r.clone());
                r
            }).collect();
            if done.send((t, own, others)).is_err() {
                return;
            }
        });
    }
    drop(done);
    let mut screen = Screen::new();
    let mut table: BTreeMap<String, [u32; 3]> = BTreeMap::new();
    let folder = |p: &str| folders.iter().find(|f| p.starts_with(**f)).map_or("", |f| f).to_owned();
    for (t, own, others) in hear {
        let result = judge(&mut screen, &t, &own, &others);
        let row = table.entry(folder(&t.path)).or_default();
        row[usize::from(result.is_err())] += 1;
        lines.push(match result {
            Ok(()) => format!("pass\t{}", t.path),
            Err(why) => format!("FAIL\t{}\t{why}", t.path),
        });
        if lines.len() % 1000 == 0 {
            eprintln!("{} of {total}, {:.0} s", lines.len(), start.elapsed().as_secs_f32());
        }
    }
    for (p, why) in &skipped {
        table.entry(folder(p)).or_default()[2] += 1;
        lines.push(format!("not\t{p}\t{why}"));
    }
    lines.sort_by(|a, b| a.split('\t').nth(1).cmp(&b.split('\t').nth(1)));
    if let Err(e) = std::fs::write(out, lines.join("\n") + "\n") {
        eprintln!("{}: {e}", out.display());
    }
    for (name, [pass, fail, not]) in &table {
        println!("{name}: {pass} pass, {fail} fail, {not} not run");
    }
    println!("{:.0} s", start.elapsed().as_secs_f32());
}

fn judge(screen: &mut Screen, t: &Test, own: &Shared, others: &[Shared]) -> Result<(), String> {
    let own = screen.show((**own).as_ref().map_err(Clone::clone)?);
    let mut why = String::from("like none of them");
    let mut matched = None;
    for ((path, same), other) in t.others.iter().zip(others) {
        let other = screen.show((**other).as_ref().map_err(|e| format!("the reference {e}"))?);
        let (count, most) = compare(&own, &other);
        let is_same = count == 0 || t.fuzzy.is_some_and(|(d, c)| most <= d[1] && count <= c[1]);
        if *same {
            if is_same {
                matched = Some(true);
            } else {
                matched = matched.or(Some(false));
                why = format!("{count} pixels by {most}");
            }
        } else if is_same {
            return Err(format!("the same as {path}"));
        }
    }
    if matched == Some(false) { Err(why) } else { Ok(()) }
}

/// One test, with pictures.
pub fn pair(root: &Path, out: &str, path: &str) {
    let Some(Found::Test(t)) = find(root, path) else { return println!("{path} is no test that can run") };
    let mut screen = Screen::new();
    let mut save = |r: &Result<Rendered, String>, name: &str| match r {
        Ok(r) => {
            let pixels = screen.show(r);
            let image = libimg::png::Image { width: SIZE.0 as u32, height: SIZE.1 as u32, pixels };
            if let Some(png) = libimg_encode::encode(&image).ok() {
                let _ = std::fs::write(format!("{out}-{name}.png"), png);
            }
        }
        Err(e) => println!("{name}: {e}"),
    };
    let own = Arc::new(render(root, path));
    save(&own, "test");
    let others: Vec<Shared> = t.others.iter().map(|o| Arc::new(render(root, &o.0))).collect();
    others.iter().for_each(|o| save(o, "ref"));
    println!("{:?} {:?}", t.others, judge(&mut screen, &t, &own, &others));
}
