//! Whose cookies, logins, and files a request goes with: those of the person, which stay, or those of private tabs,
//! which are gone with the last of them.

use crate::ask::{same_site, Post, Way};
use crate::cache::Cache;
use crate::connect::Answer;
use crate::{lock, now, origin, Hop, Places};
use breener_store::cookies::{Ask, Jar};
use breener_url::Url;
use bu_http::auth::{Auth, Login};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub struct Person {
    jar: Mutex<Jar>,
    pub cache: Cache,
    /// The logins that somebody gave for an origin, and whether that was for Basic, which shows the password to the server
    /// and to whoever reads along. They are kept in memory alone.
    logins: Mutex<HashMap<String, (Auth, bool)>>,
}
pub struct People {
    all: Mutex<HashMap<u32, Arc<Person>>>,
    /// Private tabs up to this number are closed. Each round of them has the next one.
    gone: AtomicU32,
    /// Why what is kept of files cannot be written, if it cannot.
    pub barred: Option<String>,
}

/// What a server wants to know before it shows more.
pub struct Offer {
    pub realm: String,
    /// Whether the password itself would go there, and not only a sum of it.
    pub basic: bool,
}
/// Whether an answer asks for a login of a kind that we have.
pub fn offer(url: &Url, answer: &Answer) -> Option<Offer> {
    const FIELD: &[u8] = b"WWW-Authenticate";
    if answer.status != 401 {
        return None;
    }
    // What would really be used: a word of Digest that we cannot follow is no Digest.
    let at = other(url)?;
    let works = |basic| Auth::new(at.clone(), Some(Login { user: b"a".into(), password: b"a".into() })).challenge(&at, &answer.response, 0, basic).is_ok();
    let basic = !works(false);
    if basic && !works(true) {
        return None;
    }
    let text = answer.lines(FIELD).concat();
    let text = String::from_utf8_lossy(&text).into_owned();
    let at = text.to_ascii_lowercase().find("realm=\"").map(|n| n + 7);
    let realm = at.map_or("", |n| text[n..].split('"').next().unwrap_or(""));
    let realm = realm.chars().filter(|c| !c.is_control()).take(80).collect();
    Some(Offer { realm, basic })
}
fn other(url: &Url) -> Option<bu_http::url::Url> {
    bu_http::url::Url::parse(url.bare().to_string().as_bytes()).ok()
}

impl Person {
    fn new(jar: Jar, cache: Cache) -> Self {
        Self { jar: Mutex::new(jar), cache, logins: Mutex::default() }
    }
    fn asks<'a>(hop: &Hop<'a>, way: &Way) -> Ask<'a> {
        let own = if way.is_page() { hop.from.is_none_or(|f| same_site(f, hop.url)) } else { hop.is_own() };
        Ask { url: hop.url, own, visit: way.is_page(), safe: hop.post.is_none(), script: false }
    }
    pub fn cookies(&self, hop: &Hop, way: &Way, now: i64) -> Vec<u8> {
        lock(&self.jar).get(&Self::asks(hop, way), now)
    }
    /// Take up the cookies of an answer.
    pub fn hear(&self, hop: &Hop, way: &Way, answer: &Answer, now: i64) {
        let all = answer.lines(b"Set-Cookie");
        if !all.is_empty() {
            let (mut jar, ask) = (lock(&self.jar), Self::asks(hop, way));
            for text in all {
                jar.set(&ask, &text, now);
            }
        }
    }
    pub fn clear(&self, since: i64) -> io::Result<()> {
        lock(&self.logins).clear();
        lock(&self.jar).clear(since)
    }

    /// What goes behind `Authorization:`.
    pub fn login(&self, url: &Url, post: Option<&Post>) -> Option<Vec<u8>> {
        let mut all = lock(&self.logins);
        let (auth, _) = all.get_mut(&origin(url))?;
        let body = if auth.hashes_body() { post.map_or(Some(Vec::new()), Post::here)? } else { Vec::new() };
        auth.request_field(&other(url)?, if post.is_some() { b"POST" } else { b"GET" }, &body)
    }
    /// A server asks. Whether what is known already is an answer that was not given yet: TRIES counts those that were. A
    /// password that somebody gave for Digest never goes out as it is because the server says so.
    pub fn again(&self, url: &Url, answer: &Answer, tries: usize) -> bool {
        let mut all = lock(&self.logins);
        let (Some((auth, basic)), Some(at)) = (all.get_mut(&origin(url)), other(url)) else { return false };
        auth.challenge(&at, &answer.response, tries, *basic).is_ok()
    }
    /// Take a login for what the server offered, and for no more than that.
    pub fn log_in(&self, url: &Url, answer: &Answer, basic: bool, name: String, password: String) -> bool {
        let Some(at) = other(url) else { return false };
        let mut auth = Auth::new(at.clone(), Some(Login { user: name.into(), password: password.into() }));
        let good = auth.challenge(&at, &answer.response, 0, basic).is_ok();
        lock(&self.logins).insert(origin(url), (auth, basic));
        good
    }
}

impl People {
    /// The files are only for the program that has them: BARRED says why this one does not.
    pub fn new(places: &Places, barred: Option<String>) -> Self {
        let jar = match &places.own {
            Some(dir) => Jar::open(&dir.join("cookies"), now()),
            None => Jar::default(),
        };
        let cache = Cache::new(places.cache.clone().filter(|_| barred.is_none()));
        Self { all: Mutex::new(HashMap::from([(0, Arc::new(Person::new(jar, cache)))])), gone: AtomicU32::new(0), barred }
    }
    pub fn find(&self, jar: u32) -> Arc<Person> {
        let new = || Arc::new(Person::new(Jar::default(), Cache::new(None)));
        let mut all = lock(&self.all);
        // Whoever still works for tabs that are closed leaves nothing behind.
        if jar != 0 && jar <= self.gone.load(Relaxed) {
            return new();
        }
        all.entry(jar).or_insert_with(new).clone()
    }
    pub fn forget(&self, jar: u32) {
        if jar != 0 {
            let mut all = lock(&self.all);
            self.gone.fetch_max(jar, Relaxed);
            all.retain(|j, _| *j == 0 || *j > jar);
        }
    }
}
