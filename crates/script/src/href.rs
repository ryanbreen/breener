//! Addresses as scripts take them apart (the URL standard, section 4): the whole state machine, with user names, all
//! kinds of hosts, and addresses without one. The crate breener-url has what the rest of Breener needs of it.

use std::fmt::Write;

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Record {
    pub scheme: String,
    pub username: String,
    pub password: String,
    pub host: Option<String>,
    pub port: Option<u16>,
    /// The parts of a path, or one text that nobody takes apart.
    pub path: Path,
    pub query: Option<String>,
    pub fragment: Option<String>,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Path {
    Opaque(String),
    List(Vec<String>),
}
impl Default for Path {
    fn default() -> Self {
        Self::List(vec![])
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    SchemeStart, Scheme, NoScheme, SpecialRelativeOrAuthority, PathOrAuthority, Relative, RelativeSlash, SpecialAuthoritySlashes,
    SpecialAuthorityIgnoreSlashes, Authority, Host, Hostname, Port, File, FileSlash, FileHost, PathStart, Path, Opaque, Query, Fragment,
}

fn usual_port(scheme: &str) -> Option<u16> {
    Some(match scheme {
        "ftp" => 21,
        "http" | "ws" => 80,
        "https" | "wss" => 443,
        _ => return None,
    })
}
fn is_special(scheme: &str) -> bool {
    scheme == "file" || usual_port(scheme).is_some()
}

// Which characters are written with a percent sign (section 1.3).
fn control(c: char) -> bool {
    c <= '\x1f' || c > '~'
}
fn in_fragment(c: char) -> bool {
    control(c) || " \"<>`".contains(c)
}
fn in_query(c: char) -> bool {
    control(c) || " \"#<>".contains(c)
}
fn in_special_query(c: char) -> bool {
    in_query(c) || c == '\''
}
fn in_path(c: char) -> bool {
    in_query(c) || "?^`{}".contains(c)
}
fn in_user(c: char) -> bool {
    in_path(c) || "/:;=@[\\]|".contains(c)
}
fn escape(out: &mut String, c: char, set: fn(char) -> bool) {
    if set(c) {
        let mut b = [0; 4];
        for b in c.encode_utf8(&mut b).bytes() {
            let _ = write!(out, "%{b:02X}");
        }
    } else {
        out.push(c);
    }
}
fn escaped(text: &str, set: fn(char) -> bool) -> String {
    let mut out = String::new();
    text.chars().for_each(|c| escape(&mut out, c, set));
    out
}

// Hosts (section 3.5).

fn host(text: &str, special: bool) -> Option<String> {
    if let Some(inside) = text.strip_prefix('[') {
        return Some(format!("[{}]", six(inside.strip_suffix(']')?)?));
    }
    const BAD: &[char] = &['\0', '\t', '\n', '\r', ' ', '#', '/', ':', '<', '>', '?', '@', '[', '\\', ']', '^', '|'];
    if !special {
        return (!text.contains(BAD)).then(|| escaped(text, control));
    }
    let plain = String::from_utf8_lossy(&breener_url::unescape(text)).into_owned();
    // A plain name needs no table, except where it says itself that it has one.
    let simple = plain.is_ascii() && !plain.to_ascii_lowercase().split('.').any(|l| l.starts_with("xn--"));
    let name = if simple { plain.to_ascii_lowercase() } else { String::from_utf8(bu_idn_ascii(&plain)?).ok()? };
    if name.is_empty() || name.contains(BAD) || name.contains(|c: char| c <= '\x1f' || c == '%' || c == '\x7f') {
        return None;
    }
    let mut parts: Vec<&str> = name.split('.').collect();
    if parts.len() > 1 && parts.last() == Some(&"") {
        parts.pop();
    }
    let last = parts.last()?;
    let numeric = !last.is_empty() && (last.bytes().all(|b| b.is_ascii_digit()) || part(last).is_some());
    if !numeric {
        return Some(name);
    }
    if parts.len() > 4 {
        return None;
    }
    let numbers: Vec<u64> = parts.iter().map(|p| part(p)).collect::<Option<_>>()?;
    let (end, first) = numbers.split_last()?;
    if first.iter().any(|n| *n > 255) || *end >= 1u64 << (8 * (5 - numbers.len())) {
        return None;
    }
    let whole = first.iter().enumerate().fold(*end, |sum, (n, p)| sum + (p << (24 - 8 * n))) as u32;
    Some(std::net::Ipv4Addr::from(whole).to_string())
}
fn bu_idn_ascii(name: &str) -> Option<Vec<u8>> {
    bu_idn::ascii(name.as_bytes())
}
/// A number of an address of four parts, in all the ways to write one.
fn part(t: &str) -> Option<u64> {
    if t.is_empty() {
        return None;
    }
    let (digits, base) = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(h) => (h, 16),
        None if t.len() > 1 && t.starts_with('0') => (&t[1..], 8),
        None => (t, 10),
    };
    if digits.is_empty() {
        return Some(0);
    }
    if !digits.chars().all(|c| c.is_digit(base)) {
        return None;
    }
    Some(u64::from_str_radix(digits, base).unwrap_or(u64::MAX).min(1 << 40))
}
fn six(text: &str) -> Option<String> {
    if text.contains('%') {
        return None;
    }
    let own: std::net::Ipv6Addr = text.parse().ok()?;
    let p = own.segments();
    // The longest run of zeros, if it is longer than one, becomes two colons.
    let (mut best, mut len) = (8, 1);
    let mut n = 0;
    while n < 8 {
        let run = p[n..].iter().take_while(|s| **s == 0).count();
        if run > len {
            (best, len) = (n, run);
        }
        n += run.max(1);
    }
    let mut out = String::new();
    let mut n = 0;
    while n < 8 {
        if n == best {
            out.push_str(if n == 0 { "::" } else { ":" });
            n += len;
            continue;
        }
        let _ = write!(out, "{:x}", p[n]);
        if n < 7 {
            out.push(':');
        }
        n += 1;
    }
    Some(out)
}

fn is_drive(s: &[char]) -> bool {
    s.len() == 2 && s[0].is_ascii_alphabetic() && matches!(s[1], ':' | '|')
}
fn starts_with_drive(s: &[char]) -> bool {
    s.len() >= 2 && is_drive(&s[..2]) && (s.len() == 2 || matches!(s[2], '/' | '\\' | '?' | '#'))
}
fn is_normal_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}
fn is_dot(s: &str) -> bool {
    s == "." || s.eq_ignore_ascii_case("%2e")
}
fn is_dots(s: &str) -> bool {
    matches!(&*s.to_ascii_lowercase(), ".." | ".%2e" | "%2e." | "%2e%2e")
}

