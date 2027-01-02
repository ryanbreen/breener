//! Where a person has been, what they want to find again, and what was open when the window closed.

use crate::{Log, State};
use breener_wire::wire;
use std::collections::HashMap;
use std::io;

/// How many places are remembered. When there are more, the tenth that was left alone for the longest time goes at once.
const MOST: usize = 20_000;
/// An address that is longer, as one with a whole picture in it, is nobody's way back.
const LONGEST: usize = 2048;
const MOST_MARKS: usize = 10_000;

wire! {
    struct Place {
        url: String,
        title: String,
        /// When a person was there for the last time, how often in all, and how often after typing it.
        last: i64,
        count: u32,
        typed: u32,
    }
}
wire! {
    enum Change {
        Visit { url: String, title: String, at: i64, typed: bool } = 1,
        Title { url: String, title: String } = 2,
        Whole { place: Place } = 3,
        Clear { since: i64 } = 4,
    }
}

#[derive(Default)]
pub struct Places(HashMap<String, Place>);
impl State for Places {
    type Change = Change;
    fn apply(&mut self, c: Change) {
        match c {
            Change::Visit { url, title, at, typed } => {
                let p = self.0.entry(url.clone()).or_insert(Place { url, title: String::new(), last: 0, count: 0, typed: 0 });
                if !title.is_empty() {
                    p.title = title;
                }
                p.last = p.last.max(at);
                p.count = p.count.saturating_add(1);
                p.typed = p.typed.saturating_add(u32::from(typed));
                if self.0.len() > MOST {
                    let mut times: Vec<i64> = self.0.values().map(|p| p.last).collect();
                    let (_, edge, _) = times.select_nth_unstable(MOST / 10);
                    let edge = *edge;
                    self.0.retain(|_, p| p.last > edge || p.last == at);
                }
            }
            Change::Title { url, title } => {
                if let Some(p) = self.0.get_mut(&url) {
                    p.title = title;
                }
            }
            Change::Whole { place } => drop(self.0.insert(place.url.clone(), place)),
            // Of a place that was visited before and since, nothing stays: it would say that somebody was there often.
            Change::Clear { since } => self.0.retain(|_, p| p.last < since),
        }
    }
    fn whole(&self) -> Vec<Change> {
        self.0.values().map(|p| Change::Whole { place: p.clone() }).collect()
    }
}
fn short(text: &str) -> String {
    text.chars().take(300).collect()
}

/// The history of one person.
pub type History = Log<Places>;
impl History {
    pub fn visit(&mut self, url: &str, title: &str, at: i64, typed: bool) -> io::Result<()> {
        if url.len() > LONGEST || !url.starts_with("http") {
            return Ok(());
        }
        self.change(Change::Visit { url: url.to_owned(), title: short(title), at, typed })
    }
    pub fn title(&mut self, url: &str, title: &str) -> io::Result<()> {
        match self.0.get(url) {
            Some(p) if p.title != short(title) => self.change(Change::Title { url: url.to_owned(), title: short(title) }),
            _ => Ok(()),
        }
    }
    pub fn clear(&mut self, since: i64) -> io::Result<()> {
        self.change_here(Change::Clear { since });
        self.wipe()
    }
    /// Whether somebody was there, as far as this still knows.
    pub fn has(&self, url: &str) -> bool {
        self.0.contains_key(url)
    }
    /// The places that were visited last, the newest first, with all these words in their title or address.
    pub fn latest(&self, words: &str, most: usize) -> Vec<&Place> {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        let mut all: Vec<&Place> = self.0.values().filter(|p| words.iter().all(|w| p.url.to_lowercase().contains(w) || p.title.to_lowercase().contains(w))).collect();
        all.sort_by(|a, b| (b.last, &a.url).cmp(&(a.last, &b.url)));
        all.truncate(most);
        all
    }
    /// The address that somebody means who began to type it: one that was typed before, or visited often.
    pub fn meant(&self, start: &str) -> Option<&Place> {
        if start.is_empty() {
            return None;
        }
        let fits = |p: &&Place| bare(&p.url).is_some_and(|b| b.starts_with(start)) || p.url.starts_with(start) && start.contains("//");
        let all = self.0.values().filter(fits).filter(|p| p.typed > 0 || p.count > 2);
        all.max_by(|a, b| (a.typed, a.count, b.url.len(), &b.url).cmp(&(b.typed, b.count, a.url.len(), &a.url)))
    }
}
/// An address as people type it.
pub fn bare(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    Some(rest.strip_prefix("www.").unwrap_or(rest))
}

