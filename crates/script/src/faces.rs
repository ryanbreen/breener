//! Which interface an element has (HTML, section 3.2.3, and SVG 2).

use crate::glue::{i, INTERFACES};
use breener_dom::Atom;
use std::collections::HashMap;

/// Names of elements that are not in the names of their interfaces.
const OTHERS: &[(&str, &str)] = &[
    ("a", "Anchor"), ("blockquote", "Quote"), ("q", "Quote"), ("br", "BR"), ("caption", "TableCaption"), ("col", "TableCol"), ("colgroup", "TableCol"),
    ("del", "Mod"), ("ins", "Mod"), ("dl", "DList"), ("dir", "Directory"), ("fieldset", "FieldSet"), ("frameset", "FrameSet"), ("h1", "Heading"), ("h2", "Heading"), ("h3", "Heading"),
    ("h4", "Heading"), ("h5", "Heading"), ("h6", "Heading"), ("hr", "HR"), ("iframe", "IFrame"), ("img", "Image"), ("li", "LI"), ("ol", "OList"),
    ("optgroup", "OptGroup"), ("p", "Paragraph"), ("tbody", "TableSection"), ("thead", "TableSection"), ("tfoot", "TableSection"), ("td", "TableCell"),
    ("th", "TableCell"), ("textarea", "TextArea"), ("tr", "TableRow"), ("ul", "UList"), ("datalist", "DataList"), ("listing", "Pre"), ("xmp", "Pre"),
];

fn number(name: &str) -> Option<u16> {
    INTERFACES.iter().position(|f| f.name == name).map(|n| n as u16)
}
pub fn html() -> HashMap<Atom, u16> {
    let mut out = HashMap::new();
    for (n, f) in INTERFACES.iter().enumerate() {
        let Some(middle) = f.name.strip_prefix("HTML").and_then(|m| m.strip_suffix("Element")) else { continue };
        if !middle.is_empty() && !matches!(middle, "Unknown" | "Media") {
            out.entry(Atom::new(&middle.to_ascii_lowercase())).or_insert(n as u16);
        }
    }
    for (name, middle) in OTHERS {
        out.insert(Atom::new(name), number(&format!("HTML{middle}Element")).unwrap_or(i::HTML_ELEMENT));
    }
    for name in ["anchor", "quote", "mod", "heading", "image", "paragraph", "tablecell", "tablerow", "tablesection", "tablecol", "tablecaption", "dlist", "olist", "ulist", "directory"] {
        out.remove(&Atom::new(name));
    }
    out
}
pub fn svg() -> HashMap<Atom, u16> {
    let mut out = HashMap::new();
    for (n, f) in INTERFACES.iter().enumerate() {
        let Some(middle) = f.name.strip_prefix("SVG").and_then(|m| m.strip_suffix("Element")) else { continue };
        if matches!(middle, "" | "Graphics" | "Geometry" | "Gradient" | "TextContent" | "TextPositioning") {
            continue;
        }
        // `LinearGradient` is `linearGradient`, and `SVG` is `svg`.
        let name = match middle {
            "SVG" | "TSpan" | "FE" => middle.to_ascii_lowercase(),
            _ => middle[..1].to_ascii_lowercase() + &middle[1..],
        };
        out.insert(Atom::new(&name), n as u16);
    }
    out
}
