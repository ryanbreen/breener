//! Whose cookies, logins, and files a request goes with: those of the person, which stay, or those of private tabs,
//! which are gone with the last of them.

use crate::ask::{same_site, Post, Way};
use crate::cache::Cache;
use crate::connect::Answer;
use crate::{lock, now, origin, Hop, Places};
use breener_store::cookies::{Ask, Jar};
use breener_url::Url;
use bu_http::auth::{offered, Auth, Login};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct Person {
    jar: Mutex<Jar>,
    pub cache: Cache,
    /// The logins that somebody gave for an origin, and whether they agreed to send them so that others can read them.
    /// They are kept in memory alone.
    logins: Mutex<HashMap<String, (Auth, bool)>>,
}
pub struct People(Mutex<HashMap<u32, Arc<Person>>>);

/// What a server wants to know before it shows more.
pub struct Offer {
    pub realm: String,
    /// Whether the password would go as it is, over a connection that others can read.
    pub plain: bool,
}
/// Whether an answer asks for a login of a kind that we have.
pub fn offer(url: &Url, answer: &Answer) -> Option<Offer> {
    const FIELD: &[u8] = b"WWW-Authenticate";
    if answer.status != 401 {
        return None;
    }
    let has = |scheme: &[u8]| offered(&answer.response, FIELD, scheme).is_some();
    let (digest, basic) = (has(b"Digest"), has(b"Basic"));
    if !digest && !basic {
        return None;
    }
    let text = answer.lines(FIELD).concat();
    let text = String::from_utf8_lossy(&text).into_owned();
    let at = text.to_ascii_lowercase().find("realm=\"").map(|n| n + 7);
    let realm = at.map_or("", |n| text[n..].split('"').next().unwrap_or(""));
    let realm = realm.chars().filter(|c| !c.is_control()).take(80).collect();
    Some(Offer { realm, plain: !digest && url.scheme != "https" })
}
fn other(url: &Url) -> Option<bu_http::url::Url> {
    bu_http::url::Url::parse(url.bare().to_string().as_bytes()).ok()
}

impl Person {
    fn new(jar: Jar, cache: Cache) -> Self {
        Self { jar: Mutex::new(jar), cache, logins: Mutex::default() }
    }
    fn asks<'a>(hop: &Hop<'a>, way: &Way) -> Ask<'a> {
        Ask { url: hop.url, own: hop.from.is_none_or(|f| same_site(f, hop.url)), visit: way.page, safe: hop.post.is_none(), script: false }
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
    pub fn clear(&self, since: i64) {
        let _ = lock(&self.jar).clear(since);
        lock(&self.logins).clear();
    }

    /// What goes behind `Authorization:`.
    pub fn login(&self, url: &Url, post: Option<&Post>) -> Option<Vec<u8>> {
        let mut all = lock(&self.logins);
        let (auth, _) = all.get_mut(&origin(url))?;
        let body = if auth.hashes_body() { post.map_or(Some(Vec::new()), Post::here)? } else { Vec::new() };
        auth.request_field(&other(url)?, if post.is_some() { b"POST" } else { b"GET" }, &body)
    }
    /// A server asks. Whether what is known already is an answer that was not given yet: TRIES counts those that were.
    pub fn again(&self, url: &Url, answer: &Answer, tries: usize) -> bool {
        let mut all = lock(&self.logins);
        let (Some((auth, open)), Some(at)) = (all.get_mut(&origin(url)), other(url)) else { return false };
        auth.challenge(&at, &answer.response, tries, url.scheme == "https" || *open).is_ok()
    }
    pub fn log_in(&self, url: &Url, answer: &Answer, name: String, password: String) -> bool {
        let Some(at) = other(url) else { return false };
        let mut auth = Auth::new(at.clone(), Some(Login { user: name.into(), password: password.into() }));
        let good = auth.challenge(&at, &answer.response, 0, true).is_ok();
        lock(&self.logins).insert(origin(url), (auth, true));
        good
    }
}

impl People {
    pub fn new(places: &Places) -> Self {
        let jar = match &places.own {
            Some(dir) => Jar::open(&dir.join("cookies"), now()),
            None => Jar::default(),
        };
        Self(Mutex::new(HashMap::from([(0, Arc::new(Person::new(jar, Cache::new(places.cache.clone()))))])))
    }
    pub fn find(&self, jar: u32) -> Arc<Person> {
        lock(&self.0).entry(jar).or_insert_with(|| Arc::new(Person::new(Jar::default(), Cache::new(None)))).clone()
    }
    pub fn forget(&self, jar: u32) {
        if jar != 0 {
            lock(&self.0).remove(&jar);
        }
    }
}
