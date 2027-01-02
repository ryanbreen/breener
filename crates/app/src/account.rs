//! What the window's process keeps for one page: its pictures, its fonts, its scene, what it said that nobody heard yet,
//! and what is on its way to it. All of it is counted here and nowhere else, so that no page can take the memory of all.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// The most that the window keeps for one page, in bytes. A page that wants more ends.
pub const MOST: usize = 768 << 20;

#[derive(Clone, Default)]
pub struct Account(Arc<AtomicUsize>);
impl Account {
    /// Count so many bytes until what comes back goes away. None if that is too much.
    pub fn take(&self, bytes: usize) -> Option<Hold> {
        self.take_up_to(MOST, bytes)
    }
    /// The same with another end.
    pub fn take_up_to(&self, most: usize, bytes: usize) -> Option<Hold> {
        let more = |held: usize| held.checked_add(bytes).filter(|n| *n <= most);
        self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, more).ok()?;
        Some(Hold(self.clone(), bytes))
    }
    pub fn held(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
    pub fn free(&self) -> usize {
        MOST.saturating_sub(self.held())
    }
}
/// A part of an account.
pub struct Hold(Account, usize);
impl Hold {
    /// Give back what turned out to be too much.
    pub fn shrink(&mut self, to: usize) {
        let less = self.1.saturating_sub(to);
        self.0 .0.fetch_sub(less, Ordering::AcqRel);
        self.1 -= less;
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        self.0 .0.fetch_sub(self.1, Ordering::AcqRel);
    }
}

/// A door that lets no more than so many things in at once. Whoever brings one more waits before it, and so does
/// whoever sends to them: this is how a slow reader holds back a fast writer.
#[derive(Clone)]
pub struct Gate(Arc<(Mutex<usize>, Condvar, usize)>);
impl Gate {
    pub fn new(most: usize) -> Self {
        Self(Arc::new((Mutex::new(0), Condvar::new(), most)))
    }
    /// Wait until there is room for so much. Something larger than the whole room goes in alone.
    pub fn enter(&self, many: usize) -> Ticket {
        let (inside, left, most) = &*self.0;
        let now = inside.lock().unwrap_or_else(PoisonError::into_inner);
        let mut now = left.wait_while(now, |n| *n > 0 && n.saturating_add(many) > *most).unwrap_or_else(PoisonError::into_inner);
        *now = now.saturating_add(many);
        Ticket(self.clone(), many)
    }
}
/// The place of something behind a `Gate`, which is free again when this goes away.
pub struct Ticket(Gate, usize);
impl Drop for Ticket {
    fn drop(&mut self) {
        let (inside, left, _) = &*self.0 .0;
        let mut now = inside.lock().unwrap_or_else(PoisonError::into_inner);
        *now = now.saturating_sub(self.1);
        left.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_has_an_end_and_gets_everything_back() {
        let a = Account::default();
        let mut one = a.take(MOST - 10).unwrap();
        assert!(a.take(11).is_none() && a.take(usize::MAX).is_none());
        let two = a.take(10).unwrap();
        assert_eq!(a.free(), 0);
        one.shrink(5);
        assert_eq!(a.held(), 15);
        drop((one, two));
        assert_eq!(a.held(), 0);
    }

    #[test]
    fn a_gate_holds_back_and_lets_on() {
        let g = Gate::new(2);
        let first = (g.enter(1), g.enter(1));
        let other = g.clone();
        let t = std::thread::spawn(move || drop(other.enter(5)));
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!t.is_finished());
        drop(first);
        t.join().unwrap();
    }
}
