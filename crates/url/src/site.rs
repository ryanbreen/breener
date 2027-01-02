//! Which part of a name somebody had to register: what people have to see of it, as all before it is free to choose for
//! whoever has the rest. The Public Suffix List says which endings are shared by unrelated people, such as co.uk.

use crate::Url;
use std::collections::HashSet;
use std::sync::OnceLock;

const LIST: &str = include_str!("../../../deps/userland/crates/bu-http/data/public_suffix_list.dat");

/// The rules in ASCII, with the signs that some of them begin with.
fn rules() -> &'static HashSet<String> {
    static RULES: OnceLock<HashSet<String>> = OnceLock::new();
    RULES.get_or_init(|| {
        let words = LIST.lines().filter_map(|l| l.split_whitespace().next()).filter(|w| !w.starts_with("//"));
        words.filter_map(|w| {
            let name = w.strip_prefix('!').or(w.strip_prefix("*.")).unwrap_or(w);
            let sign = &w[..w.len() - name.len()];
            if name.is_ascii() {
                return Some(w.to_ascii_lowercase());
            }
            Some(format!("{sign}{}", String::from_utf8(bu_idn::ascii(name.as_bytes())?).ok()?))
        }).collect()
    })
}

/// The registered domain at the end of a host, or the whole host if it is an address or an ending itself.
pub fn registered(host: &str) -> &str {
    let name = host.trim_end_matches('.');
    if name.starts_with('[') || name.rsplit('.').next().is_none_or(|l| l.is_empty() || l.bytes().all(|b| b.is_ascii_digit())) {
        return host;
    }
    let rules = rules();
    // Where each label begins, the last one first.
    let mut starts: Vec<usize> = name.match_indices('.').map(|d| d.0 + 1).collect();
    starts.insert(0, 0);
    // The list's own algorithm: the longest rule that fits, and the last label if none does.
    let mut shared = 1;
    for (n, at) in starts.iter().rev().enumerate() {
        let (tail, labels) = (&name[*at..], n + 1);
        if rules.contains(&format!("!{tail}")) {
            shared = labels - 1;
            break;
        }
        let above = tail.split_once('.').map(|t| t.1);
        if rules.contains(tail) || above.is_some_and(|a| rules.contains(&format!("*.{a}"))) {
            shared = labels;
        }
    }
    starts.len().checked_sub(shared + 1).map_or(host, |n| &host[starts[n]..])
}

/// Whether unrelated people have names below this one, so that none of them may speak for all. Also so for an address,
/// which has nothing below it.
pub fn is_ending(host: &str) -> bool {
    let below = format!("x.{host}");
    registered(&below) == below
}

impl Url {
    /// The host and its port in as much room as FITS says, without what is at the left. The registered domain is the
    /// last to go, and the end of it always stays.
    pub fn named(&self, fits: &dyn Fn(&str) -> bool) -> String {
        let whole = self.authority();
        if fits(&whole) {
            return whole;
        }
        let must = registered(&self.host).len() + whole.len() - self.host.len();
        let cuts = whole.match_indices('.').map(|d| d.0).filter(|at| whole.len() - at > must);
        // From the left, label by label, and then letter by letter.
        let letters = whole.char_indices().map(|c| c.0).filter(|at| whole.len() - at < must);
        let all: Vec<usize> = cuts.chain([whole.len() - must]).chain(letters).collect();
        let n = all.partition_point(|at| !fits(&format!("\u{2026}{}", &whole[*at..])));
        let at = all.get(n).copied().unwrap_or(whole.len().saturating_sub(4));
        format!("\u{2026}{}", whole.get(at..).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_that_was_registered() {
        for (host, own) in [
            ("www.example.com", "example.com"), ("example.com", "example.com"), ("com", "com"), ("a.b.example.co.uk", "example.co.uk"),
            ("co.uk", "co.uk"), ("me.github.io", "me.github.io"), ("x.me.github.io", "me.github.io"), ("www.city.kawasaki.jp", "city.kawasaki.jp"),
            ("a.b.c.kawasaki.jp", "b.c.kawasaki.jp"), ("localhost", "localhost"), ("192.168.1.1", "192.168.1.1"), ("[::1]", "[::1]"),
            ("a.unknown", "a.unknown"), ("b.a.unknown", "a.unknown"), ("www.example.com.", "example.com."), ("www.xn--85x722f.xn--55qx5d.cn", "xn--85x722f.xn--55qx5d.cn"),
        ] {
            assert_eq!(registered(host), own, "{host}");
        }
    }

    #[test]
    fn a_long_name_loses_its_start() {
        let url = Url::parse("https://www.bank.example.com.login.session.evil-site.co.uk:8443/x").unwrap();
        let named = |n: usize| url.named(&|t| t.chars().count() <= n);
        assert_eq!(named(100), url.authority());
        assert_eq!(named(40), "\u{2026}.com.login.session.evil-site.co.uk:8443");
        assert_eq!(named(28), "\u{2026}.evil-site.co.uk:8443");
        assert_eq!(named(21), "\u{2026}evil-site.co.uk:8443");
        assert_eq!(named(12), "\u{2026}.co.uk:8443");
    }
}
