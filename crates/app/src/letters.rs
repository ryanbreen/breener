//! The letters that the graphics device keeps, each drawn once for all frames. The device needs about a millisecond for
//! any number of them, and the window would wait for that. So other threads have them drawn as soon as they have read the
//! list of a page: those that are seen come together with the list, and the others while nobody waits for them. Round
//! corners, shadows, and other shapes are made in the same way.

use crate::account::Gate;
use crate::draw::{tiles, Budget};
use crate::list::List;
use crate::shelf::Tile;
use crate::types;
use breener_page::scene::{Item, Layer, Text};
use libgfx::surface::Rect as Area;
use libgfx::ttf_font::{CachedFont, Font};
use libimg::Decoded;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// A font by its number, and whether it leans by hand.
pub type Key = (u16, bool);

/// The letters of one case, in all their sizes, and their bytes.
const GLYPHS: usize = 8192;
const GLYPH_BYTES: usize = if cfg!(target_os = "breenix") { 32 << 20 } else { 160 << 20 };
/// The bytes of the letters of all fonts.
pub const ALL_GLYPHS: usize = 2 * GLYPH_BYTES;
/// From so many bytes on, cases go that no frame used for a while, and how many frames that is.
const MANY: usize = 48 << 20;
const WHILE: u64 = 300;
/// How many cases a font has at most. Each text looks for one that has all of its letters.
const CASES: usize = 12;
/// How many letters one case gets ahead, and all of them together. Chinese has thousands on a page, and a case with
/// that many takes long to look through.
const IN_CASE: usize = 700;
const AHEAD: usize = if cfg!(target_os = "breenix") { 1500 } else { 5000 };
/// How many threads have letters drawn at once: for what is seen, and for the rest. BreenGL has three parts of work under
/// way, and holds everybody who wants a fourth, the window among them.
const THREADS: (usize, usize) = (3, 1);
/// How many shapes are made ahead at once, and how many steps those take together that are seen first. The window asks
/// for the others when it needs them, and does not wait long.
const SHAPES: usize = 300;
const STEPS: usize = 1 << 23;
/// From this size on, letters are shapes. The device goes over each pixel of a letter once for each line that crosses
/// its row, in many parts that the window waits for, so the largest would hold it for a second.
pub const LARGE: f32 = 300.0;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Which letters a case has, by their sizes.
#[derive(Clone, Default)]
struct Known {
    there: HashMap<i32, Box<[u64; 1024]>>,
    /// Letters above the first 65,536, and letters that BreenGL refuses.
    high: HashSet<(i32, char)>,
    bad: HashSet<(i32, char)>,
}
impl Known {
    fn note(&mut self, size: i32, c: char) {
        match c as usize {
            n @ 0..=0xffff => self.there.entry(size).or_insert_with(|| Box::new([0; 1024]))[n / 64] |= 1 << (n % 64),
            _ => drop(self.high.insert((size, c))),
        }
    }
    /// The letters of a text that are not there.
    fn missing<'a>(&'a self, text: &'a str, size: i32) -> impl Iterator<Item = char> + 'a {
        let there = self.there.get(&size);
        text.chars().filter(move |c| match *c as usize {
            n @ 0..=0xffff => there.is_none_or(|t| t[n / 64] >> (n % 64) & 1 == 0),
            _ => !self.high.contains(&(size, *c)),
        })
    }
    fn has(&self, text: &str, size: i32) -> bool {
        self.missing(text, size).next().is_none()
    }
}

