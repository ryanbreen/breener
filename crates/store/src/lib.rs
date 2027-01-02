//! What a browser keeps for one person: cookies, places that were visited, bookmarks, open tabs, and what pages store
//! for themselves. Each kind is a value in memory with a file beside it, and the two are always changed together.
//!
//! A file is a list of changes with a sum behind each one. A change is added at its end, and now and then the whole file
//! is written anew beside the old one and takes its place in one step. A crash at any moment leaves the changes up to some
//! point, and never half of one. When the disk is full, the value in memory goes on, and the next change tries to
//! write all of it. Nobody but the owner can read any of these files.

pub mod cookies;
pub mod past;
pub mod web;

use breener_wire::{Reader, Wire};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A value that is made of its changes.
pub trait State: Default {
    type Change: Wire;
    fn apply(&mut self, c: Self::Change);
    /// Changes that make this value out of nothing.
    fn whole(&self) -> Vec<Self::Change>;
}

const NAME: &[u8; 8] = b"Breener1";
/// A file that is longer makes no sense, and is not read.
const LONGEST: u64 = 256 << 20;
/// A file is written anew when it has grown by so much, and to this many times of what it was.
const ROOM: u64 = 256 << 10;
const TIMES: u64 = 3;

/// A value and its file.
pub struct Log<S> {
    state: S,
    /// None if nothing is kept beyond this program, or if another one has the file.
    place: Option<Place>,
    /// Why this program cannot write the file, though there is one.
    barred: Option<String>,
}
struct Place {
    path: PathBuf,
    file: Option<File>,
    _lock: File,
    /// How long the file is, and how long it was when it was written as a whole.
    size: u64,
    base: u64,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Make a folder that is for its owner alone.
pub fn folder(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    if std::fs::metadata(path)?.permissions().mode() & 0o77 != 0 {
        std::fs::set_permissions(path, PermissionsExt::from_mode(0o700))?;
    }
    Ok(())
}
/// Open a file that is for its owner alone, with nothing in it if it is to be ANEW.
pub fn open(path: &Path, anew: bool) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(anew).mode(0o600).open(path)?;
    if file.metadata()?.permissions().mode() & 0o77 != 0 {
        file.set_permissions(PermissionsExt::from_mode(0o600))?;
    }
    Ok(file)
}
/// The hash of Fowler, Noll, and Vo, in 64 bits. It finds a record that was cut off, and is no secret.
fn sum(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}
fn record(c: &impl Wire, out: &mut Vec<u8>) {
    let mut own = Vec::new();
    c.put(&mut own);
    out.extend((own.len() as u32).to_le_bytes());
    out.extend(sum(&own).to_le_bytes());
    out.extend(own);
}

/// The steps of writing, so that a test can end the program at each of them.
fn step(what: &mut dyn FnMut(Option<usize>) -> io::Result<()>) -> io::Result<()> {
    #[cfg(test)]
    if let Some(n) = tests::cut() {
        let _ = what(Some(n));
        return Err(io::Error::other("the power went off"));
    }
    what(None)
}
fn write(file: &mut File, data: &[u8]) -> io::Result<()> {
    step(&mut |cut| file.write_all(&data[..cut.unwrap_or(data.len()).min(data.len())]))
}

impl Place {
    /// Write everything into a new file, which takes the place of the old one.
    fn renew(&mut self, all: &[u8]) -> io::Result<()> {
        let part = self.path.with_extension("new");
        let mut file = open(&part, true)?;
        write(&mut file, all)?;
        step(&mut |cut| if cut.is_none() { file.sync_all() } else { Ok(()) })?;
        step(&mut |cut| if cut.is_none_or(|c| c > 0) { std::fs::rename(&part, &self.path) } else { Ok(()) })?;
        // So that the new name is there after the power went off. Without it, the old file is.
        if let Some(dir) = self.path.parent().and_then(|d| File::open(d).ok()) {
            let _ = dir.sync_all();
        }
        (self.file, self.size, self.base) = (Some(file), all.len() as u64, all.len() as u64);
        Ok(())
    }
    /// Leave nothing in the file, nor in one that was never finished.
    fn empty(&mut self) -> io::Result<()> {
        step(&mut |cut| if cut.is_none() { open(&self.path, true)?.sync_all() } else { Ok(()) })?;
        let _ = std::fs::remove_file(self.path.with_extension("new"));
        Ok(())
    }
    fn add(&mut self, data: &[u8]) -> io::Result<()> {
        let Some(file) = &mut self.file else { return Err(io::ErrorKind::NotFound.into()) };
        if let Err(e) = write(file, data) {
            // What stands there now is no change, and nothing may come behind it.
            let _ = file.set_len(self.size);
            self.file = None;
            return Err(e);
        }
        self.size += data.len() as u64;
        Ok(())
    }
}

