//! The server that all three browsers have their pages from: saved pages of others, and our own. It answers each of them
//! with the same bytes, and nobody talks to the real sites.
//!
//! A host of a saved page is a port of this computer. Where a page names `https://host/`, it gets `http://127.0.0.1:port/`
//! instead, and a host that the page has no file of leads to a port with nothing behind it. So addresses stay whole, hosts
//! stay apart from each other as in the world, and no certificate is needed.

use breener_net::Kept;
use breener_url::Url;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::Failed;

/// A page, and where it is now.
#[derive(Clone, Debug)]
pub struct Page {
    pub name: String,
    /// Where it was in the world. Empty for one of our own.
    pub was: String,
    pub url: String,
    pub own: bool,
}

struct Site {
    files: HashMap<String, Kept>,
    /// The same files by their addresses without percent signs, in which two browsers can differ.
    loose: HashMap<Vec<u8>, String>,
    ports: BTreeMap<String, u16>,
}
enum Behind {
    /// A host of a saved page.
    Saved(usize, String),
    Folder(PathBuf),
    Nothing,
}
pub struct Server {
    sites: Vec<Site>,
    pub pages: Vec<Page>,
    nowhere: u16,
    /// How long it takes to answer, in milliseconds.
    pub delay: AtomicU64,
    /// Whether a page may be told that scripts are off. A page that is scrolled by a script of the driver may not.
    pub sandbox: AtomicBool,
    /// What was asked for and is not there: which browser, and the address.
    pub missing: Mutex<BTreeSet<(String, String)>>,
    /// Marks that a page sent of itself, for the starts of the browsers.
    pub marks: Mutex<Vec<f64>>,
}

/// The page that says by itself when its first text was seen.
const START: &str = "<!doctype html><meta charset=utf-8><title>Start</title><style>body{font:20px sans-serif;margin:3em}</style><h1>A page to start with</h1>\
    <p>The browser is there when this can be read.</p><script>new PerformanceObserver(l=>{for(const e of l.getEntries())if(e.name=='first-contentful-paint')\
    fetch('/mark/'+(performance.timeOrigin+e.startTime))}).observe({type:'paint',buffered:true})</script>";

fn is_host(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
}

/// A text with its addresses leading to this computer.
fn rewrite(text: &[u8], port: impl Fn(&str) -> u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + text.len() / 16);
    let mut at = 0;
    while at < text.len() {
        // In a script the slashes can have a backslash each.
        let slashes: &[u8] = if text[at..].starts_with(b"//") { b"//" } else if text[at..].starts_with(b"\\/\\/") { b"\\/\\/" } else { b"" };
        let from = at + slashes.len();
        let long = if slashes.is_empty() { 0 } else { text[from..].iter().take_while(|b| is_host(**b)).count() };
        let host = std::str::from_utf8(&text[from..from + long]).unwrap_or("");
        let scheme = [&b"https:"[..], b"http:"].into_iter().find(|s| text[..at].ends_with(s));
        let begins = scheme.is_some() || at > 0 && matches!(text[at - 1], b'"' | b'\'' | b'(' | b'=' | b' ' | b',');
        let ends = matches!(text.get(from + long), None | Some(b'/' | b'"' | b'\'' | b')' | b'?' | b'#' | b' ' | b'\\' | b'>' | b'<' | b'&'));
        // The names of XML's vocabularies look like addresses, and are none.
        if slashes.is_empty() || !begins || !ends || !host.contains('.') || host.starts_with('.') || matches!(host, "www.w3.org" | "127.0.0.1") {
            out.push(text[at]);
            at += 1;
            continue;
        }
        if scheme == Some(b"https:") {
            out.truncate(out.len() - 6);
            out.extend_from_slice(b"http:");
        }
        out.extend_from_slice(slashes);
        out.extend_from_slice(format!("127.0.0.1:{}", port(&host.to_ascii_lowercase())).as_bytes());
        at = from + long;
    }
    out
}
fn replace(text: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with(old) {
            out.extend_from_slice(new);
            at += old.len();
        } else {
            out.push(text[at]);
            at += 1;
        }
    }
    out
}

fn split(url: &str) -> Option<(String, &str)> {
    let (_, rest) = url.split_once("//")?;
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    Some((rest[..end].to_ascii_lowercase(), &rest[end..]))
}

