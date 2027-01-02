//! Drawings in SVG, as far as the pictures of articles go: shapes, lines, colors that run into each other, text,
//! and parts that are used again. What a file asks for and is not here (filters, masks, patterns, and anything that
//! moves) is left out. A drawing opens no other file.

use crate::paint::{Canvas, Ink, Path, Rule, Stop, Stroke};
use crate::Image;
use breener_css::syntax::{tokens, trim, Token};
use breener_css::values::{color, Context};
use breener_css::{Color, Rgba, Style};
use breener_dom::{a, Atom, Document, Element, Kind, NodeId, Ns};
use breener_css::syntax::spell;
use breener_css::DRAWN;
use breener_text::{Fonts, Spec};
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

pub type Matrix = [f32; 6];
pub const SAME: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// First INNER, then OUTER.
pub fn both(outer: Matrix, inner: Matrix) -> Matrix {
    let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (outer, inner);
    [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f]
}

/// What goes down from an element to those in it.
#[derive(Clone)]
struct Look {
    color: Rgba,
    fill: Paint,
    stroke: Paint,
    width: f32,
    cap: u8,
    join: u8,
    miter: f32,
    dashes: Rc<[f32]>,
    dash_start: f32,
    even: bool,
    clip_even: bool,
    fill_part: f32,
    stroke_part: f32,
    /// Of this element and of all around it.
    opacity: f32,
    hidden: bool,
    style: Rc<Style>,
    anchor: u8,
}
#[derive(Clone, PartialEq)]
enum Paint {
    None,
    Is(Rgba),
    Current,
    Server(Rc<str>, Option<Rgba>),
}

struct Rule_ {
    selector: Vec<Simple>,
    weight: u32,
    order: usize,
    set: Vec<(String, String)>,
}
/// The last part of a selector, which alone is looked at.
struct Simple {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

/// The styles that the page gives to the elements of a drawing in it.
pub type Given<'a> = &'a HashMap<NodeId, Rc<Style>>;

pub struct Drawing<'a> {
    given: Option<Given<'a>>,
    doc: &'a Document,
    fonts: Option<&'a Fonts>,
    rules: Vec<Rule_>,
    ids: HashMap<&'a str, NodeId>,
    /// Those elsewhere in the page, when one is asked for that is not in this drawing.
    others: std::cell::OnceCell<HashMap<&'a str, NodeId>>,
    canvas: Canvas,
    /// How many elements may still be drawn, so that parts which use each other come to an end.
    left: u32,
}

/// Draw the `svg` element ROOT in so many pixels. TEXT is the style around it, for `currentColor` and for fonts.
pub fn draw(doc: &Document, root: NodeId, (w, h): (u32, u32), text: &Rc<Style>, fonts: Option<&Fonts>, given: Option<Given>) -> Image {
    let mut d = Drawing { given, doc, fonts, rules: Vec::new(), ids: HashMap::new(), others: Default::default(), canvas: Canvas::new(w as usize, h as usize), left: 200_000 };
    for n in std::iter::once(root).chain(doc.all(root)) {
        let Some(e) = doc.el(n) else { continue };
        if let Some(id) = e.attr(a::ID) {
            d.ids.entry(id).or_insert(n);
        }
        if e.name == a::STYLE {
            read_rules(&doc.text(n), &mut d.rules);
        }
    }
    d.rules.sort_by_key(|r| (r.weight, r.order));
    let fill = match text.fill {
        Color::Is(c) => Paint::Is(c),
        Color::Current => Paint::Current,
    };
    let look = Look {
        color: text.color,
        fill,
        stroke: Paint::None,
        width: 1.0,
        cap: 0,
        join: 0,
        miter: 4.0,
        dashes: Rc::new([]),
        dash_start: 0.0,
        even: false,
        clip_even: false,
        fill_part: 1.0,
        stroke_part: 1.0,
        opacity: 1.0,
        hidden: false,
        style: text.clone(),
        anchor: 0,
    };
    if let Some(e) = doc.el(root) {
        let m = view(e, (w as f32, h as f32), true);
        let size = view_size(e).unwrap_or((w as f32, h as f32));
        let look = d.look(root, e, &look);
        d.children(root, m, &look, size, 0);
    }
    d.canvas.image()
}

/// Write out the abbreviations that a file defines before its first element, as `<!ENTITY name "value">`. What they
/// make of it is never longer than a few times the file.
fn own_words<'t>(head: &str, text: &'t str) -> Cow<'t, str> {
    let mut all: HashMap<&str, &str> = HashMap::new();
    for one in head.split("<!ENTITY").skip(1).take(500) {
        let Some((name, rest)) = one.trim_start().split_once(|c: char| c.is_ascii_whitespace()) else { continue };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
        if let Some(value) = rest[1..].split(quote).next() {
            all.entry(name).or_insert(value);
        }
    }
    let mut text = Cow::Borrowed(text);
    let most = text.len() * 4 + 100_000;
    // One can use another.
    for _ in 0..3 {
        if all.is_empty() || !text.contains('&') {
            break;
        }
        let mut out = String::with_capacity(text.len());
        for (n, part) in text.split('&').enumerate() {
            let value = part.split_once(';').and_then(|(name, rest)| Some((*all.get(name)?, rest)));
            match value {
                Some((value, rest)) if n > 0 && out.len() < most => {
                    out.push_str(value);
                    out.push_str(rest);
                }
                _ => {
                    if n > 0 {
                        out.push('&');
                    }
                    out.push_str(part);
                }
            }
        }
        text = Cow::Owned(out);
    }
    text
}

