//! XML into a document (XML 1.0 and Namespaces in XML), for pages that come as `application/xhtml+xml`. Nothing is
//! fetched for a DOCTYPE: the names of HTML's characters are always known. At a mistake the document ends where it is.

use crate::entities;
use breener_dom::{Atom, Attr, AttrNs, Document, Kind, NodeId, Ns};
use std::collections::HashMap;

/// As deep as the builder of HTML goes.
const DEEPEST: usize = 512;

struct Reader<'t> {
    text: &'t str,
    at: usize,
    doc: Document,
    /// The open elements with their names as written, and the prefixes that each of them declared.
    open: Vec<(NodeId, &'t str, HashMap<&'t str, String>)>,
}

/// The document of a text, and where it is not XML, if it is not.
pub fn parse(text: &str) -> (Document, Option<usize>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut r = Reader { text, at: 0, doc: Document::new(), open: Vec::new() };
    let whole = r.run();
    let at = (whole.is_none() || !r.open.is_empty()).then_some(r.at);
    (r.doc, at)
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, ':' | '_' | '-' | '.' | '\u{b7}') || c > '\u{2000}'
}
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

impl<'t> Reader<'t> {
    fn rest(&self) -> &'t str {
        &self.text[self.at..]
    }
    /// Go over a word, if it is next.
    fn skip(&mut self, word: &str) -> bool {
        let is = self.rest().starts_with(word);
        if is {
            self.at += word.len();
        }
        is
    }
    /// What comes before a word, and over both.
    fn until(&mut self, word: &str) -> Option<&'t str> {
        let n = self.rest().find(word)?;
        let text = &self.rest()[..n];
        self.at += n + word.len();
        Some(text)
    }
    fn spaces(&mut self) {
        self.at += self.rest().find(|c| !is_space(c)).unwrap_or(self.rest().len());
    }
    fn name(&mut self) -> Option<&'t str> {
        let n = self.rest().find(|c| !is_name(c)).unwrap_or(self.rest().len());
        let name = &self.rest()[..n];
        self.at += n;
        (!name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')).then_some(name)
    }
    fn here(&self) -> NodeId {
        self.open.last().map_or(self.doc.root(), |o| o.0)
    }

    fn run(&mut self) -> Option<()> {
        while self.at < self.text.len() {
            if self.skip("<!--") {
                let text = self.until("-->")?;
                let node = self.doc.create(Kind::Comment(text.into()));
                self.doc.append(self.here(), node);
            } else if self.skip("<![CDATA[") {
                let text = self.until("]]>")?;
                if self.open.is_empty() {
                    return None;
                }
                self.doc.insert_text(self.here(), &text.replace("\r\n", "\n"), None);
            } else if self.skip("<?") {
                let text = self.until("?>")?;
                let (target, data) = text.split_once(is_space).unwrap_or((text, ""));
                if target != "xml" {
                    let node = self.doc.create(Kind::Instruction { target: target.into(), data: data.trim_start().into() });
                    self.doc.append(self.here(), node);
                }
            } else if self.skip("<!DOCTYPE") {
                self.doctype()?;
            } else if self.skip("</") {
                let name = self.name()?;
                self.spaces();
                if !self.skip(">") || self.open.pop()?.1 != name {
                    return None;
                }
            } else if self.skip("<") {
                self.element()?;
            } else {
                let n = self.rest().find('<').unwrap_or(self.rest().len());
                let text = &self.rest()[..n];
                if self.open.is_empty() {
                    if !text.chars().all(is_space) {
                        return None;
                    }
                } else {
                    let text = plain(text)?;
                    self.doc.insert_text(self.here(), &text, None);
                }
                self.at += n;
            }
        }
        Some(())
    }

    fn doctype(&mut self) -> Option<()> {
        self.spaces();
        let name = self.name()?;
        let mut ids = Vec::new();
        loop {
            self.spaces();
            if self.skip(">") {
                break;
            } else if self.skip("[") {
                self.until("]")?;
            } else if self.skip("\"") {
                ids.push(self.until("\"")?);
            } else if self.skip("'") {
                ids.push(self.until("'")?);
            } else {
                self.name()?;
            }
        }
        let system = ids.pop().unwrap_or("");
        let node = self.doc.create(Kind::Doctype { name: name.into(), public: ids.pop().unwrap_or("").into(), system: system.into() });
        self.doc.append(self.here(), node);
        Some(())
    }

    fn element(&mut self) -> Option<()> {
        let name = self.name()?;
        let mut words: Vec<(&'t str, String)> = Vec::new();
        let mut spaces: HashMap<&'t str, String> = HashMap::new();
        let closed = loop {
            self.spaces();
            if self.skip("/>") {
                break true;
            } else if self.skip(">") {
                break false;
            }
            let own = self.name()?;
            self.spaces();
            if !self.skip("=") {
                return None;
            }
            self.spaces();
            let quote = if self.skip("\"") { "\"" } else if self.skip("'") { "'" } else { return None };
            let value = self.until(quote)?;
            if value.contains('<') {
                return None;
            }
            let value = plain(value)?.replace(['\n', '\t'], " ");
            if own == "xmlns" {
                spaces.insert("", value.clone());
            } else if let Some(prefix) = own.strip_prefix("xmlns:") {
                spaces.insert(prefix, value.clone());
            }
            if words.iter().any(|w| w.0 == own) {
                return None;
            }
            words.push((own, value));
        };
        if self.open.is_empty() && self.doc.html().is_some() {
            return None;
        }
        let find = |prefix: &str| {
            spaces.get(prefix).or_else(|| self.open.iter().rev().find_map(|o| o.2.get(prefix))).map(String::as_str)
        };
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        let ns = match find(prefix) {
            Some("http://www.w3.org/2000/svg") => Ns::Svg,
            Some("http://www.w3.org/1998/Math/MathML") => Ns::MathMl,
            Some(other) if !other.is_empty() => Ns::of(other),
            _ => Ns::Html,
        };
        let attrs = words.into_iter().map(|(name, value)| {
            let (prefix, local) = name.split_once(':').unwrap_or(("", name));
            let ns = match (prefix, find(prefix)) {
                ("xml", _) => AttrNs::Xml,
                ("xmlns", _) => AttrNs::Xmlns,
                ("", _) if name == "xmlns" => AttrNs::Xmlns,
                ("", _) => AttrNs::None,
                (_, Some(other)) if !other.is_empty() => AttrNs::of(other),
                _ => return Attr::plain(Atom::new(name), &value),
            };
            Attr { ns, prefix: Atom::new(prefix), name: Atom::new(local), value: value.into() }
        }).collect();
        let node = self.doc.element(ns, Atom::new(local), attrs);
        if let Some(e) = self.doc.el_mut(node) {
            e.prefix = Atom::new(prefix);
        }
        // What is nested deeper than this is put beside the rest.
        let parent = self.open.get(self.open.len().min(DEEPEST).wrapping_sub(1)).map_or(self.doc.root(), |o| o.0);
        self.doc.append(parent, node);
        if !closed {
            self.open.push((node, name, spaces));
        }
        Some(())
    }
}