impl<S: State> Default for Log<S> {
    fn default() -> Self {
        Self { state: S::default(), place: None, barred: None }
    }
}
impl<S: State> std::ops::Deref for Log<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.state
    }
}
impl<S: State> Log<S> {
    /// The value of a file, or an empty one if there is none or if it makes no sense.
    pub fn open(path: &Path) -> Self {
        let mut new = Self::default();
        let good = new.read(path).unwrap_or(0);
        let place = || -> io::Result<Place> {
            if let Some(dir) = path.parent() {
                folder(dir)?;
            }
            let lock = lock(path)?;
            let file = open(path, false)?;
            // The start of a change that never came to its end.
            let whole = good >= NAME.len() as u64 && file.set_len(good).is_ok();
            let mut file = Some(file).filter(|_| whole);
            if let Some(f) = &mut file {
                io::Seek::seek(f, io::SeekFrom::End(0))?;
            }
            Ok(Place { path: path.to_owned(), file, _lock: lock, size: good, base: good / TIMES })
        };
        match place() {
            Ok(p) => new.place = Some(p),
            Err(e) => new.barred = Some(barred(&e)),
        }
        new
    }
    /// Read what is there, and say how much of it is good.
    fn read(&mut self, path: &Path) -> io::Result<u64> {
        let mut all = Vec::new();
        let file = File::open(path)?;
        if file.metadata()?.len() > LONGEST {
            return Ok(0);
        }
        file.take(LONGEST).read_to_end(&mut all)?;
        let Some(mut rest) = all.strip_prefix(NAME) else { return Ok(0) };
        while let Some((head, more)) = rest.split_at_checked(12) {
            let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let Some((own, next)) = more.split_at_checked(n) else { break };
            if sum(own).to_le_bytes() != head[4..] {
                break;
            }
            // One that this version cannot read is left out, and those behind it count.
            let mut r = Reader(own, LONGEST as usize);
            if let Some(c) = S::Change::take(&mut r).filter(|_| r.0.is_empty()) {
                self.state.apply(c);
            }
            rest = next;
        }
        Ok((all.len() - rest.len()) as u64)
    }
    /// Whether this is written down.
    pub fn is_kept(&self) -> bool {
        self.place.as_ref().is_some_and(|p| p.file.is_some())
    }