/// Some letters of a font on the device.
pub struct Case {
    pub font: CachedFont,
    known: Arc<Known>,
    /// The last frame that it was used for.
    used: u64,
}
impl Case {
    fn new(font: &Font) -> Self {
        Self { font: CachedFont::new(font.clone(), GLYPHS), known: Arc::default(), used: 0 }
    }
    fn clear(&mut self) {
        self.font.clear();
        self.known = Arc::default();
    }
    /// Draw these letters where the device keeps them, as far as there is time. STRANGE is a font that a page brought,
    /// whose letters can be as hard to draw as it likes.
    fn prepare(&mut self, mut missing: Vec<char>, size: f32, size26: i32, strange: bool, budget: &mut Budget) {
        let mut seen = HashSet::new();
        missing.retain(|c| seen.insert(*c));
        // Few at once if they are large, as the clock is read between them.
        let few = (if strange && !budget.patient { 4.0 } else { 64.0 } * (32.0 / size).powi(2).min(1.0)).ceil() as usize;
        let known = Arc::make_mut(&mut self.known);
        for some in missing.chunks(few.max(1)) {
            let before = self.font.cache_stats();
            if before.entries + some.len() > GLYPHS || before.bytes > GLYPH_BYTES || budget.glyphs == 0 {
                return;
            }
            if budget.any && Instant::now() > budget.letters {
                budget.late = true;
                return;
            }
            budget.any = true;
            let part: String = some.iter().collect();
            let _ = self.font.prepare(&[part.as_bytes()], size, false);
            let after = self.font.cache_stats();
            budget.glyphs = budget.glyphs.saturating_sub(after.bytes.saturating_sub(before.bytes));
            if (after.misses - before.misses) as usize > after.entries.saturating_sub(before.entries) {
                // BreenGL tries them again each time, which costs as much each time.
                for c in some {
                    let was = self.font.cache_stats().misses;
                    let _ = self.font.prepare(&[c.encode_utf8(&mut [0; 4]).as_bytes()], size, false);
                    if self.font.cache_stats().misses > was {
                        known.bad.insert((size26, *c));
                    }
                }
            }
            some.iter().for_each(|c| known.note(size26, *c));
        }
    }
}

/// What somebody made ahead: letters with the font that they are of, and shapes.
#[derive(Default)]
pub struct Made {
    pub letters: Vec<(Key, Case)>,
    pub shapes: Vec<(Tile, Decoded<'static>)>,
}

/// A font as the graphics device has it.
pub struct Face {
    pub font: Font,
    strange: bool,
    cases: Vec<Case>,
    /// Whether the last case is the window's own, which gets the letters that were not there in time.
    own: bool,
}
impl Face {
    pub fn new(font: &Font, slant: bool, strange: bool) -> Self {
        Self { font: if slant { font.slanted() } else { font.clone() }, strange, cases: Vec::new(), own: false }
    }
    /// The same font with more letters. Those that were drawn stay as they are.
    pub fn renew(&mut self, font: &Font, slant: bool) {
        self.font = if slant { font.slanted() } else { font.clone() };
        self.own = false;
    }
    pub fn add(&mut self, case: Case, frame: u64) {
        if self.cases.len() >= CASES {
            let old = self.cases.iter().enumerate().take(self.cases.len() - usize::from(self.own)).min_by_key(|c| c.1.used).map_or(0, |c| c.0);
            self.cases.remove(old);
        }
        self.cases.insert(self.cases.len() - usize::from(self.own), Case { used: frame, ..case });
    }
    pub fn bytes(&self) -> usize {
        self.cases.iter().map(|c| c.font.cache_stats().bytes).sum()
    }
    /// How many letters there are to look through for each one.
    pub fn many(&self) -> usize {
        self.cases.iter().map(|c| c.font.cache_stats().entries).max().unwrap_or(0)
    }
    /// Make room for other letters, if there are many.
    pub fn clean(&mut self, frame: u64, tight: bool) {
        if tight {
            let (own, mut at, many) = (self.own, 0, self.cases.len());
            self.cases.retain(|c| {
                at += 1;
                c.used + WHILE > frame || own && at == many
            });
        }
        if let Some(c) = self.cases.last_mut().filter(|_| self.own) {
            let s = c.font.cache_stats();
            if s.entries > GLYPHS * 3 / 4 || s.bytes > GLYPH_BYTES / 2 || c.known.there.len() > 1000 {
                c.clear();
            }
        }
    }
    /// Find a case for each of these texts, and draw the letters that are in none. Texts for which there is no time are
    /// left out. SIZE and TEXT say what of each matters. All of one size go together, as the device takes long to begin
    /// and to end. They go in the order of the text: where a letter is kept can change the last bit of its edge.
    pub fn sort<'s, R>(&mut self, runs: Vec<R>, text: impl Fn(&R) -> (&'s str, f32), frame: u64, budget: &mut Budget, unit: u64) -> Vec<(&mut Case, Vec<R>)> {
        let own = self.cases.len() - usize::from(self.own);
        let mut out: Vec<Vec<R>> = self.cases.iter().map(|_| Vec::new()).collect();
        let mut rest = Vec::new();
        for r in runs {
            let (t, size) = text(&r);
            let Ok(size) = Font::size26(size) else { continue };
            // The newest has what is seen now.
            match (0..own).rev().find(|n| self.cases[*n].known.has(t, size)) {
                Some(n) => out[n].push(r),
                None => rest.push(r),
            }
        }
        if !rest.is_empty() {
            if !self.own {
                self.cases.push(Case::new(&self.font));
                out.push(Vec::new());
                self.own = true;
            }
            if let Some(case) = self.cases.last_mut() {
                let (mut sizes, mut places) = (Vec::<(i32, f32, Vec<char>)>::new(), HashMap::new());
                for r in &rest {
                    let (t, size) = text(r);
                    let Ok(size26) = Font::size26(size) else { continue };
                    let mut missing = case.known.missing(t, size26).peekable();
                    if missing.peek().is_some() {
                        let at = *places.entry(size26).or_insert_with(|| {
                            sizes.push((size26, size, Vec::new()));
                            sizes.len() - 1
                        });
                        sizes[at].2.extend(missing);
                    }
                }
                for (size26, size, missing) in sizes {
                    case.prepare(missing, size, size26, self.strange, budget);
                }
                rest.retain(|r| {
                    let (t, size) = text(r);
                    Font::size26(size).is_ok_and(|size| case.known.has(t, size))
                });
            }
            if let Some(last) = out.last_mut() {
                last.extend(rest);
            }
        }
        self.cases.iter_mut().zip(out).filter(|c| !c.1.is_empty()).map(|(case, mut runs)| {
            case.used = frame;
            let bad = &case.known.bad;
            if !bad.is_empty() {
                runs.retain(|r| {
                    let (t, size) = text(r);
                    Font::size26(size).is_ok_and(|size| t.chars().filter(|c| bad.contains(&(size, *c))).all(|_| budget.spend(unit)))
                });
            }
            (case, runs)
        }).collect()
    }
}
/// Whether cases that are not used have to go.
pub fn is_tight(bytes: usize) -> bool {
    bytes > MANY
}

