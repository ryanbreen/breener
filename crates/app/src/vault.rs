//! Where passwords are kept: with the system, and never in a file of Breener's. The window asks for one only after
//! somebody did something for it, and it goes to the page of the same origin alone.

use std::collections::BTreeMap;

pub trait Vault {
    /// The names that have a password for this origin, as `https://host:port`.
    fn names(&self, origin: &str) -> Vec<String>;
    fn get(&self, origin: &str, name: &str) -> Option<String>;
    /// Keep it in place of the one before, or say why not.
    fn put(&mut self, origin: &str, name: &str, password: &str) -> Result<(), String>;
}

/// One that is gone with the window, to try things out.
#[derive(Default)]
pub struct InMemory(BTreeMap<(String, String), String>);
impl Vault for InMemory {
    fn names(&self, origin: &str) -> Vec<String> {
        self.0.keys().filter(|k| k.0 == origin).map(|k| k.1.clone()).collect()
    }
    fn get(&self, origin: &str, name: &str) -> Option<String> {
        self.0.get(&(origin.to_owned(), name.to_owned())).cloned()
    }
    fn put(&mut self, origin: &str, name: &str, password: &str) -> Result<(), String> {
        self.0.insert((origin.to_owned(), name.to_owned()), password.to_owned());
        Ok(())
    }
}

/// The one of this system, if Breener can use it.
pub fn of_system() -> Option<Box<dyn Vault>> {
    None
}
