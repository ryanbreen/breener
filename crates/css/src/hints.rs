//! What old attributes of HTML say about looks, as declarations (section 15 of the HTML standard). Those with a
//! fixed effect are in hints.css; here are the ones that carry a length, a color, or an address.

use crate::sheet::{declaration, Block, Decl, Resolve, Value, What};
use crate::style::Prop;
use crate::syntax::{tokens, Token};
use crate::values::{legacy_color, Rgba};
use breener_dom::{a, is_space, Atom, Document, Element, NodeId, Ns};

/// The attributes that are read here. Together with their values they say which elements look the same.
const READ: &[&str] = &[
    "width", "height", "bgcolor", "text", "link", "background", "marginwidth", "marginheight", "topmargin", "leftmargin", "rightmargin", "bottommargin",
    "border", "bordercolor", "cellspacing", "cellpadding", "hspace", "vspace", "size", "color", "face", "align", "start", "value", "noshade", "rows", "cols",
];
const SVG: &[&str] = &["fill", "color", "display", "visibility", "opacity", "font-size", "font-family", "font-weight", "width", "height"];

/// A whole number of 0 or more at the start of a value.
fn whole(text: &str) -> Option<u32> {
    let text = text.trim_start_matches(is_space);
    let text = text.strip_prefix('+').unwrap_or(text);
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    text[..end].parse().ok()
}
/// A length or a part, as `width` has one.
fn dimension(text: &str) -> Option<Token> {
    let text = text.trim_start_matches(is_space);
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let end = match text[end..].strip_prefix('.') {
        Some(rest) if end > 0 => end + 1 + rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len()),
        _ => end,
    };
    let n: f32 = text[..end].trim_end_matches('.').parse().ok()?;
    Some(if text[end..].starts_with('%') { Token::Percent(n) } else { px(n) })
}
fn px(n: f32) -> Token {
    Token::Dim(n, "px".into())
}

pub(crate) struct Page {
    /// The color of links that `body` asks for.
    pub link: Option<Rgba>,
}
impl Page {
    pub fn new(doc: &Document) -> Self {
        let body = doc.body().and_then(|b| doc.el(b));
        Self { link: body.and_then(|b| b.attr(a::LINK)).and_then(legacy_color) }
    }
}

fn table_of(doc: &Document, id: NodeId) -> Option<&Element> {
    doc.ancestors(id).take(3).find(|&n| doc.is(n, a::TABLE)).and_then(|t| doc.el(t))
}

/// All that the declarations of an element hang on, or nothing for one that has none.
pub(crate) fn key(doc: &Document, id: NodeId, e: &Element, page: &Page) -> String {
    let mut out = String::new();
    if e.ns == Ns::MathMl {
        return out;
    }
    let names = if e.ns == Ns::Svg { SVG } else { READ };
    for at in &e.attrs {
        if names.contains(&at.name.as_str()) {
            out += at.name.as_str();
            out.push('=');
            out += &at.value;
            out.push('\n');
        }
    }
    if e.is(a::TD) || e.is(a::TH) {
        if let Some(table) = table_of(doc, id) {
            for name in [a::CELLPADDING, a::BORDER] {
                if let Some(v) = table.attr(name) {
                    out += name.as_str();
                    out.push(':');
                    out += v;
                    out.push('\n');
                }
            }
        }
    }
    if page.link.is_some() && crate::selector::is_link(e) {
        out.push('l');
    }
    if matches!(e.name, a::INPUT | a::TEXTAREA | a::SELECT) && e.ns == Ns::Html {
        // These have a size even where nothing is said of it.
        out.push_str(e.attr(a::TYPE).unwrap_or("text"));
        out.push(if e.attr(Atom::new("multiple")).is_some() { 'm' } else { ' ' });
    }
    if !out.is_empty() {
        out += e.name.as_str();
    }
    out
}

