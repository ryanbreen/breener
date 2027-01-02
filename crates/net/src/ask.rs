//! What a request says beyond its address: what it sends, where it comes from, and what it tells of that.

use breener_url::{registered, Url};
use breener_wire::{wire, Bytes};
use bu_http::auth::base64;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read};

wire! {
    /// A part of what a form sends.
    enum Part {
        Here { own: Bytes } = 0,
        /// A file of this computer that somebody chose, as long as it was then.
        File { path: String, size: u64 } = 1,
    }
}
wire! {
    struct Post {
        kind: String,
        parts: Vec<Part>,
    }
}
wire! {
    /// A download that goes on where it stopped.
    struct Resume {
        /// The file with what is there already, and where it belongs in the end.
        part: String,
        path: String,
        /// What the server called the file as it was then.
        mark: String,
    }
}
wire! {
    /// What an answer is for. The window decides that, and what comes of another site has to be of that kind.
    enum Need {
        /// A page of its own, or a file to save.
        Page = 0,
        Sheet = 1,
        Font = 2,
        Picture = 3,
    }
}
wire! {
    struct Way {
        post: Option<Post>,
        /// The page that leads there or has this in it. None if a person chose the address.
        from: Option<String>,
        /// What that page wants to be told of itself, in the words of the standard. Empty for the usual.
        policy: String,
        /// Whose cookies, logins, and files: 0 for those that stay, and others for private tabs.
        jar: u32,
        need: Need,
        /// Whether somebody wrote something for it, into a form.
        form: bool,
        /// Write it into a file, whatever it is.
        save: bool,
        resume: Option<Resume>,
        /// Whether a password is in the address, which then goes into no file, or in that of the page that asks.
        secret: bool,
        /// Whether a password that was kept is in what is sent, which then goes to no other origin than the first.
        bound: bool,
    }
}
impl Way {
    /// As somebody asks who chose the address.
    pub fn person() -> Self {
        Self { post: None, from: None, policy: String::new(), jar: 0, need: Need::Page, form: false, save: false, resume: None, secret: false, bound: false }
    }
    pub(crate) fn is_page(&self) -> bool {
        self.need == Need::Page
    }
}
impl Post {
    pub fn size(&self) -> u64 {
        self.parts.iter().fold(0, |n, p| n.saturating_add(match p {
            Part::Here { own } => own.0.len() as u64,
            Part::File { size, .. } => *size,
        }))
    }
    /// All of it, if it is short and no file is in it.
    pub(crate) fn here(&self) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        for p in &self.parts {
            match p {
                Part::Here { own } if out.len() + own.0.len() <= 16 << 20 => out.extend(&own.0),
                _ => return None,
            }
        }
        Some(out)
    }
    pub(crate) fn feed(&self) -> Feed {
        Feed { parts: self.parts.iter().cloned().collect(), at: 0, file: None }
    }
}
/// The bytes of what is sent, from first to last.
pub(crate) struct Feed {
    parts: VecDeque<Part>,
    at: usize,
    file: Option<(File, u64)>,
}
impl Read for Feed {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some((file, left)) = &mut self.file {
                if *left > 0 && !out.is_empty() {
                    let most = usize::try_from(*left).unwrap_or(usize::MAX).min(out.len());
                    let n = file.read(&mut out[..most])?;
                    // The server was told how long it is.
                    if n == 0 {
                        return Err(io::Error::other("a file became shorter while it was sent"));
                    }
                    *left -= n as u64;
                    return Ok(n);
                }
                self.file = None;
                self.parts.pop_front();
            }
            match self.parts.front() {
                None => return Ok(0),
                Some(Part::Here { own }) if self.at < own.0.len() => {
                    let n = (own.0.len() - self.at).min(out.len());
                    out[..n].copy_from_slice(&own.0[self.at..self.at + n]);
                    self.at += n;
                    return Ok(n);
                }
                Some(Part::Here { .. }) => {
                    self.parts.pop_front();
                    self.at = 0;
                }
                Some(Part::File { path, size }) => {
                    let file = File::open(path)?;
                    if !file.metadata()?.is_file() {
                        return Err(io::Error::other("it is no file"));
                    }
                    self.file = Some((file, *size));
                }
            }
        }
    }
}

