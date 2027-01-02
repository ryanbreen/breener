//! Breener beside Safari and Chrome: the same pages in all three, how far apart they look, and how fast and how large the
//! browsers are. docs/compare.md says how to use it. `scripts/compare.py` builds it, brings it to where it runs, and
//! gets the report.
#![forbid(unsafe_code)]

mod browsers;
mod figures;
mod group;
mod looks;
mod pixels;
mod places;
mod procs;
mod report;
mod screen;
mod serve;
mod wire;

use browsers::Programs;
use serve::{Page, Server};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

type Failed = Box<dyn std::error::Error>;

/// Say what is going on now.
fn note(text: &str) {
    eprintln!("compare: {text}");
}

const HELP: &str = "breener-compare [OPTIONS] [PAGE...]

  Pages by their names, or by a part of them. Without one: all of them, and the times as well.

  --breener FILE   the program, or the application Breener.app
  --chrome APP     Google Chrome.app
  --saved DIR      saved pages, a folder for each
  --own DIR        pages of our own
  --out DIR        where the report goes
  --parts LIST     of looks, times, tabs, and starts
  --rounds N       how often each time is taken (7)
  --timed LIST     the pages whose times are taken, a long one first
  --views N        how many windows of each page are compared from its top (4)
  --size WxH       the size of a page's window (1280x800)
  --delay N        how many milliseconds the server waits with each answer
  --commit NAME    what Breener this is
  --last FILE      figures of an earlier run, to compare with
  --raw            put the places as each browser gave them beside the report
  --cold           empty the system's memory of files before some starts
  --pair A,B       lay one page beside another in each browser, and say what moved: a proof of the measure
  --list           only say which pages there are";

fn run() -> Result<(), Failed> {
    let started = Instant::now();
    let mut p = Programs { breener: PathBuf::new(), chrome: PathBuf::from("/Applications/Google Chrome.app"), scratch: PathBuf::new(), size: (1280, 800), cold: false, raw: None };
    let (mut saved, mut own, mut out, mut last): (Option<PathBuf>, PathBuf, PathBuf, Option<PathBuf>) = (None, PathBuf::from("crates/compare/pages"), PathBuf::from("."), None);
    let (mut parts, mut timed) = (String::new(), String::from("wiki-long,news,plain-hn,mdn"));
    let mut pair = None;
    let (mut rounds, mut views, mut delay, mut commit, mut list) = (7usize, 4u32, 0u64, String::new(), false);
    let mut names = Vec::new();
    let mut all = std::env::args().skip(1);
    while let Some(a) = all.next() {
        let mut value = || all.next().ok_or_else(|| format!("{a} needs a value"));
        match &*a {
            "--breener" => p.breener = value()?.into(),
            "--chrome" => p.chrome = value()?.into(),
            "--saved" => saved = Some(value()?.into()),
            "--own" => own = value()?.into(),
            "--out" => out = value()?.into(),
            "--parts" => parts = value()?,
            "--rounds" => rounds = value()?.parse()?,
            "--timed" => timed = value()?,
            "--views" => views = value()?.parse()?,
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size WxH")?;
                p.size = (w.parse()?, h.parse()?);
            }
            "--delay" => delay = value()?.parse()?,
            "--commit" => commit = value()?,
            "--last" => last = Some(value()?.into()),
            "--cold" => p.cold = true,
            "--raw" => p.raw = Some(PathBuf::new()),
            "--pair" => pair = Some(value()?),
            "--list" => list = true,
            "--help" => return Ok(println!("{HELP}")),
            _ if a.starts_with("--") => return Err(format!("there is no {a}\n{HELP}").into()),
            _ => names.push(a),
        }
    }
    std::fs::create_dir_all(&out)?;
    p.raw = p.raw.map(|_| out.clone());
    let app = p.breener.clone();
    if p.breener.extension().is_some_and(|e| e == "app") {
        p.breener = browsers::inside(&p.breener, "breener");
    }
    p.scratch = std::path::absolute(&out)?.join("scratch");
    let _ = std::fs::remove_dir_all(&p.scratch);
    std::fs::create_dir_all(&p.scratch)?;
    let server = Server::start(saved.as_deref(), &own)?;
    server.delay.store(delay, Relaxed);
    let chosen: Vec<Page> = server.pages.iter().filter(|p| names.is_empty() || names.iter().any(|n| p.name == *n) || names.iter().all(|n| server.pages.iter().all(|p| p.name != *n)) && names.iter().any(|n| p.name.contains(&**n))).cloned().collect();
    if list {
        chosen.iter().for_each(|p| println!("{}\t{}\t{}", p.name, p.url, p.was));
        return Ok(());
    }
    if let Some(two) = pair {
        let find = |n: &str| server.pages.iter().find(|p| p.name == n).ok_or_else(|| format!("no page is named {n}"));
        let (a, b) = two.split_once(',').ok_or("--pair A,B")?;
        return looks::pair(&p, views, find(a)?, find(b)?);
    }
    if chosen.is_empty() {
        return Err("no page has such a name".into());
    }
    if parts.is_empty() {
        parts = if names.is_empty() { "looks,times,tabs,starts".into() } else { "looks".into() };
    }
    let has = |w: &str| parts.split(',').any(|p| p == w);
    let mut timed: Vec<Page> = timed.split(',').filter_map(|n| server.pages.iter().find(|p| p.name == n)).cloned().collect();
    // Not every browser opens a page that it shows already, so there is another between two visits.
    if let [only] = &timed[..] {
        timed.extend(server.pages.iter().find(|p| p.name != only.name).cloned());
    }
    let load = procs::load();

    let mut l = looks::Looks::new(&p, views, server.colors_page());
    let looked = if has("looks") { l.all(&chosen) } else { Vec::new() };
    l.quit();
    let mut versions = l.versions.clone();
    for (which, version) in versions.iter_mut().enumerate().skip(1) {
        if version.is_empty() {
            if let Ok(mut b) = browsers::start(which, &p) {
                *version = b.version();
                b.quit();
            }
        }
    }
    versions[0] = commit;
    let mut r = report::Report {
        looked, figures: figures::Figures::default(), versions, load: [load; 2], size: p.size, views, delay, missing: Default::default(), took: 0.0, last: last.and_then(|l| report::last(&l)),
    };
    // After each part, so that one that fails takes nothing of the others with it.
    let write = |r: &mut report::Report| -> Result<(), Failed> {
        r.load[1] = procs::load();
        r.took = started.elapsed().as_secs_f64();
        r.missing.clone_from(&*server.missing.lock().map_err(|_| "a lock")?);
        r.write(&out)
    };
    write(&mut r)?;
    if has("times") && !timed.is_empty() {
        figures::pages(&p, &server, &timed, rounds, &mut r.figures)?;
        write(&mut r)?;
    }
    if has("starts") && app.extension().is_some_and(|e| e == "app") {
        figures::starts(&p, &app, &server, rounds, &mut r.figures)?;
        figures::sizes(&p, &app, &mut r.figures);
        write(&mut r)?;
    }
    if has("tabs") {
        let ten: Vec<Page> = server.pages.iter().filter(|p| !p.own).cloned().collect();
        figures::tabs(&p, &ten, rounds, &mut r.figures)?;
        write(&mut r)?;
    }
    // A process that is about to end can still write into it.
    for _ in 0..10 {
        if std::fs::remove_dir_all(&p.scratch).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    print!("{}", r.words());
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("compare: {e}");
        std::process::exit(1);
    }
}

