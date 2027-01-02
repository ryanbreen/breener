//! What a form sends, and where to (HTML, section 4.10.22).

use crate::{chosen, has, is_disabled, names, option_value, options, value, Index, Kind};
use breener_dom::{a, Atom, Document, NodeId, Picked};
use breener_url::Url;

#[derive(Clone, PartialEq, Debug)]
pub enum Given {
    Text(String),
    File(Picked),
    /// A field for files without one.
    NoFile,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub name: String,
    pub value: Given,
}
impl Entry {
    pub fn text(name: &str, value: &str) -> Self {
        Self { name: name.into(), value: Given::Text(value.into()) }
    }
}

/// The fields of a form that go out, in the order of the page. BY is the button, and AT the place of the click in it.
pub fn entries(doc: &Document, index: &Index, form: NodeId, by: Option<NodeId>, at: (i32, i32), charset: &str, rtl: &dyn Fn(NodeId) -> bool) -> Vec<Entry> {
    let mut out = Vec::new();
    for &n in index.fields(form) {
        let Some((e, kind)) = doc.el(n).and_then(|e| Some((e, Kind::of(e)?))) else { continue };
        if !kind.can_be_sent() || is_disabled(doc, n) || doc.ancestors(n).any(|p| doc.is(p, a::DATALIST)) || kind.is_button() && by != Some(n) {
            continue;
        }
        if matches!(kind, Kind::Checkbox | Kind::Radio) && !e.is_checked() {
            continue;
        }
        let name = e.attr(a::NAME).unwrap_or("");
        if kind == Kind::Image {
            let dot = if name.is_empty() { String::new() } else { format!("{name}.") };
            out.push(Entry::text(&format!("{dot}x"), &at.0.to_string()));
            out.push(Entry::text(&format!("{dot}y"), &at.1.to_string()));
            continue;
        }
        if name.is_empty() {
            continue;
        }
        match kind {
            Kind::Select => {
                let these = chosen(doc, n);
                out.extend(options(doc, n).into_iter().filter(|o| these.contains(o) && !is_disabled(doc, *o)).map(|o| Entry::text(name, &option_value(doc, o))));
            }
            Kind::File => match e.state.as_ref().map(|s| &*s.files).unwrap_or_default() {
                [] => out.push(Entry { name: name.into(), value: Given::NoFile }),
                files => out.extend(files.iter().map(|f| Entry { name: name.into(), value: Given::File(f.clone()) })),
            },
            Kind::Hidden if name.eq_ignore_ascii_case("_charset_") => out.push(Entry::text(name, charset)),
            Kind::Area if e.attr(Atom::new("wrap")).is_some_and(|w| w.eq_ignore_ascii_case("hard")) => {
                let cols = e.attr(a::COLS).and_then(crate::number::whole).filter(|c| *c > 0).unwrap_or(20);
                out.push(Entry::text(name, &wrapped(&value(doc, n), cols as usize)));
            }
            _ => out.push(Entry::text(name, &value(doc, n))),
        }
        if let Some(dir) = e.attr(names::dirname()).filter(|d| !d.is_empty() && (kind.is_typed() && kind != Kind::Number || kind == Kind::Hidden || kind.is_button())) {
            out.push(Entry::text(dir, if rtl(n) { "rtl" } else { "ltr" }));
        }
    }
    out
}