/// A text with its references written out.
fn plain(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut parts = text.split('&');
    out.push_str(parts.next()?);
    for part in parts {
        let (name, rest) = part.split_once(';')?;
        if let Some(n) = name.strip_prefix("#x") {
            out.push(char::from_u32(u32::from_str_radix(n, 16).ok()?)?);
        } else if let Some(n) = name.strip_prefix('#') {
            out.push(char::from_u32(n.parse().ok()?)?);
        } else {
            let whole = format!("{name};");
            let (length, text) = entities::find(&whole)?;
            if length != whole.len() {
                return None;
            }
            out.push_str(text);
        }
        out.push_str(rest);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::parse;
    use breener_dom::tree;

    #[test]
    fn elements_close_themselves() {
        let (doc, bad) = parse("<?xml version=\"1.0\"?><!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\"><body><div a='1 &lt; 2'/><p>x&nbsp;<![CDATA[<y>]]></p></body></html>");
        assert_eq!(bad, None);
        let text = tree(&doc, doc.root());
        assert!(text.contains("a=\"1 < 2\"") && text.contains("x\u{a0}<y>"), "{text}");
    }
    #[test]
    fn mistakes_end_the_document() {
        for text in ["<a><b></a></b>", "<a b=1/>", "<a>&what;</a>", "<a", "<a b='<'/>", "<", "</a>", "<a/><b/>", "<a>", "&", "<a b='1' b='2'/>"] {
            assert!(parse(text).1.is_some(), "{text}");
        }
    }
}
