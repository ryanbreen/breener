//! A tree as a text: HTML (HTML, section 13.3) and XML (DOM Parsing and Serialization, section 3.2).

use breener_dom::{a, Atom, Attr, AttrNs, Document, Kind, NodeId, Ns};
use std::collections::HashMap;

const EMPTY: &[Atom] = &[
    a::AREA, a::BASE, a::BR, a::COL, a::EMBED, a::HR, a::IMG, a::INPUT, a::LINK, a::META, a::SOURCE, a::TRACK, a::WBR,
];
const RAW: &[&str] = &["style", "script", "xmp", "iframe", "noembed", "noframes", "plaintext", "noscript"];

fn is_empty(e: &breener_dom::Element) -> bool {
    e.ns == Ns::Html && (EMPTY.contains(&e.name) || matches!(e.name.as_str(), "basefont" | "bgsound" | "frame" | "keygen" | "param"))
}
fn text(out: &mut String, t: &str) {
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}
fn value(out: &mut String, t: &str) {
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}
/// Where the children of a node are that its markup has.
fn inside(doc: &Document, n: NodeId) -> NodeId {
    doc.el(n).and_then(|e| e.contents).unwrap_or(n)
}
enum Do {
    Node(NodeId),
    End(String),
}
fn run(doc: &Document, left: Vec<Do>) -> String {
    run_with(doc, left, &|_| false)
}
fn run_with(doc: &Document, mut left: Vec<Do>, shows: &dyn Fn(NodeId) -> bool) -> String {
    let mut out = String::new();
    while let Some(next) = left.pop() {
        let n = match next {
            Do::Node(n) => n,
            Do::End(t) => {
                out += &t;
                continue;
            }
        };
        match doc.kind(n) {
            Kind::Element(e) => {
                let name = if matches!(e.ns, Ns::Html | Ns::Svg | Ns::MathMl) && e.prefix == a::EMPTY { e.name.as_str().to_owned() } else { e.full_name() };
                out.push('<');
                out += &name;
                if let Some(is) = e.state.as_ref().and_then(|s| s.is.as_deref()).filter(|_| !e.attrs.iter().any(|at| at.name.as_str() == "is")) {
                    out += &format!(" is=\"{is}\"");
                }
                for at in &e.attrs {
                    out.push(' ');
                    out += &match at.ns {
                        AttrNs::None => at.name.as_str().to_owned(),
                        AttrNs::Xml => format!("xml:{}", at.name),
                        AttrNs::Xmlns if at.name.as_str() == "xmlns" => "xmlns".into(),
                        AttrNs::Xmlns => format!("xmlns:{}", at.name),
                        AttrNs::Xlink => format!("xlink:{}", at.name),
                        _ => at.full_name(),
                    };
                    out += "=\"";
                    value(&mut out, &at.value);
                    out.push('"');
                }
                out.push('>');
                if !is_empty(e) {
                    left.push(Do::End(format!("</{name}>")));
                    push_children(doc, inside(doc, n), &mut left);
                    push_shadow(doc, n, &mut left, shows);
                }
            }
            Kind::Text(t) => {
                let raw = doc.parent(n).and_then(|p| doc.el(p)).is_some_and(|e| e.ns == Ns::Html && RAW.contains(&e.name.as_str()));
                if raw { out += t } else { text(&mut out, t) }
            }
            Kind::Comment(t) => out += &format!("<!--{t}-->"),
            Kind::Instruction { target, data } => out += &format!("<?{target} {data}>"),
            Kind::Doctype { name, .. } => out += &format!("<!DOCTYPE {name}>"),
            Kind::Document | Kind::Fragment => push_children(doc, n, &mut left),
        }
    }
    out
}
fn push_children(doc: &Document, n: NodeId, left: &mut Vec<Do>) {
    let all: Vec<NodeId> = doc.children(n).collect();
    left.extend(all.into_iter().rev().map(Do::Node));
}
fn push_shadow(doc: &Document, host: NodeId, left: &mut Vec<Do>, shows: &dyn Fn(NodeId) -> bool) {
    let Some((root, s)) = doc.shadow_of(host).filter(|r| shows(*r)).and_then(|r| Some((r, doc.shadow(r)?))) else { return };
    left.push(Do::End("</template>".into()));
    push_children(doc, root, left);
    let more: String = [(s.delegates, "delegatesfocus"), (s.serializable, "serializable"), (s.clonable, "clonable")]
        .iter().filter(|m| m.0).map(|m| format!(" shadowroot{}=\"\"", m.1)).collect();
    left.push(Do::End(format!("<template shadowrootmode=\"{}\"{more}>", if s.open { "open" } else { "closed" })));
}
/// The same as `inner`, with the shadow trees that are wanted.
pub fn inner_with(doc: &Document, n: NodeId, shows: &dyn Fn(NodeId) -> bool) -> String {
    let mut left = vec![];
    if !doc.el(n).is_some_and(is_empty) {
        push_children(doc, inside(doc, n), &mut left);
        push_shadow(doc, n, &mut left, shows);
    }
    run_with(doc, left, shows)
}
pub fn inner(doc: &Document, n: NodeId) -> String {
    if doc.el(n).is_some_and(is_empty) {
        return String::new();
    }
    let mut left = vec![];
    push_children(doc, inside(doc, n), &mut left);
    run(doc, left)
}
pub fn outer(doc: &Document, n: NodeId) -> String {
    run(doc, vec![Do::Node(n)])
}