/// What the part of a setter says about the address that it changes.
struct Stop(bool);

impl Record {
    pub fn parse(text: &str, base: Option<&Record>) -> Option<Self> {
        let text = text.trim_matches(|c: char| c <= ' ');
        let mut out = Record::default();
        out.run(text, base, None).ok().map(|()| out)
    }
    fn empty() -> Path {
        Path::List(vec![])
    }
    fn special(&self) -> bool {
        is_special(&self.scheme)
    }
    fn shorten(&mut self) {
        let file = self.scheme == "file";
        if let Path::List(p) = &mut self.path {
            if file && p.len() == 1 && is_normal_drive(&p[0]) {
                return;
            }
            p.pop();
        }
    }
    fn push(&mut self, part: String) {
        if let Path::List(p) = &mut self.path {
            p.push(part);
        }
    }
    /// The state machine of section 4.4. ONLY is the state that a setter begins in.
    fn run(&mut self, text: &str, base: Option<&Record>, only: Option<State>) -> Result<(), Stop> {
        use State::*;
        let t: Vec<char> = text.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
        let mut state = only.unwrap_or(SchemeStart);
        let fixed = only.is_some();
        let mut buf = String::new();
        let (mut at_seen, mut brackets, mut password_seen) = (false, false, false);
        let mut n: isize = 0;
        let bad = || Err(Stop(false));
        loop {
            let c = t.get(n as usize).copied();
            let rest = |k: usize| t.get(n as usize + k).copied();
            match state {
                SchemeStart => match c {
                    Some(c) if c.is_ascii_alphabetic() => {
                        buf.push(c.to_ascii_lowercase());
                        state = Scheme;
                    }
                    _ if !fixed => {
                        state = NoScheme;
                        n -= 1;
                    }
                    _ => return bad(),
                },
                Scheme => match c {
                    Some(c) if c.is_ascii_alphanumeric() || "+-.".contains(c) => buf.push(c.to_ascii_lowercase()),
                    Some(':') => {
                        if fixed {
                            if self.special() != is_special(&buf) || (!self.username.is_empty() || !self.password.is_empty() || self.port.is_some()) && buf == "file" || self.scheme == "file" && self.host.as_deref().unwrap_or("").is_empty() {
                                return Ok(());
                            }
                        }
                        self.scheme = std::mem::take(&mut buf);
                        if fixed {
                            if self.port == usual_port(&self.scheme) {
                                self.port = None;
                            }
                            return Ok(());
                        }
                        state = if self.scheme == "file" { File }
                            else if self.special() && base.is_some_and(|b| b.scheme == self.scheme) { SpecialRelativeOrAuthority }
                            else if self.special() { SpecialAuthoritySlashes }
                            else if rest(1) == Some('/') { n += 1; PathOrAuthority }
                            else { self.path = crate::href::Path::Opaque(String::new()); Opaque };
                    }
                    _ if !fixed => {
                        buf.clear();
                        state = NoScheme;
                        n = -1;
                    }
                    _ => return bad(),
                },
                NoScheme => {
                    let Some(b) = base else { return bad() };
                    if let crate::href::Path::Opaque(_) = b.path {
                        if c != Some('#') {
                            return bad();
                        }
                        (self.scheme, self.path, self.query, self.fragment) = (b.scheme.clone(), b.path.clone(), b.query.clone(), Some(String::new()));
                        state = Fragment;
                    } else {
                        state = if b.scheme == "file" { File } else { Relative };
                        n -= 1;
                    }
                }
                SpecialRelativeOrAuthority => {
                    if c == Some('/') && rest(1) == Some('/') {
                        state = SpecialAuthorityIgnoreSlashes;
                        n += 1;
                    } else {
                        state = Relative;
                        n -= 1;
                    }
                }
                PathOrAuthority => {
                    if c == Some('/') {
                        state = Authority;
                    } else {
                        state = Path;
                        n -= 1;
                    }
                }
                Relative => {
                    let Some(b) = base else { return bad() };
                    self.scheme = b.scheme.clone();
                    if c == Some('/') || self.special() && c == Some('\\') {
                        state = RelativeSlash;
                    } else {
                        (self.username, self.password, self.host, self.port) = (b.username.clone(), b.password.clone(), b.host.clone(), b.port);
                        (self.path, self.query) = (b.path.clone(), b.query.clone());
                        match c {
                            Some('?') => (self.query, state) = (Some(String::new()), Query),
                            Some('#') => (self.fragment, state) = (Some(String::new()), Fragment),
                            Some(_) => {
                                self.query = None;
                                self.shorten();
                                state = Path;
                                n -= 1;
                            }
                            None => {}
                        }
                    }
                }
                RelativeSlash => {
                    if self.special() && matches!(c, Some('/' | '\\')) {
                        state = SpecialAuthorityIgnoreSlashes;
                    } else if c == Some('/') {
                        state = Authority;
                    } else {
                        let Some(b) = base else { return bad() };
                        (self.username, self.password, self.host, self.port) = (b.username.clone(), b.password.clone(), b.host.clone(), b.port);
                        state = Path;
                        n -= 1;
                    }
                }
                SpecialAuthoritySlashes => {
                    state = SpecialAuthorityIgnoreSlashes;
                    if c == Some('/') && rest(1) == Some('/') { n += 1 } else { n -= 1 }
                }
                SpecialAuthorityIgnoreSlashes => {
                    if !matches!(c, Some('/' | '\\')) {
                        state = Authority;
                        n -= 1;
                    }
                }
                Authority => match c {
                    Some('@') => {
                        if at_seen {
                            buf.insert_str(0, "%40");
                        }
                        at_seen = true;
                        for c in std::mem::take(&mut buf).chars() {
                            if c == ':' && !password_seen {
                                password_seen = true;
                            } else {
                                escape(if password_seen { &mut self.password } else { &mut self.username }, c, in_user);
                            }
                        }
                    }
                    None | Some('/' | '?' | '#') => {
                        if at_seen && buf.is_empty() {
                            return bad();
                        }
                        n -= buf.chars().count() as isize + 1;
                        buf.clear();
                        state = Host;
                    }
                    Some('\\') if self.special() => {
                        if at_seen && buf.is_empty() {
                            return bad();
                        }
                        n -= buf.chars().count() as isize + 1;
                        buf.clear();
                        state = Host;
                    }
                    Some(c) => buf.push(c),
                },
                Host | Hostname => {
                    let ends = matches!(c, None | Some('/' | '?' | '#')) || self.special() && c == Some('\\');
                    if fixed && self.scheme == "file" {
                        n -= 1;
                        state = FileHost;
                    } else if c == Some(':') && !brackets {
                        if buf.is_empty() || only == Some(Hostname) {
                            return bad();
                        }
                        self.host = Some(host(&buf, self.special()).ok_or(Stop(false))?);
                        buf.clear();
                        state = Port;
                    } else if ends {
                        n -= 1;
                        if self.special() && buf.is_empty() {
                            return bad();
                        }
                        if fixed && buf.is_empty() && (!self.username.is_empty() || !self.password.is_empty() || self.port.is_some()) {
                            return bad();
                        }
                        self.host = Some(if buf.is_empty() { String::new() } else { host(&buf, self.special()).ok_or(Stop(false))? });
                        buf.clear();
                        state = PathStart;
                        if fixed {
                            return Ok(());
                        }
                    } else if let Some(c) = c {
                        brackets = match c { '[' => true, ']' => false, _ => brackets };
                        buf.push(c);
                    }
                }
                Port => match c {
                    Some(c) if c.is_ascii_digit() => buf.push(c),
                    _ if matches!(c, None | Some('/' | '?' | '#')) || self.special() && c == Some('\\') || fixed => {
                        if !buf.is_empty() {
                            let digits = buf.trim_start_matches('0');
                            let port: u16 = if digits.is_empty() { 0 } else { digits.parse().map_err(|_| Stop(false))? };
                            self.port = Some(port).filter(|p| Some(*p) != usual_port(&self.scheme));
                            buf.clear();
                            if fixed {
                                return Ok(());
                            }
                        }
                        if fixed {
                            return bad();
                        }
                        state = PathStart;
                        n -= 1;
                    }
                    _ => return bad(),
                },
                File => {
                    self.scheme = "file".into();
                    self.host = Some(String::new());
                    if matches!(c, Some('/' | '\\')) {
                        state = FileSlash;
                    } else if let Some(b) = base.filter(|b| b.scheme == "file") {
                        (self.host, self.path, self.query) = (b.host.clone(), b.path.clone(), b.query.clone());
                        match c {
                            Some('?') => (self.query, state) = (Some(String::new()), Query),
                            Some('#') => (self.fragment, state) = (Some(String::new()), Fragment),
                            Some(_) => {
                                self.query = None;
                                if starts_with_drive(&t[n as usize..]) { self.path = Self::empty() } else { self.shorten() }
                                state = Path;
                                n -= 1;
                            }
                            None => {}
                        }
                    } else {
                        state = Path;
                        n -= 1;
                    }
                }
                FileSlash => {
                    if matches!(c, Some('/' | '\\')) {
                        state = FileHost;
                    } else {
                        if let Some(b) = base.filter(|b| b.scheme == "file") {
                            self.host.clone_from(&b.host);
                            if !starts_with_drive(&t[(n as usize).min(t.len())..]) {
                                if let crate::href::Path::List(p) = &b.path {
                                    if let Some(d) = p.first().filter(|d| is_normal_drive(d)) {
                                        self.push(d.clone());
                                    }
                                }
                            }
                        }
                        state = Path;
                        n -= 1;
                    }
                }
                FileHost => match c {
                    None | Some('/' | '\\' | '?' | '#') => {
                        n -= 1;
                        let chars: Vec<char> = buf.chars().collect();
                        if !fixed && is_drive(&chars) {
                            state = Path;
                        } else if buf.is_empty() {
                            self.host = Some(String::new());
                            if fixed {
                                return Ok(());
                            }
                            state = PathStart;
                        } else {
                            let own = host(&buf, true).ok_or(Stop(false))?;
                            self.host = Some(if own == "localhost" { String::new() } else { own });
                            if fixed {
                                return Ok(());
                            }
                            buf.clear();
                            state = PathStart;
                        }
                    }
                    Some(c) => buf.push(c),
                },
                PathStart => {
                    if self.special() {
                        state = Path;
                        if !matches!(c, Some('/' | '\\')) {
                            n -= 1;
                        }
                    } else if !fixed && c == Some('?') {
                        (self.query, state) = (Some(String::new()), Query);
                    } else if !fixed && c == Some('#') {
                        (self.fragment, state) = (Some(String::new()), Fragment);
                    } else if c.is_some() {
                        state = Path;
                        if c != Some('/') {
                            n -= 1;
                        }
                    } else if fixed && self.host.is_none() {
                        self.push(String::new());
                    }
                }
                Path => {
                    let slash = c == Some('/') || self.special() && c == Some('\\');
                    if c.is_none() || slash || !fixed && matches!(c, Some('?' | '#')) {
                        if is_dots(&buf) {
                            self.shorten();
                            if !slash {
                                self.push(String::new());
                            }
                        } else if is_dot(&buf) {
                            if !slash {
                                self.push(String::new());
                            }
                        } else {
                            let first = matches!(&self.path, crate::href::Path::List(p) if p.is_empty());
                            if self.scheme == "file" && first && is_drive(&buf.chars().collect::<Vec<_>>()) {
                                buf.replace_range(1..2, ":");
                            }
                            self.push(std::mem::take(&mut buf));
                        }
                        buf.clear();
                        match c {
                            Some('?') => (self.query, state) = (Some(String::new()), Query),
                            Some('#') => (self.fragment, state) = (Some(String::new()), Fragment),
                            _ => {}
                        }
                    } else if let Some(c) = c {
                        escape(&mut buf, c, in_path);
                    }
                }
                Opaque => match c {
                    Some('?') => (self.query, state) = (Some(String::new()), Query),
                    Some('#') => (self.fragment, state) = (Some(String::new()), Fragment),
                    Some(c) => {
                        if let crate::href::Path::Opaque(p) = &mut self.path {
                            if c == ' ' && matches!(rest(1), Some('?' | '#')) {
                                p.push_str("%20");
                            } else {
                                escape(p, c, control);
                            }
                        }
                    }
                    None => {}
                },
                Query => match c {
                    Some('#') if !fixed => (self.fragment, state) = (Some(String::new()), Fragment),
                    Some(c) => {
                        let set = if self.special() { in_special_query } else { in_query };
                        escape(self.query.get_or_insert_default(), c, set);
                    }
                    None => {}
                },
                Fragment => {
                    if let Some(c) = c {
                        escape(self.fragment.get_or_insert_default(), c, in_fragment);
                    }
                }
            }
            if c.is_none() && n >= t.len() as isize {
                return Ok(());
            }
            n += 1;
        }
    }

