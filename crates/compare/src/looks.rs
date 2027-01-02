//! How pages look: each in all three browsers at once, the places of its elements, and its pictures.

use crate::browsers::{self, Browser, Programs, BREENER, CHROME, NAMES, SAFARI};
use crate::group::group;
use crate::pixels::{differ, Picture};
use crate::places::{self, Cause, Element, Off};
use crate::screen::Screen;
use crate::serve::Page;
use crate::wire::base64;
use crate::{note, Failed};
use libjson::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A cause as it is told to somebody.
#[derive(Clone, Debug)]
pub struct Told {
    pub name: String,
    pub text: String,
    pub path: Vec<u32>,
    pub kind: &'static str,
    pub is: f64,
    pub should: [f64; 2],
    pub weight: usize,
    pub group: String,
}

#[derive(Clone, Debug)]
pub struct Looked {
    pub page: Page,
    /// Of each pair (Breener with Safari, Breener with Chrome, and those two with each other): how many things there are and are off, and the share of points that differ.
    pub off: [Off; 3],
    pub differs: [f64; 3],
    /// How high the page is in each.
    pub high: [f64; 3],
    pub causes: Vec<Told>,
    /// The nearer one of the two others.
    pub near: usize,
    /// Breener, Safari, Chrome, and Breener with what differs from the nearer one, as data of a page.
    pub pictures: Vec<String>,
}
impl Looked {
    /// How far Breener is from the nearer one, in percent: the mean of the places that are wrong by themselves and of the
    /// points. And how far the two are from each other, which is the yardstick.
    pub fn far(&self) -> (f64, f64) {
        let of = |n: usize| (self.off[n].own_share() + self.differs[n]) / 2.0;
        (of(0).min(of(1)), of(2))
    }
    pub fn done(&self) -> bool {
        let (own, yard) = self.far();
        own <= yard + 0.05
    }
}

struct Seen {
    places: String,
    picture: Picture,
    high: f64,
}
fn see(b: &mut dyn Browser, page: &Page, size: (u32, u32), views: u32) -> Result<Seen, Failed> {
    b.open(&page.url, false)?;
    b.rest()?;
    let places = b.places()?;
    let high = places::read(&places).iter().filter_map(|e| e.place).map(|p| p[1] + p[3]).fold(0.0, f64::max);
    let mut picture = Picture::default();
    for n in 0..views {
        let y = f64::from(n * size.1);
        if n > 0 && y >= high {
            break;
        }
        let at = if n > 0 { b.scroll(y)? } else { 0.0 };
        picture.put(&Picture::read(&b.picture()?)?, at.round() as usize);
        if at < y {
            break;
        }
    }
    Ok(Seen { places, picture, high })
}

