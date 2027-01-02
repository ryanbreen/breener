//! Which picture an element shows, and how large it is by itself.

use breener_css::syntax::{tokens, trim, Token};
use breener_css::values::{length, Context};
use breener_css::{Env, Media};
use breener_dom::{a, Document, Element, NodeId};

/// The size that a picture has by itself, where it has one.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Natural {
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// The width of a height of 1, for a picture without a size.
    pub ratio: Option<f32>,
}
impl Natural {
    pub fn ratio(&self) -> Option<f32> {
        match (self.width, self.height) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(w / h),
            _ => self.ratio,
        }
    }
}

/// The address of the picture of an `img`, by its `srcset`, and by the `source` elements before it in a `picture`.
/// WINDOW is the width and how many pixels of the screen are in one of CSS.
pub fn choose(doc: &Document, img: NodeId, window: (f32, f32)) -> Option<String> {
    let e = doc.el(img)?;
    let env = Env { viewport: (window.0, window.0), dark: false, scale: window.1, scripts: false };
    if let Some(parent) = doc.parent(img).filter(|&p| doc.is(p, a::PICTURE)) {
        for s in doc.children(parent).take_while(|&n| n != img).filter(|&n| doc.is(n, a::SOURCE)) {
            let Some(s) = doc.el(s) else { continue };
            let kind = s.attr(a::TYPE).unwrap_or("").trim().to_ascii_lowercase();
            let known = kind.is_empty() || matches!(&*kind, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/svg+xml" | "image/apng");
            if !known || s.attr(a::MEDIA).is_some_and(|m| !Media::read(&tokens(m)).holds(&env)) {
                continue;
            }
            if let Some(url) = s.attr(a::SRCSET).and_then(|set| best(set, s.attr(a::SIZES), None, window)) {
                return Some(url);
            }
        }
    }
    let src = e.attr(a::SRC).map(str::trim).filter(|s| !s.is_empty());
    e.attr(a::SRCSET).and_then(|set| best(set, e.attr(a::SIZES), src, window)).or(src.map(str::to_owned))
}

/// All addresses that an `img` names, for one to show until the right one is there.
pub fn named(doc: &Document, img: NodeId) -> Vec<String> {
    let Some(e) = doc.el(img) else { return Vec::new() };
    let set = e.attr(a::SRCSET).unwrap_or("").split(|c: char| c == ',' || c.is_ascii_whitespace()).filter(|t| t.contains(['/', '.']) && !t.ends_with(['x', 'w'])).map(str::to_owned);
    e.attr(a::SRC).map(|s| s.trim().to_owned()).into_iter().chain(set).filter(|s| !s.is_empty()).collect()
}

/// The smallest picture of a set that is sharp on this screen, or the largest one there is.
fn best(set: &str, sizes: Option<&str>, src: Option<&str>, window: (f32, f32)) -> Option<String> {
    let mut all: Vec<(f32, String)> = Vec::new();
    let mut rest = set.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
    let mut wide = false;
    while !rest.is_empty() {
        let end = rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len());
        let url = rest[..end].trim_end_matches(',');
        let mut how = "";
        if url.len() == end {
            let behind = &rest[end..];
            let comma = behind.find(',').unwrap_or(behind.len());
            how = behind[..comma].trim();
            rest = &behind[comma..];
        } else {
            rest = &rest[end..];
        }
        rest = rest.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        let first = how.split_ascii_whitespace().next().unwrap_or("1x");
        let number = |t: &str| t.parse::<f32>().ok().filter(|n| *n > 0.0);
        let scale = match (first.strip_suffix('w'), first.strip_suffix('x')) {
            (Some(w), _) => {
                wide = true;
                number(w).map(|w| w / slot(sizes, window.0).max(1.0))
            }
            (_, Some(x)) => number(x),
            _ => None,
        };
        all.extend(scale.map(|s| (s, url.to_owned())));
    }
    if let (Some(src), false) = (src, wide) {
        if !all.iter().any(|(s, _)| *s == 1.0) {
            all.push((1.0, src.into()));
        }
    }
    all.sort_by(|x, y| x.0.total_cmp(&y.0));
    all.iter().find(|(s, _)| *s >= window.1 * 0.99).or(all.last()).map(|(_, u)| u.clone())
}

/// The width that `sizes` says the picture will have.
fn slot(sizes: Option<&str>, width: f32) -> f32 {
    let c = Context { viewport: (width, width), ..Context::default() };
    let env = Env { viewport: (width, width), ..Env::default() };
    let t = tokens(sizes.unwrap_or("100vw"));
    for one in breener_css::syntax::commas(&t) {
        let all = breener_css::syntax::words(one);
        let Some(last) = all.last() else { continue };
        let Some(n) = length(last, &c).and_then(|l| l.of(None)) else { continue };
        let media: Vec<Token> = one[..one.len() - last.len()].to_vec();
        if Media::read(trim(&media)).holds(&env) {
            return n;
        }
    }
    width
}

/// The size of an `svg` element by its attributes.
pub fn svg_size(e: &Element) -> Natural {
    let c = Context::default();
    let get = |name| -> Option<f32> {
        let text = e.attr(name)?;
        match text.trim().parse::<f32>() {
            Ok(n) => Some(n),
            Err(_) => length(trim(&tokens(text)), &c)?.of(None),
        }.filter(|n| n.is_finite() && *n >= 0.0)
    };
    let view: Vec<f32> = e.attr(a::VIEWBOX).unwrap_or("").split(|c: char| c == ',' || c.is_ascii_whitespace()).filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect();
    let ratio = match view[..] {
        [_, _, w, h] if w > 0.0 && h > 0.0 => Some(w / h),
        _ => None,
    };
    Natural { width: get(a::WIDTH), height: get(a::HEIGHT), ratio }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_picture_of_a_set() {
        let b = |set: &str, sizes: Option<&str>, scale: f32| best(set, sizes, Some("s"), (1000.0, scale));
        assert_eq!(b("a 1.5x, b 2x", None, 2.0).as_deref(), Some("b"));
        assert_eq!(b("a 1.5x, b 2x", None, 1.0).as_deref(), Some("s"));
        assert_eq!(b("a 300w, b 600w,c 1200w", Some("(max-width: 500px) 100vw, 300px"), 2.0).as_deref(), Some("b"));
        assert_eq!(b("a, b 3x", None, 4.0).as_deref(), Some("b"));
        // A comma inside belongs to the address, as the standard collects up to the next blank.
        assert_eq!(b("a,b 3x", None, 4.0).as_deref(), Some("a,b"));
    }
}