/// A whole file.
pub fn read(bytes: &[u8]) -> Option<(Document, NodeId)> {
    let text = String::from_utf8_lossy(bytes);
    // The parser of HTML reads the elements of SVG with their own names, and never fails.
    let at = text.find("<svg").or_else(|| text.find(":svg").and_then(|n| text[..n].rfind('<')))?;
    let doc = breener_html::parse(&own_words(&text[..at], &text[at..]));
    let root = doc.all(doc.root()).find(|n| doc.el(*n).is_some_and(|e| e.name == a::SVG && e.ns == Ns::Svg))?;
    Some((doc, root))
}

fn numbers(text: &str) -> Vec<f32> {
    let mut s = Scan(text.as_bytes(), 0);
    let mut out = Vec::new();
    while let Some(n) = s.number() {
        out.push(n);
        if out.len() > 100_000 {
            break;
        }
    }
    out
}
fn view_size(e: &Element) -> Option<(f32, f32)> {
    match numbers(e.attr(Atom::new("viewBox"))?)[..] {
        [_, _, w, h] if w > 0.0 && h > 0.0 => Some((w, h)),
        _ => None,
    }
}
/// What puts the view box of an element into a room of this size.
fn view(e: &Element, (w, h): (f32, f32), is_root: bool) -> Matrix {
    let Some([x, y, vw, vh]) = e.attr(Atom::new("viewBox")).map(numbers).and_then(|n| <[f32; 4]>::try_from(n).ok()) else {
        // Without one, a unit is a pixel of CSS, and the room can have more of its own.
        let own = |name: Atom| e.attr(name).and_then(|v| length(v, 0.0)).filter(|n| *n > 0.0);
        return match (is_root, own(a::WIDTH), own(a::HEIGHT)) {
            (true, Some(ow), Some(oh)) => [w / ow, 0.0, 0.0, h / oh, 0.0, 0.0],
            _ => SAME,
        };
    };
    if vw <= 0.0 || vh <= 0.0 {
        return SAME;
    }
    let keep = e.attr(Atom::new("preserveAspectRatio")).unwrap_or("").trim();
    let (sx, sy) = (w / vw, h / vh);
    if keep.starts_with("none") {
        return [sx, 0.0, 0.0, sy, -x * sx, -y * sy];
    }
    let s = if keep.ends_with("slice") { sx.max(sy) } else { sx.min(sy) };
    let part = |low: &str, high: &str| if keep.contains(low) { 0.0 } else if keep.contains(high) { 1.0 } else { 0.5 };
    let (px, py) = (part("xMin", "xMax"), part("YMin", "YMax"));
    [s, 0.0, 0.0, s, (w - vw * s) * px - x * s, (h - vh * s) * py - y * s]
}

/// A length in the units of the drawing. WHOLE is what a percentage is of.
fn length(text: &str, whole: f32) -> Option<f32> {
    let t = text.trim();
    let end = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))).unwrap_or(t.len());
    // The `e` of `em` is no exponent.
    let end = if t[..end].ends_with(['e', 'E']) { end - 1 } else { end };
    let n: f32 = t[..end].parse().ok().filter(|n: &f32| n.is_finite())?;
    Some(n * match t[end..].trim() {
        "" | "px" => 1.0,
        "%" => whole / 100.0,
        "em" | "rem" => 16.0,
        "ex" => 8.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    })
}

fn read_rules(text: &str, out: &mut Vec<Rule_>) {
    let mut rest = String::with_capacity(text.len());
    let mut t = text;
    while let Some(at) = t.find("/*") {
        rest.push_str(&t[..at]);
        t = t[at..].find("*/").map_or("", |end| &t[at + end + 2..]);
    }
    rest.push_str(t);
    for part in rest.split('}').take(20_000) {
        let Some((names, body)) = part.rsplit_once('{') else { continue };
        let set: Vec<(String, String)> = body.split(';').filter_map(|d| d.split_once(':')).map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().trim_end_matches("!important").trim().to_owned())).collect();
        for name in names.split(',') {
            let last = name.split_whitespace().next_back().unwrap_or("");
            if last.is_empty() || last.contains([':', '[', '@', '>']) {
                continue;
            }
            let mut own = Simple { tag: None, id: None, classes: Vec::new() };
            let mut start = 0;
            let ends = last.char_indices().skip(1).filter(|(_, c)| matches!(c, '.' | '#')).map(|(n, _)| n).chain([last.len()]);
            for end in ends {
                match (&last[start..end], last.as_bytes()[start]) {
                    (s, b'.') => own.classes.push(s[1..].into()),
                    (s, b'#') => own.id = Some(s[1..].into()),
                    ("*", _) => {}
                    (s, _) => own.tag = Some(s.into()),
                }
                start = end;
            }
            let weight = u32::from(own.id.is_some()) * 10_000 + own.classes.len() as u32 * 100 + u32::from(own.tag.is_some());
            out.push(Rule_ { selector: vec![own], weight, order: out.len(), set: set.clone() });
        }
    }
}