impl Server {
    /// SAVED has a folder for each saved page, and may have a list `pages.tsv` of their names and addresses. OWN has pages
    /// as files. The ports are the same for as long as the pages are.
    pub fn start(saved: Option<&Path>, own: &Path) -> Result<Arc<Self>, Failed> {
        let (mut sites, mut pages, mut listeners) = (Vec::new(), Vec::new(), Vec::new());
        let mut next = 21000u16;
        let mut listen = |behind: Behind| -> Result<u16, Failed> {
            for _ in 0..2000 {
                next += 1;
                if let Ok(l) = TcpListener::bind(("127.0.0.1", next)) {
                    listeners.push((l, behind));
                    return Ok(next);
                }
            }
            Err("no port is free".into())
        };
        let nowhere = listen(Behind::Nothing)?;
        let port = listen(Behind::Folder(own.to_owned()))?;
        let mut names: Vec<String> = std::fs::read_dir(own)?.filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".html").map(str::to_owned)).collect();
        names.sort();
        for name in names {
            pages.push(Page { url: format!("http://127.0.0.1:{port}/{name}.html"), name, was: String::new(), own: true });
        }
        let list = saved.and_then(|s| std::fs::read_to_string(s.join("pages.tsv")).ok()).unwrap_or_default();
        let known: HashMap<&str, &str> = list.lines().filter_map(|l| l.split_once('\t')).collect();
        let mut folders: Vec<PathBuf> = saved.map(std::fs::read_dir).transpose()?.into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.is_dir()).collect();
        folders.sort();
        for folder in folders {
            let name = folder.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let files: HashMap<String, Kept> = std::fs::read_dir(&folder)?.filter_map(|e| Kept::open(&e.ok()?.path())).map(|k| (k.url.clone(), k)).collect();
            let html = |k: &&Kept| k.status == 200 && k.header("content-type").is_some_and(|t| t.contains("html"));
            let first = known.get(&*name).map(|u| (*u).to_owned()).or_else(|| files.values().filter(html).max_by_key(|k| k.body.0.len()).map(|k| k.url.clone()));
            let Some(was) = first.and_then(|u| Some(Url::parse(&u)?.bare().to_string())).filter(|u| files.contains_key(u)) else {
                eprintln!("compare: {name} has no page in it");
                continue;
            };
            let hosts: BTreeSet<String> = files.keys().filter_map(|u| Some(split(u)?.0)).collect();
            let mut ports = BTreeMap::new();
            for h in hosts {
                ports.insert(h.clone(), listen(Behind::Saved(sites.len(), h))?);
            }
            let (host, path) = split(&was).unwrap_or_default();
            pages.push(Page { url: format!("http://127.0.0.1:{}{path}", ports[&host]), name, was: was.clone(), own: false });
            let loose = files.keys().map(|u| (breener_url::unescape(u), u.clone())).collect();
            sites.push(Site { files, loose, ports });
        }
        let server = Arc::new(Self { sites, pages, nowhere, delay: AtomicU64::new(0), sandbox: AtomicBool::new(true), missing: Mutex::default(), marks: Mutex::default() });
        for (listener, behind) in listeners {
            let (server, behind) = (server.clone(), Arc::new(behind));
            std::thread::Builder::new().stack_size(1 << 18).spawn(move || {
                for c in listener.incoming().flatten() {
                    let (server, behind) = (server.clone(), behind.clone());
                    let _ = std::thread::Builder::new().stack_size(1 << 19).spawn(move || server.talk(&c, &behind));
                }
            })?;
        }
        Ok(server)
    }
    pub fn colors_page(&self) -> String {
        format!("http://127.0.0.1:{}/colors", self.nowhere)
    }
    pub fn start_page(&self) -> String {
        format!("http://127.0.0.1:{}/start", self.nowhere)
    }

    fn talk(&self, c: &TcpStream, behind: &Behind) -> Option<()> {
        let _ = c.set_nodelay(true);
        let _ = c.set_read_timeout(Some(Duration::from_secs(120)));
        let mut from = BufReader::new(c);
        loop {
            let (mut line, mut agent, mut same) = (String::new(), String::new(), None);
            if from.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let path = line.split(' ').nth(1)?.to_owned();
            loop {
                line.clear();
                from.read_line(&mut line).ok()?;
                let Some((name, value)) = line.split_once(':') else { break };
                match &*name.to_ascii_lowercase() {
                    "user-agent" => agent = value.trim().to_owned(),
                    "if-none-match" => same = Some(value.trim().to_owned()),
                    _ => {}
                }
            }
            let delay = self.delay.load(Relaxed);
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            let (head, body) = self.answer(behind, &path, &agent, same.as_deref());
            let mut out = head.into_bytes();
            out.extend_from_slice(format!("Content-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: keep-alive\r\n\r\n", body.len()).as_bytes());
            out.extend_from_slice(&body);
            (&*c).write_all(&out).ok()?;
        }
    }

    fn miss(&self, agent: &str, url: String) -> (String, Vec<u8>) {
        let who = if agent.contains("Chrome/") { "Chrome" } else if agent.contains("Safari/") { "Safari" } else { "Breener" };
        if !url.ends_with("/favicon.ico") && !url.contains("apple-touch-icon") {
            self.missing.lock().unwrap_or_else(PoisonError::into_inner).insert((who.into(), url));
        }
        ("HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\n".into(), Vec::new())
    }

    fn answer(&self, behind: &Behind, path: &str, agent: &str, same: Option<&str>) -> (String, Vec<u8>) {
        // The parser of a page treats `noscript` as a page without scripts has it, as well.
        let sandbox = |kind: &str| match self.sandbox.load(Relaxed) {
            _ if !kind.contains("html") => "",
            true => "Content-Security-Policy: sandbox allow-same-origin\r\n",
            false => "Content-Security-Policy: script-src 'none'\r\n",
        };
        match behind {
            Behind::Nothing => {
                if let Some(time) = path.strip_prefix("/mark/") {
                    self.marks.lock().unwrap_or_else(PoisonError::into_inner).extend(time.parse::<f64>().ok());
                    return ("HTTP/1.1 204 No Content\r\n".into(), Vec::new());
                }
                if path == "/colors" {
                    return ("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n".into(), crate::screen::page().into());
                }
                if path == "/start" {
                    return ("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\n".into(), START.into());
                }
                ("HTTP/1.1 404 Not Found\r\n".into(), Vec::new())
            }
            Behind::Folder(folder) => {
                let name = path.split(['?', '#']).next().unwrap_or("").trim_start_matches('/');
                let bytes = if name.contains("..") { None } else { std::fs::read(folder.join(name)).ok() };
                let Some(bytes) = bytes else { return self.miss(agent, path.to_owned()) };
                let kind = match name.rsplit('.').next().unwrap_or("") {
                    "html" => "text/html; charset=utf-8",
                    "css" => "text/css",
                    "svg" => "image/svg+xml",
                    "png" => "image/png",
                    "jpg" => "image/jpeg",
                    "woff2" => "font/woff2",
                    _ => "application/octet-stream",
                };
                (format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: max-age=600\r\n{}", sandbox(kind)), bytes)
            }
            Behind::Saved(n, host) => {
                let site = &self.sites[*n];
                let found = ["https", "http"].iter().find_map(|s| {
                    let url = format!("{s}://{host}{path}");
                    site.files.get(&url).or_else(|| site.files.get(site.loose.get(&breener_url::unescape(&url))?))
                });
                let Some(k) = found else { return self.miss(agent, format!("https://{host}{path}")) };
                let port = |h: &str| site.ports.get(h).copied().unwrap_or(self.nowhere);
                let kind = k.header("content-type").unwrap_or("application/octet-stream");
                let tag = k.header("etag").map(str::to_owned);
                let cache = k.header("cache-control").map_or_else(String::new, |c| format!("Cache-Control: {c}\r\n")) + &tag.as_ref().map_or_else(String::new, |t| format!("ETag: {t}\r\n"));
                if let Some(to) = k.header("location").filter(|_| (300..400).contains(&k.status)) {
                    let to = String::from_utf8_lossy(&rewrite(to.as_bytes(), port)).into_owned();
                    return (format!("HTTP/1.1 {} Moved\r\nLocation: {to}\r\n{cache}", k.status), Vec::new());
                }
                if tag.is_some() && tag.as_deref() == same {
                    return (format!("HTTP/1.1 304 Not Modified\r\n{cache}"), Vec::new());
                }
                let is_text = ["html", "css", "svg", "javascript", "json", "xml"].iter().any(|t| kind.contains(t));
                let mut body = if is_text { rewrite(&k.body.0, port) } else { k.body.0.clone() };
                if kind.contains("html") {
                    // The sums of files that are changed here would be wrong, and there is no https to go to.
                    body = replace(&body, b" integrity=", b" data-was-integrity=");
                    body = replace(&body, b"upgrade-insecure-requests", b"");
                }
                (format!("HTTP/1.1 {} OK\r\nContent-Type: {kind}\r\n{cache}{}", k.status, sandbox(kind)), body)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses_lead_here() {
        let port = |h: &str| if h == "a.org" { 1 } else { 2 };
        let to = |t: &str| String::from_utf8(super::rewrite(t.as_bytes(), port)).unwrap();
        assert_eq!(to("<img src=\"https://a.org/x//y.png\">"), "<img src=\"http://127.0.0.1:1/x//y.png\">");
        assert_eq!(to("url(//b.org/z) // a comment"), "url(//127.0.0.1:2/z) // a comment");
        assert_eq!(to("xmlns=\"http://www.w3.org/2000/svg\""), "xmlns=\"http://www.w3.org/2000/svg\"");
        assert_eq!(to("\"https:\\/\\/a.org\\/x\""), "\"http:\\/\\/127.0.0.1:1\\/x\"");
        assert_eq!(to("<a href='https://a.org'>"), "<a href='http://127.0.0.1:1'>");
    }
}