/// A text in lines of no more than so many characters, broken after a blank where there is one.
fn wrapped(text: &str, most: usize) -> String {
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        // Where this piece begins, how many characters it has, and those after its last blank.
        let (mut from, mut count, mut blank) = (0, 0, None);
        for (at, c) in line.char_indices() {
            if count == most {
                let (end, rest) = blank.unwrap_or((at, 0));
                out.push_str(&line[from..end]);
                out.push('\n');
                (from, count, blank) = (end, rest, None);
            }
            count += 1;
            blank = if c == ' ' { Some((at + 1, 0)) } else { blank.map(|(b, n)| (b, n + 1)) };
        }
        out.push_str(&line[from..]);
    }
    out
}
/// Each end of a line as the two characters that the network has for it.
fn ends(text: &str) -> String {
    if !text.contains(['\n', '\r']) {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n")
}
fn pair(e: &Entry) -> (String, String) {
    let value = match &e.value {
        Given::Text(t) => ends(t),
        Given::File(f) => ends(&f.name),
        Given::NoFile => String::new(),
    };
    (ends(&e.name), value)
}
/// Letters as the bytes of the page's encoding, where those that it does not have are written `&#8364;`.
pub type Encode<'a> = &'a dyn Fn(&str) -> Vec<u8>;

/// Names and values as an address has them (URL, section 5.2).
pub fn form_encoded(all: &[Entry], encode: Encode) -> String {
    let mut out = String::new();
    for e in all {
        if !out.is_empty() {
            out.push('&');
        }
        let (name, value) = pair(e);
        for (text, end) in [(name, "="), (value, "")] {
            for b in encode(&text) {
                match b {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
                    b' ' => out.push('+'),
                    _ => out.push_str(&format!("%{b:02X}")),
                }
            }
            out.push_str(end);
        }
    }
    out
}
pub fn plain(all: &[Entry]) -> String {
    all.iter().map(pair).map(|(n, v)| format!("{n}={v}\r\n")).collect()
}

/// A piece of a body: bytes, or a file that the window has under this number.
#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    Bytes(Vec<u8>),
    File(u32),
}
/// A line between parts that no value has in it by accident.
pub fn boundary(random: u128) -> String {
    format!("----form-{random:032x}")
}
/// The parts of a body after RFC 7578.
pub fn multipart(all: &[Entry], encode: Encode, boundary: &str) -> Vec<Part> {
    let named = |text: &str| {
        let mut out = Vec::new();
        for b in encode(text) {
            match b {
                b'\n' => out.extend(b"%0A"),
                b'\r' => out.extend(b"%0D"),
                b'"' => out.extend(b"%22"),
                _ => out.push(b),
            }
        }
        out
    };
    let mut out = Vec::new();
    let mut own: Vec<u8> = Vec::new();
    for e in all {
        own.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"").bytes());
        own.extend(named(&ends(&e.name)));
        own.push(b'"');
        let file = |own: &mut Vec<u8>, name: &str, kind: &str| {
            own.extend(b"; filename=\"");
            own.extend(named(name));
            own.extend(format!("\"\r\nContent-Type: {kind}\r\n\r\n").bytes());
        };
        match &e.value {
            Given::Text(t) => {
                own.extend(b"\r\n\r\n");
                own.extend(encode(&ends(t)));
            }
            Given::NoFile => file(&mut own, "", "application/octet-stream"),
            Given::File(f) => {
                // A type comes from a name here, but a page can hand one in too.
                let good = f.kind.contains('/') && f.kind.bytes().all(|b| b.is_ascii_graphic());
                file(&mut own, &f.name, if good { &f.kind } else { "application/octet-stream" });
                out.push(Part::Bytes(std::mem::take(&mut own)));
                out.push(Part::File(f.id));
            }
        }
        own.extend(b"\r\n");
    }
    own.extend(format!("--{boundary}--\r\n").bytes());
    out.push(Part::Bytes(own));
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Get,
    Post,
    Dialog,
}
/// A form on its way.
#[derive(Clone, PartialEq, Debug)]
pub struct Sent {
    pub url: Url,
    /// The type of the body, and the body. None for a form that is a question to the server.
    pub post: Option<(String, Vec<Part>)>,
    /// The name of the window that the answer goes to.
    pub target: String,
    pub no_referrer: bool,
}
/// What a form says of the way, which its button can say otherwise.
struct Ways<'a> {
    doc: &'a Document,
    form: NodeId,
    by: Option<NodeId>,
}
impl<'a> Ways<'a> {
    fn of(&self, name: &str) -> Option<&'a str> {
        let doc: &'a Document = self.doc;
        let own = self.by.and_then(|b| doc.el(b)).filter(|e| Kind::of(e).is_some_and(Kind::sends)).and_then(|e| e.attr(Atom::new(&format!("form{name}"))));
        own.or_else(|| doc.el(self.form)?.attr(Atom::new(name)))
    }
    fn method(&self) -> Method {
        match self.of("method").unwrap_or("").to_ascii_lowercase().as_str() {
            "post" => Method::Post,
            "dialog" => Method::Dialog,
            _ => Method::Get,
        }
    }
    fn to(&self, base: &Url, page: &Url) -> Option<Url> {
        let action = self.of("action").map(|t| t.trim_matches(breener_dom::is_space)).unwrap_or("");
        if action.is_empty() { Some(page.clone()) } else { base.join(action) }
    }
}
/// Where a form goes that somebody sends with the Return key, without what it says.
pub fn destination(doc: &Document, index: &Index, form: NodeId, (base, page): (&Url, &Url)) -> Option<Url> {
    Ways { doc, form, by: index.default_button(form) }.to(base, page)
}
/// Where a form goes, with what it says. The method `dialog` gives back none, and its dialog closes instead.
/// BASE is what addresses in the page hang on, and PAGE is the page's own.
#[allow(clippy::too_many_arguments)]
pub fn submission(doc: &Document, index: &Index, form: NodeId, by: Option<NodeId>, at: (i32, i32), (base, page): (&Url, &Url), (charset, encode): (&str, Encode), rtl: &dyn Fn(NodeId) -> bool, random: u128) -> Option<Sent> {
    let ways = Ways { doc, form, by };
    let method = ways.method();
    if method == Method::Dialog {
        return None;
    }
    let mut url = ways.to(base, page)?;
    let all = entries(doc, index, form, by, at, charset, rtl);
    let by_base = || doc.all(doc.root()).find(|n| doc.is(*n, a::BASE) && doc.el(*n).is_some_and(|e| has(e, Atom::new("target")))).and_then(|n| doc.el(n)?.attr(Atom::new("target")));
    let target = ways.of("target").or_else(by_base).unwrap_or("").to_owned();
    let no_referrer = doc.el(form).and_then(|e| e.attr(a::REL)).is_some_and(|r| r.split(breener_dom::is_space).any(|w| w.eq_ignore_ascii_case("noreferrer")));
    let enctype = ways.of("enctype").unwrap_or("").to_ascii_lowercase();
    let mut post = None;
    match (&*url.scheme, method) {
        ("http" | "https", Method::Post) => {
            let bytes = |t: String| vec![Part::Bytes(t.into_bytes())];
            post = Some(match &*enctype {
                "multipart/form-data" => {
                    let line = boundary(random);
                    (format!("multipart/form-data; boundary={line}"), multipart(&all, encode, &line))
                }
                "text/plain" => ("text/plain".into(), vec![Part::Bytes(encode(&plain(&all)))]),
                _ => ("application/x-www-form-urlencoded".into(), bytes(form_encoded(&all, encode))),
            });
        }
        ("mailto", Method::Post) => {
            let body = if enctype == "text/plain" { breener_url::escaped(&plain(&all)) } else { form_encoded(&all, encode) };
            let q = url.query.take().filter(|q| !q.is_empty()).map_or(String::new(), |q| q + "&");
            url.query = Some(format!("{q}body={body}"));
        }
        ("mailto", _) => url.query = Some(form_encoded(&all, encode).replace('+', "%20")),
        ("http" | "https", _) | ("data", Method::Get) => {
            url.query = Some(form_encoded(&all, encode));
        }
        // Any other address is only opened.
        _ => {}
    }
    Some(Sent { url, post, target, no_referrer })
}
/// Whether nobody looks at the fields before the form goes.
pub(crate) fn is_unchecked(doc: &Document, form: NodeId, by: Option<NodeId>) -> bool {
    doc.el(form).is_some_and(|e| has(e, names::novalidate())) || by.and_then(|b| doc.el(b)).is_some_and(|e| Kind::of(e).is_some_and(Kind::sends) && has(e, Atom::new("formnovalidate")))
}
impl Method {
    pub fn of(doc: &Document, form: NodeId, by: Option<NodeId>) -> Self {
        Ways { doc, form, by }.method()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn utf8(t: &str) -> Vec<u8> {
        t.as_bytes().to_vec()
    }
    fn send(text: &str, by: Option<&str>) -> Option<Sent> {
        let doc = page(text);
        let index = Index::new(&doc);
        let form = doc.all(doc.root()).find(|n| doc.is(*n, a::FORM)).unwrap();
        let page = Url::parse("https://a.test/dir/page?old=1").unwrap();
        submission(&doc, &index, form, by.map(|b| by_id(&doc, b)), (3, 4), (&page, &page), ("UTF-8", &utf8), &|_| false, 7)
    }
    fn get(text: &str, by: Option<&str>) -> String {
        send(text, by).unwrap().url.to_string()
    }

    #[test]
    fn hard_lines() {
        for (text, most, want) in [("aaaa bbbb cccc", 10, "aaaa bbbb \ncccc"), ("abcdefg", 3, "abc\ndef\ng"), ("ab\n\nabcd", 3, "ab\n\nabc\nd"), ("abc", 3, "abc"), ("", 3, "")] {
            assert_eq!(wrapped(text, most), want);
        }
    }
    #[test]
    fn what_goes_into_an_address() {
        let all = [
            ("<form><input name=a value='1 +&=\u{e9}'><input name=b disabled><input value=x><input name=c type=checkbox><input name=c type=checkbox checked>", None, "?a=1+%2B%26%3D%C3%A9&c=on"),
            ("<form action='/go?x=1#f'><select name=s multiple><option selected>a<option>b<option selected disabled>c<option selected value=4>d</select>", None, "https://a.test/go?s=a&s=4#f"),
            ("<form><textarea name=t>a\nb</textarea><button name=b value=1 id=x></button><input type=submit name=c>", Some("x"), "?t=a%0D%0Ab&b=1"),
            ("<form><input type=image name=i id=x><input type=image id=y>", Some("x"), "?i.x=3&i.y=4"),
            ("<form><input type=image name=i id=x><input type=image id=y>", Some("y"), "?x=3&y=4"),
            ("<form><input name=q dirname=d value=x><input type=hidden name=_charset_ value=q><input type=file name=f>", None, "?q=x&d=ltr&_charset_=UTF-8&f="),
            ("<form><datalist><input name=q></datalist><input type=radio name=r><input type=number name=n value=x>", None, "?n="),
            ("<form action=a><button id=x formaction=b>", Some("x"), "https://a.test/dir/b?"),
            ("<form method=post><button id=x formmethod=get>", Some("x"), "?"),
            ("<form action='mailto:x@y'><input name=a value='1 2'>", None, "mailto:x@y?a=1%202"),
            ("<form action='mailto:x@y?subject=s' method=post enctype=text/plain><input name=a value='1 2'>", None, "mailto:x@y?subject=s&body=a=1%202%0D%0A"),
        ];
        for (text, by, want) in all {
            let want = if want.starts_with('?') { format!("https://a.test/dir/page{want}") } else { want.into() };
            assert_eq!(get(text, by), want, "{text}");
        }
    }

    #[test]
    fn bodies_of_all_three_kinds() {
        let fields = "<input name='a\"b' value='1\n'><textarea name=t>x\ny</textarea><input type=file name=f>";
        let body = |kind: &str| {
            let s = send(&format!("<form method=post enctype='{kind}'>{fields}"), None).unwrap();
            assert_eq!(s.url.query.as_deref(), Some("old=1"));
            let (kind, parts) = s.post.unwrap();
            let bytes: Vec<u8> = parts.into_iter().flat_map(|p| if let Part::Bytes(b) = p { b } else { vec![] }).collect();
            (kind, String::from_utf8(bytes).unwrap())
        };
        assert_eq!(body("").1, "a%22b=1&t=x%0D%0Ay&f=");
        assert_eq!(body("TEXT/plain"), ("text/plain".into(), "a\"b=1\r\nt=x\r\ny\r\nf=\r\n".into()));
        let (kind, text) = body("multipart/form-data");
        let line = kind.split_once("boundary=").unwrap().1;
        let want = format!("--{line}\r\nContent-Disposition: form-data; name=\"a%22b\"\r\n\r\n1\r\n--{line}\r\nContent-Disposition: form-data; name=\"t\"\r\n\r\nx\r\ny\r\n\
            --{line}\r\nContent-Disposition: form-data; name=\"f\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n--{line}--\r\n");
        assert_eq!(text, want);
    }

    #[test]
    fn a_file_is_sent_under_its_name_alone() {
        let f = Picked { id: 9, name: "a\"\n.txt".into(), kind: "text/plain".into(), size: 3 };
        let parts = multipart(&[Entry { name: "f".into(), value: Given::File(f) }], &utf8, "B");
        assert_eq!(parts[1], Part::File(9));
        assert_eq!(parts[0], Part::Bytes(b"--B\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a%22%0A.txt\"\r\nContent-Type: text/plain\r\n\r\n".to_vec()));
        assert_eq!(parts[2], Part::Bytes(b"\r\n--B--\r\n".to_vec()));
    }

    #[test]
    fn a_dialog_sends_nothing() {
        assert!(send("<dialog open><form method=dialog><button id=x>", Some("x")).is_none());
    }
}