wire! {
    struct Mark {
        url: String,
        title: String,
        at: i64,
    }
}
wire! {
    enum Marking {
        Add { mark: Mark } = 1,
        Drop { url: String } = 2,
    }
}
/// Bookmarks in the order in which they were made.
#[derive(Default)]
pub struct Marks(pub Vec<Mark>);
impl State for Marks {
    type Change = Marking;
    fn apply(&mut self, c: Marking) {
        match c {
            Marking::Add { mark } => match self.0.iter().position(|m| m.url == mark.url) {
                Some(n) => self.0[n] = mark,
                None if self.0.len() < MOST_MARKS => self.0.push(mark),
                None => {}
            },
            Marking::Drop { url } => self.0.retain(|m| m.url != url),
        }
    }
    fn whole(&self) -> Vec<Marking> {
        self.0.iter().map(|m| Marking::Add { mark: m.clone() }).collect()
    }
}
impl Marks {
    pub fn has(&self, url: &str) -> bool {
        self.0.iter().any(|m| m.url == url)
    }
}

wire! {
    /// One step in the way of a tab.
    struct Step {
        url: String,
        title: String,
        scroll: f32,
    }
}
wire! {
    struct Kept {
        at: u32,
        steps: Vec<Step>,
    }
}
wire! {
    struct Window {
        shown: u32,
        tabs: Vec<Kept>,
    }
}
/// The tabs of the last window. What was sent with a form is not among it, as that may be a secret.
#[derive(Default)]
pub struct Tabs(pub Option<Window>);
impl State for Tabs {
    type Change = Window;
    fn apply(&mut self, c: Window) {
        self.0 = Some(c);
    }
    fn whole(&self) -> Vec<Window> {
        self.0.clone().into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let dir = crate::tests::place("places");
        let mut h = History::open(&dir.join("history"));
        for (url, title, at, typed) in [
            ("https://www.one.example/", "One", 10, true), ("https://one.example/deep/", "Deep", 20, false), ("https://two.example/", "Two and one", 30, false),
            ("data:text/html,x", "No", 31, true), ("https://www.one.example/", "", 32, false),
        ] {
            h.visit(url, title, at, typed).unwrap();
        }
        let urls = |h: &History, w: &str| -> Vec<String> { h.latest(w, 9).iter().map(|p| bare(&p.url).unwrap().to_owned()).collect() };
        assert_eq!(urls(&h, ""), ["one.example/", "two.example/", "one.example/deep/"]);
        assert_eq!(urls(&h, "TWO one"), ["two.example/"]);
        assert_eq!(h.meant("on").unwrap().title, "One");
        assert!(h.meant("tw").is_none() && h.meant("").is_none());
        drop(h);
        let mut h = History::open(&dir.join("history"));
        assert_eq!(h.latest("", 1)[0].count, 2);
        h.clear(25).unwrap();
        assert_eq!(urls(&h, ""), ["one.example/deep/"]);
        for n in 0..MOST + 5 {
            h.change_here(Change::Visit { url: format!("https://x.example/{n}"), title: String::new(), at: 100 + n as i64, typed: false });
        }
        assert!(h.0.len() <= MOST && h.0.len() > MOST / 2 && h.0.contains_key(&format!("https://x.example/{}", MOST + 4)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
