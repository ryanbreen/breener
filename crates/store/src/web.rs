//! What pages store for themselves: `localStorage`, which stays, and `sessionStorage`, which ends with its tab. Keys and
//! values are bytes here, so that whoever speaks for a script can keep its strings as they are.
//!
//! A page's process gets the area of its own origin as a whole, answers its scripts from that, and sends each change. It
//! never names an origin itself: the process that keeps these files knows whose page it is.

use crate::{folder, Log, State};
use breener_wire::{wire, Bytes};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

/// How many bytes the keys and values of one origin can have.
pub const MOST_OF_ONE: usize = 5 << 20;
/// How much room the files of all have. When it is full, those that were not written for the longest time go.
const MOST: u64 = 256 << 20;
/// How many areas are held in memory, and how many of tabs there can be.
const OPEN: usize = 32;
const SESSIONS: usize = 256;

wire! {
    enum Change {
        Set { key: Bytes, value: Bytes } = 1,
        Remove { key: Bytes } = 2,
        Clear = 3,
    }
}

/// The keys and values of one origin. Their order stays as it is as long as none comes or goes.
#[derive(Default)]
pub struct Area {
    at: HashMap<Arc<[u8]>, usize>,
    all: Vec<(Arc<[u8]>, Vec<u8>)>,
    size: usize,
}
impl Area {
    pub fn len(&self) -> usize {
        self.all.len()
    }
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    pub fn key(&self, n: usize) -> Option<&[u8]> {
        self.all.get(n).map(|e| &*e.0)
    }
    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.at.get(key).map(|n| &*self.all[*n].1)
    }
    /// Whether there is room for this, which a script has to be told before it changes anything.
    pub fn has_room(&self, c: &Change) -> bool {
        let Change::Set { key, value } = c else { return true };
        let old = self.get(&key.0).map_or(0, |v| v.len() + key.0.len());
        self.size - old + key.0.len() + value.0.len() <= MOST_OF_ONE
    }
}
impl State for Area {
    type Change = Change;
    /// A change that has no room is none.
    fn apply(&mut self, c: Change) {
        if !self.has_room(&c) {
            return;
        }
        match c {
            Change::Set { key, value } => {
                self.size += value.0.len();
                if let Some(n) = self.at.get(&*key.0) {
                    self.size -= self.all[*n].1.len();
                    self.all[*n].1 = value.0;
                    return;
                }
                self.size += key.0.len();
                let key: Arc<[u8]> = key.0.into();
                self.at.insert(key.clone(), self.all.len());
                self.all.push((key, value.0));
            }
            Change::Remove { key } => {
                if let Some(n) = self.at.remove(&*key.0) {
                    let (key, value) = self.all.swap_remove(n);
                    self.size -= key.len() + value.len();
                    if let Some(moved) = self.all.get(n) {
                        self.at.insert(moved.0.clone(), n);
                    }
                }
            }
            Change::Clear => *self = Self::default(),
        }
    }
    fn whole(&self) -> Vec<Change> {
        self.all.iter().map(|(k, v)| Change::Set { key: Bytes(k.to_vec()), value: Bytes(v.clone()) }).collect()
    }
}

