//! What a page may ask of a server, and what it hears of the answer: the rules of the Fetch standard for origins. They
//! are here and not in the page, since a page is what nobody trusts.

use crate::connect::Ask;
use crate::{header, now, Broken, How, Job, Shared, Who};
use breener_url::policy::Origin;
use breener_url::Url;
use std::collections::HashMap;

/// How an answer may be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// It is the page's own.
    Own,
    /// The server lets this page read it.
    Shared,
    /// The page may use it, and not read it.
    Closed,
}

/// A request on its way from one address to the next.
pub struct Trip {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub way: Way,
    /// A server of another origin sent on to a third one, so that the third does not hear where this began.
    nobody: bool,
}

/// Names that only the browser says (Fetch, section 2.2.2), and those of what it does by itself.
fn is_forbidden(name: &str) -> bool {
    matches!(
        name,
        "accept-charset" | "accept-encoding" | "access-control-request-headers" | "access-control-request-method" | "connection" | "content-length" | "cookie" | "cookie2"
            | "date" | "dnt" | "expect" | "host" | "keep-alive" | "origin" | "referer" | "set-cookie" | "te" | "trailer" | "transfer-encoding" | "upgrade" | "via" | "user-agent"
    ) || name.starts_with("proxy-") || name.starts_with("sec-")
}
fn is_token(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}
/// Whether a form could have sent this field too, so that no server has to be asked first.
fn is_plain(name: &str, value: &str) -> bool {
    if value.len() > 128 {
        return false;
    }
    let odd = |b: u8| b < 0x20 && b != 9 || b"\"():<>?@[\\]{}\x7f".contains(&b);
    match name {
        "accept" => !value.bytes().any(odd),
        "accept-language" | "content-language" => value.bytes().all(|b| b.is_ascii_alphanumeric() || b" *,-.;=".contains(&b)),
        "content-type" => {
            let kind = value.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
            !value.bytes().any(odd) && matches!(&*kind, "application/x-www-form-urlencoded" | "multipart/form-data" | "text/plain")
        }
        "range" => value.strip_prefix("bytes=").is_some_and(|r| r.split_once('-').is_some_and(|(a, b)| !a.is_empty() && a.bytes().chain(b.bytes()).all(|b| b.is_ascii_digit()))),
        _ => false,
    }
}