impl<'a> Drawing<'a> {
    fn set(&self, look: &mut Look, name: &str, value: &str) {
        let v = value.trim();
        if v == "inherit" {
            return;
        }
        let paint = || -> Option<Paint> {
            if v == "none" || v == "transparent" {
                return Some(Paint::None);
            }
            if v.eq_ignore_ascii_case("currentcolor") {
                return Some(Paint::Current);
            }
            if let Some(rest) = v.strip_prefix("url(") {
                let (name, after) = rest.split_once(')')?;
                let name = name.trim().trim_matches(['"', '\'']).trim_start_matches('#');
                return Some(Paint::Server(name.into(), read_color(after)));
            }
            read_color(v).map(Paint::Is)
        };
        let part = || length(v, 1.0).map(|n| n.clamp(0.0, 1.0));
        match name {
            "color" => look.color = read_color(v).unwrap_or(look.color),
            "fill" => look.fill = paint().unwrap_or(look.fill.clone()),
            "stroke" => look.stroke = paint().unwrap_or(look.stroke.clone()),
            "stroke-width" => look.width = length(v, 100.0).filter(|n| *n >= 0.0).unwrap_or(look.width),
            "stroke-linecap" => look.cap = match v { "round" => 1, "square" => 2, _ => 0 },
            "stroke-linejoin" => look.join = match v { "round" => 1, "bevel" => 2, _ => 0 },
            "stroke-miterlimit" => look.miter = length(v, 1.0).filter(|n| *n >= 1.0).unwrap_or(look.miter),
            "stroke-dasharray" => {
                let all = if v == "none" { Vec::new() } else { numbers(v) };
                let good = all.iter().all(|n| *n >= 0.0) && all.iter().sum::<f32>() > 0.0 && all.len() < 1000;
                look.dashes = if good { all.into() } else { Rc::new([]) };
            }
            "stroke-dashoffset" => look.dash_start = length(v, 100.0).unwrap_or(0.0),
            "fill-rule" => look.even = v == "evenodd",
            "clip-rule" => look.clip_even = v == "evenodd",
            "fill-opacity" => look.fill_part = part().unwrap_or(look.fill_part),
            "stroke-opacity" => look.stroke_part = part().unwrap_or(look.stroke_part),
            "opacity" => look.opacity *= part().unwrap_or(1.0),
            "visibility" => look.hidden = v != "visible",
            "text-anchor" => look.anchor = match v { "middle" => 1, "end" => 2, _ => 0 },
            "font-size" => {
                if let Some(n) = length(v, look.style.font_size).filter(|n| *n > 0.0) {
                    let mut s = (*look.style).clone();
                    s.font_size = n;
                    look.style = Rc::new(s);
                }
            }
            "font-weight" => {
                let mut s = (*look.style).clone();
                s.font_weight = match v { "bold" | "bolder" => 700, "normal" => 400, v => v.parse().unwrap_or(s.font_weight) };
                look.style = Rc::new(s);
            }
            "font-style" => {
                let mut s = (*look.style).clone();
                s.italic = v != "normal";
                look.style = Rc::new(s);
            }
            "font-family" => {
                use breener_css::style::Family;
                let mut s = (*look.style).clone();
                s.font_family = v.split(',').map(|f| f.trim().trim_matches(['"', '\''])).filter(|f| !f.is_empty()).map(|f| match &*f.to_ascii_lowercase() {
                    "serif" => Family::Serif,
                    "sans-serif" => Family::Sans,
                    "monospace" => Family::Mono,
                    name => Family::Name(name.into()),
                }).collect::<Vec<_>>().into();
                look.style = Rc::new(s);
            }
            _ => {}
        }
    }

    fn look(&self, n: NodeId, e: &Element, around: &Look) -> Look {
        let mut look = around.clone();
        for at in &e.attrs {
            self.set(&mut look, at.name.as_str(), &at.value);
        }
        if let Some(own) = self.given.and_then(|g| g.get(&n)) {
            // All rules of the page were asked. What differs from the element around this one was said about it.
            let up = self.doc.parent(n).and_then(|p| self.given?.get(&p));
            for (name, plain) in DRAWN {
                if let Some(v) = own.custom.get(*name).filter(|v| up.is_none_or(|u| u.custom.get(*name) != Some(v))) {
                    self.set(&mut look, plain, &spell(v));
                }
            }
            if up.is_none_or(|u| u.color != own.color) {
                look.color = own.color;
            }
            look.opacity = around.opacity * own.opacity;
            look.hidden = own.visibility != breener_css::style::Visibility::Visible;
            look.style = own.clone();
            return look;
        }
        // What a rule says about opacity replaces the attribute, and does not come on top of it.
        let mut later: Vec<(&str, &str)> = Vec::new();
        for r in &self.rules {
            let hit = r.selector.iter().any(|s| {
                s.tag.as_deref().is_none_or(|t| t == e.name.as_str()) && s.id.as_deref().is_none_or(|i| e.attr(a::ID) == Some(i)) && s.classes.iter().all(|c| e.classes().any(|own| own == c))
            });
            if hit {
                later.extend(r.set.iter().map(|(n, v)| (n.as_str(), v.as_str())));
            }
        }
        let inline = e.attr(a::STYLE).unwrap_or("");
        later.extend(inline.split(';').filter_map(|d| d.split_once(':')).map(|(n, v)| (n.trim(), v.trim())));
        if later.iter().any(|(n, _)| *n == "opacity") {
            look.opacity = around.opacity;
            if let Some(at) = later.iter().rposition(|(n, _)| *n == "opacity") {
                let keep = later[at];
                later.retain(|(n, _)| *n != "opacity");
                later.push(keep);
            }
        }
        later.iter().for_each(|(n, v)| self.set(&mut look, n, v));
        look
    }
    /// One property that does not go down, from wherever it is set.
    fn own(&self, e: &Element, name: &str) -> Option<String> {
        let inline = e.attr(a::STYLE).unwrap_or("").split(';').filter_map(|d| d.split_once(':')).find(|(n, _)| n.trim() == name).map(|(_, v)| v.trim().to_owned());
        inline.or_else(|| self.rules.iter().rev().find(|r| r.selector.iter().any(|s| {
            s.tag.as_deref().is_none_or(|t| t == e.name.as_str()) && s.id.as_deref().is_none_or(|i| e.attr(a::ID) == Some(i)) && s.classes.iter().all(|c| e.classes().any(|own| own == c))
        }) && r.set.iter().any(|(n, _)| n == name)).and_then(|r| r.set.iter().find(|(n, _)| n == name)).map(|(_, v)| v.clone()))
            .or_else(|| e.attr(Atom::new(name)).map(str::to_owned))
    }