    pub fn path_text(&self) -> String {
        match &self.path {
            Path::Opaque(p) => p.clone(),
            Path::List(all) => all.iter().fold(String::new(), |t, p| t + "/" + p),
        }
    }
    pub fn host_text(&self) -> String {
        let host = self.host.clone().unwrap_or_default();
        match self.port {
            Some(p) => format!("{host}:{p}"),
            None => host,
        }
    }
    pub fn origin(&self) -> String {
        match &*self.scheme {
            "http" | "https" | "ws" | "wss" | "ftp" => format!("{}://{}", self.scheme, self.host_text()),
            "blob" => Self::parse(&self.path_text(), None).filter(|u| matches!(&*u.scheme, "http" | "https")).map_or("null".into(), |u| u.origin()),
            _ => "null".into(),
        }
    }
    /// What the setter of a member does (section 6.1).
    pub fn set(&mut self, name: &str, v: &str) {
        let opaque = matches!(self.path, Path::Opaque(_));
        let no_user = self.host.as_deref().unwrap_or("").is_empty() || self.scheme == "file";
        let old = self.clone();
        let done = match name {
            "protocol" => self.run(&format!("{v}:"), None, Some(State::SchemeStart)),
            "username" if !no_user => { self.username = escaped(v, in_user); Ok(()) }
            "password" if !no_user => { self.password = escaped(v, in_user); Ok(()) }
            "host" if !opaque => self.run(v, None, Some(State::Host)),
            "hostname" if !opaque => self.run(v, None, Some(State::Hostname)),
            "port" if !no_user => {
                if v.is_empty() { self.port = None; Ok(()) } else { self.run(v, None, Some(State::Port)) }
            }
            "pathname" if !opaque => { self.path = Path::List(vec![]); self.run(v, None, Some(State::PathStart)) }
            "search" => {
                if v.is_empty() { self.query = None; Ok(()) } else { self.query = Some(String::new()); self.run(v.strip_prefix('?').unwrap_or(v), None, Some(State::Query)) }
            }
            "hash" => {
                if v.is_empty() { self.fragment = None; Ok(()) } else { self.fragment = Some(String::new()); self.run(v.strip_prefix('#').unwrap_or(v), None, Some(State::Fragment)) }
            }
            _ => Ok(()),
        };
        if done.is_err_and(|s| !s.0) && !(name == "host" && self.host != old.host) {
            *self = old;
        }
    }
}
impl std::fmt::Display for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}:", self.scheme)?;
        if self.host.is_some() {
            f.write_str("//")?;
            if !self.username.is_empty() || !self.password.is_empty() {
                f.write_str(&self.username)?;
                if !self.password.is_empty() {
                    write!(f, ":{}", self.password)?;
                }
                f.write_str("@")?;
            }
            f.write_str(&self.host_text())?;
        } else if matches!(&self.path, Path::List(p) if p.len() > 1 && p[0].is_empty()) {
            f.write_str("/.")?;
        }
        f.write_str(&self.path_text())?;
        if let Some(q) = &self.query {
            write!(f, "?{q}")?;
        }
        if let Some(own) = &self.fragment {
            write!(f, "#{own}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_come_apart() {
        let base = Record::parse("http://a.example/b/c?d#e", None).unwrap();
        let to = |t: &str| Record::parse(t, Some(&base)).map(|u| u.to_string());
        assert_eq!(to("../x y?'#z").as_deref(), Some("http://a.example/x%20y?%27#z"));
        assert_eq!(to("//u:p@0x7f.1:80/").as_deref(), Some("http://u:p@127.0.0.1/"));
        assert_eq!(to("mailto:a b").as_deref(), Some("mailto:a b"));
        assert_eq!(to("http://[1::0:0:2]:81").as_deref(), Some("http://[1::2]:81/"));
        assert_eq!(to("http://a b/"), None);
        assert_eq!(to("file:///c|/../d").as_deref(), Some("file:///c:/d"));
        let mut own = base.clone();
        own.set("port", "8080x");
        own.set("hash", "");
        own.set("host", "");
        assert_eq!(own.to_string(), "http://a.example:8080/b/c?d");
    }
}
