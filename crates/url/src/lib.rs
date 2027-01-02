//! Addresses after the URL standard of the WHATWG, as far as a browser that opens `https`, `http`, `data`, `file`,
//! and `about` needs them.

mod site;
pub use site::{is_ending, registered, shown_origin};

use std::fmt;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Url {
    /// In small letters and without the colon.
    pub scheme: String,
    /// The name as it goes to the network, in ASCII. Empty for an address without one.
    pub host: String,
    /// None for the one that the scheme has.
    pub port: Option<u16>,
    /// From its first slash on, or all of it for an address such as `data:`.
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

fn special(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss" | "ftp" | "file")
}
fn usual(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

/// Write bytes that do not belong into an address as `%` with two digits.
fn escape(text: &str, more: &[u8], out: &mut String) {
    for b in text.bytes() {
        if !(0x21..0x7f).contains(&b) || more.contains(&b) {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
}
const PATH: &[u8] = b"\"#<>?^`{}";
const QUERY: &[u8] = b"\"#<>'";
const FRAGMENT: &[u8] = b"\"<>`";

/// Any text as a part of an address, with all of its signs as `%` and two digits.
pub fn escaped(text: &str) -> String {
    let mut out = String::new();
    escape(text, b"\"#<>?`{}%/:;@[\\]^|$&+,'", &mut out);
    out
}
/// The text behind `%` signs.
pub fn unescape(text: &str) -> Vec<u8> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut n = 0;
    while n < b.len() {
        let two = b.get(n + 1..n + 3).filter(|t| b[n] == b'%' && t.iter().all(u8::is_ascii_hexdigit)).and_then(|t| std::str::from_utf8(t).ok());
        match two.and_then(|t| u8::from_str_radix(t, 16).ok()) {
            Some(own) => {
                out.push(own);
                n += 3;
            }
            None => {
                out.push(b[n]);
                n += 1;
            }
        }
    }
    out
}

/// A host in the form that goes to the network. None if it can be none.
fn host(text: &str) -> Option<String> {
    if let Some(inside) = text.strip_prefix('[') {
        let six: std::net::Ipv6Addr = inside.strip_suffix(']')?.parse().ok()?;
        return Some(format!("[{six}]"));
    }
    let plain = String::from_utf8(unescape(text)).ok()?;
    let name = if plain.is_ascii() { plain.to_ascii_lowercase() } else { String::from_utf8(bu_idn::ascii(plain.as_bytes())?).ok()? };
    if name.is_empty() || name.bytes().any(|b| b <= b' ' || b == 0x7f || b"#/<>?@[\\]^|%:".contains(&b)) {
        return None;
    }
    // A name whose last part is a number is an address of four numbers, in all the ways to write one.
    let last = name.trim_end_matches('.').rsplit('.').next()?;
    let is_number = |t: &str| !t.is_empty() && (t.bytes().all(|b| b.is_ascii_digit()) || t.strip_prefix("0x").is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit())));
    if !is_number(last) {
        return Some(name);
    }
    let parts: Vec<&str> = name.trim_end_matches('.').split('.').collect();
    let read = |t: &str| match t.strip_prefix("0x") {
        Some("") => Some(0),
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None if t.len() > 1 && t.starts_with('0') => u32::from_str_radix(t, 8).ok(),
        None => t.parse().ok(),
    };
    let numbers: Vec<u32> = parts.iter().map(|p| read(p)).collect::<Option<_>>()?;
    let (end, first) = numbers.split_last()?;
    if first.len() > 3 || first.iter().any(|n| *n > 255) || u64::from(*end) >= 1u64 << (8 * (4 - first.len())) {
        return None;
    }
    let whole = first.iter().enumerate().fold(*end, |sum, (n, p)| sum | p << (24 - 8 * n));
    Some(std::net::Ipv4Addr::from(whole).to_string())
}

/// Take `.` and `..` out of a path.
fn clean(path: &str, back: bool) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut ends = false;
    for part in path.split(|c| c == '/' || back && c == '\\') {
        let own = part.to_ascii_lowercase().replace("%2e", ".");
        ends = false;
        match &*own {
            "." => ends = true,
            ".." => {
                out.pop();
                ends = true;
            }
            _ => out.push(part),
        }
    }
    let mut all = String::new();
    for part in out {
        all.push('/');
        escape(part, PATH, &mut all);
    }
    if ends {
        all.push('/');
    }
    all
}