    fn children(&mut self, n: NodeId, m: Matrix, look: &Look, size: (f32, f32), depth: u32) {
        let doc = self.doc;
        for c in doc.children(n) {
            self.element(c, m, look, size, depth + 1);
        }
    }

    fn element(&mut self, n: NodeId, m: Matrix, around: &Look, size: (f32, f32), depth: u32) {
        let doc = self.doc;
        let Some(e) = doc.el(n).filter(|e| e.ns == Ns::Svg) else { return };
        if self.left == 0 || depth > 60 {
            return;
        }
        self.left -= 1;
        let name = e.name.as_str();
        if matches!(name, "defs" | "symbol" | "clipPath" | "mask" | "marker" | "pattern" | "linearGradient" | "radialGradient" | "style" | "title" | "desc" | "metadata" | "filter" | "script") {
            return;
        }
        let gone = self.given.and_then(|g| g.get(&n)).is_some_and(|s| s.display == breener_css::style::Display::None);
        if gone || self.own(e, "display").as_deref() == Some("none") {
            return;
        }
        let look = self.look(n, e, around);
        let m = self.own(e, "transform").map_or(m, |t| both(m, transform(&t)));
        let before = self.own(e, "clip-path").and_then(|c| {
            let name = c.strip_prefix("url(")?.split(')').next()?.trim().trim_matches(['"', '\'']).trim_start_matches('#').to_owned();
            let clip = self.named(name.as_str())?;
            let path = self.clip(clip, m, &look, size);
            Some(self.canvas.clip(&path, if look.clip_even { Rule::Even } else { Rule::Winding }))
        });
        let num = |name: &str, whole: f32| e.attr(Atom::new(name)).and_then(|v| length(v, whole)).unwrap_or(0.0);
        match name {
            "g" | "a" => self.children(n, m, &look, size, depth),
            "switch" => {
                if let Some(first) = doc.children(n).find(|c| doc.el(*c).is_some_and(|e| e.ns == Ns::Svg && e.attr(Atom::new("requiredExtensions")).is_none())) {
                    self.element(first, m, &look, size, depth + 1);
                }
            }
            "svg" => {
                let w = e.attr(a::WIDTH).and_then(|v| length(v, size.0)).unwrap_or(size.0);
                let h = e.attr(a::HEIGHT).and_then(|v| length(v, size.1)).unwrap_or(size.1);
                let m = both(both(m, [1.0, 0.0, 0.0, 1.0, num("x", size.0), num("y", size.1)]), view(e, (w, h), false));
                self.children(n, m, &look, view_size(e).unwrap_or((w, h)), depth);
            }
            "use" => {
                let href = e.attr(a::HREF).or_else(|| e.any_attr(a::HREF)).unwrap_or("");
                let Some(what) = self.named(href.trim().trim_start_matches('#')) else { return };
                let m = both(m, [1.0, 0.0, 0.0, 1.0, num("x", size.0), num("y", size.1)]);
                let Some(own) = doc.el(what) else { return };
                if own.name.as_str() == "symbol" {
                    let w = e.attr(a::WIDTH).and_then(|v| length(v, size.0)).unwrap_or(size.0);
                    let h = e.attr(a::HEIGHT).and_then(|v| length(v, size.1)).unwrap_or(size.1);
                    let m = if view_size(own).is_some() { both(m, view(own, (w, h), false)) } else { m };
                    let look = self.look(what, own, &look);
                    self.children(what, m, &look, view_size(own).unwrap_or((w, h)), depth);
                } else {
                    self.element(what, m, &look, size, depth + 1);
                }
            }
            "text" => self.text(n, m, &look, size),
            _ => {
                if let Some(path) = shape(e, size) {
                    self.paint(&path, m, &look);
                }
            }
        }
        if let Some(before) = before {
            self.canvas.set_clip(before);
        }
    }

    /// The element with this name, here or anywhere in the page.
    fn named(&self, name: &str) -> Option<NodeId> {
        if let Some(&n) = self.ids.get(name) {
            return Some(n);
        }
        let all = self.others.get_or_init(|| {
            let mut out = HashMap::new();
            for n in self.doc.all(self.doc.root()) {
                if let Some(id) = self.doc.el(n).filter(|e| e.ns == Ns::Svg).and_then(|e| e.attr(a::ID)) {
                    out.entry(id).or_insert(n);
                }
            }
            out
        });
        all.get(name).copied()
    }

