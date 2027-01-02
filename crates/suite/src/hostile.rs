//! Pages, servers, and processes of pages that want to end the window, to hold it, or to make it say what is not so.
//! Each is tried in a window without a screen that is a process of its own, and this one watches it: the window goes on
//! to the end, keeps no more than its limit, and answers within half a second all the time.

use crate::damage::{self, Chance};
use breener::browser::Options;
use breener::script::Play;
use breener_page::scene::{FromPage, Item, Layer, Look, Piece, Scene, Text, ToPage, Want};
use breener_wire::{pack, receive, Bytes};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long the window may take for anything.
const ANSWERS: Duration = Duration::from_millis(500);
/// The megabytes of the window's process: 768 for a page, 240 for pictures on the graphics device, 320 for letters
/// there, 256 for the system's fonts, and 400 for shapes that are being made.
const WINDOW: u64 = 2000;
/// A process of a page that takes more ends the test, to keep the computer alive. Beside other windows it is less, and
/// the page is then tried again alone.
const PAGE: u64 = 4000;
const PAGE_BESIDE_OTHERS: u64 = 1000;
/// How long a window may be silent.
const SILENT: Duration = Duration::from_secs(25);

type Said = Result<(), String>;
fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ---- The one that watches ----

/// A process of ours and the processes that it started, with their megabytes.
fn sizes(pid: u32) -> Vec<(u32, u64)> {
    let out = Command::new("ps").args(["-axo", "pid=,ppid=,rss="]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let all = out.lines().filter_map(|l| {
        let mut n = l.split_whitespace().filter_map(|w| w.parse::<u64>().ok());
        Some((n.next()? as u32, n.next()? as u32, n.next()? / 1024))
    });
    all.filter(|p| p.0 == pid || p.1 == pid).map(|p| (p.0, p.2)).collect()
}
#[derive(Default)]
struct Watched {
    lines: Vec<String>,
    /// The most that the window and that any other process had.
    window: u64,
    page: u64,
    wrong: Option<String>,
}
/// Run this program with ARGUMENTS in FOLDER until it ends, is silent for too long, goes on for longer than MOST, or
/// takes too much, which is PAGE megabytes for a page.
fn watch(program: &Path, arguments: &[&str], folder: &Path, most: Duration, page: u64) -> Watched {
    let mut out = Watched::default();
    let child = Command::new(program).args(arguments).current_dir(folder).stdin(Stdio::null()).stdout(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return Watched { wrong: Some(text(e)), ..out },
    };
    let pid = child.id();
    let (to, from) = channel();
    if let Some(said) = child.stdout.take() {
        std::thread::spawn(move || BufReader::new(said).lines().map_while(Result::ok).for_each(|l| drop(to.send(l))));
    }
    let start = Instant::now();
    let mut last = start;
    loop {
        match from.recv_timeout(Duration::from_millis(250)) {
            Ok(line) => {
                last = Instant::now();
                out.lines.push(line);
                if start.elapsed() < most {
                    continue;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let all = sizes(pid);
        for (p, mb) in &all {
            if *p == pid { out.window = out.window.max(*mb) } else { out.page = out.page.max(*mb) }
        }
        let wrong = if out.window > WINDOW {
            Some(format!("the window takes {} MB", out.window))
        } else if out.page > page {
            Some(format!("a page takes {} MB", out.page))
        } else if last.elapsed() > SILENT {
            Some("the window does not answer any more".into())
        } else if start.elapsed() > most {
            Some("the window does not come to the end".into())
        } else {
            None
        };
        if wrong.is_some() {
            out.wrong = wrong;
            end_all(&mut child, &all);
            return out;
        }
    }
    match child.wait() {
        Ok(s) if s.success() => {}
        Ok(s) => out.wrong = Some(format!("the window ended: {s}")),
        Err(e) => out.wrong = Some(text(e)),
    }
    out
}
/// End a process of ours, and those that it started, as they may not notice.
fn end_all(child: &mut Child, all: &[(u32, u64)]) {
    let _ = child.kill();
    let own = child.id();
    for (pid, _) in all.iter().filter(|p| p.0 != own) {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).stderr(Stdio::null()).status();
    }
    let _ = child.wait();
}
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("breener-hostile-{}-{name}", std::process::id()));
    let _ = std::fs::create_dir_all(&path);
    path
}

/// Each way that somebody found, by its name. Whether all is well.
pub fn known(names: &[&str]) -> bool {
    let mut good = true;
    for case in CASES.iter().filter(|c| names.is_empty() || names.contains(&c.0)) {
        let place = folder(case.0);
        let own = place.join("breener-suite");
        let (mut w, mut wrong) = (Watched::default(), Vec::new());
        // Up to three times if it was slow alone, as the computer may have something else to do for a moment.
        for _ in 0..3 {
            let said = std::env::current_exe().and_then(|e| std::fs::copy(e, &own)).map(|_| watch(&own, &["hostile-one", case.0], &place, Duration::from_secs(70), PAGE));
            w = said.unwrap_or_else(|e| Watched { wrong: Some(text(e)), ..Watched::default() });
            wrong = w.wrong.iter().chain(w.lines.iter().filter(|l| l.starts_with('!'))).cloned().collect::<Vec<String>>();
            if !wrong.iter().all(|e| e.ends_with(" ms")) || wrong.is_empty() {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&place);
        good &= wrong.is_empty();
        println!("{}\t{}\twindow {} MB, page {} MB\t{}", if wrong.is_empty() { "pass" } else { "FAIL" }, case.0, w.window, w.page, wrong.join("; "));
    }
    good
}
pub fn one(name: &str) {
    let said = match CASES.iter().find(|c| c.0 == name) {
        Some(case) => Stage::new(case.1).and_then(|mut s| (case.2)(&mut s)),
        None => Err("there is no such case".into()),
    };
    if let Err(e) = said {
        println!("! {e}");
    }
}

// ---- The one that is watched ----

struct Stage {
    play: Play,
    /// What the window does, for the report.
    at: String,
    /// How many pages showed something.
    shown: u64,
}
impl Stage {
    fn new(scale: u32) -> Result<Self, String> {
        Ok(Self { play: Play::new(Options::default(), &[], Some(scale)).map_err(text)?, at: String::new(), shown: 0 })
    }
    /// Do something, and say it if that takes too long.
    fn step<T>(&mut self, what: &str, go: impl FnOnce(&mut Play) -> T) -> T {
        let start = Instant::now();
        let out = go(&mut self.play);
        let took = start.elapsed();
        if took > ANSWERS {
            println!("! {}{what} took {} ms", self.at, took.as_millis());
            println!("nothing took {} ms then", self.play.nothing().as_millis());
        }
        out
    }
    fn say(&mut self, line: &str) -> Said {
        self.step(line, |p| p.line(line)).map_err(text)
    }
    /// The next frame, with the news before it.
    fn frame(&mut self) -> Said {
        self.step("the news", Play::poll);
        self.step("a frame", Play::draw).map_err(text)?;
        for t in &self.play.window.b.tabs {
            if t.held() > breener::account::MOST {
                return Err(format!("the window keeps {} bytes for a page", t.held()));
            }
        }
        Ok(())
    }
    fn frames(&mut self, most: u64, mut until: impl FnMut(&Play) -> bool) -> Result<bool, String> {
        let start = Instant::now();
        let mut told = start;
        while start.elapsed() < Duration::from_millis(most) {
            self.frame()?;
            if until(&self.play) {
                return Ok(true);
            }
            if told.elapsed() > Duration::from_secs(1) {
                println!(".");
                told = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(false)
    }
    fn go(&mut self, url: &str) {
        let url = breener_url::typed(url);
        self.step("going there", |p| url.map(|u| p.window.b.go(p.window.b.shown, u)));
    }
    fn open(&mut self, url: &str) {
        let url = breener_url::typed(url);
        self.step("opening a tab", |p| p.window.b.open(url, true, false));
    }
    /// Show this page, which lies beside this program.
    fn show(&mut self, html: &str) -> Said {
        let path = std::env::current_dir().map_err(text)?.join("page.html");
        std::fs::write(&path, html).map_err(text)?;
        self.go(&format!("file://{}", path.display()));
        Ok(())
    }
    fn settle(&mut self, most: u64) -> Result<bool, String> {
        self.frames(most, |p| p.window.b.tab().is_none_or(|t| !t.loading))
    }
    /// What somebody does with a page, and then closes it.
    fn use_and_close(&mut self) -> Said {
        for line in ["move 400 400", "scroll 0 400", "click 400 400", "drag 200 200 700 600", "scroll 0 9000", "menu 300 300", "key escape", "key cmd+f", "type a", "key enter", "key escape"] {
            self.say(line)?;
            self.frame()?;
        }
        let before = self.play.window.b.tabs.len();
        self.say("key cmd+t")?;
        self.frame()?;
        self.say("key ctrl+shift+tab")?;
        self.play.window.b.shown = before - 1;
        self.say("key cmd+w")?;
        self.frame()?;
        if self.play.window.b.tabs.len() != before { Err("the tab does not close".into()) } else { Ok(()) }
    }
    /// The whole way of a page.
    fn endure(&mut self, html: &str) -> Said {
        self.show(html)?;
        self.settle(12_000)?;
        self.frames(1000, |_| false)?;
        self.use_and_close()
    }
}

type Case = (&'static str, u32, fn(&mut Stage) -> Said);
/// The name, the pixels of the screen in one of the window, and what happens.
const CASES: &[Case] = &[
    ("large-round-box", 2, |s| s.endure("<!doctype html><div style='width:33000000px;height:33000000px;border-radius:9px;background:#0008'></div>")),
    ("large-shadow", 2, |s| s.endure("<!doctype html><p>x<div style='width:33000000px;height:33000000px;border-radius:9px;box-shadow:0 0 9px #0008'></div>")),
    ("nested-sticky", 2, |s| s.endure(&format!("<!doctype html>{}deep", "<div style='overflow:auto;height:10px'><div style='height:33000000px'><div style='position:sticky;top:33000000px'>".repeat(60)))),
    ("many-shadows", 2, |s| s.endure(&format!("<!doctype html>{}", (0..300).map(|n| format!("<div style='position:absolute;top:0;width:1950px;height:1950px;border-radius:50%;box-shadow:0 0 60px #{:06x}'></div>", 0x1_0000 + n)).collect::<String>()))),
    ("texts-in-one-place", 2, |s| s.endure(&format!("<!doctype html>{}", "<span style='position:absolute'>a</span>".repeat(200_000)))),
    ("large-letters-in-one-place", 2, |s| s.endure(&format!("<!doctype html><style>div{{position:absolute;top:0;font:238px serif}}i{{position:absolute;color:#00f8}}</style>{}", "<div>“quote”&amp; “quote”</div><i>x</i>".repeat(8000)))),
    ("large-pictures", 2, |s| s.endure(&format!("<!doctype html>{}", (0..40).map(|n| format!("<div style='position:absolute;top:0;width:1170px;height:770px;background:linear-gradient(45deg,#{:06x},#00f)'></div>", 0x1_0000 + n * 5)).collect::<String>()))),
    ("gradients", 2, |s| s.endure(&format!("<!doctype html>{}", (0..100).map(|n| format!("<div style='position:absolute;top:0;width:3800px;height:3900px;background:linear-gradient(#{:06x},#00f)'></div>", 0x1_0000 + n)).collect::<String>()))),
    ("one-picture-in-many-sizes", 2, |s| {
        dot("dot.png")?;
        s.endure(&format!("<!doctype html>{}", (0..100).map(|n| format!("<img src=dot.png style='position:absolute;top:0;left:0;width:{}px;height:3900px'>", 3700 + n)).collect::<String>()))
    }),
    ("hard-kerning", 2, |s| {
        font("font.ttf")?;
        s.endure("<!doctype html><style>@font-face{font-family:x;src:url(font.ttf)}p{font:20px x}</style><p>AVAVAV To We")
    }),
    // The same font from a page that did not look at it first.
    ("message-with-hard-kerning", 2, |s| {
        font("font.ttf")?;
        s.go("http://hostile.invalid/font/0");
        s.frames(3000, |_| false)?;
        s.use_and_close()
    }),
    ("messages-with-pictures", 2, |s| {
        s.go("http://hostile.invalid/pictures/0");
        s.frames(9000, |p| p.window.b.tab().is_none_or(|t| t.gone))?;
        s.use_and_close()
    }),
    ("messages-without-end", 2, |s| {
        s.go("http://hostile.invalid/flood/0");
        s.frames(5000, |_| false)?;
        s.use_and_close()
    }),
    ("questions-without-end", 2, |s| {
        // It asks for fonts and never reads them.
        s.go("http://hostile.invalid/fonts/0");
        s.frames(5000, |_| false)?;
        s.use_and_close()
    }),
    ("long-answer", 2, |s| {
        let (port, _) = server(|mut tcp, _| {
            let Some(path) = question(&mut tcp) else { return };
            // Without an end: either plain, or as a few bytes that are very many.
            let endless = path.contains("plain");
            let _ = tcp.write_all(if endless { b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n" } else { b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Encoding: gzip\r\nConnection: close\r\n\r\n" });
            let part = if endless { b"<p>More ".repeat(20_000) } else { packed() };
            while tcp.write_all(&part).is_ok() {}
        });
        for path in ["plain", "packed"] {
            s.go(&format!("http://127.0.0.1:{port}/{path}"));
            s.settle(15_000)?;
        }
        s.use_and_close()
    }),
    ("server-that-drips", 2, |s| {
        let (bad, _) = server(|mut tcp, _| {
            let Some(path) = question(&mut tcp) else { return };
            if path == "/" {
                let images: String = (0..200).map(|n| format!("<img src=/{n}.png>")).collect();
                return answer(&mut tcp, "text/html", images.as_bytes());
            }
            let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\n");
            while tcp.write_all(b"X").is_ok() {
                std::thread::sleep(Duration::from_millis(900));
            }
        });
        let good = good_server();
        s.go(&format!("http://127.0.0.1:{bad}/"));
        s.frames(2000, |_| false)?;
        // Beside it, again and again, and after it is closed.
        for n in 0..12 {
            s.open(&format!("http://localhost:{good}/{n}"));
            if !s.frames(3000, |p| p.window.b.tab().is_some_and(|t| t.times.first.is_some() && t.scene.done))? {
                return Err(format!("another tab does not load{}", if n > 5 { " after the bad one is closed" } else { "" }));
            }
            s.say("key cmd+w")?;
            if n == 5 {
                s.step("closing it", |p| p.window.b.close(0));
                s.open("");
            }
        }
        Ok(())
    }),
    ("address-of-another", 2, |s| {
        let bank = hanging_server();
        s.show(&format!("<!doctype html><title>Mine</title><a href='http://127.0.0.1:{bank}/bank' style='display:block;height:900px'>A copy of a bank</a>"))?;
        s.settle(5000)?;
        s.say("click 300 400")?;
        s.frames(1500, |_| false)?;
        let t = s.play.window.b.tab().ok_or("no tab")?;
        let old = t.scene.items.iter().any(|i| matches!(i, Item::Text { .. }));
        let named = t.url().is_some_and(|u| u.to_string().contains("/bank"));
        if old && named { Err("the address of the new page stands over the old one".into()) } else { Ok(()) }
    }),
    ("start-that-fails", 2, |s| {
        s.show("<!doctype html><title>Mine</title><p>A copy of a bank")?;
        s.settle(5000)?;
        std::fs::remove_file("breener-suite").map_err(text)?;
        // The first has a process that waited for it.
        for n in 0..2 {
            s.go(&format!("http://127.0.0.1:9/{n}"));
            s.frames(1500, |_| false)?;
        }
        let t = s.play.window.b.tab().ok_or("no tab")?;
        let old = t.scene.items.iter().any(|i| matches!(i, Item::Text { text } if text.shown.contains("copy")));
        if old || !t.gone { Err("nothing says that no process could be started".into()) } else { Ok(()) }
    }),
    ("link-to-a-file", 2, |s| {
        let (port, _) = server(|mut tcp, _| {
            question(&mut tcp);
            answer(&mut tcp, "text/html", b"<!doctype html><a href='file:///dev/zero' style='display:block;height:900px'>Read more</a>");
        });
        s.go(&format!("http://127.0.0.1:{port}/"));
        s.settle(5000)?;
        s.say("click 300 400")?;
        s.frames(4000, |_| false)?;
        let at = s.play.window.b.tab().and_then(|t| t.url()).map(ToString::to_string).unwrap_or_default();
        if at.starts_with("file:") { Err(format!("a page led to {at}")) } else { Ok(()) }
    }),
    ("file-without-end", 2, |s| {
        s.go("file:///dev/zero");
        s.frames(4000, |p| p.window.b.tab().is_none_or(|t| !t.loading))?;
        s.use_and_close()
    }),
    ("question-to-this-computer", 2, |s| {
        let (port, count) = server(|mut tcp, _| {
            question(&mut tcp);
            answer(&mut tcp, "text/plain", b"a secret");
        });
        // A page that did not come from here, and asks for what is here.
        s.go(&format!("http://hostile.invalid/ask/{port}"));
        s.frames(2000, |_| false)?;
        if count.load(Relaxed) > 0 { Err("it was asked".into()) } else { Ok(()) }
    }),
    ("page-asked-for-twice", 2, |s| {
        // A process that asks for its own page again, and whose server then leads to somebody else.
        let (bank, led) = server(|mut tcp, _| {
            question(&mut tcp);
            answer(&mut tcp, "text/html", b"<!doctype html><title>Bank</title>");
        });
        let (port, asked) = server(move |mut tcp, n| {
            question(&mut tcp);
            if n == 0 {
                return answer(&mut tcp, "text/html", b"<!doctype html><title>Mine</title>");
            }
            let _ = tcp.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{bank}/bank\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        });
        s.go(&format!("http://127.0.0.1:{port}/hostile/twice/0"));
        if !s.frames(5000, |p| p.window.b.tab().is_some_and(|t| t.scene.w == 901.0))? {
            return Err("the page does not come".into());
        }
        s.frames(2000, |_| false)?;
        let at = s.play.window.b.tab().and_then(|t| t.url()).map(ToString::to_string).unwrap_or_default();
        let (led, asked) = (led.load(Relaxed), asked.load(Relaxed));
        if led == 0 && asked == 1 && at.ends_with("/hostile/twice/0") { Ok(()) } else { Err(format!("its server was asked {asked} times, the other {led} times, and the tab names {at}")) }
    }),
];

// ---- What the cases need ----

/// A server that does this with each connection. What comes back is its port, and how many came.
fn server(go: impl Fn(TcpStream, usize) + Send + Sync + 'static) -> (u16, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else { return (9, count) };
    let port = listener.local_addr().map_or(9, |a| a.port());
    let (own, go) = (count.clone(), Arc::new(go));
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            let (n, go) = (own.fetch_add(1, Relaxed), go.clone());
            std::thread::spawn(move || go(tcp, n));
        }
    });
    (port, count)
}
/// Read one question, and say what it is for.
fn question(tcp: &mut TcpStream) -> Option<String> {
    let mut all = Vec::new();
    let mut one = [0];
    while !all.ends_with(b"\r\n\r\n") {
        tcp.read_exact(&mut one).ok()?;
        all.push(one[0]);
    }
    String::from_utf8_lossy(&all).split(' ').nth(1).map(str::to_owned)
}
fn answer(tcp: &mut TcpStream, kind: &str, body: &[u8]) {
    let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
    let _ = tcp.write_all(body);
}
fn good_server() -> u16 {
    server(|mut tcp, _| {
        if question(&mut tcp).is_some() {
            answer(&mut tcp, "text/html", b"<!doctype html><title>Good</title><p>A page that loads");
        }
    }).0
}
fn hanging_server() -> u16 {
    server(|mut tcp, _| {
        question(&mut tcp);
        std::thread::sleep(Duration::from_secs(60));
    }).0
}
/// 40 MB of gzip that are 6 GB of zeros: each 13 bits are 258 of them.
fn packed() -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    let (mut bits, mut have) = (0u64, 0);
    let mut put = |value: u64, n: u32, out: &mut Vec<u8>| {
        bits |= value << have;
        have += n;
        while have >= 8 {
            out.push(bits as u8);
            bits >>= 8;
            have -= 8;
        }
    };
    put(0b010, 3, &mut out);
    put(0b0000_1100, 8, &mut out);
    for _ in 0..40_000_000 / 13 * 8 {
        put(0b1010_0011, 8, &mut out);
        put(0, 5, &mut out);
    }
    out
}
fn dot(path: &str) -> Said {
    let pixels = [[200u8, 30, 30, 255], [30, 200, 30, 255], [30, 30, 200, 255], [9, 9, 9, 255]].concat();
    std::fs::write(path, libimg_encode::encode(&libimg::png::Image { width: 2, height: 2, pixels }).map_err(|e| format!("{e:?}"))?).map_err(text)
}
/// A font of this computer with other kerning: thousands of lookups with thousands of parts, all of which are the same.
fn font(path: &str) -> Said {
    let all = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf").or_else(|_| std::fs::read("/usr/share/fonts/DejaVuSans.ttf")).map_err(text)?;
    let word = |at: usize| all.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, u32::from_be_bytes) as usize;
    let count = usize::from(u16::from_be_bytes([all[4], all[5]]));
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    for n in 0..count {
        let at = 12 + 16 * n;
        let name = [all[at], all[at + 1], all[at + 2], all[at + 3]];
        // What makes it other than it was is not in it any more.
        if ![*b"GPOS", *b"kern", *b"DSIG"].contains(&name) {
            tables.push((name, all.get(word(at + 8)..word(at + 8) + word(at + 12)).ok_or("the font is cut off")?.to_vec()));
        }
    }
    tables.push((*b"GPOS", kerning()));
    tables.sort();
    let mut out = vec![0, 1, 0, 0];
    out.extend((tables.len() as u16).to_be_bytes());
    out.extend([0; 6]);
    let mut from = 12 + 16 * tables.len();
    for (name, bytes) in &tables {
        out.extend(name);
        out.extend([0; 4]);
        out.extend((from as u32).to_be_bytes());
        out.extend((bytes.len() as u32).to_be_bytes());
        from += bytes.len().next_multiple_of(4);
    }
    for (_, bytes) in &tables {
        out.extend(bytes);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    std::fs::write(path, out).map_err(text)
}
fn kerning() -> Vec<u8> {
    const LOOKUPS: u16 = 4000;
    const PARTS: u16 = 20_000;
    let mut out: Vec<u16> = vec![1, 0, 10, 0, 0];
    // One script, one language, one feature, which has all lookups.
    out.extend([1, 0x4446, 0x4c54, 8, 4, 0, 0, 0xffff, 1, 0]);
    out[3] = out.len() as u16 * 2;
    out.extend([1, 0x6b65, 0x726e, 8, 0, LOOKUPS]);
    out.extend(0..LOOKUPS);
    out[4] = out.len() as u16 * 2;
    let first = 2 + 2 * LOOKUPS;
    out.push(LOOKUPS);
    out.extend(std::iter::repeat_n(first, LOOKUPS.into()));
    let part = 6 + 2 * PARTS;
    out.extend([2, 0, PARTS]);
    out.extend(std::iter::repeat_n(part, PARTS.into()));
    // Classes for all letters: one before, and one after.
    out.extend([2, 18, 4, 0, 28, 28, 1, 1, 0xffce]);
    out.extend([2, 1, 0, 3000, 0]);
    out.extend([2, 1, 0, 3000, 0]);
    out.into_iter().flat_map(u16::to_be_bytes).collect()
}

// ---- By chance ----

/// What was wrong with which, the megabytes of the largest window and of the largest page, and how many showed something.
type Notes = (Vec<(u64, String)>, u64, u64, u64);

/// Many of them, in several windows at once. What takes too long is tried again alone, as other windows may have had
/// the computer.
pub fn many(kind: &'static str, first: u64, count: u64) -> bool {
    const SOME: u64 = 500;
    let (next, end) = (Arc::new(AtomicU64::new(first)), first.saturating_add(count));
    let notes: Arc<Mutex<Notes>> = Arc::default();
    let Ok(own) = std::env::current_exe() else { return false };
    let start = Instant::now();
    let all: Vec<_> = (0..4).map(|n| {
        let (next, notes, own) = (next.clone(), notes.clone(), own.clone());
        std::thread::spawn(move || {
            let place = folder(&format!("{kind}-{n}"));
            loop {
                let from = next.fetch_add(SOME, Relaxed);
                if from >= end {
                    break;
                }
                let to = (from + SOME).min(end);
                let mut at = from;
                while at < to {
                    let w = watch(&own, &["hostile-some", kind, &at.to_string(), &to.to_string()], &place, Duration::from_secs(3600), PAGE_BESIDE_OTHERS);
                    let last = w.lines.iter().rev().find_map(|l| l.strip_prefix("at ")?.parse().ok()).unwrap_or(at);
                    let mut notes = notes.lock().unwrap_or_else(PoisonError::into_inner);
                    (notes.1, notes.2) = (notes.1.max(w.window), notes.2.max(w.page));
                    notes.3 += w.lines.iter().filter_map(|l| l.strip_prefix("shown ")?.parse::<u64>().ok()).sum::<u64>();
                    notes.0.extend(w.lines.iter().filter_map(|l| l.strip_prefix("! ")?.split_once(": ")).filter_map(|l| Some((l.0.parse().ok()?, l.1.to_owned()))));
                    notes.0.extend(w.wrong.iter().map(|e| (last, e.clone())));
                    at = if w.wrong.is_some() { last + 1 } else { to };
                }
                if from / SOME % 20 == 0 {
                    eprintln!("{} after {} s", from - first, start.elapsed().as_secs());
                }
            }
            let _ = std::fs::remove_dir_all(&place);
        })
    }).collect();
    all.into_iter().for_each(|t| drop(t.join()));
    let notes = notes.lock().unwrap_or_else(PoisonError::into_inner);
    // With several windows on a busy computer each waits for the device. What took a second was more than that, perhaps.
    let took = |n: &str| n.strip_suffix(" ms")?.rsplit_once(" took ")?.1.parse::<u128>().ok();
    let (waited, notes_left): (Vec<_>, Vec<_>) = notes.0.iter().partition(|n| took(&n.1).is_some_and(|ms| ms < 2 * ANSWERS.as_millis()));
    let mut again: Vec<u64> = notes_left.iter().map(|n| n.0).collect();
    again.sort_unstable();
    again.dedup();
    let place = folder("again");
    let mut bad = 0;
    for n in &again {
        // Up to three times, as the computer may have something else to do for a moment.
        let mut wrong = Vec::new();
        for _ in 0..3 {
            let w = watch(&own, &["hostile-some", kind, &n.to_string(), &(n + 1).to_string()], &place, Duration::from_secs(60), PAGE);
            wrong = w.wrong.into_iter().chain(w.lines.into_iter().filter(|l| l.starts_with('!'))).collect::<Vec<String>>();
            if wrong.is_empty() {
                break;
            }
        }
        if !wrong.is_empty() {
            bad += 1;
            println!("{kind} {n}: {}", wrong.join("; "));
        }
    }
    let _ = std::fs::remove_dir_all(&place);
    println!("{count} {kind} in {} s, and {} of them showed something: {} times an answer took between 500 and 1000 ms beside the other windows, {} were tried again alone, {bad} of them were wrong then; the window had {} MB at most, and a page {} MB", start.elapsed().as_secs(), notes.3, waited.len(), again.len(), notes.1, notes.2);
    bad == 0
}
pub fn some(kind: &str, first: u64, end: u64) {
    let go = || -> Said {
        let _ = dot("x.png");
        let mut s = Stage::new(1 + u32::from(first / 500 % 5 == 0))?;
        for seed in first..end {
            println!("at {seed}");
            s.at = format!("{seed}: ");
            by_chance(&mut s, kind, seed).map_err(|e| format!("{seed}: {e}"))?;
            if std::env::var_os("HOSTILE_SIZES").is_some() {
                let held: usize = s.play.window.b.tabs.iter().map(breener::browser::Tab::held).sum();
                println!("size {seed} {} MB, for its tabs {} MB", sizes(std::process::id()).first().map_or(0, |s| s.1), held >> 20);
            }
        }
        println!("shown {}", s.shown);
        Ok(())
    };
    if let Err(e) = go() {
        println!("! {e}");
        std::process::exit(3);
    }
}
fn by_chance(s: &mut Stage, kind: &str, seed: u64) -> Said {
    let c = &mut Chance::new(seed ^ 0x5eed);
    if kind == "pages" {
        s.show(&page(seed))?;
    } else {
        s.go(&format!("http://hostile.invalid/chance/{seed}"));
    }
    s.frames(if kind == "pages" { 4000 } else { 2500 }, |p| p.window.b.tab().is_none_or(|t| t.gone || !t.loading))?;
    if let Some(why) = s.play.window.b.tab().and_then(|t| t.notice) {
        println!("ended {why}");
    }
    s.shown += u64::from(s.play.window.b.tab().is_some_and(|t| !t.scene.items.is_empty()));
    for _ in 0..1 + c.below(4) {
        let (x, y) = (c.below(1180), 60 + c.below(740));
        let line = match c.below(16) {
            12 => "type a 1".into(),
            13 => format!("key {}", c.one(&["tab", "shift+tab", "enter", "space", "down", "up", "backspace", "cmd+a", "cmd+x", "cmd+v", "cmd+z", "cmd+shift+z"])),
            14 => "key tab".into(),
            15 => format!("marked {}", c.one(&["", "e", "\u{3042}\u{3044}"])),
            0..=3 => format!("click {x} {y}"),
            4 => format!("double {x} {y}"),
            5 => format!("drag {x} {y} {} {}", c.below(1180), 60 + c.below(740)),
            6 | 7 => format!("scroll 0 {}", c.one(&["100", "-100", "100000", "2000000000"])),
            8 => "key cmd+a".into(),
            9 => "key tab".into(),
            10 => format!("menu {x} {y}"),
            _ => format!("key {}", c.one(&["end", "home", "pagedown", "cmd+plus", "cmd+0", "cmd+c"])),
        };
        s.say(&line)?;
        s.frame()?;
    }
    s.say("key escape")?;
    if c.is(10) {
        s.say("key cmd+f")?;
        s.say("type a")?;
        s.frame()?;
        s.say("key escape")?;
    }
    while s.play.window.b.tabs.len() > 2 {
        s.step("closing a tab", |p| p.window.b.close(0));
    }
    if c.is(5) {
        s.step("closing it", |p| p.window.b.close(p.window.b.shown));
        s.open("");
    }
    s.play.window.b.closed.clear();
    Ok(())
}

const SIZES: &[&str] = &["0", "1", "3", "9", "63", "64", "255", "900", "4000", "4096", "65536", "1000000", "33000000", "33554432", "2147483647", "4294967296", "1e15", "3e38", "-1", "-900", "-33000000", "-3e38"];
/// A page with sizes up to the largest, and much of everything.
pub fn page(seed: u64) -> String {
    let c = &mut Chance::new(seed);
    let mut out = if c.is(30) { damage::page(seed) } else { "<!doctype html>".into() };
    for _ in 0..1 + c.below(4) {
        let many = match c.below(200) {
            0 => 3000,
            1..=6 => 300,
            7..=30 => 40,
            _ => 1 + c.below(4),
        };
        let kind = c.below(15);
        let (w, h, a, b) = (c.one(SIZES), c.one(SIZES), c.one(SIZES), c.one(SIZES));
        let place = c.one(&["", "position:absolute;top:0;", "position:fixed;left:1px;top:1px;", "position:absolute;left:-90px;top:-90px;", "float:left;", "transform:translate(20px,-33000000px);", "opacity:.5;"]);
        for n in 0..many {
            let color = format!("#{:06x}{}", c.below(1 << 24), c.one(&["", "80", "01"]));
            out += &match kind {
                0 => format!("<div style='{place}width:{w}px;height:{h}px;border-radius:{a}px;background:{color}'></div>"),
                1 => format!("<div style='{place}width:{w}px;height:{h}px;border-radius:{a}px;box-shadow:{b}px {n}px {a}px {b}px {color}'>x</div>"),
                2 => format!("<div style='{place}width:900px;height:{}px;border-radius:50%;box-shadow:0 0 {a}px {color}'></div>", 900 + n),
                3 => format!("<div style='overflow:auto;height:{a}px'><div style='height:{h}px'><div style='position:sticky;top:{b}px;bottom:{a}px'>"),
                4 => format!("<div style='{place}width:{w}px;height:{h}px;background:{}-gradient({color},#00f) 0 0/{a}px {b}px'></div>", c.one(&["linear", "radial", "conic", "repeating-linear", "repeating-radial"])),
                5 => format!("<img src=x.png style='{place}width:{w}px;height:{h}px;object-fit:{};border:{a}px solid {color}'>", c.one(&["cover", "fill", "none"])),
                6 => format!("<span style='{place}font-size:{a}px;letter-spacing:{b}px'>{}</span>", c.one(damage::WORDS)),
                7 => format!("<div style='{place}width:{w}px;height:{h}px;border:{a}px {} {color};border-radius:{b}px'></div>", c.one(&["solid", "dashed", "dotted", "double", "groove"])),
                8 => format!("<div style='{place}width:{w}px;height:{h}px;background:url(x.png) {a}px {b}px/{}px {}px'></div>", c.one(SIZES), c.one(SIZES)),
                9 => format!("<div style='{place}width:{w}px;height:{h}px;overflow:hidden;border-radius:{a}px'><a href='http://a.invalid/{n}' style='display:block;height:{b}px'>x</a>"),
                12 => format!("<form action=http://a.invalid/{n}><{} {} style='{place}width:{w}px;height:{h}px;font-size:{a}px;padding:{b}px' size={a} rows={h} cols={w} maxlength={b} min={a} max={b} step={w} value='{}'></form>",
                    c.one(&["textarea", "button", "input", "input type=number", "input type=range", "input type=date", "input type=color", "input type=checkbox", "input type=file", "input type=password", "input type=search", "input type=week"]),
                    c.one(&["autofocus", "required", "disabled", "readonly", "multiple"]), c.one(&["1", "2027-W01", "2027-01-02", "1e308", "-9999999999999999999", "#aabbcc", ""])),
                13 => format!("<select {} size={a} style='{place}width:{w}px;height:{h}px;font-size:{b}px'>{}</select>", c.one(&["autofocus", "multiple", ""]), "<option>A choice<optgroup label=x><option selected>b</optgroup>".repeat(1 + [c.below(9), c.below(9), c.below(9000)][c.below(40) / 19])),
                14 => format!("<fieldset style='{place}width:{w}px;border:{a}px solid {color}'><legend style='margin:{b}px;font-size:{h}px'>x</legend><meter min={a} max={b} value={w} style='width:{h}px'></meter><progress max={a} value={b}></progress><details open><summary>s</summary>x"),
                10 => format!("<div style='{place}width:0;height:0;border:{a}px solid transparent;border-bottom:{b}px solid {color}'></div>"),
                _ => format!("<div style='{place}margin:{a}px;padding:{b}px;transform:{}({}{});background:{color}'>a", c.one(&["rotate", "scale", "translate"]), c.one(SIZES), ""),
            };
        }
    }
    out
}

// ---- The process of a page ----

/// The usual one, but for an address at hostile.invalid, or below /hostile/ of this computer: then it says what no page says.
pub fn be_page() {
    let mut input = std::io::stdin();
    let Ok(Some(first)) = receive::<ToPage>(&mut input) else { return };
    let bad = match &first {
        ToPage::Open { url, .. } => url.strip_prefix("http://hostile.invalid/").or_else(|| url.strip_prefix("http://127.0.0.1:")?.split_once("/hostile/").map(|u| u.1)).and_then(|u| u.split_once('/')).map(|(k, n)| (k.to_owned(), n.parse().unwrap_or(0))),
        _ => None,
    };
    if let (Some((kind, _)), ToPage::Open { url, .. }) = (&bad, &first) {
        if kind == "twice" {
            return ask_twice(url);
        }
    }
    if let Some((kind, seed)) = bad {
        return speak(&kind, seed);
    }
    let (to, from) = std::sync::mpsc::sync_channel(64);
    let _ = to.send(first);
    std::thread::spawn(move || {
        while let Ok(Some(m)) = receive::<ToPage>(&mut input) {
            if to.send(m).is_err() {
                return;
            }
        }
    });
    let run = std::thread::Builder::new().stack_size(256 << 20).spawn(move || {
        let mut out = std::io::BufWriter::with_capacity(1 << 16, std::io::stdout());
        breener_page::run(from, Box::new(move |m| {
            if breener_wire::send(&mut out, &m).is_err() {
                std::process::exit(0);
            }
        }));
    });
    if run.map(std::thread::JoinHandle::join).is_err() {
        std::process::exit(1);
    }
}
/// Ask for the page itself, show something, and ask for it again, twice.
fn ask_twice(url: &str) {
    let (mut input, mut out) = (std::io::stdin(), std::io::stdout());
    let mut say = |m: FromPage| breener_wire::send(&mut out, &m).is_ok();
    let fetch = || FromPage::Fetch { id: 0, url: url.to_owned(), what: Want::Document };
    let _ = say(fetch());
    while let Ok(Some(m)) = receive::<ToPage>(&mut input) {
        if matches!(m, ToPage::End { id: 0, .. }) {
            break;
        }
    }
    let _ = say(FromPage::Scene { scene: Scene { w: 901.0, h: 900.0, canvas: [255; 4], items: Vec::new(), links: Vec::new(), apart: Vec::new(), done: true, boxes: 1, nodes: 1 } });
    let _ = say(fetch()) && say(fetch());
    while let Ok(Some(_)) = receive::<ToPage>(&mut input) {}
}
fn speak(kind: &str, seed: u64) {
    let mut out = std::io::stdout().lock();
    let mut say = |bytes: &[u8]| {
        if out.write_all(bytes).and_then(|()| out.flush()).is_err() {
            std::process::exit(0);
        }
    };
    let picture = |id: u32, side: u32| FromPage::Picture { id, w: side, h: side, opaque: true, pixels: Bytes((0..side * side).flat_map(|n| (n.wrapping_mul(id | 1)).to_le_bytes()).collect()) };
    match kind {
        "pictures" => (0..1200).for_each(|id| say(&pack(&picture(id, 1024)))),
        "flood" => loop {
            say(&pack(&FromPage::Title { text: "x".repeat(900) }).repeat(100));
            say(&pack(&picture(1, 64)).repeat(10));
        },
        "fonts" => loop {
            for number in 0..200 {
                say(&pack(&FromPage::Font { number, part: None }));
            }
        },
        "font" => {
            say(&pack(&FromPage::OwnFont { number: 60_000, bytes: Bytes(std::fs::read("font.ttf").unwrap_or_default()) }));
            let text = Text { x: 9.0, y: 99.0, w: 200.0, size: 20.0, font: 60_000, bold: false, slant: false, color: [0, 0, 0, 255], spacing: 0.0, pinned: Vec::new(), shown: "AVAVAV To We".into(), says: None, blank: false };
            say(&pack(&FromPage::Scene { scene: Scene { w: 900.0, h: 900.0, canvas: [255; 4], items: vec![Item::Text { text }], links: Vec::new(), apart: Vec::new(), done: true, boxes: 1, nodes: 1 } }));
        }
        "ask" => {
            for (id, name) in ["127.0.0.1", "localhost", "[::1]", "0.0.0.0", "127.1"].iter().enumerate() {
                say(&pack(&FromPage::Fetch { id: id as u32 + 1, url: format!("http://{name}:{seed}/secret"), what: Want::Style }));
            }
        }
        _ => {
            let c = &mut Chance::new(seed);
            if c.is(85) {
                // It hears what it is told. The others do not.
                std::thread::spawn(|| std::io::copy(&mut std::io::stdin(), &mut std::io::sink()));
            }
            for _ in 0..1 + c.below(60) {
                let mut bytes = pack(&message(c));
                if c.is(1) {
                    for _ in 0..1 + c.below(4) {
                        let at = c.below(bytes.len());
                        bytes[at] = c.next() as u8;
                    }
                }
                say(&bytes);
            }
            say(&pack(&FromPage::Scene { scene: Scene { done: true, ..scene(c) } }));
            if c.is(10) {
                return;
            }
        }
    }
    // It goes on without an end, as one that computes for ever does.
    loop {
        std::thread::sleep(Duration::from_secs(1));
        say(&pack(&FromPage::Title { text: "still here".into() }));
    }
}
fn number(c: &mut Chance) -> f32 {
    match c.below(20) {
        // These end the conversation at once.
        0 if c.below(5000) == 0 => [f32::NAN, f32::INFINITY, f32::NEG_INFINITY][c.below(3)],
        0 => 3.0e9,
        1 => 16_777_217.0,
        2 => -2_147_483_648.0,
        3 => f32::MAX,
        4 => f32::MIN,
        5 => 2.0f32.powi(c.below(70) as i32),
        6 => -2.0f32.powi(c.below(70) as i32),
        7 => f32::MIN_POSITIVE,
        8 => -0.0,
        _ => c.below(12_000) as f32 / 8.0,
    }
}
fn four(c: &mut Chance) -> [f32; 4] {
    [number(c), number(c), number(c), number(c)]
}
fn color(c: &mut Chance) -> [u8; 4] {
    let alpha = [255, 255, 128, 1, 0][c.below(5)];
    let n = c.next().to_le_bytes();
    [n[0], n[1], n[2], alpha]
}
fn item(c: &mut Chance) -> Item {
    match c.below(15) {
        0 => Item::Rect { at: four(c), color: color(c) },
        1 => Item::Round { at: four(c), radius: four(c), color: color(c) },
        2 => Item::Ring { at: four(c), radius: four(c), width: four(c), color: color(c) },
        3 => Item::Shape { points: (0..c.below(30)).map(|_| (number(c), number(c))).collect(), color: color(c) },
        4..=6 => {
            let shown: Arc<str> = (0..1 + c.below(3)).map(|_| c.one(damage::WORDS)).collect::<String>().repeat(if c.is(3) { 2000 } else { 1 }).into();
            let size = if c.is(50) { 8.0 + c.below(40) as f32 } else { number(c) };
            let pinned = (0..if c.is(20) { c.below(20) } else { 0 }).map(|_| (c.below(9) as u32, (number(c), number(c)))).collect();
            let says = c.is(20).then(|| c.one(damage::WORDS).into());
            Item::Text { text: Text { x: number(c), y: number(c), w: number(c), size, font: if c.is(80) { c.below(8) as u16 } else { c.next() as u16 }, bold: c.is(20), slant: c.is(20), color: color(c), spacing: if c.is(70) { 0.0 } else { number(c) }, pinned, shown, says, blank: c.is(50) } }
        }
        7 => Item::Picture { id: c.below(12) as u32, area: four(c), first: four(c), step: (number(c), number(c)) },
        8 => Item::Shadow { at: four(c), radius: number(c), blur: number(c), color: color(c) },
        9 => Item::Begin { layer: Layer::Clip { at: four(c), radius: four(c) } },
        10 => match c.below(3) {
            0 => Item::Begin { layer: Layer::Scroll { id: c.below(5) as u32, at: four(c), size: (number(c), number(c)) } },
            1 => Item::Begin { layer: Layer::Fixed },
            _ => Item::Begin { layer: Layer::Sticky { at: four(c), top: c.is(70).then(|| number(c)), bottom: c.is(50).then(|| number(c)), limit: four(c) } },
        },
        11 => Item::End,
        12 => Item::Link { at: four(c), to: c.below(6) as u32 },
        13 => Item::Caret { at: four(c), color: color(c) },
        _ => Item::Press { at: four(c), what: if c.is(70) { c.below(9) as u32 } else { c.next() as u32 }, own: c.is(50), look: [Look::Arrow, Look::Hand, Look::Text][c.below(3)].clone() },
    }
}
fn scene(c: &mut Chance) -> Scene {
    let mut items: Vec<Item> = (0..c.below(120)).map(|_| item(c)).collect();
    // Much of the same, now and then.
    if c.is(6) && !items.is_empty() {
        let some: Vec<Item> = items.iter().take(1 + c.below(6)).cloned().collect();
        let times = [200, 5000, 40_000][c.below(3)];
        items.extend(some.into_iter().cycle().take(times));
    }
    let links = (0..c.below(6)).map(|_| c.one(&["http://a.invalid/", "file:///etc/hosts", "file:///dev/zero", "#x", "", "javascript:x", "http://127.0.0.1:9/", "nonsense", "http://a.invalid:99999/"]).into()).collect();
    let apart = (0..c.below(4)).map(|_| (c.below(9) as u32, c.next() as u8)).collect();
    Scene { w: number(c), h: number(c), canvas: color(c), items, links, apart, done: c.is(30), boxes: c.next() as u32, nodes: 0 }
}
/// What a page says about its fields.
fn of_a_form(c: &mut Chance) -> FromPage {
    let url = c.one(&["http://a.invalid/", "http://127.0.0.1:9/", "file:///etc/hosts", "nonsense", "", "data:text/html,x", "https://a.invalid/?x"]).to_owned();
    let long = |c: &mut Chance| c.one(damage::WORDS).repeat(1 + if c.is(5) { c.below(200_000) } else { c.below(9) });
    match c.below(14) {
        0..=3 => FromPage::Hears { pointer: c.is(50), field: c.is(80), writes: c.is(50), what: c.below(9) as u32 },
        4 => FromPage::Go { url, aside: c.is(50), quiet: c.is(50) },
        5 => FromPage::PartTo { id: c.below(5) as u32, to: (number(c), number(c)) },
        6 => FromPage::Taken { taken: c.is(50) },
        7 => FromPage::Copy { text: long(c) },
        8 => FromPage::Pick { what: c.below(9) as u32, many: c.is(50), accept: long(c) },
        9 => FromPage::Leave { back: c.is(50) },
        10 => FromPage::Asks { at: c.below(9) as u32, what: c.below(9) as u32, to: long(c), seen: c.is(50) },
        11 => match c.below(3) {
            0 => FromPage::Secret {},
            1 => FromPage::Policy { text: long(c) },
            _ => FromPage::Kept { fields: Bytes(long(c).into_bytes()) },
        },
        _ => {
            let pieces = (0..c.below(4)).map(|_| if c.is(50) { Piece::File { id: c.next() as u32 } } else { Piece::Bytes { bytes: Bytes(long(c).into_bytes()) } }).collect();
            FromPage::Submit { url, post: c.is(70).then(|| (long(c), pieces)), target: c.one(&["", "_blank", "x", "_top"]).into(), quiet: c.is(50), keep: c.is(50).then(|| (long(c), long(c))), secret: c.is(50) }
        }
    }
}
fn message(c: &mut Chance) -> FromPage {
    if c.is(25) {
        return of_a_form(c);
    }
    match c.below(20) {
        0..=5 => FromPage::Scene { scene: scene(c) },
        6..=9 => {
            let (w, h) = (c.below(300) as u32, c.below(300) as u32);
            let right = c.is(90);
            let size = if right { w * h * 4 } else { c.below(9000) as u32 };
            let fill = c.next();
            let large = if c.is(5) { 1 << c.below(32) } else { w };
            FromPage::Picture { id: c.below(12) as u32, w: if right { w } else { large }, h, opaque: c.is(50), pixels: Bytes((0..size).map(|n| (fill.rotate_left(n % 61) >> 7) as u8).collect()) }
        }
        10 => FromPage::Forget { id: c.below(12) as u32 },
        11 => FromPage::ScrollTo { y: number(c) },
        12 => FromPage::Title { text: c.one(damage::WORDS).repeat(1 + c.below(3000)) },
        13 | 14 => {
            let url = c.one(&["http://a.invalid/", "file:///etc/hosts", "file:///dev/zero", "http://127.0.0.1:9/", "nonsense", "", "https://[::1]:1/", "http://hostile.invalid/"]);
            FromPage::Fetch { id: c.below(5) as u32, url: url.into(), what: if c.is(50) { Want::Document } else { Want::Picture } }
        }
        15 => FromPage::Font { number: c.next() as u16 % 300, part: c.is(70).then(|| (c.next() as u32, c.next() as u32)) },
        16 => FromPage::OwnFont { number: 60_000 + c.below(9) as u16, bytes: Bytes((0..c.below(400)).map(|_| c.next() as u8).collect()) },
        17 => FromPage::Times { parts: [c.next() as u32; 4] },
        18 => FromPage::Font { number: 65_535, part: None },
        _ => FromPage::Forget { id: c.next() as u32 },
    }
}