/// A picture as the data of a page, made small by the system's own program.
fn shown(p: &Picture, scratch: &Path, name: &str) -> Result<String, Failed> {
    let (from, to): (PathBuf, PathBuf) = (scratch.join(format!("{name}.png")), scratch.join(format!("{name}.jpg")));
    let small = if p.h > 1000 { p.half() } else { p.clone() };
    std::fs::write(&from, small.png()?)?;
    Command::new("/usr/bin/sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "60"]).arg(&from).arg("--out").arg(&to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    let bytes = std::fs::read(&to)?;
    let _ = (std::fs::remove_file(&from), std::fs::remove_file(&to));
    Ok(format!("data:image/jpeg;base64,{}", base64(&bytes)))
}

/// Causes that are there beside both of the others. Where the two do not agree, nobody is wrong.
fn beside_both(own: &[Element], others: [&[Element]; 2]) -> (Vec<(Cause, f64)>, [Vec<Off>; 2]) {
    let pairs = others.map(|o| places::pairs(own, o));
    let found = [0, 1].map(|n| places::causes(own, others[n], &pairs[n]));
    let off = [0, 1].map(|n| places::off(own, others[n], &pairs[n]));
    let near = usize::from(places::sum(&off[1]).own < places::sum(&off[0]).own);
    let both = found[near].iter().filter_map(|c| Some((c.clone(), found[1 - near].iter().find(|o| o.element == c.element && o.kind == c.kind)?.should))).collect();
    (both, off)
}

/// One page beside another in each browser by itself, and what moved from the one to the other.
pub fn pair(programs: &Programs, views: u32, a: &Page, b: &Page) -> Result<(), Failed> {
    // Breener says nothing of how its boxes stand in each other, so it takes that from one of the others, which come first.
    let mut told: Vec<Element> = Vec::new();
    for which in [CHROME, SAFARI, BREENER] {
        let name = NAMES[which];
        let mut browser = browsers::start(which, programs)?;
        let seen = see(browser.as_mut(), a, programs.size, views).and_then(|a| Ok([a, see(browser.as_mut(), b, programs.size, views)?]));
        browser.quit();
        let seen = seen?;
        let [mut from, to] = [0, 1].map(|n: usize| places::read(&seen[n].places));
        if which == BREENER {
            let same = places::pairs(&from, &told);
            for (e, n) in from.iter_mut().zip(same) {
                if let Some(o) = n.map(|n| &told[n]) {
                    (e.display, e.position, e.float) = (o.display.clone(), o.position.clone(), o.float.clone());
                }
            }
        }
        let pairs = places::pairs(&to, &from);
        let all = places::sum(&places::off(&to, &from, &pairs));
        let (points, _) = differ(&seen[0].picture, &seen[1].picture);
        println!("{name}: {} of {} things moved, {} of them by themselves, and {points:.3} percent of the points differ", all.off, all.all, all.own);
        for c in places::causes(&to, &from, &pairs) {
            let path: Vec<String> = places::path(&to, c.element).iter().map(u32::to_string).collect();
            println!("  element {}: {}, {} and not {}", path.join("/"), c.kind.name(), c.is, c.should);
        }
        told = from;
    }
    Ok(())
}

pub struct Looks<'a> {
    pub programs: &'a Programs,
    pub views: u32,
    open: [Option<Box<dyn Browser + Send>>; 3],
    pub versions: [String; 3],
    /// A page with all colors, and what became of them in both others.
    colors: String,
    screens: [Option<Screen>; 3],
}
impl<'a> Looks<'a> {
    pub fn new(programs: &'a Programs, views: u32, colors: String) -> Self {
        Self { programs, views, open: [None, None, None], versions: Default::default(), colors, screens: [None, None, None] }
    }
    pub fn quit(&mut self) {
        self.open.iter_mut().filter_map(Option::take).for_each(|mut b| b.quit());
    }
    /// One page in all three, and the work that is left for its pictures, which needs no browser.
    fn page(&mut self, page: &Page) -> Result<(Looked, [Picture; 3]), Failed> {
        let (programs, views, colors) = (self.programs, self.views, &self.colors);
        let seen: Vec<Result<Seen, String>> = std::thread::scope(|s| {
            let all: Vec<_> = self.open.iter_mut().zip(&mut self.screens).enumerate().map(|(which, (b, screen))| {
                s.spawn(move || {
                    let mut once = || -> Result<Seen, Failed> {
                        if b.is_none() {
                            let b = b.insert(browsers::start(which, programs)?);
                            if which > 0 && screen.is_none() {
                                b.open(colors, false)?;
                                b.rest()?;
                                *screen = Screen::read(&Picture::read(&b.picture()?)?, programs.size.0);
                            }
                        }
                        see(b.as_mut().ok_or("no browser")?.as_mut(), page, programs.size, views)
                    };
                    once().map_err(|e| {
                        // The next page gets a new one.
                        if let Some(mut b) = b.take() {
                            b.quit();
                        }
                        format!("{}: {e}", NAMES[which])
                    })
                })
            }).collect();
            all.into_iter().map(|t| t.join().unwrap_or_else(|_| Err("a thread ended".into()))).collect()
        });
        for (which, b) in self.open.iter().enumerate() {
            if let Some(b) = b.as_ref().filter(|_| self.versions[which].is_empty()) {
                self.versions[which] = b.version();
            }
        }
        let mut all = Vec::new();
        for s in seen {
            all.push(s?);
        }
        if let Some(folder) = &programs.raw {
            for (s, name) in all.iter().zip(NAMES) {
                std::fs::write(folder.join(format!("{}-{name}.txt", page.name)), &s.places)?;
            }
        }
        let mut lists: Vec<Vec<Element>> = all.iter().map(|s| places::read(&s.places)).collect();
        places::uncut(&mut lists);
        let (causes, off) = beside_both(&lists[0], [&lists[1], &lists[2]]);
        let between = places::off(&lists[1], &lists[2], &places::pairs(&lists[1], &lists[2]));
        let sums = [places::sum(&off[0]), places::sum(&off[1]), places::sum(&between)];
        let near = usize::from(sums[1].own < sums[0].own);
        let plain: Vec<Cause> = causes.iter().map(|c| c.0.clone()).collect();
        let weights = places::weigh(&plain, &off[near]);
        let paths: Vec<Vec<u32>> = plain.iter().flat_map(|c| {
            let own = places::path(&lists[0], c.element);
            let up = own[..own.len().saturating_sub(1)].to_vec();
            [own, up]
        }).collect();
        let looks = match self.open[near + 1].as_mut() {
            Some(b) if !paths.is_empty() => b.looks(&paths)?,
            _ => Vec::new(),
        };
        let none = Value::Null;
        let told = causes.iter().enumerate().map(|(n, (c, other))| {
            let (look, around) = (looks.get(2 * n).unwrap_or(&none), looks.get(2 * n + 1).unwrap_or(&none));
            let text = |k: &str| look[k].as_str().unwrap_or("").to_owned();
            Told {
                name: text("name"),
                text: text("text"),
                path: paths[2 * n].clone(),
                kind: c.kind.name(),
                is: c.is,
                should: if near == 0 { [c.should, *other] } else { [*other, c.should] },
                weight: weights[n],
                group: group(c.kind, look, around),
            }
        }).collect();
        let high = [all[0].high, all[1].high, all[2].high];
        let looked = Looked { page: page.clone(), off: sums, differs: [0.0; 3], high, causes: told, near: near + 1, pictures: Vec::new() };
        let mut pictures = all.into_iter().map(|s| s.picture);
        let pictures = [0; 3].map(|_| pictures.next().unwrap_or_default());
        Ok((looked, pictures))
    }