pub(crate) fn hints(doc: &Document, id: NodeId, e: &Element, page: &Page, resolve: Resolve) -> Block {
    let mut out = Block::new();
    let mut put = |prop: Prop, value: Vec<Token>| {
        if crate::sheet::good(prop, &value) {
            out.push(Decl { what: What::Prop(prop), value: Value::Is(value.into()), important: false });
        }
    };
    let color = |c: Rgba| vec![Token::Function("rgb".into()), number(c.0[0]), Token::Space, number(c.0[1]), Token::Space, number(c.0[2]), Token::Close(')')];
    if e.ns == Ns::Svg {
        for at in e.attrs.iter().filter(|at| SVG.contains(&at.name.as_str())) {
            if matches!(at.name, a::WIDTH | a::HEIGHT) && e.name != a::SVG {
                continue;
            }
            let mut t = vec![Token::Ident(at.name.as_str().into()), Token::Colon];
            t.extend(tokens(&at.value));
            // A length of SVG may stand without a unit.
            let long = matches!(at.name, a::WIDTH | a::HEIGHT) || at.name.as_str() == "font-size";
            if let (true, Some(Token::Number(n, _))) = (long, t.get(2)) {
                t[2] = px(*n);
            }
            declaration(&t, &mut out);
        }
        return out;
    }
    if e.ns != Ns::Html {
        return out;
    }
    let get = |name: Atom| e.attr(name);
    let length = |name: Atom| get(name).and_then(dimension);
    let bg = |put: &mut dyn FnMut(Prop, Vec<Token>)| {
        if let Some(c) = get(a::BGCOLOR).and_then(legacy_color) {
            put(Prop::BackgroundColor, color(c));
        }
        if let Some(u) = get(a::BACKGROUND).map(str::trim).filter(|u| !u.is_empty()) {
            put(Prop::BackgroundImage, vec![Token::Url(resolve(u).into())]);
        }
    };
    if let Some(c) = page.link.filter(|_| crate::selector::is_link(e)) {
        put(Prop::Color, color(c));
    }
    match e.name {
        a::BODY => {
            bg(&mut put);
            if let Some(c) = get(a::TEXT).and_then(legacy_color) {
                put(Prop::Color, color(c));
            }
            for (prop, names) in [
                (Prop::MarginTop, ["marginheight", "topmargin"]), (Prop::MarginBottom, ["marginheight", "bottommargin"]),
                (Prop::MarginLeft, ["marginwidth", "leftmargin"]), (Prop::MarginRight, ["marginwidth", "rightmargin"]),
            ] {
                if let Some(n) = names.iter().find_map(|n| whole(get(Atom::new(n))?)) {
                    put(prop, vec![px(n as f32)]);
                }
            }
        }
        a::TABLE => {
            bg(&mut put);
            for (prop, name) in [(Prop::Width, a::WIDTH), (Prop::Height, a::HEIGHT)] {
                if let Some(l) = length(name).filter(|l| !matches!(l, Token::Percent(0.0) | Token::Dim(0.0, _))) {
                    put(prop, vec![l]);
                }
            }
            if let Some(n) = get(a::CELLSPACING).and_then(whole) {
                put(Prop::BorderSpacing, vec![px(n as f32)]);
            }
            if let Some(b) = get(a::BORDER) {
                let n = whole(b).unwrap_or(1);
                for prop in [Prop::BorderTopWidth, Prop::BorderRightWidth, Prop::BorderBottomWidth, Prop::BorderLeftWidth] {
                    put(prop, vec![px(n as f32)]);
                }
                if n > 0 {
                    for prop in [Prop::BorderTopStyle, Prop::BorderRightStyle, Prop::BorderBottomStyle, Prop::BorderLeftStyle] {
                        put(prop, vec![Token::Ident("outset".into())]);
                    }
                }
            }
            if let Some(c) = get(Atom::new("bordercolor")).and_then(legacy_color) {
                for prop in [Prop::BorderTopColor, Prop::BorderRightColor, Prop::BorderBottomColor, Prop::BorderLeftColor] {
                    put(prop, color(c));
                }
            }
        }
        a::TD | a::TH | a::TR | a::TBODY | a::THEAD | a::TFOOT | a::COL | a::COLGROUP => {
            bg(&mut put);
            for (prop, name) in [(Prop::Width, a::WIDTH), (Prop::Height, a::HEIGHT)] {
                if let Some(l) = length(name).filter(|l| !matches!(l, Token::Percent(0.0) | Token::Dim(0.0, _))) {
                    put(prop, vec![l]);
                }
            }
            if let Some(how) = get(a::ALIGN) {
                let how = match &*how.to_ascii_lowercase() {
                    "left" => "-webkit-left",
                    "right" => "-webkit-right",
                    "center" | "middle" | "absmiddle" => "-webkit-center",
                    "justify" => "justify",
                    _ => "",
                };
                put(Prop::TextAlign, vec![Token::Ident(how.into())]);
            }
            if let Some(table) = matches!(e.name, a::TD | a::TH).then(|| table_of(doc, id)).flatten() {
                if let Some(n) = table.attr(a::CELLPADDING).and_then(whole) {
                    for prop in [Prop::PaddingTop, Prop::PaddingRight, Prop::PaddingBottom, Prop::PaddingLeft] {
                        put(prop, vec![px(n as f32)]);
                    }
                }
                if table.attr(a::BORDER).is_some_and(|b| whole(b) != Some(0)) {
                    for prop in [Prop::BorderTopWidth, Prop::BorderRightWidth, Prop::BorderBottomWidth, Prop::BorderLeftWidth] {
                        put(prop, vec![px(1.0)]);
                    }
                    for prop in [Prop::BorderTopStyle, Prop::BorderRightStyle, Prop::BorderBottomStyle, Prop::BorderLeftStyle] {
                        put(prop, vec![Token::Ident("inset".into())]);
                    }
                }
            }
        }
        a::IMG | a::IFRAME | a::EMBED | a::OBJECT | a::VIDEO | a::CANVAS | a::INPUT | a::MARQUEE | a::SOURCE => {
            if e.name == a::INPUT && !get(a::TYPE).is_some_and(|t| t.eq_ignore_ascii_case("image")) {
                // A field is as wide as so many letters, unless the page says something else.
                let wide = match &*get(a::TYPE).unwrap_or("").to_ascii_lowercase() {
                    "submit" | "reset" | "button" | "checkbox" | "radio" | "hidden" | "color" => return out,
                    "range" => {
                        put(Prop::FieldWidth, vec![Token::Dim(129.0, "px".into())]);
                        return out;
                    }
                    "file" => 19.0,
                    "date" => 8.8,
                    "time" => 7.2,
                    _ => get(a::SIZE).and_then(whole).filter(|n| *n > 0).unwrap_or(20).min(1000) as f32 * 0.525 + 0.375,
                };
                put(Prop::FieldWidth, vec![Token::Dim(wide, "em".into())]);
                return out;
            }
            let (w, h) = (length(a::WIDTH), length(a::HEIGHT));
            if let (Some(Token::Dim(w, _)), Some(Token::Dim(h, _)), true) = (&w, &h, matches!(e.name, a::IMG | a::VIDEO | a::CANVAS | a::INPUT)) {
                if *w > 0.0 && *h > 0.0 {
                    put(Prop::AspectRatio, vec![Token::Ident("auto".into()), Token::Space, Token::Number(*w, false), Token::Delim('/'), Token::Number(*h, false)]);
                }
            }
            if e.name != a::CANVAS {
                for (prop, l) in [(Prop::Width, w), (Prop::Height, h)] {
                    if let Some(l) = l {
                        put(prop, vec![l]);
                    }
                }
            }
            for (name, props) in [(a::HSPACE, [Prop::MarginLeft, Prop::MarginRight]), (a::VSPACE, [Prop::MarginTop, Prop::MarginBottom])] {
                if let Some(l) = length(name) {
                    for prop in props {
                        put(prop, vec![l.clone()]);
                    }
                }
            }
            if let Some(n) = get(a::BORDER).and_then(whole).filter(|n| *n > 0) {
                for prop in [Prop::BorderTopWidth, Prop::BorderRightWidth, Prop::BorderBottomWidth, Prop::BorderLeftWidth] {
                    put(prop, vec![px(n as f32)]);
                }
                for prop in [Prop::BorderTopStyle, Prop::BorderRightStyle, Prop::BorderBottomStyle, Prop::BorderLeftStyle] {
                    put(prop, vec![Token::Ident("solid".into())]);
                }
            }
        }
        a::TEXTAREA => {
            let count = |name, other| get(name).and_then(whole).filter(|n| *n > 0).unwrap_or(other).min(1000) as f32;
            put(Prop::FieldWidth, tokens(&format!("calc({}ch + 16px)", count(a::COLS, 20))));
            put(Prop::FieldLines, vec![Token::Number(count(a::ROWS, 2), true)]);
        }
        a::SELECT => {
            let many = get(Atom::new("multiple")).is_some();
            let lines = get(a::SIZE).and_then(whole).filter(|n| *n > 0).unwrap_or(if many { 4 } else { 1 });
            if many || lines > 1 {
                put(Prop::Height, tokens(&format!("calc({} * (1.2em + 1px))", lines.min(1000))));
            }
        }
        a::LEGEND => {
            if let Some(how) = get(a::ALIGN).map(str::to_ascii_lowercase).filter(|a| matches!(&**a, "left" | "center" | "right")) {
                put(Prop::JustifySelf, vec![Token::Ident(how.into())]);
            }
        }
        a::HR => {
            if let Some(l) = length(a::WIDTH) {
                put(Prop::Width, vec![l]);
            }
            if let Some(c) = get(a::COLOR).and_then(legacy_color) {
                put(Prop::Color, color(c));
            }
            if let Some(n) = get(a::SIZE).and_then(whole).filter(|n| *n > 0) {
                if get(a::COLOR).is_some() || get(a::NOSHADE).is_some() {
                    for prop in [Prop::BorderTopWidth, Prop::BorderBottomWidth] {
                        put(prop, vec![px(n as f32 / 2.0)]);
                    }
                } else if n == 1 {
                    put(Prop::BorderBottomWidth, vec![px(0.0)]);
                } else {
                    put(Prop::Height, vec![px(n as f32 - 2.0)]);
                }
            }
        }
        a::FONT => {
            if let Some(c) = get(a::COLOR).and_then(legacy_color) {
                put(Prop::Color, color(c));
            }
            if let Some(face) = get(a::FACE) {
                put(Prop::FontFamily, tokens(face));
            }
            if let Some(size) = get(a::SIZE).map(str::trim) {
                let n = match size.chars().next() {
                    Some('+') => whole(&size[1..]).map(|n| 3 + n.min(4)),
                    Some('-') => whole(&size[1..]).map(|n| 3 - n.min(2)),
                    _ => whole(size),
                };
                if let Some(n) = n {
                    let words = ["x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large"];
                    put(Prop::FontSize, vec![Token::Ident(words[(n.clamp(1, 7) - 1) as usize].into())]);
                }
            }
        }
        _ => {}
    }
    out
}

fn number(n: u8) -> Token {
    Token::Number(f32::from(n), true)
}
