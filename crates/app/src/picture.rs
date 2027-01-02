//! Pages without a window: as a picture in a file, and as figures.

use crate::browser::{Browser, Options};
use crate::draw::{self, Tools};
use libgfx::surface::{Format, Rect as Area, Surface};
use libimg::png::Image;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Job {
    pub url: String,
    /// Where the pictures go: the top of the page, and its middle.
    pub top: Option<PathBuf>,
    pub middle: Option<PathBuf>,
    /// In pixels of CSS.
    pub size: (u32, u32),
    pub scale: f32,
    pub dark: bool,
    /// Say how long everything took.
    pub measure: bool,
    pub scroll: Option<f32>,
}

type Failed = Box<dyn std::error::Error>;

/// Hear what there is until the page is whole, or nothing more comes for a while.
fn settle(b: &mut Browser, whole: bool, most: Duration, quiet: Duration) {
    let start = Instant::now();
    let mut last = Instant::now();
    while start.elapsed() < most {
        let turn = b.tab().map(|t| t.turn);
        if b.listen() || b.tab().map(|t| t.turn) != turn {
            last = Instant::now();
        }
        let done = b.tab().is_none_or(|t| !t.loading);
        if (!whole || done) && last.elapsed() > quiet || b.tab().is_some_and(|t| t.gone) {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn write(b: &mut Browser, tools: &mut Tools, surface: &mut Surface, path: &PathBuf) -> Result<(), Failed> {
    let (w, h) = (surface.width(), surface.height());
    let scale = b.scale * b.tab().map_or(1.0, |t| t.zoom);
    if let Some(t) = b.tab_mut() {
        let scene = t.scene.clone();
        surface.batch(|fb| draw::draw(fb, tools, &mut t.brush, &scene, Area::new(0, 0, w as i32, h as i32), scale, t.scroll, &t.scrollers, &[]));
    }
    let mut pixels = vec![0; w * h * 4];
    surface.read(&mut pixels, w * 4).map_err(|e| format!("reading the picture back: {e}"))?;
    pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    let image = Image { width: w as u32, height: h as u32, pixels };
    std::fs::write(path, libimg_encode::encode(&image).map_err(|e| format!("{e:?}"))?)?;
    Ok(())
}

/// The memory of a process, in megabytes, as the system's own program tells it.
fn memory(pid: Option<u32>) -> f32 {
    let Some(pid) = pid else { return 0.0 };
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output();
    out.ok().and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse::<f32>().ok()).unwrap_or(0.0) / 1024.0
}

pub fn run(job: &Job, options: Options) -> Result<(), Failed> {
    let (w, h) = job.size;
    let device = |v: u32| (v as f32 * job.scale).round() as usize;
    let url = breener_url::typed(&job.url).ok_or("this is not an address")?;
    let mut b = Browser::new(options, (w as f32, h as f32), job.scale, job.dark)?;
    b.open(Some(url), true);
    settle(&mut b, true, Duration::from_secs(60), Duration::from_millis(30));
    // A page that its scripts make can have nothing to read yet when all of it is there.
    let start = Instant::now();
    while b.tab().is_some_and(|t| t.times.first.is_none() && !t.gone) && start.elapsed() < Duration::from_secs(3) {
        settle(&mut b, true, Duration::from_millis(100), Duration::from_millis(50));
    }
    let mut surface = Surface::new(device(w), device(h), Format::BGRX).map_err(|e| format!("{e:?}"))?;
    let mut tools = Tools::default();
    if let Some(y) = job.scroll {
        b.scroll_to(0, y);
        settle(&mut b, true, Duration::from_secs(10), Duration::from_millis(400));
    }
    if let Some(path) = &job.top {
        write(&mut b, &mut tools, &mut surface, path)?;
    }
    if let Some(path) = &job.middle {
        let y = b.tab().map_or(0.0, |t| t.scene.h / 2.0);
        b.scroll_to(0, y);
        settle(&mut b, true, Duration::from_secs(10), Duration::from_millis(400));
        write(&mut b, &mut tools, &mut surface, path)?;
    }
    let Some(tab) = b.tab() else { return Ok(()) };
    let ms = |d: Option<Duration>| d.map_or(-1.0, |d| d.as_secs_f64() * 1e3);
    let parts = tab.times.parts.map(|p| f64::from(p) / 1e3);
    println!("{}\t{:.0} by {:.0}\t{} nodes\t{} boxes\t{} items{}", tab.title, tab.scene.w, tab.scene.h, tab.scene.nodes, tab.scene.boxes, tab.scene.items.len(), if tab.gone { "\tTHE PAGE ENDED" } else { "" });
    println!("first text {:.0} ms, whole page {:.0} ms; the last time styles {:.1} ms, boxes {:.1} ms, list {:.1} ms", ms(tab.times.first), ms(tab.times.whole), parts[1], parts[2], parts[3]);
    if job.measure {
        // As a window does it.
        figures(&mut b, &mut Tools::in_haste(), &mut surface)?;
    }
    Ok(())
}

/// What the window does for each frame while somebody scrolls through the whole page, and the memory of it all.
fn figures(b: &mut Browser, tools: &mut Tools, surface: &mut Surface) -> Result<(), Failed> {
    let (w, h) = (surface.width() as i32, surface.height() as i32);
    let (tab_mb, net_mb, own) = (memory(b.tab().and_then(|t| t.pid())), memory(b.net_pid()), memory(Some(std::process::id())));
    println!("memory: the page {tab_mb:.0} MB, the network {net_mb:.0} MB, the window {own:.0} MB");
    b.scroll_to(0, 0.0);
    let scale = b.scale;
    let (mut sent, mut ended) = (Vec::new(), Vec::new());
    let (mut y, mut steps) = (0.0, 0);
    while sent.len() < 600 {
        y += 60.0;
        if !b.scroll_to(0, y) {
            break;
        }
        let start = Instant::now();
        b.listen();
        let Some(t) = b.tab_mut() else { break };
        let scene = t.scene.clone();
        surface.batch(|fb| draw::draw(fb, tools, &mut t.brush, &scene, Area::new(0, 0, w, h), scale, t.scroll, &t.scrollers, &[]));
        sent.push(start.elapsed().as_secs_f64() * 1e3);
        steps = steps.max(tools.steps);
        surface.wait().map_err(|e| format!("a frame: {e}"))?;
        ended.push(start.elapsed().as_secs_f64() * 1e3);
    }
    if sent.is_empty() {
        return Ok(());
    }
    let late = ended.iter().filter(|t| **t > 1000.0 / 60.0).count();
    sent.sort_by(f64::total_cmp);
    ended.sort_by(f64::total_cmp);
    let of = |v: &[f64], part: usize| v[(v.len() * part / 100).min(v.len() - 1)];
    println!("scrolling: {} frames, {:.1} ms to send and {:.1} ms to the end in the middle, {:.1} ms for 99 of 100, {:.1} ms at most, {late} longer than a 60th of a second; the busiest used {:.1} % of its steps", sent.len(), of(&sent, 50), of(&ended, 50), of(&ended, 99), ended[ended.len() - 1], steps as f64 * 100.0 / draw::STEPS as f64);
    Ok(())
}
