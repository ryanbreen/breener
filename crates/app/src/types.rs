//! The fonts of the system, once for all pages. The threads that read what the pages say make them ready, before the
//! window hears of a page that needs them, so the window itself opens none. A page gets what it measures with, and the
//! window has the lines of those letters that some page shows.

use breener_page::scene::{Item, Much as Wanted, Scene};
use breener_page::{font, Letters, Much, PICTURES, SYSTEM};
use libgfx::ttf_font::Font;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

/// The largest file with fonts of the system that is opened, how many bytes of what pages measure with are kept at hand,
/// and how many of what is drawn.
const FILE: u64 = 64 << 20;
const MEASURES: usize = 32 << 20;
const DRAWN: usize = 256 << 20;
/// How many fonts of the system one page shows at most. The busiest ones have some forty.
const FONTS: usize = 400;

/// Of each font: the letters that it has or gets, while somebody makes it, and what there is of it.
#[derive(Default)]
struct Slot {
    making: Mutex<Letters>,
    ready: Mutex<(Option<Font>, usize)>,
}
type Cell = Arc<OnceLock<Option<Arc<Vec<u8>>>>>;
static MEASURE: LazyLock<Mutex<HashMap<u16, Cell>>> = LazyLock::new(Mutex::default);
static SLOTS: LazyLock<Mutex<HashMap<u16, Arc<Slot>>>> = LazyLock::new(Mutex::default);
/// Goes up with each font that is new or has more letters, and with each time that they were thrown away.
static TURN: AtomicU64 = AtomicU64::new(1);
static AGE: AtomicU64 = AtomicU64::new(1);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn read(path: &str, from: u64, len: usize) -> Option<Vec<u8>> {
    std::fs::metadata(path).ok().filter(|m| m.len() <= FILE && from.checked_add(len as u64).is_some_and(|end| end <= m.len()))?;
    part(path, from, len)
}
fn part(path: &str, from: u64, len: usize) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut out = vec![0; len];
    file.read_exact(&mut out).ok()?;
    Some(out)
}

/// What a page asked for.
pub fn answer(number: u16, much: &Wanted) -> Option<Vec<u8>> {
    match much {
        Wanted::Measure => {
            let cell = lock(&MEASURE).entry(number).or_default().clone();
            let own = cell.get_or_init(|| font(number.into(), Much::Measure, &read).map(Arc::new)).clone();
            let mut all = lock(&MEASURE);
            if all.values().filter_map(|c| c.get()?.as_ref()).map(|b| b.len()).sum::<usize>() > MEASURES {
                all.clear();
            }
            own.map(|b| b.to_vec())
        }
        Wanted::Letters { text } => font(number.into(), Much::Letters(&text.chars().collect()), &read),
        Wanted::All => font(number.into(), Much::All, &read),
        Wanted::Part { from, len } => Some(PICTURES).filter(|p| number == breener_page::COLOR && !p.is_empty()).and_then(|p| part(p, (*from).into(), (*len).min(1 << 22) as usize)),
    }
}

/// The letters of each font of the system in a list.
fn letters(scene: &Scene) -> HashMap<u16, Letters> {
    let mut out: HashMap<u16, Letters> = HashMap::new();
    for item in &scene.items {
        let Item::Text { text } = item else { continue };
        if usize::from(text.font) < SYSTEM && (out.len() < FONTS || out.contains_key(&text.font)) {
            let own = out.entry(text.font).or_insert_with(Letters::usual);
            text.shown.chars().for_each(|c| own.add(c));
        }
    }
    out
}
/// Make the fonts ready that a page is drawn with. The answer is the age of all fonts, as `age` tells it: while it is the
/// same, this page needs no other look at them.
pub fn prepare(scene: &Scene) -> u64 {
    let age = AGE.load(Ordering::Acquire);
    let wanted = letters(scene);
    std::thread::scope(|s| {
        for (number, letters) in &wanted {
            let slot = lock(&SLOTS).entry(*number).or_default().clone();
            let make = move || {
                // Whoever comes second waits here, and finds most of what it wants.
                let mut known = lock(&slot.making);
                if !known.join(letters) {
                    return;
                }
                let new = font((*number).into(), Much::Letters(&known), &read);
                *lock(&slot.ready) = (new.as_ref().and_then(|b| Font::parse(b).ok()), new.map_or(0, |b| b.len()));
                TURN.fetch_add(1, Ordering::AcqRel);
            };
            if wanted.len() == 1 { make() } else { drop(s.spawn(make)) }
        }
    });
    let mut all = lock(&SLOTS);
    if all.values().map(|s| lock(&s.ready).1).sum::<usize>() > DRAWN {
        all.retain(|n, _| wanted.contains_key(n));
        TURN.fetch_add(1, Ordering::AcqRel);
        return AGE.fetch_add(1, Ordering::AcqRel) + 1;
    }
    age
}
pub fn age() -> u64 {
    AGE.load(Ordering::Acquire)
}
pub fn turn() -> u64 {
    TURN.load(Ordering::Acquire)
}
/// A font with the letters that it has by now.
pub fn drawn(number: u16) -> Option<Font> {
    let slot = lock(&SLOTS).get(&number).cloned()?;
    let ready = lock(&slot.ready);
    ready.0.clone()
}
/// How many bytes the fonts have that the window draws with.
pub fn size() -> usize {
    lock(&SLOTS).values().map(|s| lock(&s.ready).1).sum()
}