    fn clip(&self, n: NodeId, m: Matrix, look: &Look, size: (f32, f32)) -> Path {
        let mut out = Path::default();
        let Some(e) = self.doc.el(n) else { return out };
        let m = self.own(e, "transform").map_or(m, |t| both(m, transform(&t)));
        for c in self.doc.children(n) {
            let Some(mut own) = self.doc.el(c) else { continue };
            let mut m = self.own(own, "transform").map_or(m, |t| both(m, transform(&t)));
            if own.name.as_str() == "use" {
                let href = own.attr(a::HREF).or_else(|| own.any_attr(a::HREF)).unwrap_or("");
                let num = |name: &str| own.attr(Atom::new(name)).and_then(|v| length(v, 0.0)).unwrap_or(0.0);
                m = both(m, [1.0, 0.0, 0.0, 1.0, num("x"), num("y")]);
                match self.named(href.trim().trim_start_matches('#')).and_then(|n| self.doc.el(n)) {
                    Some(e) => own = e,
                    None => continue,
                }
            }
            if let Some(p) = shape(own, size) {
                out.join(&p.turned(m));
            }
        }
        let _ = look;
        out
    }

    fn ink(&self, paint: &Paint, look: &Look, part: f32, path: &Path, m: Matrix) -> Option<Ink> {
        let fade = part * look.opacity;
        let (name, other) = match paint {
            Paint::None => return None,
            Paint::Is(c) => return Some(Ink::Flat(c.faded(fade))),
            Paint::Current => return Some(Ink::Flat(look.color.faded(fade))),
            Paint::Server(name, other) => (name, other),
        };
        let plain = || other.map(|c| Ink::Flat(c.faded(fade)));
        let Some(n) = self.named(&**name) else { return plain() };
        let Some(e) = self.doc.el(n) else { return plain() };
        // What one gradient leaves out it takes from the one that it names.
        let mut chain = vec![n];
        while let Some(next) = chain.last().and_then(|n| self.doc.el(*n)).and_then(|e| e.attr(a::HREF).or_else(|| e.any_attr(a::HREF))).and_then(|h| self.named(h.trim().trim_start_matches('#'))) {
            if chain.contains(&next) || chain.len() > 10 {
                break;
            }
            chain.push(next);
        }
        let attr = |name: &str| { let name = Atom::new(name); chain.iter().filter_map(|n| self.doc.el(*n)).find_map(|e| e.attr(name)) };
        let mut stops: Vec<Stop> = Vec::new();
        let from = chain.iter().find(|n| self.doc.children(**n).any(|c| self.doc.el(c).is_some_and(|e| e.name.as_str() == "stop")))?;
        for c in self.doc.children(*from) {
            let Some(e) = self.doc.el(c).filter(|e| e.name.as_str() == "stop") else { continue };
            let at = e.attr(Atom::new("offset")).and_then(|v| length(v, 1.0)).unwrap_or(0.0).clamp(0.0, 1.0);
            let color = self.own(e, "stop-color").map_or(Some(Rgba::BLACK), |c| if c.eq_ignore_ascii_case("currentcolor") { Some(look.color) } else { read_color(&c) }).unwrap_or(Rgba::BLACK);
            let part = self.own(e, "stop-opacity").and_then(|v| length(&v, 1.0)).unwrap_or(1.0);
            let at = stops.last().map_or(at, |s: &Stop| at.max(s.at));
            stops.push(Stop { at, color: color.faded(part * fade) });
        }
        let boxed = attr("gradientUnits") != Some("userSpaceOnUse");
        let (x0, y0, x1, y1) = path.bounds()?;
        let size = if boxed { (1.0, 1.0) } else { (self.canvas.w as f32, self.canvas.h as f32) };
        let unit = if boxed { [(x1 - x0).max(1e-6), 0.0, 0.0, (y1 - y0).max(1e-6), x0, y0] } else { SAME };
        let m = both(m, unit);
        let m = attr("gradientTransform").map_or(m, |t| both(m, transform(t)));
        let num = |name: &str, other: f32, whole: f32| attr(name).and_then(|v| length(v, whole)).unwrap_or(other * whole);
        let spread = match attr("spreadMethod") { Some("repeat") => 1, Some("reflect") => 2, _ => 0 };
        let back = invert(m)?;
        Some(if e.name.as_str() == "radialGradient" {
            let (cx, cy, r) = (num("cx", 0.5, size.0), num("cy", 0.5, size.1), num("r", 0.5, size.0));
            let (fx, fy) = (attr("fx").and_then(|v| length(v, size.0)).unwrap_or(cx), attr("fy").and_then(|v| length(v, size.1)).unwrap_or(cy));
            Ink::Round { back, center: (cx, cy), focus: (fx, fy), r, stops, spread }
        } else {
            let (x1, y1, x2, y2) = (num("x1", 0.0, size.0), num("y1", 0.0, size.1), num("x2", 1.0, size.0), num("y2", 0.0, size.1));
            Ink::Straight { back, from: (x1, y1), to: (x2, y2), stops, spread }
        })
    }

    fn paint(&mut self, path: &Path, m: Matrix, look: &Look) {
        if look.hidden || look.opacity <= 0.0 {
            return;
        }
        if let Some(ink) = self.ink(&look.fill, look, look.fill_part, path, m) {
            self.canvas.fill(&path.turned(m), if look.even { Rule::Even } else { Rule::Winding }, &ink);
        }
        if look.width > 0.0 {
            if let Some(ink) = self.ink(&look.stroke, look, look.stroke_part, path, m) {
                let stroke = Stroke { width: look.width, cap: look.cap, join: look.join, miter: look.miter, dashes: look.dashes.clone(), start: look.dash_start };
                self.canvas.fill(&path.stroked(&stroke, m), Rule::Winding, &ink);
            }
        }
    }