impl Trip {
    pub fn new(how: &How) -> Result<Self, Broken> {
        let upper = how.method.to_ascii_uppercase();
        let method = if matches!(&*upper, "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "OPTIONS") { upper } else { how.method.clone() };
        if !is_token(&method) || matches!(&*method.to_ascii_uppercase(), "CONNECT" | "TRACE" | "TRACK") {
            return Err(Broken::new("This request makes no sense", "No page may ask in this way."));
        }
        let mut headers: Vec<(String, String)> = Vec::new();
        for (name, value) in &how.headers {
            let name = name.to_ascii_lowercase();
            if is_forbidden(&name) || !is_token(&name) || value.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')) {
                continue;
            }
            match headers.iter_mut().find(|h| h.0 == name) {
                Some(h) => h.1 = format!("{}, {value}", h.1),
                None => headers.push((name, value.trim().to_owned())),
            }
        }
        if how.mode == "no-cors" {
            headers.retain(|h| is_plain(&h.0, &h.1));
            if !matches!(&*method, "GET" | "HEAD" | "POST") {
                return Err(Broken::new("This request makes no sense", "A page may not ask another server in this way."));
            }
        }
        let body = how.body.as_ref().map(|b| b.0.clone()).filter(|_| !matches!(&*method, "GET" | "HEAD"));
        Ok(Self { method, headers, body, way: Way::Own, nobody: false })
    }
    /// The name of the answer where answers are kept. The address alone is that of a plain question.
    pub fn name(&self, bare: &str) -> String {
        if self.method == "GET" {
            return bare.to_owned();
        }
        let sum: String = bu_cipher::hash(256, self.body.as_deref().unwrap_or(&[])).iter().take(10).map(|b| format!("{b:02x}")).collect();
        format!("{} {bare} {sum}", self.method)
    }
    /// Whether what is kept may be the answer.
    pub fn is_usual(&self) -> bool {
        self.method == "GET" && self.headers.iter().all(|h| h.0 == "accept" && h.1 == "*/*")
    }
    /// What was at another origin once is not the page's own any more, even if that sent it back.
    fn is_own(&self, job: &Job, url: &Url) -> bool {
        self.way == Way::Own && job.origin.is(&Origin::of(url))
    }
    fn origin(&self, job: &Job) -> String {
        if self.nobody { "null".into() } else { job.origin.to_string() }
    }
    /// What goes to the server besides the usual.
    pub fn fields(&self, job: &Job, url: &Url) -> Vec<(&str, String)> {
        let mut out: Vec<(&str, String)> = self.headers.iter().map(|h| (&*h.0, h.1.clone())).collect();
        if !job.opens && (self.way == Way::Shared || !matches!(&*self.method, "GET" | "HEAD")) || job.opens && self.method == "POST" {
            out.push(("Origin", self.origin(job)));
        }
        if let Some(from) = job.from.as_ref().filter(|_| !job.opens) {
            // A page speaks for its own origin alone.
            let own = Url::parse(&job.how.referrer).filter(|u| Origin::of(u).is(&job.origin));
            out.extend(referer(own.as_ref().unwrap_or(from), url, &job.how.policy).map(|r| ("Referer", r)));
        }
        out
    }
    /// The next address, and what becomes of the request on the way there.
    pub fn onward(&mut self, job: &Job, from: &Url, to: &Url, status: u16) -> Result<(), Broken> {
        if status == 303 && !matches!(&*self.method, "GET" | "HEAD") || matches!(status, 301 | 302) && self.method == "POST" {
            self.method = "GET".into();
            self.body = None;
            self.headers.retain(|h| !h.0.starts_with("content-"));
        }
        let (a, b) = (Origin::of(from), Origin::of(to));
        if self.way == Way::Shared && !b.is(&a) && !job.origin.is(&a) {
            self.nobody = true;
        }
        if !b.is(&a) {
            self.headers.retain(|h| h.0 != "authorization");
        }
        Ok(())
    }
}
/// What a server hears of the address that asks (Referrer Policy, section 8.3).
fn referer(from: &Url, to: &Url, policy: &str) -> Option<String> {
    if !matches!(&*from.scheme, "http" | "https") {
        return None;
    }
    let own = Origin::of(from).is(&Origin::of(to));
    let falls = from.scheme == "https" && to.scheme != "https";
    let site = format!("{}://{}/", from.scheme, from.authority());
    let whole = Some(from.bare().to_string()).filter(|t| t.len() <= 4096).unwrap_or_else(|| site.clone());
    match policy {
        "no-referrer" => None,
        "no-referrer-when-downgrade" => (!falls).then_some(whole),
        "same-origin" => own.then_some(whole),
        "origin" => Some(site),
        "strict-origin" => (!falls).then_some(site),
        "origin-when-cross-origin" => Some(if own { whole } else { site }),
        "unsafe-url" => Some(whole),
        _ if own => Some(whole),
        _ => (!falls).then_some(site),
    }
}
fn refused(url: &Url, why: &str) -> Broken {
    Broken::new("This page may not read that", &format!("{} belongs to somebody else, and its server did not agree. {why}", url.shown_host()))
}

/// The requests that servers agreed to, and until when.
pub type Agreed = HashMap<(String, String), i64>;

impl Shared {
    /// Before a request goes out: whether it may, and in which way.
    pub(crate) fn may_go(&self, job: &Job, url: &Url, who: &Who, trip: &mut Trip) -> Result<(), Broken> {
        if job.reads {
            let policies = crate::lock(&self.policies);
            if policies.get(&job.page).is_some_and(|p| !p.allows_connection(url)) {
                return Err(Broken::new("This page forbids itself that", &format!("Its policy names the servers that it talks to, and {} is none of them.", url.shown_host())));
            }
        }
        if job.opens || trip.is_own(job, url) {
            return Ok(());
        }
        match &*job.how.mode {
            "same-origin" => Err(refused(url, "The page asked for its own things only.")),
            "no-cors" => {
                trip.way = Way::Closed;
                Ok(())
            }
            _ => {
                trip.way = Way::Shared;
                self.ask_first(job, url, who, trip)
            }
        }
    }