impl Url {
    pub fn parse(text: &str) -> Option<Self> {
        Self::read(text, None)
    }
    /// An address that is written inside the page at this one.
    pub fn join(&self, text: &str) -> Option<Self> {
        Self::read(text, Some(self))
    }

    fn read(text: &str, base: Option<&Self>) -> Option<Self> {
        let text: String = text.trim_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
        let (text, fragment) = match text.split_once('#') {
            Some((t, f)) => {
                let mut own = String::new();
                escape(f, FRAGMENT, &mut own);
                (t.to_owned(), Some(own))
            }
            None => (text, None),
        };
        let scheme = text.split_once(':').map(|s| s.0).filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)));
        let (scheme, rest) = match scheme {
            Some(s) => (s.to_ascii_lowercase(), &text[s.len() + 1..]),
            None => {
                let base = base?;
                return base.relative(&text, fragment);
            }
        };
        let is_special = special(&scheme);
        if let Some(base) = base.filter(|b| is_special && b.scheme == scheme && !rest.starts_with(['/', '\\'])) {
            return base.relative(rest, fragment);
        }
        if !is_special && !rest.starts_with('/') {
            // All of it is one text.
            let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
            let mut own = String::new();
            path.bytes().for_each(|b| if (0x20..0x7f).contains(&b) { own.push(b as char) } else { own.push_str(&format!("%{b:02X}")) });
            return Some(Self { scheme, host: String::new(), port: None, path: own, query: query.map(quoted), fragment });
        }
        if scheme == "file" {
            let path = rest.trim_start_matches(['/', '\\']);
            return Some(Self { path: clean(path, true), query: None, fragment, scheme, host: String::new(), port: None });
        }
        let slashes = |c: char| c == '/' || is_special && c == '\\';
        let rest = if is_special { rest.trim_start_matches(slashes) } else { rest.strip_prefix("//")? };
        Self::with_host(scheme, rest, fragment)
    }

    fn with_host(scheme: String, rest: &str, fragment: Option<String>) -> Option<Self> {
        let is_special = special(&scheme);
        let end = rest.find(|c| matches!(c, '/' | '?') || is_special && c == '\\').unwrap_or(rest.len());
        let (who, rest) = rest.split_at(end);
        // A name and a password in an address are not taken along: nothing here signs in.
        let who = who.rsplit_once('@').map_or(who, |w| w.1);
        let (name, port) = match who.rfind(':').filter(|n| who[*n..].bytes().skip(1).all(|b| b.is_ascii_digit())) {
            Some(n) => (&who[..n], &who[n + 1..]),
            None => (who, ""),
        };
        let port = if port.is_empty() { None } else { Some(port.parse::<u16>().ok()?) }.filter(|p| usual(&scheme) != Some(*p));
        let host = host(name)?;
        let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(quoted(q))));
        let path = clean(path.strip_prefix(['/', '\\']).unwrap_or(path), is_special);
        Some(Self { scheme, host, port, path: if path.is_empty() { "/".into() } else { path }, query, fragment })
    }

    fn relative(&self, text: &str, fragment: Option<String>) -> Option<Self> {
        if text.is_empty() {
            return Some(Self { fragment, ..self.clone() });
        }
        let is_special = special(&self.scheme);
        if !is_special && !self.path.starts_with('/') {
            return None;
        }
        let slash = |t: &str| t.starts_with('/') || is_special && t.starts_with('\\');
        if slash(text) && slash(&text[1..]) && self.scheme != "file" {
            return Self::with_host(self.scheme.clone(), text[2..].trim_start_matches(['/', '\\']), fragment);
        }
        let (path, query) = text.split_once('?').map_or((text, None), |(p, q)| (p, Some(quoted(q))));
        let path = if path.is_empty() {
            self.path.clone()
        } else if slash(path) {
            clean(&path[1..], is_special)
        } else {
            let folder = self.path.rfind('/').map_or("", |n| &self.path[..n]);
            clean(&format!("{}/{path}", folder.trim_start_matches('/')), is_special).replacen("//", "/", usize::from(folder.is_empty()))
        };
        Some(Self { path: if path.is_empty() { "/".into() } else { path }, query, fragment, ..self.clone() })
    }

    pub fn port(&self) -> u16 {
        self.port.or_else(|| usual(&self.scheme)).unwrap_or(0)
    }
    /// The host with its port, where that is not the usual one.
    pub fn authority(&self) -> String {
        self.port.map_or_else(|| self.host.clone(), |p| format!("{}:{p}", self.host))
    }
    /// What is asked of the server.
    pub fn target(&self) -> String {
        self.query.as_ref().map_or_else(|| self.path.clone(), |q| format!("{}?{q}", self.path))
    }
    /// The same address without the place in the page.
    pub fn bare(&self) -> Self {
        Self { fragment: None, ..self.clone() }
    }
    /// The host as it is written in a sentence. A very long one has lost its start.
    pub fn shown_host(&self) -> String {
        self.named(&|t| t.len() <= 60)
    }
    /// The type and the bytes of a `data:` address (RFC 2397).
    pub fn data(&self) -> Option<(String, Vec<u8>)> {
        if self.scheme != "data" {
            return None;
        }
        let whole = self.target();
        let (head, body) = whole.split_once(',')?;
        let bytes = unescape(body);
        let kind = head.trim_end();
        let base64 = kind.to_ascii_lowercase().strip_suffix("base64").is_some_and(|k| k.trim_end().ends_with(';'));
        if !base64 {
            return Some((if kind.is_empty() { "text/plain;charset=US-ASCII".into() } else { kind.into() }, bytes));
        }
        let kind = kind[..kind.len() - 6].trim_end().trim_end_matches(';').to_owned();
        let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
        let (mut sum, mut bits) = (0u32, 0);
        for b in bytes.into_iter().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
            let n = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            sum = sum << 6 | u32::from(n);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((sum >> bits) as u8);
                sum &= (1 << bits) - 1;
            }
        }
        Some((kind, out))
    }
}
fn quoted(text: &str) -> String {
    let mut out = String::new();
    escape(text, QUERY, &mut out);
    out
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.scheme)?;
        if !self.host.is_empty() || self.scheme == "file" {
            write!(f, "//{}", self.authority())?;
        }
        f.write_str(&self.path)?;
        if let Some(q) = &self.query {
            write!(f, "?{q}")?;
        }
        if let Some(own) = &self.fragment {
            write!(f, "#{own}")?;
        }
        Ok(())
    }
}