    fn text(&mut self, n: NodeId, m: Matrix, look: &Look, size: (f32, f32)) {
        let Some(fonts) = self.fonts else { return };
        // The pieces with their own places and looks.
        let mut pieces: Vec<(String, Look, Option<f32>, Option<f32>, f32, f32)> = Vec::new();
        self.spans(n, look, size, &mut pieces, 0);
        let (mut x, mut y) = (0.0, 0.0);
        let mut at = 0;
        while at < pieces.len() {
            // A piece with a place of its own starts a part that is set as one.
            let end = (at + 1..pieces.len()).find(|k| pieces[*k].2.is_some()).unwrap_or(pieces.len());
            let wide: f32 = pieces[at..end].iter().map(|p| self.width(fonts, &p.0, &p.1) + p.4).sum();
            x = pieces[at].2.unwrap_or(x) - match pieces[at].1.anchor { 1 => wide / 2.0, 2 => wide, _ => 0.0 };
            for (text, look, _, py, dx, dy) in pieces[at..end].to_vec() {
                y = py.unwrap_or(y) + dy;
                x += dx;
                let mut path = Path::default();
                x = self.glyphs(fonts, &text, &look, (x, y), &mut path);
                self.paint(&path, m, &look);
            }
            at = end;
        }
    }
    #[allow(clippy::type_complexity)]
    fn spans(&self, n: NodeId, look: &Look, size: (f32, f32), out: &mut Vec<(String, Look, Option<f32>, Option<f32>, f32, f32)>, depth: u32) {
        let Some(e) = self.doc.el(n) else { return };
        let num = |name: &str, whole: f32| e.attr(Atom::new(name)).and_then(|v| v.split([' ', ',']).next().and_then(|v| length(v, whole)));
        let mut own = (num("x", size.0), num("y", size.1), num("dx", size.0).unwrap_or(0.0), num("dy", size.1).unwrap_or(0.0));
        for c in self.doc.children(n) {
            match self.doc.kind(c) {
                Kind::Text(t) => {
                    let mut text = t.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
                    if t.starts_with(|c: char| c.is_ascii_whitespace()) && !out.is_empty() && !text.is_empty() {
                        text.insert(0, ' ');
                    }
                    if t.ends_with(|c: char| c.is_ascii_whitespace()) && self.doc.next(c).is_some() {
                        text.push(' ');
                    }
                    if !text.trim().is_empty() {
                        out.push((text, look.clone(), own.0.take(), own.1.take(), std::mem::take(&mut own.2), std::mem::take(&mut own.3)));
                    }
                }
                Kind::Element(e) if e.ns == Ns::Svg && depth < 20 && matches!(e.name.as_str(), "tspan" | "a" | "textPath") => {
                    let look = self.look(c, e, look);
                    let first = out.len();
                    self.spans(c, &look, size, out, depth + 1);
                    if let Some(p) = out.get_mut(first) {
                        p.2 = p.2.or(own.0.take());
                        p.3 = p.3.or(own.1.take());
                        p.4 += std::mem::take(&mut own.2);
                        p.5 += std::mem::take(&mut own.3);
                    }
                }
                _ => {}
            }
        }
    }
    fn width(&self, fonts: &Fonts, text: &str, look: &Look) -> f32 {
        let mut sum = 0.0;
        let spec = Spec::of(&look.style);
        for c in text.chars() {
            if let Some(font) = fonts.face(&spec, c).and_then(|f| fonts.font(f.number)) {
                sum += f32::from(font.advance_units(font.glyph_for(c as u32))) / f32::from(font.units_per_em()) * look.style.font_size;
            }
        }
        sum
    }
    fn glyphs(&self, fonts: &Fonts, text: &str, look: &Look, (mut x, y): (f32, f32), out: &mut Path) -> f32 {
        let spec = Spec::of(&look.style);
        for c in text.chars() {
            let Some(font) = fonts.face(&spec, c).and_then(|f| fonts.drawn(f.number, text)) else { continue };
            x = glyph(&font, c, look.style.font_size, (x, y), out);
        }
        x
    }
}

/// Words on a line that begins at 0, 0, moved by M.
#[allow(clippy::too_many_arguments)]
pub fn words(fonts: &Fonts, font: u16, text: &str, (size, spacing): (f32, f32), (slant, bold): (bool, bool), color: Rgba, m: Matrix, (w, h): (u32, u32)) -> Image {
    let mut path = Path::default();
    if let Some(font) = fonts.drawn(font, text) {
        let mut x = 0.0;
        for c in text.chars() {
            x = glyph(&font, c, size, (x, 0.0), &mut path) + spacing;
        }
    }
    let m = if slant { both(m, [1.0, 0.0, -0.2, 1.0, 0.0, 0.0]) } else { m };
    let mut canvas = Canvas::new(w as usize, h as usize);
    canvas.fill(&path.turned(m), Rule::Winding, &Ink::Flat(color));
    if bold {
        canvas.fill(&path.turned(both(m, [1.0, 0.0, 0.0, 1.0, size / 24.0, 0.0])), Rule::Winding, &Ink::Flat(color));
    }
    canvas.image()
}

