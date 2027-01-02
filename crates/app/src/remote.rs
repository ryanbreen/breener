//! The window as another program uses it: lines of text come in, and lines of text go out. `breener-compare` lays Breener
//! beside other browsers with it. Nothing of it is there unless the window was started with `--remote`.
//!
//! | It reads | It writes |
//! | --- | --- |
//! | `go ADDRESS`, or `tab ADDRESS` for a tab of its own | `began`, and then `first`, `largest`, and `whole`, each with a time, as they are on the screen |
//! | `rest` | `rest`, once the page is whole and nothing has come for a while |
//! | `places` | `places BYTES`, and then so many bytes: the list of `breener_page`'s `places` |
//! | `scroll Y`, in pixels of CSS | `scroll`, with the place it came to |
//! | `picture FILE` | `picture`, after what is seen of the page was written there as PNG |
//! | `roll STEP` | `roll`, with the time of each frame, while the page went so far with each of them |
//! | `frames` | `frames`, with the milliseconds that the window itself took for each frame of the last `roll` |
//! | `quit` | |
//!
//! The end of its input is the end of the window, unless nothing was ever said there. Times are in milliseconds since 1970, as the clock of the system has them.

use crate::browser::{Drawn, Tab};
use crate::window::Window;
use breener_page::scene::Item;
use breengel::app::Ui;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1e3)
}

/// What the one on the other side still waits for.
#[derive(Default)]
pub struct Remote {
    places: bool,
    rest: bool,
    /// How far each frame goes, and when they were.
    roll: Option<(f32, Vec<f64>)>,
    /// How long the window took for each of them, until the graphics device had it.
    frames: Vec<f64>,
}

/// The timer for `rest`, and how long nothing may come, in milliseconds.
pub const REST: u64 = 4;
const QUIET: u64 = 150;

fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    // Nobody listens any more: the window goes on until it is told to end, or its input does.
    let _ = writeln!(out, "{text}").and_then(|()| out.flush());
}

impl Remote {
    pub fn rolls(&self) -> bool {
        self.roll.is_some()
    }
    /// A frame is drawn.
    pub fn made(&mut self) {
        if let Some(began) = self.roll.as_ref().and_then(|r| r.1.last()) {
            self.frames.push(now() - began);
        }
    }
}

impl Window {
    pub fn told(&mut self, ui: &mut Ui) {
        for line in std::mem::take(&mut self.b.told) {
            let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
            if matches!(word, "go" | "tab") {
                say(&format!("began {:.3}", now()));
            }
            match word {
                "rest" => self.remote.get_or_insert_default().rest = true,
                "go" | "tab" => match breener_url::typed(rest) {
                    Some(url) if word == "go" => self.b.go(self.b.shown, url),
                    Some(url) => self.b.open(Some(url), true),
                    None => say("bad address"),
                },
                "places" => {
                    self.remote.get_or_insert_default().places = true;
                    self.b.ask_places();
                }
                "scroll" => {
                    self.b.scroll_to(self.b.shown, rest.parse().unwrap_or(0.0));
                    say(&format!("scroll {}", self.b.tab().map_or(0.0, |t| t.scroll.1)));
                }
                "picture" => say(&match self.write(&PathBuf::from(rest)) {
                    Ok(()) => "picture".to_owned(),
                    Err(e) => format!("bad picture: {e}"),
                }),
                "roll" => {
                    let r = self.remote.get_or_insert_default();
                    (r.roll, r.frames) = (Some((rest.parse().unwrap_or(60.0), Vec::new())), Vec::new());
                }
                "frames" => {
                    let all: Vec<String> = self.remote.iter().flat_map(|r| &r.frames).map(|t| format!("{t:.2}")).collect();
                    say(&format!("frames {}", all.join(" ")));
                }
                "quit" => ui.quit(),
                _ => say("bad word"),
            }
        }
        if self.remote.as_ref().is_some_and(|r| r.rest) {
            ui.timer(REST, QUIET, 0);
        }
        if let Some(text) = self.b.places.take() {
            if let Some(r) = self.remote.as_mut().filter(|r| r.places) {
                r.places = false;
                say(&format!("places {}", text.len()));
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            }
        }
    }

