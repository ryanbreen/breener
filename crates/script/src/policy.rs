//! What a page allows itself (Content Security Policy, level 3), as far as scripts and connections go, and which
//! page is of the same origin as another.

use crate::scripts::Loaded;
use breener_html::encoding::{Decoder, Encoding};
use breener_url::Url;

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
    fn every(&self, names: &[&str], f: impl Fn(&[String]) -> bool) -> bool {
        self.all.iter().all(|p| names.iter().find_map(|n| p.iter().find(|d| d.name == *n)).is_none_or(|d| f(&d.values)))
    }
    pub fn allows_inline_script(&self, text: &str, nonce: Option<&str>, _by_parser: bool) -> bool {
        self.every(&["script-src-elem", "script-src", "default-src"], |v| inline(v, text, nonce))
    }
    pub fn allows_inline_handler(&self, text: &str) -> bool {
        self.every(&["script-src-attr", "script-src", "default-src"], |v| inline(v, text, None) && (has(v, "'unsafe-hashes'") || inline(v, "", None)))
    }
    pub fn allows_eval(&self) -> bool {
        self.every(&["script-src", "default-src"], |v| has(v, "'unsafe-eval'"))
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
fn has(v: &[String], word: &str) -> bool {
    v.iter().any(|w| w.eq_ignore_ascii_case(word))
}
fn nonce_of(s: &str) -> Option<&str> {
    let t = s.strip_suffix('\'')?;
    let head = t.get(..7)?;
    head.eq_ignore_ascii_case("'nonce-").then(|| &t[7..])
}
fn inline(v: &[String], text: &str, nonce: Option<&str>) -> bool {
    if nonce.is_some_and(|n| !n.is_empty() && v.iter().any(|s| nonce_of(s) == Some(n))) {
        return true;
    }
    fn hash(s: &String) -> Option<(&'static str, &str)> {
        let s = s.trim_matches('\'');
        ["sha256-", "sha384-", "sha512-"].iter().find_map(|k| s.get(..k.len()).filter(|h| h.eq_ignore_ascii_case(k)).map(|_| (*k, &s[k.len()..])))
    }
    let strict = v.iter().any(|s| nonce_of(s).is_some() || hash(s).is_some()) || has(v, "'strict-dynamic'");
    for (kind, want) in v.iter().filter_map(hash) {
        let want = want.replace('-', "+").replace('_', "/");
        let own = match kind {
            "sha256-" => crate::hash::sha256(text.as_bytes()).to_vec(),
            "sha384-" => crate::hash::sha384(text.as_bytes()),
            _ => crate::hash::sha512(text.as_bytes()),
        };
        if crate::hash::base64(&own) == want {
            return true;
        }
    }
    has(v, "'unsafe-inline'") && !strict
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

/// The text of a script: in the encoding that its type names, or FALLBACK, or UTF-8.
pub fn text_of(r: &Loaded, fallback: Option<&str>) -> String {
    let kind = r.headers.iter().find(|h| h.0.eq_ignore_ascii_case("content-type")).map_or("", |h| &*h.1).to_ascii_lowercase();
    let named = kind.find("charset=").map(|at| kind[at + 8..].split(';').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_owned());
    let encoding = match &*r.body {
        [0xef, 0xbb, 0xbf, ..] => Encoding::Utf8,
        _ => named.as_deref().and_then(Encoding::of).or_else(|| fallback.and_then(Encoding::of)).unwrap_or(Encoding::Utf8),
    };
    let text = Decoder::new(encoding).decode(&r.body, true);
    text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_policy_lets_through_what_it_names() {
        let own = Url::parse("https://a.test/page").unwrap();
        let mut p = Policy::default();
        p.add("script-src 'self' *.cdn.test https://x.test/js/ 'nonce-abc'; connect-src 'none'", &own);
        let fits = |u: &str| p.allows_script(&Url::parse(u).unwrap(), None, true);
        assert!(fits("https://a.test/a.js") && fits("https://b.cdn.test/a.js") && fits("https://x.test/js/a.js"));
        assert!(!fits("https://cdn.test/a.js") && !fits("https://x.test/other.js") && !fits("http://b.cdn.test/a.js") && !fits("https://evilcdn.test/"));
        assert!(!p.allows_inline_script("1", None, true) && p.allows_inline_script("1", Some("abc"), true));
        assert!(!p.allows_eval() && !p.allows_inline_handler("go()"));
        assert!(!p.allows_connection(&own));
        let mut p = Policy::default();
        p.add("script-src 'sha256-qznLcsROx4GACP2dm0UCKCzCG+HiZ1guq6ZZDob/Tng='", &own);
        assert!(p.allows_inline_script("alert('Hello, world.');", None, true) && !p.allows_inline_script("alert(1)", None, true));
    }
    #[test]
    fn a_file_has_an_origin_of_its_own() {
        let file = Origin::of(&Url::parse("file:///a").unwrap());
        assert!(!file.is(&file));
        assert_eq!(Origin::of(&Url::parse("http://a.test:8000/b").unwrap()).to_string(), "http://a.test:8000");
    }
}