/// What somebody typed into the address line. A name without a scheme is asked for with TLS.
pub fn typed(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    if let Some(u) = Url::parse(text).filter(|u| matches!(&*u.scheme, "http" | "https" | "file" | "data" | "about") && (text.contains("//") || !special(&u.scheme))) {
        return Some(u);
    }
    let u = Url::parse(&format!("https://{text}"))?;
    (u.host.contains('.') || u.host == "localhost" || u.host.starts_with('[')).then_some(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_join() {
        let base = Url::parse("https://Example.org:443/a/b/c?x=1#y").unwrap();
        assert_eq!(base.to_string(), "https://example.org/a/b/c?x=1#y");
        for (text, want) in [
            ("d", "https://example.org/a/b/d"),
            ("../d", "https://example.org/a/d"),
            ("../../../d/.", "https://example.org/d/"),
            ("/d?e f", "https://example.org/d?e%20f"),
            ("//other.net", "https://other.net/"),
            ("?q", "https://example.org/a/b/c?q"),
            ("#z", "https://example.org/a/b/c?x=1#z"),
            ("", "https://example.org/a/b/c?x=1"),
            ("http://one.net/\u{e4}", "http://one.net/%C3%A4"),
            ("data:text/plain,a b", "data:text/plain,a b"),
            ("https:d", "https://example.org/a/b/d"),
            ("\\\\back.net\\x", "https://back.net/x"),
        ] {
            assert_eq!(base.join(text).map(|u| u.to_string()).as_deref(), Some(want), "{text}");
        }
        assert_eq!(Url::parse("http://0x7f.1/").unwrap().host, "127.0.0.1");
        assert_eq!(Url::parse("http://b\u{fc}cher.example/").unwrap().host, "xn--bcher-kva.example");
        assert!(Url::parse("http://a b/").is_none() && Url::parse("http://1.2.3.4.5/").is_none());
        assert_eq!(Url::parse("https://root.net").unwrap().join("x").unwrap().to_string(), "https://root.net/x");
        assert_eq!(Url::parse("data:;base64,aGk=").unwrap().data().unwrap().1, b"hi");
        assert_eq!(typed("example.org/x").unwrap().to_string(), "https://example.org/x");
        assert!(typed("two words").is_none() && typed("word").is_none());
    }
}