/// What has cases, of which fonts.
type Register = Mutex<HashMap<Key, Vec<Weak<Known>>>>;
/// The cases with the fonts of the system, which all pages share.
static SHARED: LazyLock<Register> = LazyLock::new(Mutex::default);
/// The largest shape takes some 200 MB while it is made.
static MAKING: LazyLock<Gate> = LazyLock::new(|| Gate::new(2));

/// What the threads know of a page that have its letters drawn, and of who looks at it.
#[derive(Default)]
pub struct Ahead {
    /// How many pixels of the screen one of the page has, and which part of it is seen.
    scale: AtomicU32,
    top: AtomicU32,
    high: AtomicU32,
    shown: AtomicBool,
    /// Counts up with each list, and each time somebody scrolled far: whoever is at an older one stops.
    turn: AtomicU64,
    /// Where the page was when this was asked for the last time.
    asked: AtomicU32,
    list: Mutex<Weak<List>>,
    /// The fonts that the page brought, and the cases that have them.
    own: Mutex<HashMap<u16, Font>>,
    known: Register,
    /// The shapes that the window got.
    shapes: Mutex<HashSet<Tile>>,
}
impl Ahead {
    fn get(v: &AtomicU32) -> f32 {
        f32::from_bits(v.load(Relaxed))
    }
    /// Whether letters are needed that were not before.
    pub fn look(&self, scale: f32, top: f32, high: f32, shown: bool) -> bool {
        self.top.store(top.to_bits(), Relaxed);
        self.high.store(high.to_bits(), Relaxed);
        let other = self.scale.swap(scale.to_bits(), Relaxed) != scale.to_bits();
        shown & (!self.shown.swap(shown, Relaxed) | other)
    }
    pub fn font(&self, number: u16, font: &Font) {
        lock(&self.own).insert(number, font.clone());
        lock(&self.known).retain(|k, _| k.0 != number);
    }
    /// What is seen of a new list.
    pub fn first(&self, list: &Arc<List>) -> Made {
        self.turn.fetch_add(1, Relaxed);
        *lock(&self.list) = Arc::downgrade(list);
        if !self.shown.load(Relaxed) {
            return Made::default();
        }
        let (top, high) = (Self::get(&self.top), Self::get(&self.high));
        let (range, turn) = ((top - high * 0.1, top + high * 1.1), self.turn.load(Relaxed));
        std::thread::scope(|s| {
            let shapes = s.spawn(|| self.shapes(list, range, turn, STEPS));
            let letters = self.make(list, range, turn, THREADS.0);
            Made { letters, shapes: shapes.join().unwrap_or_default() }
        })
    }
    /// Have everything else made that is near, and give it to GIVE. In a thread of its own.
    pub fn rest(self: &Arc<Self>, give: impl Fn(Made) + Send + 'static) {
        let own = self.clone();
        let turn = self.turn.load(Relaxed);
        self.asked.store(self.top.load(Relaxed), Relaxed);
        std::thread::spawn(move || {
            // While a page is not whole, the next list comes soon, and often with fonts of its own.
            std::thread::sleep(Duration::from_millis(15));
            if lock(&own.list).upgrade().is_some_and(|l| !l.done) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let Some(list) = lock(&own.list).upgrade() else { return };
            let (top, high) = (Self::get(&own.top), Self::get(&own.high).max(1.0));
            // What comes next on the way down, then above, and then farther away.
            for (from, to) in [(0.0, 3.0), (-2.0, 0.0), (3.0, 12.0), (-10.0, -2.0), (12.0, 60.0)] {
                if own.turn.load(Relaxed) != turn || !own.shown.load(Relaxed) {
                    return;
                }
                let range = (top + from * high, top + to * high);
                let made = Made { shapes: own.shapes(&list, range, turn, usize::MAX), letters: own.make(&list, range, turn, THREADS.1) };
                if !made.letters.is_empty() || !made.shapes.is_empty() {
                    give(made);
                }
            }
        });
    }
    /// Somebody scrolled. Whether it is so far that other letters may be near now.
    pub fn is_far(&self, top: f32) -> bool {
        self.top.store(top.to_bits(), Relaxed);
        let high = Self::get(&self.high).max(1.0);
        if (top - Self::get(&self.asked)).abs() < 4.0 * high {
            return false;
        }
        self.turn.fetch_add(1, Relaxed);
        true
    }