    /// Change the value, and write that down. The value changes in any case.
    pub fn change(&mut self, c: S::Change) -> io::Result<()> {
        self.change_all(vec![c])
    }
    /// Several changes, which are all there after a crash, or those up to one of them.
    pub fn change_all(&mut self, all: Vec<S::Change>) -> io::Result<()> {
        let mut data = Vec::new();
        for c in &all {
            if self.place.is_some() {
                record(c, &mut data);
            }
        }
        all.into_iter().for_each(|c| self.state.apply(c));
        let Some(p) = &mut self.place else { return Ok(()) };
        if p.file.is_some() && p.size + (data.len() as u64) < p.base * TIMES + ROOM {
            return p.add(&data);
        }
        self.renew()
    }
    /// Write a change down, and leave the value as it is.
    fn write_only(&mut self, c: S::Change) -> io::Result<()> {
        let mut data = Vec::new();
        record(&c, &mut data);
        match &mut self.place {
            Some(p) if p.file.is_some() => p.add(&data),
            _ => Ok(()),
        }
    }
    /// A change that only this program knows of.
    pub fn change_here(&mut self, c: S::Change) {
        self.state.apply(c);
    }
    /// Write the whole file anew, after which nothing is in it that the value does not have.
    pub fn renew(&mut self) -> io::Result<()> {
        let Some(p) = &mut self.place else { return Ok(()) };
        let mut all = NAME.to_vec();
        self.state.whole().iter().for_each(|c| record(c, &mut all));
        p.renew(&all)
    }
    /// The same after something was cleared. It is done only when nothing of that stands in the file any more, and
    /// otherwise this says why. What could not be written now is written with the next change.
    pub fn wipe(&mut self) -> io::Result<()> {
        if let Some(why) = &self.barred {
            return Err(io::Error::other(why.clone()));
        }
        let done = self.renew();
        let Some(p) = &mut self.place else { return done };
        done.or_else(|e| {
            p.file = None;
            // To leave nothing takes no room, so that works on a full disk too.
            if self.state.whole().is_empty() { p.empty() } else { Err(e) }
        })
    }
}
/// Why a file cannot be written, as the one reads it who wanted that.
pub fn barred(e: &io::Error) -> String {
    if e.kind() == io::ErrorKind::WouldBlock { "another Breener is open and has them".into() } else { e.to_string() }
}
/// The lock beside a file, which the first program has until its end.
pub fn lock(path: &Path) -> io::Result<File> {
    let lock = open(&path.with_extension("lock"), false)?;
    lock.try_lock().map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))?;
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::BTreeMap;

    thread_local! {
        /// After how many steps the power goes off, how many bytes of that step are written, and whether it is off.
        static CUT: Cell<Option<(usize, usize, bool)>> = const { Cell::new(None) };
    }
    pub(crate) fn cut() -> Option<usize> {
        match CUT.get()? {
            (_, _, true) => Some(0),
            (0, n, _) => {
                CUT.set(Some((0, n, true)));
                Some(n)
            }
            (k, n, _) => {
                CUT.set(Some((k - 1, n, false)));
                None
            }
        }
    }
    pub(crate) fn power(at: Option<(usize, usize)>) -> bool {
        let was = CUT.replace(at.map(|(k, n)| (k, n, false)));
        was.is_some_and(|w| w.2)
    }
    pub(crate) fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("breener-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        folder(&dir).unwrap();
        dir
    }

    #[derive(Default, PartialEq, Debug, Clone)]
    struct Words(BTreeMap<String, String>);
    impl State for Words {
        type Change = (String, String);
        fn apply(&mut self, (k, v): (String, String)) {
            if v.is_empty() { drop(self.0.remove(&k)) } else { drop(self.0.insert(k, v)) }
        }
        fn whole(&self) -> Vec<(String, String)> {
            self.0.clone().into_iter().collect()
        }
    }

    /// The changes of a program that ends at each step of writing, and after each few bytes of it. What is there
    /// afterwards is the value after some change, and not before the last one that was said to be written.
    #[test]
    fn a_crash_at_each_write() {
        let dir = place("crash");
        let change = |n: usize| (format!("key {}", n % 7), if n % 5 == 4 { String::new() } else { format!("value {n} ").repeat(n % 3 + 1) });
        let mut value = vec![Words::default()];
        for n in 0..14 {
            let mut next = value[n].clone();
            next.apply(change(n));
            value.push(next);
        }
        let mut crashes = 0;
        for bytes in [0, 5, 13, 1000] {
            for at in 0.. {
                let path = dir.join(format!("words-{bytes}-{at}"));
                let mut log = Log::<Words>::open(&path);
                power(Some((at, bytes)));
                let mut written = 0;
                for n in 0..14 {
                    // A few times everything is written anew.
                    let done = if n % 6 == 5 { log.change_here(change(n)); log.renew() } else { log.change(change(n)) };
                    if done.is_err() {
                        break;
                    }
                    written = n + 1;
                }
                drop(log);
                if !power(None) {
                    break;
                }
                crashes += 1;
                let log = Log::<Words>::open(&path);
                let found = value.iter().enumerate().filter(|(n, v)| *n >= written && *n <= written + 1 && **v == *log).count();
                assert!(found > 0, "{bytes} bytes of step {at}: {written} changes were written");
                // And it goes on from there.
                let mut log = log;
                log.change(("more".into(), "yes".into())).unwrap();
                let now = log.0.clone();
                drop(log);
                assert_eq!(Log::<Words>::open(&path).0, now);
            }
        }
        assert!(crashes > 60, "{crashes}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Words are cleared, and the program ends or the disk is full at each step of it. Whatever says that it is done left
    /// nothing in any file, and whatever does not left all or nothing.
    #[test]
    fn what_was_cleared_is_gone_from_the_files() {
        let dir = place("wipe");
        let there = |path: &Path| [path.to_owned(), path.with_extension("new")].iter().any(|p| std::fs::read(p).is_ok_and(|t| t.windows(6).any(|w| w == b"secret")));
        let (mut done, mut not) = (0, 0);
        for (all, bytes) in [(true, 0), (true, 9), (true, 5000), (false, 0), (false, 9), (false, 5000)] {
            for at in 0..9 {
                let path = dir.join(format!("words-{all}-{bytes}-{at}"));
                let mut log = Log::<Words>::open(&path);
                log.change(("a".into(), "secret".into())).unwrap();
                log.change(("b".into(), if all { String::new() } else { "stays".into() })).unwrap();
                log.change_here(("a".into(), String::new()));
                power(Some((at, bytes)));
                let said = log.wipe();
                let off = power(None);
                if said.is_ok() {
                    assert!(!there(&path), "{all} {bytes} {at}");
                    done += 1;
                } else {
                    assert!(off);
                    not += 1;
                }
                // The next change writes what could not be written.
                log.change(("c".into(), "later".into())).unwrap();
                assert!(!there(&path), "{all} {bytes} {at}");
                drop(log);
                let log = Log::<Words>::open(&path);
                assert_eq!((log.0.get("a"), log.0.contains_key("b"), &*log.0["c"]), (None, !all, "later"));
            }
        }
        assert!(done > 5 && not > 5, "{done} {not}");
        // Another program has the file, so it says that, and does nothing.
        let path = dir.join("two");
        let mut one = Log::<Words>::open(&path);
        one.change(("a".into(), "secret".into())).unwrap();
        let mut two = Log::<Words>::open(&path);
        two.change_here(("a".into(), String::new()));
        assert!(two.wipe().unwrap_err().to_string().contains("another Breener") && there(&path));
        one.change_here(("a".into(), String::new()));
        one.wipe().unwrap();
        two.change(("a".into(), "secret".into())).unwrap();
        assert!(!there(&path));
        // Without a file there is nothing to say.
        Log::<Words>::default().wipe().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_full_disk_loses_nothing_of_the_memory() {
        let dir = place("full");
        let path = dir.join("words");
        let mut log = Log::<Words>::open(&path);
        log.change(("a".into(), "1".into())).unwrap();
        power(Some((0, 7)));
        assert!(log.change(("b".into(), "2".into())).is_err());
        assert!(log.change(("c".into(), "3".into())).is_err());
        assert_eq!(log.0.len(), 3);
        power(None);
        log.change(("d".into(), "4".into())).unwrap();
        drop(log);
        assert_eq!(Log::<Words>::open(&path).0.len(), 4);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn files_are_for_one_person_and_one_program() {
        use std::os::unix::fs::PermissionsExt;
        let dir = place("own");
        let path = dir.join("deep/words");
        let mut log = Log::<Words>::open(&path);
        for n in 0..20_000 {
            log.change(("a".into(), n.to_string())).unwrap();
        }
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
        // The same key again and again takes no room for ever.
        assert!(std::fs::metadata(&path).unwrap().len() < 2 * ROOM);
        // A second program reads, and writes nothing.
        let mut other = Log::<Words>::open(&path);
        assert!(!other.is_kept() && other.0["a"] == "19999");
        other.change(("a".into(), "other".into())).unwrap();
        drop((log, other));
        assert_eq!(Log::<Words>::open(&path).0["a"], "19999");
        // What is no such file counts for nothing, and is written anew.
        std::fs::write(&path, "something else").unwrap();
        let mut log = Log::<Words>::open(&path);
        assert!(log.0.is_empty());
        log.change(("a".into(), "1".into())).unwrap();
        drop(log);
        assert_eq!(Log::<Words>::open(&path).0.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