/// The areas of all origins. Without a folder, all of them end with the program.
#[derive(Default)]
pub struct Areas {
    folder: Option<PathBuf>,
    lasting: HashMap<String, (Log<Area>, u64)>,
    sessions: HashMap<(u32, String), (Area, u64)>,
    turn: u64,
}
impl Areas {
    pub fn open(path: PathBuf) -> Self {
        Self { folder: folder(&path).ok().map(|()| path), ..Self::default() }
    }
    /// A file for an origin such as `https://site.example:8443`.
    fn file(&self, origin: &str) -> Option<PathBuf> {
        let name = origin.replace("://", "_").replace(':', "_");
        let good = name.len() < 200 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'[' | b']'));
        self.folder.as_ref().filter(|_| good).map(|f| f.join(name + ".area"))
    }
    /// What `localStorage` of an origin is.
    pub fn lasting(&mut self, origin: &str) -> &mut Log<Area> {
        self.turn += 1;
        // One without a file stays, as it would be lost.
        if self.lasting.len() >= OPEN && !self.lasting.contains_key(origin) {
            let old = self.lasting.iter().filter(|(_, a)| a.0.is_kept()).min_by_key(|(_, a)| a.1).map(|(k, _)| k.clone());
            old.and_then(|k| self.lasting.remove(&k));
        }
        let file = self.file(origin);
        if file.as_ref().is_some_and(|f| !f.exists()) {
            self.make_room();
        }
        let area = self.lasting.entry(origin.to_owned()).or_insert_with(|| (file.map_or_else(Log::default, |f| Log::open(&f)), 0));
        area.1 = self.turn;
        &mut area.0
    }
    /// What `sessionStorage` of an origin is in a tab.
    pub fn session(&mut self, tab: u32, origin: &str) -> &mut Area {
        self.turn += 1;
        let key = (tab, origin.to_owned());
        if self.sessions.len() >= SESSIONS && !self.sessions.contains_key(&key) {
            let old = self.sessions.iter().min_by_key(|(_, a)| a.1).map(|(k, _)| k.clone());
            old.and_then(|k| self.sessions.remove(&k));
        }
        let area = self.sessions.entry(key).or_default();
        area.1 = self.turn;
        &mut area.0
    }
    pub fn close(&mut self, tab: u32) {
        self.sessions.retain(|k, _| k.0 != tab);
    }
    fn files(&self) -> Vec<(SystemTime, u64, PathBuf)> {
        let all = self.folder.as_ref().and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten();
        let ours = all.filter(|e| e.path().extension().is_some_and(|x| x == "area" || x == "new"));
        ours.filter_map(|e| e.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), e.path())))).collect()
    }
    fn make_room(&mut self) {
        let mut all = self.files();
        all.sort();
        let mut size: u64 = all.iter().map(|f| f.1).sum();
        for (_, own, path) in all {
            if size + (MOST_OF_ONE as u64) < MOST {
                break;
            }
            let held: Vec<PathBuf> = self.lasting.keys().filter_map(|o| self.file(o)).collect();
            if !held.contains(&path) {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(path.with_extension("lock"));
                size -= own;
            }
        }
    }
    /// Forget the areas that were changed at this time or later, and those of all tabs.
    pub fn clear(&mut self, since: SystemTime) -> io::Result<()> {
        let mut out = Ok(());
        self.lasting.clear();
        self.sessions.clear();
        for (_, _, path) in self.files().into_iter().filter(|f| f.0 >= since) {
            let _ = std::fs::remove_file(path.with_extension("lock"));
            out = out.and(std::fs::remove_file(path));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(key: &str, value: &str) -> Change {
        Change::Set { key: Bytes(key.into()), value: Bytes(value.into()) }
    }

    #[test]
    fn areas() {
        let dir = crate::tests::place("areas");
        let mut all = Areas::open(dir.join("web"));
        let one = all.lasting("https://one.example");
        for (k, v) in [("a", "1"), ("b", "2"), ("c", "3"), ("a", "4")] {
            one.change(set(k, v)).unwrap();
        }
        one.change(Change::Remove { key: Bytes("b".into()) }).unwrap();
        assert_eq!((one.len(), one.get(b"a"), one.get(b"b"), one.key(1)), (2, Some(&b"4"[..]), None, Some(&b"c"[..])));
        let big = set("big", &"x".repeat(MOST_OF_ONE - 6));
        assert!(!one.has_room(&big) && one.has_room(&set("big", &"x".repeat(MOST_OF_ONE - 7))));
        one.change(big).unwrap();
        assert_eq!(one.size, 4);
        assert!(all.lasting("https://one.example:8443").is_empty());
        all.session(1, "https://one.example").apply(set("s", "1"));
        assert!(all.session(2, "https://one.example").is_empty());
        all.close(1);
        assert!(all.session(1, "https://one.example").is_empty());
        // Many more origins than are held, and every one is found again.
        for n in 0..OPEN * 2 {
            all.lasting(&format!("https://s{n}.example")).change(set("n", &n.to_string())).unwrap();
        }
        assert_eq!(all.lasting.len(), OPEN);
        for n in 0..OPEN * 2 {
            assert_eq!(all.lasting(&format!("https://s{n}.example")).get(b"n"), Some(n.to_string().as_bytes()));
        }
        drop(all);
        let mut all = Areas::open(dir.join("web"));
        assert_eq!(all.lasting("https://one.example").get(b"c"), Some(&b"3"[..]));
        all.clear(SystemTime::UNIX_EPOCH).unwrap();
        assert!(all.lasting("https://one.example").is_empty() && all.files().len() == 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