    /// The shapes between two places that the window has not got, as far as STEPS go.
    fn shapes(&self, list: &List, (from, to): (f32, f32), turn: u64, mut steps: usize) -> Vec<(Tile, Decoded<'static>)> {
        let scale = Self::get(&self.scale);
        // The pieces do not change with the place that the page is scrolled to.
        let port = Area::new(0, 0, 1 << 16, ((to - from) * scale).clamp(1.0, 1e6) as i32);
        let wanted = {
            let mut known = lock(&self.shapes);
            if known.len() > 10 * SHAPES {
                known.clear();
            }
            let mut wanted = Vec::new();
            for t in tiles(list, port, scale, (0.0, from)) {
                let left = steps.checked_sub(t.steps());
                if let (Some(left), false, true) = (left, known.contains(&t), wanted.len() < SHAPES) {
                    known.insert(t.clone());
                    wanted.push(t);
                    steps = left;
                }
            }
            wanted
        };
        let (gone, mut out) = (AtomicBool::new(false), Vec::new());
        for t in wanted {
            // Those that are not made are asked for later.
            if self.turn.load(Relaxed) != turn {
                lock(&self.shapes).remove(&t);
                continue;
            }
            let _turn = MAKING.enter(1);
            if let Some(image) = t.made(&gone) {
                out.push((t, image));
            }
        }
        out
    }
    /// Cases for the texts between two places that are in none yet.
    fn make(&self, list: &List, (from, to): (f32, f32), turn: u64, threads: usize) -> Vec<(Key, Case)> {
        let scale = Self::get(&self.scale);
        let mut wanted: HashMap<Key, Vec<(&str, f32, i32)>> = HashMap::new();
        for text in texts(list, from, to) {
            let size = text.size * scale;
            if text.color[3] > 0 && (1.0..=LARGE).contains(&size) {
                if let Ok(size26) = Font::size26(size) {
                    wanted.entry((text.font, text.slant)).or_default().push((&text.shown, size, size26));
                }
            }
        }
        let mut jobs = Vec::new();
        let mut left = AHEAD;
        for (key, texts) in wanted {
            let own = lock(&self.own).get(&key.0).cloned();
            let (register, strange) = if own.is_some() { (&self.known, true) } else { (&*SHARED, false) };
            let Some(font) = own.or_else(|| types::drawn(key.0)) else { continue };
            let known: Vec<Arc<Known>> = lock(register).get(&key).map(|all| all.iter().filter_map(Weak::upgrade).collect()).unwrap_or_default();
            // Each text finds all of its letters in one case.
            let mut job: (Known, Vec<(f32, i32, Vec<char>)>, usize) = Default::default();
            let mut done = |job: (Known, Vec<(f32, i32, Vec<char>)>, usize)| {
                if job.2 > 0 {
                    jobs.push((key, font.clone(), job.1, strange, register));
                }
            };
            for (text, size, size26) in texts {
                if left == 0 {
                    break;
                }
                if job.0.has(text, size26) || known.iter().any(|k| k.has(text, size26)) {
                    continue;
                }
                if job.2 >= IN_CASE {
                    done(std::mem::take(&mut job));
                }
                let missing: Vec<char> = job.0.missing(text, size26).collect();
                for c in missing {
                    if job.0.has(c.encode_utf8(&mut [0; 4]), size26) {
                        continue;
                    }
                    job.0.note(size26, c);
                    match job.1.iter_mut().find(|s| s.1 == size26) {
                        Some(s) => s.2.push(c),
                        None => job.1.push((size, size26, vec![c])),
                    }
                    (job.2, left) = (job.2 + 1, left.saturating_sub(1));
                }
            }
            done(job);
        }
        let jobs = Mutex::new(jobs);
        let out = Mutex::new(Vec::new());
        let work = || {
            while let Some((key, font, sizes, strange, register)) = { let job = lock(&jobs).pop(); job } {
                if self.turn.load(Relaxed) != turn {
                    return;
                }
                let mut case = Case::new(&if key.1 { font.slanted() } else { font });
                let mut budget = Budget::new(true);
                for (size, size26, letters) in sizes {
                    case.prepare(letters, size, size26, strange, &mut budget);
                }
                // One that is not whole would hide what it lacks.
                if !budget.late {
                    let mut all = lock(register);
                    let same = all.entry(key).or_default();
                    same.retain(|k| k.strong_count() > 0);
                    same.push(Arc::downgrade(&case.known));
                    lock(&out).push((key, case));
                }
            }
        };
        let many = lock(&jobs).len().min(threads);
        if many < 2 {
            work();
        } else {
            std::thread::scope(|s| (0..many).for_each(|_| drop(s.spawn(work))));
        }
        out.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The texts that stand between two places of the page. What stays in the window is always there, and what scrolls by
/// itself counts as if it were as long as what it stands in.
fn texts(list: &List, from: f32, to: f32) -> impl Iterator<Item = &Text> {
    let (mut fixed, mut open) = (0usize, Vec::new());
    list.items.iter().filter_map(move |item| {
        match item {
            Item::Begin { layer } => {
                let own = !matches!(layer, Layer::Clip { .. });
                open.push(own);
                fixed += usize::from(own);
            }
            Item::End => fixed -= usize::from(open.pop() == Some(true)),
            Item::Text { text } if fixed > 0 || text.y > from && text.y - text.size < to => return Some(text),
            _ => {}
        }
        None
    })
}