/// Scheme, host, and port.
pub fn origin(url: &Url) -> String {
    format!("{}://{}", url.scheme, url.authority())
}
/// Whether two addresses belong to the same people, and both are secret or both are not.
pub fn same_site(a: &Url, b: &Url) -> bool {
    a.scheme == b.scheme && registered(&a.host) == registered(&b.host)
}
/// The last word of a field or an attribute that is a policy, as the standard of Referrer Policy has them.
pub fn policy(text: &str) -> Option<String> {
    const ALL: [&str; 8] = ["no-referrer", "no-referrer-when-downgrade", "same-origin", "origin", "strict-origin", "origin-when-cross-origin", "strict-origin-when-cross-origin", "unsafe-url"];
    text.split(',').map(|w| w.trim().to_ascii_lowercase()).filter(|w| ALL.contains(&&**w)).last()
}
/// A page's own address, or a part of it, for the one that it leads to.
pub(crate) fn referer(from: Option<&Url>, to: &Url, policy: &str) -> Option<String> {
    let from = from.filter(|f| matches!(&*f.scheme, "http" | "https"))?;
    let (same, down) = (origin(from) == origin(to), from.scheme == "https" && to.scheme != "https");
    let (whole, part) = (from.bare().to_string(), origin(from) + "/");
    let out = match policy {
        "no-referrer" => return None,
        "origin" => part,
        "unsafe-url" => whole,
        "strict-origin" if !down => part,
        "same-origin" if same => whole,
        "origin-when-cross-origin" => if same { whole } else { part },
        "no-referrer-when-downgrade" if !down => whole,
        "strict-origin" | "same-origin" | "no-referrer-when-downgrade" => return None,
        _ if same => whole,
        _ if down => return None,
        _ => part,
    };
    // Some servers take no long field, and nobody needs one.
    Some(if out.len() > 4096 { origin(from) + "/" } else { out })
}
/// The value of `Origin` for what a form sends, after the Fetch standard.
pub(crate) fn sender(from: Option<&Url>, to: &Url, policy: &str, led: bool) -> String {
    let Some(from) = from.filter(|f| matches!(&*f.scheme, "http" | "https") && !led) else { return "null".into() };
    let silent = match policy {
        "no-referrer" => true,
        "same-origin" => origin(from) != origin(to),
        "origin" | "origin-when-cross-origin" | "unsafe-url" => false,
        _ => from.scheme == "https" && to.scheme != "https",
    };
    if silent { "null".into() } else { origin(from) }
}
/// A short sum of a secret, to see later whether it is still the same.
pub(crate) fn seal(text: &[u8]) -> String {
    String::from_utf8_lossy(&base64(&bu_cipher::hash(256, text))).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_tells_of_itself() {
        let u = |t: &str| Url::parse(t).unwrap();
        let from = u("https://a.example/deep?q=1#part");
        let (same, other, plain) = (u("https://a.example/x"), u("https://b.example/"), u("http://a.example/"));
        let (whole, part) = (Some("https://a.example/deep?q=1"), Some("https://a.example/"));
        for (policy, to_same, to_other, to_plain) in [
            ("", whole, part, None), ("strict-origin-when-cross-origin", whole, part, None), ("no-referrer", None, None, None),
            ("no-referrer-when-downgrade", whole, whole, None), ("same-origin", whole, None, None), ("origin", part, part, part),
            ("strict-origin", part, part, None), ("origin-when-cross-origin", whole, part, part), ("unsafe-url", whole, whole, whole),
        ] {
            let got = [&same, &other, &plain].map(|to| referer(Some(&from), to, policy));
            assert_eq!(got.each_ref().map(Option::as_deref), [to_same, to_other, to_plain], "{policy}");
        }
        assert_eq!(referer(Some(&u("file:///etc/hosts")), &same, "unsafe-url"), None);
        assert_eq!(sender(Some(&from), &other, "", false), "https://a.example");
        assert_eq!(sender(Some(&from), &other, "", true), "null");
        assert_eq!(sender(Some(&from), &plain, "", false), "null");
        assert_eq!(sender(Some(&from), &other, "same-origin", false), "null");
        assert_eq!(policy("no-referrer, nonsense, ORIGIN").as_deref(), Some("origin"));
        assert!(same_site(&from, &u("https://www.a.example:8443/")) && !same_site(&from, &plain) && !same_site(&from, &other));
    }
}
