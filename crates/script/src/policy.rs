//! What a page's policy says of scripts that stand in the page itself. The rest of it is where the network's process
//! finds it too.

use crate::scripts::Loaded;
use breener_html::encoding::{Decoder, Encoding};
pub use breener_url::policy::{Origin, Policy};
use breener_url::policy::{has, nonce_of};

pub trait Inline {
    fn allows_inline_script(&self, text: &str, nonce: Option<&str>, _by_parser: bool) -> bool;
    fn allows_inline_handler(&self, text: &str) -> bool;
    fn allows_eval(&self) -> bool;
}
impl Inline for Policy {
    fn allows_inline_script(&self, text: &str, nonce: Option<&str>, _by_parser: bool) -> bool {
        self.every(&["script-src-elem", "script-src", "default-src"], |v| inline(v, text, nonce))
    }
    fn allows_inline_handler(&self, text: &str) -> bool {
        self.every(&["script-src-attr", "script-src", "default-src"], |v| inline(v, text, None) && (has(v, "'unsafe-hashes'") || inline(v, "", None)))
    }
    fn allows_eval(&self) -> bool {
        self.every(&["script-src", "default-src"], |v| has(v, "'unsafe-eval'"))
    }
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
    use breener_url::Url;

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