    pub fn all(&mut self, pages: &[Page]) -> Vec<Looked> {
        let scratch = self.programs.scratch.clone();
        std::thread::scope(|s| {
            let (mut work, mut ready) = (Vec::new(), Vec::new());
            for (n, page) in pages.iter().enumerate() {
                note(&format!("looks, {} of {}: {}", n + 1, pages.len(), page.name));
                let done = self.page(page).or_else(|e| {
                    eprintln!("compare: {}: {e}; once more", page.name);
                    self.page(page)
                });
                let (mut looked, pictures) = match done {
                    Ok(d) => d,
                    Err(e) => {
                        eprintln!("compare: {}: {e}", page.name);
                        continue;
                    }
                };
                // Not more than some at once, for the memory that they take.
                if work.len() >= 4 {
                    let first: std::thread::ScopedJoinHandle<'_, Looked> = work.remove(0);
                    ready.extend(first.join());
                }
                let (scratch, screens) = (&scratch, self.screens.clone());
                work.push(s.spawn(move || {
                    let mut marked = Vec::new();
                    // Breener's picture as each of the others has it from the screen.
                    let [own, safari, chrome] = pictures;
                    let as_in = |which: usize| screens[which].as_ref().map_or_else(|| own.clone(), |s| s.show(&own));
                    let own = [as_in(1), as_in(2)];
                    let sides = [(&own[0], &safari), (&own[1], &chrome), (&safari, &chrome)];
                    for (n, (a, b)) in sides.into_iter().enumerate() {
                        let (share, picture) = differ(a, b);
                        looked.differs[n] = share;
                        marked.push(picture);
                    }
                    let near = if looked.near == SAFARI { 0 } else { 1 };
                    for (k, p) in [&own[near], &safari, &chrome, &marked[near]].into_iter().enumerate() {
                        looked.pictures.push(shown(p, scratch, &format!("{n}-{k}")).unwrap_or_default());
                    }
                    looked
                }));
            }
            ready.extend(work.into_iter().filter_map(|w| w.join().ok()));
            ready
        })
    }
}

impl Told {
    pub fn json(&self) -> Value {
        json!({
            "name": self.name.clone(), "text": self.text.clone(), "path": self.path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("/"),
            "kind": self.kind, "is": self.is, "safari": self.should[0], "chrome": self.should[1], "weight": self.weight, "group": self.group.clone(),
        })
    }
}