    /// Nothing came for a while.
    pub fn rested(&mut self, ui: &mut Ui) {
        if self.b.tab().is_some_and(|t| t.loading) {
            return ui.timer(REST, QUIET, 0);
        }
        if let Some(r) = self.remote.as_mut().filter(|r| r.rest) {
            r.rest = false;
            say("rest");
        }
    }

    /// One frame of `roll`. Whether the page moved.
    pub fn roll(&mut self) -> bool {
        let Some((step, times)) = self.remote.as_mut().and_then(|r| r.roll.as_mut()) else { return false };
        times.push(now());
        let (step, many) = (*step, times.len());
        let y = self.b.tab().map_or(0.0, |t| t.scroll.1);
        if many < 301 && self.b.scroll_to(self.b.shown, y + step) {
            return true;
        }
        if let Some((_, times)) = self.remote.as_mut().and_then(|r| r.roll.take()) {
            let times: Vec<String> = times.iter().map(|t| format!("{t:.3}")).collect();
            say(&format!("roll {}", times.join(" ")));
        }
        false
    }
}

/// The largest picture or block of text that is seen of a page, as the area that it takes in the window. It follows
/// "Largest Contentful Paint" of the W3C: a picture as large as the window is a background, and no content.
fn largest(t: &Tab, (w, h): (f32, f32)) -> f32 {
    let seen = |r: [f32; 4]| {
        let (x0, y0) = ((r[0] - t.scroll.0).max(0.0), (r[1] - t.scroll.1).max(0.0));
        let (x1, y1) = ((r[0] + r[2] - t.scroll.0).min(w), (r[1] + r[3] - t.scroll.1).min(h));
        (x1 - x0).max(0.0) * (y1 - y0).max(0.0)
    };
    let mut most = 0f32;
    // The list has lines and not blocks: what goes on a line below, in letters of the same size, is the same block.
    let mut block: Option<([f32; 4], f32)> = None;
    for item in &t.scene.items {
        match item {
            Item::Picture { id, area, .. } if t.brush.has(*id) => {
                let a = seen(*area);
                if a < w * h {
                    most = most.max(a);
                }
            }
            Item::Text { text: l } => {
                let own = [l.x, l.y - l.size, l.w, l.size * 1.3];
                block = Some(match block {
                    Some((r, size)) if size == l.size && own[1] >= r[1] - 1.0 && own[1] < r[1] + r[3] + size && own[0] < r[0] + r[2] + size && own[0] + own[2] > r[0] - size => {
                        let (x, y) = (r[0].min(own[0]), r[1].min(own[1]));
                        ([x, y, (r[0] + r[2]).max(own[0] + own[2]) - x, (r[1] + r[3]).max(own[1] + own[3]) - y], size)
                    }
                    _ => (own, l.size),
                });
                most = most.max(block.map_or(0.0, |b| seen(b.0)));
            }
            _ => {}
        }
    }
    most
}

/// What was drawn just now, for the times of a page. LATE says that some of it comes with the next frame.
pub fn drawn(t: &mut Tab, size: (f32, f32), late: bool) {
    if t.drawn.whole || t.turn <= t.drawn.from && !t.gone {
        return;
    }
    let now = now();
    if !t.drawn.first && t.scene.items.iter().any(|i| matches!(i, Item::Text { .. } | Item::Picture { .. })) {
        t.drawn.first = true;
        say(&format!("first {now:.3}"));
    }
    let most = largest(t, size);
    if most > t.drawn.most {
        t.drawn.most = most;
        say(&format!("largest {now:.3}"));
    }
    if t.done && !late {
        t.drawn = Drawn { whole: true, ..t.drawn };
        say(&format!("whole {now:.3}"));
    }
}