    /// Ask the server whether it takes a request that no form could send (section 4.8).
    fn ask_first(&self, job: &Job, url: &Url, who: &Who, trip: &Trip) -> Result<(), Broken> {
        let mut names: Vec<&str> = trip.headers.iter().filter(|h| !is_plain(&h.0, &h.1)).map(|h| &*h.0).collect();
        names.sort_unstable();
        let plain = matches!(&*trip.method, "GET" | "HEAD" | "POST");
        if plain && names.is_empty() || self.places.saved.is_some() {
            return Ok(());
        }
        let list = names.join(",");
        let key = (format!("{} {} {}", job.site, job.how.credentials, url.bare()), format!("{} {list}", trip.method));
        if crate::lock(&self.agreed).get(&key).is_some_and(|until| *until > now()) {
            return Ok(());
        }
        let mut extra = vec![("Accept", "*/*".to_owned()), ("Access-Control-Request-Method", trip.method.clone()), ("Origin", trip.origin(job))];
        if !names.is_empty() {
            extra.push(("Access-Control-Request-Headers", list.clone()));
        }
        let answer = self.pool.ask(url, &Ask { method: "OPTIONS", extra: &extra, body: None, tab: job.tab, who, stop: &job.open.stop })?;
        let get = |name: &str| header(&answer, name).unwrap_or("").to_owned();
        let (status, methods, headers, age) = (answer.status, get("access-control-allow-methods"), get("access-control-allow-headers"), get("access-control-max-age"));
        let good = reads(job, trip, &answer.headers);
        answer.finish();
        if !good || !(200..300).contains(&status) {
            return Err(refused(url, "It was asked first."));
        }
        let open = job.how.credentials != "include";
        let all = |text: &str| -> Vec<String> { text.split(',').map(|w| w.trim().to_owned()).filter(|w| !w.is_empty()).collect() };
        let (methods, headers) = (all(&methods), all(&headers));
        if !plain && !methods.iter().any(|m| *m == trip.method || open && m == "*") {
            return Err(refused(url, &format!("It does not take {} from here.", trip.method)));
        }
        if let Some(n) = names.iter().find(|n| !headers.iter().any(|h| h.eq_ignore_ascii_case(n) || open && h == "*" && **n != "authorization")) {
            return Err(refused(url, &format!("It does not take the field {n} from here.")));
        }
        let mut agreed = crate::lock(&self.agreed);
        if agreed.len() > 1000 {
            agreed.clear();
        }
        agreed.insert(key, now() + age.parse::<i64>().unwrap_or(5).clamp(0, 7200));
        Ok(())
    }

    /// Whether the page may have this answer, and what it hears of it: the state, the fields, and the words for both.
    pub(crate) fn heard(&self, job: &Job, url: &Url, trip: &Trip, status: u16, all: &[(String, String)]) -> Result<(u16, Vec<(String, String)>), Broken> {
        let get = |name: &str| all.iter().find(|h| h.0 == name).map(|h| &*h.1);
        if trip.way == Way::Shared && !reads(job, trip, all) {
            return Err(refused(url, ""));
        }
        if job.opens {
            let wanted = |n: &str| matches!(n, "content-security-policy" | "last-modified" | "refresh");
            return Ok((status, all.iter().filter(|h| wanted(&h.0)).cloned().collect()));
        }
        if !job.reads {
            if job.runs && trip.way == Way::Closed {
                // What was never meant to be a script of somebody else does not come near the page.
                let kind = get("content-type").unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
                let strict = get("x-content-type-options").is_some_and(|v| v.eq_ignore_ascii_case("nosniff"));
                if kind.ends_with("json") || strict && (kind == "text/html" || kind.ends_with("xml") || kind == "text/plain" || kind == "text/csv") {
                    return Err(refused(url, "What it sent is no script."));
                }
            }
            let wanted = |n: &str| matches!(n, "content-type" | "x-content-type-options");
            return Ok((status, all.iter().filter(|h| wanted(&h.0)).cloned().collect()));
        }
        let mut out: Vec<(String, String)> = match trip.way {
            Way::Closed => return Ok((0, vec![(":type".into(), "opaque".into())])),
            Way::Own => all.iter().filter(|h| !h.0.starts_with(':') && !matches!(&*h.0, "set-cookie" | "set-cookie2")).cloned().collect(),
            Way::Shared => {
                let shown: Vec<String> = all.iter().filter(|h| h.0 == "access-control-expose-headers").flat_map(|h| h.1.split(',')).map(|w| w.trim().to_ascii_lowercase()).collect();
                let any = job.how.credentials != "include" && shown.iter().any(|s| s == "*");
                let fits = |n: &str| any || shown.iter().any(|s| s == n) || matches!(n, "cache-control" | "content-language" | "content-length" | "content-type" | "expires" | "last-modified" | "pragma");
                all.iter().filter(|h| !h.0.starts_with(':') && fits(&h.0) && !matches!(&*h.0, "set-cookie" | "set-cookie2")).cloned().collect()
            }
        };
        out.push((":type".into(), if trip.way == Way::Own { "basic" } else { "cors" }.into()));
        out.push((":text".into(), words_of(status).into()));
        Ok((status, out))
    }
}
/// Whether the server says that this page may read its answer (section 4.9).
fn reads(job: &Job, trip: &Trip, all: &[(String, String)]) -> bool {
    let of = |name: &str| -> Vec<&str> { all.iter().filter(|h| h.0 == name).map(|h| h.1.trim()).collect() };
    let (named, with) = (of("access-control-allow-origin"), of("access-control-allow-credentials"));
    let [one] = named[..] else { return false };
    if job.how.credentials != "include" && one == "*" {
        return true;
    }
    one == trip.origin(job) && (job.how.credentials != "include" || with == ["true"])
}

