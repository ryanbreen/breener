//! What a page allows itself (Content Security Policy, level 3), as far as scripts and connections go, and which
//! page is of the same origin as another.

use crate::Url;

/// An origin. That of a file, of `data:`, and of what has no host is like no other one, not even itself.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Origin(pub Option<(String, String, u16)>);
impl Origin {
    pub fn of(url: &Url) -> Self {
        Self(matches!(&*url.scheme, "http" | "https" | "ws" | "wss").then(|| (url.scheme.clone(), url.host.clone(), url.port())))
    }
    pub fn is(&self, other: &Self) -> bool {
        self.0.is_some() && self == other
    }
}
impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.0 {
            None => f.write_str("null"),
            Some((scheme, host, port)) => {
                write!(f, "{scheme}://{host}")?;
                let usual = matches!((&**scheme, port), ("http" | "ws", 80) | ("https" | "wss", 443));
                if usual { Ok(()) } else { write!(f, ":{port}") }
            }
        }
    }
}

#[derive(Clone, Debug)]
struct Directive {
    name: String,
    values: Vec<String>,
}
/// All policies of a page. Each of them has to allow a thing.
#[derive(Clone, Default, Debug)]
pub struct Policy {
    all: Vec<Vec<Directive>>,
    own: Option<Url>,
}

impl Policy {
    /// Take in the value of a header, or of a `meta` that says the same.
    pub fn add(&mut self, text: &str, own: &Url) {
        self.own = Some(own.clone());
        for one in text.split(',') {
            let mut list: Vec<Directive> = Vec::new();
            for d in one.split(';') {
                let mut words = d.split_ascii_whitespace();
                let Some(name) = words.next().map(str::to_ascii_lowercase) else { continue };
                if !list.iter().any(|o| o.name == name) {
                    list.push(Directive { name, values: words.map(str::to_owned).collect() });
                }
            }
            if !list.is_empty() {
                self.all.push(list);
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    /// The first of these directives that each policy has.
    pub fn every(&self, names: &[&str], f: impl Fn(&[String]) -> bool) -> bool {
        self.all.iter().all(|p| names.iter().find_map(|n| p.iter().find(|d| d.name == *n)).is_none_or(|d| f(&d.values)))
    }
    pub fn allows_script(&self, url: &Url, nonce: Option<&str>, by_parser: bool) -> bool {
        self.every(&["script-src-elem", "script-src", "default-src"], |v| {
            if nonce.is_some_and(|n| !n.is_empty() && v.iter().any(|s| nonce_of(s) == Some(n))) {
                return true;
            }
            if has(v, "'strict-dynamic'") {
                return !by_parser;
            }
            self.lists(v, url)
        })
    }
    pub fn allows_worker(&self, url: &Url) -> bool {
        self.every(&["worker-src", "child-src", "script-src", "default-src"], |v| self.lists(v, url))
    }
    pub fn allows_connection(&self, url: &Url) -> bool {
        self.every(&["connect-src", "default-src"], |v| self.lists(v, url))
    }
    /// The sources that a connection may go to, for the process that makes them.
    pub fn connections(&self) -> Vec<String> {
        self.all.iter().filter_map(|p| ["connect-src", "default-src"].iter().find_map(|n| p.iter().find(|d| d.name == *n))).map(|d| d.values.join(" ")).collect()
    }
    fn lists(&self, sources: &[String], url: &Url) -> bool {
        sources.iter().any(|s| source_fits(s, url, self.own.as_ref()))
    }
}
pub fn has(v: &[String], word: &str) -> bool {
    v.iter().any(|w| w.eq_ignore_ascii_case(word))
}
pub fn nonce_of(s: &str) -> Option<&str> {
    let t = s.strip_suffix('\'')?;
    let head = t.get(..7)?;
    head.eq_ignore_ascii_case("'nonce-").then(|| &t[7..])
}
/// Whether an address is one that a source names (section 6.7.2.7 and after it).
pub fn source_fits(source: &str, url: &Url, own: Option<&Url>) -> bool {
    let s = source.to_ascii_lowercase();
    match &*s {
        "*" => return matches!(&*url.scheme, "http" | "https" | "ws" | "wss") || own.is_some_and(|o| o.scheme == url.scheme),
        "'self'" => return own.is_some_and(|o| {
            o.host == url.host && !o.host.is_empty() && (o.scheme == url.scheme && o.port() == url.port() || upgrades(&o.scheme, &url.scheme) && usual_ports(o, url))
        }),
        _ if s.starts_with('\'') => return false,
        _ => {}
    }
    if let Some(scheme) = s.strip_suffix(':').filter(|x| !x.contains('/')) {
        return scheme == url.scheme || upgrades(scheme, &url.scheme);
    }
    let (scheme, rest) = s.split_once("://").map_or((None, &*s), |(a, b)| (Some(a), b));
    let at = rest.find('/').unwrap_or(rest.len());
    let (host, path) = (&rest[..at], &source[source.len() - (rest.len() - at)..]);
    let (host, port) = match host.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host, None),
    };
    let scheme_fits = match scheme {
        Some(s) => s == url.scheme || upgrades(s, &url.scheme),
        None => own.is_none_or(|o| o.scheme == url.scheme || upgrades(&o.scheme, &url.scheme) || !matches!(&*o.scheme, "http" | "https")),
    };
    let host_fits = match host.strip_prefix("*.") {
        Some(end) => url.host.len() > end.len() && url.host.ends_with(end) && url.host.as_bytes()[url.host.len() - end.len() - 1] == b'.',
        None => host == url.host,
    };
    let usual = if matches!(&*url.scheme, "https" | "wss") { 443 } else { 80 };
    let port_fits = match port {
        Some("*") => true,
        Some(p) => p.parse() == Ok(url.port()) || p == "80" && url.port() == 443,
        None => url.port() == usual,
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path_fits = path.is_empty() || path == "/" && false || if path.ends_with('/') { url.path.starts_with(path) } else { url.path == path };
    scheme_fits && host_fits && port_fits && path_fits
}
fn upgrades(from: &str, to: &str) -> bool {
    matches!((from, to), ("http", "https" | "ws" | "wss") | ("ws", "wss" | "http" | "https") | ("https", "wss") | ("wss", "https"))
}
fn usual_ports(a: &Url, b: &Url) -> bool {
    let usual = |u: &Url| u.port() == if matches!(&*u.scheme, "https" | "wss") { 443 } else { 80 };
    a.port() == b.port() || usual(a) && usual(b)
}
