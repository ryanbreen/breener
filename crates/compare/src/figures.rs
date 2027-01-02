//! Times, memory, and what the processor has to do, from outside of the browsers or as the standard's own calls say it, and
//! in the same way for all three. They take turns, so what else the machine does is there for each of them alike.

use crate::browsers::{self, now, Programs, Times, BREENER, CHROME, CHROME_OPTIONS, NAMES, SAFARI};
use crate::serve::{Page, Server};
use crate::{note, procs, Failed};
use libjson::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

/// Everything that was measured: a name, for each browser its values.
#[derive(Default)]
pub struct Figures(pub BTreeMap<String, [Vec<f64>; 3]>);
impl Figures {
    fn add(&mut self, name: &str, which: usize, value: f64) {
        if value.is_finite() {
            self.0.entry(name.to_owned()).or_default()[which].push(value);
        }
    }
    pub fn json(&self) -> Value {
        Value::Object(self.0.iter().map(|(n, all)| (n.clone(), Value::Array(all.iter().map(|v| json!(spread(v).map(|s| (s * 100.0).round() / 100.0).to_vec())).collect()))).collect())
    }
}
/// The middle one of some values, and the least and the most of the middle half of them. Not a number without any.
pub fn spread(all: &[f64]) -> [f64; 3] {
    let mut v = all.to_vec();
    v.sort_by(f64::total_cmp);
    let of = |part: f64| {
        let at = part * (v.len().max(1) - 1) as f64;
        let (low, high) = (v.get(at.floor() as usize).copied().unwrap_or(0.0), v.get(at.ceil() as usize).copied().unwrap_or(0.0));
        low + (high - low) * at.fract()
    };
    [of(0.5), of(0.25), of(0.75)]
}