/// The lines of one letter, which the pen begins at X and Y, and where it goes from there.
fn glyph(font: &breener_text::Font, c: char, size: f32, (x, y): (f32, f32), out: &mut Path) -> f32 {
    let g = font.glyph_for(c as u32);
    let scale = size / f32::from(font.units_per_em());
    if let Ok(outline) = font.glyph_outline(g) {
        for c in outline.contours().filter(|c| c.len() > 1) {
            let at = |n: usize| { let p = &c[n % c.len()]; ((x + p.x * scale, y - p.y * scale), p.on_curve) };
            let half = |p: (f32, f32), q: (f32, f32)| ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            // A contour can start between two points, neither of which is on the line.
            let first = (0..c.len()).find(|n| at(*n).1).unwrap_or(0);
            let start = if at(first).1 { at(first).0 } else { half(at(0).0, at(c.len() - 1).0) };
            let skip = usize::from(at(first).1);
            out.go(start);
            let mut bend: Option<(f32, f32)> = None;
            for n in first + skip..first + c.len() {
                let (p, on) = at(n);
                match (bend, on) {
                    (None, true) => out.to(p),
                    (Some(b), true) => { out.quad(b, b, p); bend = None; }
                    (None, false) => bend = Some(p),
                    (Some(b), false) => { out.quad(b, b, half(b, p)); bend = Some(p); }
                }
            }
            if let Some(b) = bend {
                out.quad(b, b, start);
            }
            out.close();
        }
    }
    x + f32::from(font.advance_units(g)) * scale
}

fn read_color(text: &str) -> Option<Rgba> {
    let t = tokens(text);
    let own = trim(&t);
    if own.is_empty() || matches!(own, [Token::Ident(n)] if n.eq_ignore_ascii_case("none")) {
        return None;
    }
    match color(own, &Context::default())? {
        Color::Is(c) => Some(c),
        Color::Current => None,
    }
}

/// The path of an element that is a shape.
fn shape(e: &Element, size: (f32, f32)) -> Option<Path> {
    let get = |name: &str, whole: f32| e.attr(Atom::new(name)).and_then(|v| length(v, whole));
    let num = |name: &str, whole: f32| get(name, whole).unwrap_or(0.0);
    let mut p = Path::default();
    match e.name.as_str() {
        "path" => path(e.attr(Atom::new("d")).unwrap_or(""), &mut p),
        "rect" => {
            let (x, y, w, h) = (num("x", size.0), num("y", size.1), num("width", size.0), num("height", size.1));
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let (rx, ry) = (get("rx", size.0), get("ry", size.1));
            let (rx, ry) = (rx.or(ry).unwrap_or(0.0).clamp(0.0, w / 2.0), ry.or(rx).unwrap_or(0.0).clamp(0.0, h / 2.0));
            p.rect((x, y, w, h), [(rx, ry); 4]);
        }
        "circle" | "ellipse" => {
            let r = num("r", size.0);
            let (rx, ry) = if e.name.as_str() == "circle" { (r, r) } else { (num("rx", size.0), num("ry", size.1)) };
            if rx <= 0.0 || ry <= 0.0 {
                return None;
            }
            p.rect((num("cx", size.0) - rx, num("cy", size.1) - ry, rx * 2.0, ry * 2.0), [(rx, ry); 4]);
        }
        "line" => {
            p.go((num("x1", size.0), num("y1", size.1)));
            p.to((num("x2", size.0), num("y2", size.1)));
        }
        name @ ("polyline" | "polygon") => {
            let all = numbers(e.attr(Atom::new("points")).unwrap_or(""));
            for (n, c) in all.chunks_exact(2).enumerate() {
                if n == 0 { p.go((c[0], c[1])) } else { p.to((c[0], c[1])) }
            }
            if name == "polygon" {
                p.close();
            }
        }
        _ => return None,
    }
    Some(p)
}

struct Scan<'a>(&'a [u8], usize);
impl Scan<'_> {
    fn skip(&mut self) {
        while matches!(self.0.get(self.1), Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b',')) {
            self.1 += 1;
        }
    }
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.1;
        let mut at = start;
        let get = |n: usize| self.0.get(n).copied().unwrap_or(0);
        if matches!(get(at), b'+' | b'-') {
            at += 1;
        }
        let digits = at;
        while get(at).is_ascii_digit() {
            at += 1;
        }
        let mut count = at - digits;
        if get(at) == b'.' {
            at += 1;
            let more = at;
            while get(at).is_ascii_digit() {
                at += 1;
            }
            count += at - more;
        }
        if count == 0 {
            return None;
        }
        if matches!(get(at), b'e' | b'E') && (get(at + 1).is_ascii_digit() || matches!(get(at + 1), b'+' | b'-') && get(at + 2).is_ascii_digit()) {
            at += 2;
            while get(at).is_ascii_digit() {
                at += 1;
            }
        }
        self.1 = at;
        std::str::from_utf8(&self.0[start..at]).ok()?.parse().ok().filter(|n: &f32| n.is_finite())
    }
    /// The 0 or 1 of an arc, which can stand without anything behind it.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let own = match self.0.get(self.1)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.1 += 1;
        Some(own)
    }
    fn two(&mut self) -> Option<(f32, f32)> {
        Some((self.number()?, self.number()?))
    }
}