/// The words that go with a state, since only the oldest version of HTTP still sends them.
fn words_of(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        410 => "Gone",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mode;

    fn job(mode: &str, credentials: &str) -> Job {
        let how = How { method: "GET".into(), headers: vec![], body: None, mode: mode.into(), credentials: credentials.into(), redirect: "follow".into(), referrer: String::new(), policy: String::new() };
        let origin = Origin::of(&Url::parse("https://a.test/").unwrap());
        Job { id: 1, page: 1, url: String::new(), site: "https://a.test".into(), from: None, origin, opens: false, reads: true, runs: false, how, mode: Mode::Usual, tab: 1, who: Who::Person, open: Default::default() }
    }
    fn says(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|h| (h.0.to_owned(), h.1.to_owned())).collect()
    }
    #[test]
    fn a_server_says_who_reads_it() {
        let (any, with) = (job("cors", "same-origin"), job("cors", "include"));
        let mut trip = Trip::new(&any.how).ok().unwrap();
        trip.way = Way::Shared;
        assert!(reads(&any, &trip, &says(&[("access-control-allow-origin", "*")])));
        assert!(reads(&any, &trip, &says(&[("access-control-allow-origin", "https://a.test")])));
        assert!(!reads(&any, &trip, &says(&[("access-control-allow-origin", "https://a.test:444")])));
        assert!(!reads(&any, &trip, &says(&[("access-control-allow-origin", "*"), ("access-control-allow-origin", "*")])));
        assert!(!reads(&any, &trip, &[]));
        assert!(!reads(&with, &trip, &says(&[("access-control-allow-origin", "*"), ("access-control-allow-credentials", "true")])));
        assert!(reads(&with, &trip, &says(&[("access-control-allow-origin", "https://a.test"), ("access-control-allow-credentials", "true")])));
        // Somebody else who sends a request back to where it came from does not make it the page's own.
        let own = Url::parse("https://a.test/x").unwrap();
        let mut closed = Trip::new(&job("no-cors", "include").how).ok().unwrap();
        assert!(closed.is_own(&any, &own));
        closed.way = Way::Closed;
        assert!(!closed.is_own(&any, &own) && !trip.is_own(&any, &own));
        // A third server does not hear where a request came from, and has to agree to nobody.
        let (b, c) = (Url::parse("https://b.test/").unwrap(), Url::parse("https://c.test/").unwrap());
        trip.onward(&any, &b, &c, 302).ok().unwrap();
        assert!(!reads(&any, &trip, &says(&[("access-control-allow-origin", "https://a.test")])));
        assert!(reads(&any, &trip, &says(&[("access-control-allow-origin", "null")])));
    }
    #[test]
    fn a_page_says_only_what_it_may() {
        let mut how = job("cors", "omit").how;
        how.headers = says(&[("Cookie", "a=b"), ("Sec-Fetch-Site", "none"), ("X-Own", "1"), ("X-Own", "2"), ("bad name", "1"), ("X-Lines", "a\r\nb: c"), ("Content-Type", "text/plain")]);
        let t = Trip::new(&how).ok().unwrap();
        assert_eq!(t.headers, says(&[("x-own", "1, 2"), ("content-type", "text/plain")]));
        how.mode = "no-cors".into();
        assert_eq!(Trip::new(&how).ok().unwrap().headers, says(&[("content-type", "text/plain")]));
        how.method = "TRACE".into();
        assert!(Trip::new(&how).is_err());
        assert!(is_plain("content-type", "text/plain;charset=utf-8") && !is_plain("content-type", "application/json") && !is_plain("authorization", "x"));
    }
}