// XML.

fn xml_text(t: &str, quotes: bool) -> String {
    let t = t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    if quotes { t.replace('"', "&quot;").replace('\t', "&#9;").replace('\n', "&#10;").replace('\r', "&#13;") } else { t }
}
type Spaces = HashMap<String, String>;
/// A name for a namespace that the prefixes here do not have yet.
fn fresh(known: &Spaces, count: &mut u32) -> String {
    loop {
        *count += 1;
        let name = format!("ns{count}");
        if !known.contains_key(&name) {
            return name;
        }
    }
}
fn write_xml(doc: &Document, n: NodeId, known: &Spaces, count: &mut u32, depth: usize, out: &mut String) {
    match doc.kind(n) {
        Kind::Text(t) => out.push_str(&xml_text(t, false)),
        Kind::Comment(t) => *out += &format!("<!--{t}-->"),
        Kind::Instruction { target, data } => *out += &format!("<?{target} {data}?>"),
        Kind::Doctype { name, public, system } => {
            *out += &format!("<!DOCTYPE {name}");
            if !public.is_empty() {
                *out += &format!(" PUBLIC \"{public}\"");
            } else if !system.is_empty() {
                *out += " SYSTEM";
            }
            if !system.is_empty() {
                *out += &format!(" \"{system}\"");
            }
            out.push('>');
        }
        Kind::Document | Kind::Fragment => doc.children(n).for_each(|c| write_xml(doc, c, known, count, depth, out)),
        Kind::Element(e) => {
            let mut own = known.clone();
            let mut more = String::new();
            for at in e.attrs.iter().filter(|at| at.ns == AttrNs::Xmlns && at.name.as_str() != "xmlns") {
                own.insert(at.name.as_str().into(), at.value.to_string());
            }
            let ns = e.ns.url().unwrap_or("").to_owned();
            let declared = e.attrs.iter().find(|at| at.ns == AttrNs::Xmlns && at.name.as_str() == "xmlns").map(|at| at.value.to_string());
            let usual = known.get("").cloned().unwrap_or_default();
            let mut prefix = e.prefix.as_str().to_owned();
            if prefix == "xml" {
            } else if prefix.is_empty() {
                let here = declared.clone().unwrap_or(usual);
                if here != ns {
                    more += &format!(" xmlns=\"{}\"", xml_text(&ns, true));
                }
                own.insert(String::new(), ns.clone());
            } else if own.get(&prefix) != Some(&ns) {
                if let Some((p, _)) = known.iter().find(|(p, v)| **v == ns && !p.is_empty()) {
                    prefix = p.clone();
                } else {
                    if own.contains_key(&prefix) && e.attrs.iter().any(|at| at.ns == AttrNs::Xmlns && at.name.as_str() == prefix) {
                        prefix = fresh(&own, count);
                    }
                    more += &format!(" xmlns:{prefix}=\"{}\"", xml_text(&ns, true));
                    own.insert(prefix.clone(), ns.clone());
                }
            }
            let name = if prefix.is_empty() { e.name.as_str().to_owned() } else { format!("{prefix}:{}", e.name) };
            *out += &format!("<{name}{more}");
            for at in &e.attrs {
                xml_attr(at, &ns, &more, &mut own, count, out);
            }
            let inner = inside(doc, n);
            if doc.first(inner).is_none() {
                *out += if e.ns == Ns::Html && is_empty(e) { " />" } else if e.ns == Ns::Html { "" } else { "/>" };
                if e.ns == Ns::Html && !is_empty(e) {
                    *out += &format!("></{name}>");
                }
                return;
            }
            out.push('>');
            // A tree that is deeper than the stack is not written to its end.
            if depth < 2000 {
                doc.children(inner).for_each(|c| write_xml(doc, c, &own, count, depth + 1, out));
            }
            *out += &format!("</{name}>");
        }
    }
}
fn xml_attr(at: &Attr, ns: &str, more: &str, own: &mut Spaces, count: &mut u32, out: &mut String) {
    let text = xml_text(&at.value, true);
    let name = match at.ns {
        AttrNs::None => at.name.as_str().to_owned(),
        AttrNs::Xml => format!("xml:{}", at.name),
        AttrNs::Xmlns if at.name.as_str() == "xmlns" => {
            // The element said another one already.
            if more.contains(" xmlns=") || *at.value != *ns && !ns.is_empty() {
                return;
            }
            "xmlns".into()
        }
        AttrNs::Xmlns => format!("xmlns:{}", at.name),
        _ => {
            let url = at.ns.url().unwrap_or("").to_owned();
            let wanted = at.prefix.as_str();
            let prefix = if !wanted.is_empty() && own.get(wanted) == Some(&url) {
                wanted.to_owned()
            } else if let Some((p, _)) = own.iter().find(|(p, v)| **v == url && !p.is_empty()) {
                p.clone()
            } else {
                let p = if wanted.is_empty() || own.contains_key(wanted) { fresh(own, count) } else { wanted.to_owned() };
                *out += &format!(" xmlns:{p}=\"{}\"", xml_text(&url, true));
                own.insert(p.clone(), url);
                p
            };
            format!("{prefix}:{}", at.name)
        }
    };
    *out += &format!(" {name}=\"{text}\"");
}
pub fn inner_xml(doc: &Document, n: NodeId) -> String {
    let (mut out, mut count) = (String::new(), 0);
    doc.children(inside(doc, n)).for_each(|c| write_xml(doc, c, &Spaces::new(), &mut count, 0, &mut out));
    out
}
pub fn outer_xml(doc: &Document, n: NodeId) -> String {
    let (mut out, mut count) = (String::new(), 0);
    write_xml(doc, n, &Spaces::new(), &mut count, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_was_read_is_written_again() {
        let html = "<!DOCTYPE html><html><head></head><body><p class=\"a&amp;b\">x &lt; y<br>z</p><script>a < b</script><svg viewBox=\"0 0 1 1\"><path></path></svg></body></html>";
        let doc = breener_html::parse(html);
        assert_eq!(super::outer(&doc, doc.root()), html);
        let (doc, _) = breener_html::xml::parse("<a xmlns=\"u:v\" b=\"1\"><c/>t</a>");
        assert_eq!(super::outer_xml(&doc, doc.root()), "<a xmlns=\"u:v\" b=\"1\"><c/>t</a>");
    }
}