/// Path data. It is drawn up to the first mistake.
fn path(text: &str, p: &mut Path) {
    let mut s = Scan(text.as_bytes(), 0);
    let (mut at, mut start) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    let mut command = 0u8;
    // The second point of the last curve, for one that goes on smoothly.
    let (mut cubic, mut quad): (Option<(f32, f32)>, Option<(f32, f32)>) = (None, None);
    let mut steps = 0;
    loop {
        s.skip();
        let Some(&b) = s.0.get(s.1) else { return };
        if b.is_ascii_alphabetic() {
            command = b;
            s.1 += 1;
        } else if command == 0 || matches!(command, b'z' | b'Z') {
            return;
        }
        steps += 1;
        if steps > 500_000 {
            return;
        }
        let relative = command.is_ascii_lowercase();
        let o = if relative { at } else { (0.0, 0.0) };
        let plus = |q: (f32, f32)| (q.0 + o.0, q.1 + o.1);
        let mut next = (None, None);
        let ok = match command.to_ascii_uppercase() {
            b'M' => s.two().map(|q| {
                at = plus(q);
                start = at;
                p.go(at);
                command = if relative { b'l' } else { b'L' };
            }),
            b'L' => s.two().map(|q| { at = plus(q); p.to(at); }),
            b'H' => s.number().map(|x| { at.0 = x + o.0; p.to(at); }),
            b'V' => s.number().map(|y| { at.1 = y + o.1; p.to(at); }),
            b'Z' => {
                p.close();
                at = start;
                Some(())
            }
            b'C' => (|| {
                let (a, b, c) = (plus(s.two()?), plus(s.two()?), plus(s.two()?));
                p.cubic(at, a, b, c);
                (next.0, at) = (Some(b), c);
                Some(())
            })(),
            b'S' => (|| {
                let (b, c) = (plus(s.two()?), plus(s.two()?));
                let a = cubic.map_or(at, |l| (2.0 * at.0 - l.0, 2.0 * at.1 - l.1));
                p.cubic(at, a, b, c);
                (next.0, at) = (Some(b), c);
                Some(())
            })(),
            b'Q' => (|| {
                let (a, b) = (plus(s.two()?), plus(s.two()?));
                p.quad(at, a, b);
                (next.1, at) = (Some(a), b);
                Some(())
            })(),
            b'T' => s.two().map(|q| {
                let b = plus(q);
                let a = quad.map_or(at, |l| (2.0 * at.0 - l.0, 2.0 * at.1 - l.1));
                p.quad(at, a, b);
                (next.1, at) = (Some(a), b);
            }),
            b'A' => (|| {
                let (r, turn) = (s.two()?, s.number()?);
                let (large, sweep) = (s.flag()?, s.flag()?);
                let end = plus(s.two()?);
                arc(p, at, r, turn, large, sweep, end);
                at = end;
                Some(())
            })(),
            _ => None,
        };
        if ok.is_none() {
            return;
        }
        (cubic, quad) = next;
    }
}

/// An arc of an ellipse, as the implementation notes of SVG find its center (section B.2.4).
fn arc(p: &mut Path, from: (f32, f32), (rx, ry): (f32, f32), turn: f32, large: bool, sweep: bool, to: (f32, f32)) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        return p.to(to);
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
    let over = (x / rx).powi(2) + (y / ry).powi(2);
    if over > 1.0 {
        (rx, ry) = (rx * over.sqrt(), ry * over.sqrt());
    }
    let down = (rx * y).powi(2) + (ry * x).powi(2);
    let k = (((rx * ry).powi(2) - down).max(0.0) / down.max(1e-12)).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let center = (cos * cx - sin * cy + (from.0 + to.0) / 2.0, sin * cx + cos * cy + (from.1 + to.1) / 2.0);
    let first = ((y - cy) / ry).atan2((x - cx) / rx);
    let last = ((-y - cy) / ry).atan2((-x - cx) / rx);
    let mut way = last - first;
    let whole = std::f32::consts::TAU;
    if sweep && way < 0.0 {
        way += whole;
    } else if !sweep && way > 0.0 {
        way -= whole;
    }
    let count = (way.abs() / (whole / 8.0)).ceil().max(1.0) as usize;
    let step = way / count as f32;
    let handle = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |x: f32, y: f32| (center.0 + cos * x * rx - sin * y * ry, center.1 + sin * x * rx + cos * y * ry);
    let mut at = from;
    for n in 0..count {
        let (a, b) = (first + step * n as f32, first + step * (n + 1) as f32);
        let end = if n + 1 == count { to } else { point(b.cos(), b.sin()) };
        p.cubic(at, point(a.cos() - handle * a.sin(), a.sin() + handle * a.cos()), point(b.cos() + handle * b.sin(), b.sin() - handle * b.cos()), end);
        at = end;
    }
}

fn transform(text: &str) -> Matrix {
    let mut m = SAME;
    for part in text.split(')').take(1000) {
        let Some((name, inside)) = part.split_once('(') else { continue };
        let n = numbers(&inside.replace("deg", " ").replace("px", " "));
        let get = |at: usize, other: f32| n.get(at).copied().unwrap_or(other);
        let own = match name.trim_start_matches([' ', ',', '\t', '\n', '\r']).trim() {
            "translate" => [1.0, 0.0, 0.0, 1.0, get(0, 0.0), get(1, 0.0)],
            "scale" => { let s = get(0, 1.0); [s, 0.0, 0.0, get(1, s), 0.0, 0.0] }
            "rotate" => {
                let (sin, cos) = get(0, 0.0).to_radians().sin_cos();
                let (x, y) = (get(1, 0.0), get(2, 0.0));
                [cos, sin, -sin, cos, x - cos * x + sin * y, y - sin * x - cos * y]
            }
            "skewX" => [1.0, 0.0, get(0, 0.0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, get(0, 0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            "matrix" if n.len() == 6 => [n[0], n[1], n[2], n[3], n[4], n[5]],
            _ => continue,
        };
        m = both(m, own);
    }
    m
}
pub fn invert([a, b, c, d, e, f]: Matrix) -> Option<Matrix> {
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)])
}