fn rest(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
fn turns(round: usize) -> [usize; 3] {
    [0, 1, 2].map(|n| (n + round) % 3)
}

/// Pages from an empty browser, and again; what that costs the processor; and how a long page scrolls.
pub fn pages(p: &Programs, server: &Server, timed: &[Page], rounds: usize, out: &mut Figures) -> Result<(), Failed> {
    for round in 0..rounds {
        for which in turns(round) {
            note(&format!("times, round {} of {rounds}: {}", round + 1, NAMES[which]));
            if let Err(e) = session(p, server, timed, round, which, out) {
                eprintln!("compare: {}: {e}", NAMES[which]);
            }
        }
    }
    Ok(())
}
fn worked(own: &[u32], which: usize, before: &HashSet<u32>) -> Result<f64, Failed> {
    Ok(procs::family(own, which == SAFARI, before)?.iter().map(|p| p.worked).sum())
}
fn footprint(own: &[u32], which: usize, before: &HashSet<u32>) -> Result<(f64, usize), Failed> {
    let all: Vec<u32> = procs::family(own, which == SAFARI, before)?.iter().map(|p| p.pid).collect();
    let sizes = procs::memory(&all)?;
    Ok((sizes.values().sum(), sizes.len()))
}

fn session(p: &Programs, server: &Server, timed: &[Page], round: usize, which: usize, out: &mut Figures) -> Result<(), Failed> {
    let before: HashSet<u32> = procs::all()?.iter().map(|p| p.pid).collect();
    let mut b = browsers::start(which, p)?;
    let own = b.processes();
    let result = (|| -> Result<(), Failed> {
        rest(700);
        let start = worked(&own, which, &before)?;
        let put = |what: &str, page: &str, t: Times, out: &mut Figures| {
            for (name, v) in [("first text", t.first), ("largest part", t.largest), ("whole page", t.whole)] {
                out.add(&format!("{what}|{name}|{page}"), which, v);
            }
        };
        for page in timed {
            let t = b.open(&page.url, false)?;
            put("open", &page.name, t, out);
            rest(200);
        }
        rest(500);
        out.add("processor|for these pages|ms", which, worked(&own, which, &before)? - start);
        for page in timed {
            let t = b.open(&page.url, false)?;
            put("again", &page.name, t, out);
            rest(100);
        }
        if let Some(long) = timed.first().filter(|_| round < 5) {
            // Frames call back into a script, which a page without any right to scripts does not do.
            server.sandbox.store(false, Relaxed);
            let opened = b.open(&long.url, false);
            server.sandbox.store(true, Relaxed);
            opened?;
            b.rest()?;
            if round < 3 {
                let (mb, count) = footprint(&own, which, &before)?;
                out.add("memory|one page|MB", which, mb);
                out.add("memory|one page|processes", which, count as f64);
                let (from, time) = (worked(&own, which, &before)?, Instant::now());
                rest(5000);
                out.add("processor|while nothing happens|percent", which, (worked(&own, which, &before)? - from) / time.elapsed().as_secs_f64() / 10.0);
            }
            let frames = b.roll(60)?;
            let mut gaps: Vec<f64> = frames.windows(2).map(|w| w[1] - w[0]).collect();
            if gaps.len() > 20 {
                let late = gaps.iter().filter(|g| **g > 1000.0 / 60.0 * 1.5).count();
                out.add("scrolling|late frames|percent", which, late as f64 * 100.0 / gaps.len() as f64);
                gaps.sort_by(f64::total_cmp);
                out.add("scrolling|longest frame|ms", which, gaps[gaps.len() - 1]);
                out.add("scrolling|middle frame|ms", which, gaps[gaps.len() / 2]);
            }
        }
        Ok(())
    })();
    b.quit();
    result
}

/// Ten pages in ten tabs.
pub fn tabs(p: &Programs, pages: &[Page], rounds: usize, out: &mut Figures) -> Result<(), Failed> {
    for round in 0..rounds {
        for which in turns(round) {
            note(&format!("ten tabs, round {} of {rounds}: {}", round + 1, NAMES[which]));
            let before: HashSet<u32> = procs::all()?.iter().map(|p| p.pid).collect();
            let mut b = browsers::start(which, p)?;
            let own = b.processes();
            let result = (|| -> Result<(), Failed> {
                for (n, page) in pages.iter().take(10).enumerate() {
                    b.open(&page.url, n > 0)?;
                }
                rest(2000);
                let (mb, count) = footprint(&own, which, &before)?;
                out.add("memory|ten tabs|MB", which, mb);
                out.add("memory|ten tabs|processes", which, count as f64);
                Ok(())
            })();
            b.quit();
            if let Err(e) = result {
                eprintln!("compare: ten tabs: {}: {e}", NAMES[which]);
            }
        }
    }
    Ok(())
}

/// From the command that starts an application, to the first text of the page that it was started with.
pub fn starts(p: &Programs, app: &Path, server: &Server, rounds: usize, out: &mut Figures) -> Result<(), Failed> {
    // The system keeps files in memory. Only an administrator can empty that, which makes the start a cold one.
    let cold = p.cold && Command::new("/usr/bin/sudo").args(["-n", "/usr/sbin/purge"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    let kinds = if cold { vec![("cold", 3), ("warm", rounds)] } else { vec![("warm", rounds)] };
    for (kind, rounds) in kinds {
        for round in 0..rounds {
            for which in turns(round) {
                note(&format!("starts, {kind}, round {} of {rounds}: {}", round + 1, NAMES[which]));
                if kind == "cold" {
                    let _ = Command::new("/usr/bin/sudo").args(["-n", "/usr/sbin/purge"]).stdin(Stdio::null()).status();
                }
                match one_start(p, app, server, which) {
                    Ok(t) => out.add(&format!("start|{kind}|ms"), which, t),
                    Err(e) => eprintln!("compare: start: {}: {e}", NAMES[which]),
                }
            }
        }
    }
    Ok(())
}
fn one_start(p: &Programs, app: &Path, server: &Server, which: usize) -> Result<f64, Failed> {
    let program = match which {
        BREENER => "/MacOS/breener",
        SAFARI => "/MacOS/Safari",
        _ => "/MacOS/Google Chrome",
    };
    let before: HashSet<u32> = procs::all()?.iter().map(|p| p.pid).collect();
    let url = server.start_page();
    let said: PathBuf = p.scratch.join("start.txt");
    let _ = std::fs::remove_file(&said);
    server.marks.lock().map_err(|_| "a lock")?.clear();
    let mut c = Command::new("/usr/bin/open");
    match which {
        BREENER => {
            c.args(["-n", "--stdout"]).arg(&said).arg(app).args(["--args", "--remote", "--size", &format!("{}x{}", p.size.0, p.size.1), &url]);
        }
        SAFARI => {
            if procs::all()?.iter().any(|o| o.command.ends_with(program)) {
                return Err("it is open already".into());
            }
            c.args(["-a", "Safari", &url]);
        }
        _ => {
            let folder = p.scratch.join("chrome-start");
            let _ = std::fs::remove_dir_all(&folder);
            c.arg("-n").arg(&p.chrome).arg("--args").arg(format!("--user-data-dir={}", folder.display()));
            c.args(CHROME_OPTIONS.iter().filter(|o| !o.contains("remote-debugging"))).arg(&url);
        }
    }
    let start = now();
    if !c.stdin(Stdio::null()).status()?.success() {
        return Err("the system does not open it".into());
    }
    let wait = Instant::now();
    let seen = loop {
        let mark = match which {
            BREENER => std::fs::read_to_string(&said).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("first ")?.parse::<f64>().ok())),
            _ => server.marks.lock().map_err(|_| "a lock")?.first().copied(),
        };
        if mark.is_some() || wait.elapsed() > Duration::from_secs(60) {
            break mark;
        }
        rest(10);
    };
    rest(500);
    // Only what this started is ended.
    let own: Vec<u32> = procs::all()?.iter().filter(|o| !before.contains(&o.pid) && o.parent == 1 && o.command.ends_with(program)).map(|o| o.pid).collect();
    for pid in &own {
        let _ = Command::new("/bin/kill").arg(pid.to_string()).status();
    }
    let wait = Instant::now();
    while wait.elapsed() < Duration::from_secs(10) && procs::all()?.iter().any(|o| own.contains(&o.pid)) {
        rest(100);
    }
    rest(300);
    Ok(seen.ok_or("no first text within a minute")? - start)
}

/// The applications on the disk. Safari's engine is a part of the system, so its own size would say nothing.
pub fn sizes(p: &Programs, app: &Path, out: &mut Figures) {
    out.add("disk|the application|MB", BREENER, procs::size(app));
    out.add("disk|the application|MB", CHROME, procs::size(&p.chrome));
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_middle() {
        assert_eq!(super::spread(&[5.0, 1.0, 3.0]), [3.0, 2.0, 4.0]);
        assert_eq!(super::spread(&[2.0]), [2.0, 2.0, 2.0]);
    }
}
