//! What the value of each property means, and what the short properties stand for.
//!
//! A value stays a list of tokens until an element asks for it. `set` then reads it into the element's style. The
//! same function says whether a declaration is any good when the sheet is read, so the two cannot differ.

use crate::style::*;
use crate::syntax::{commas, function, split, trim, words, Token};
use crate::values::{angle, color, length, number, part, pixels, whole, Color, Context, Len, Rgba};
use breener_dom::Atom;
use std::rc::Rc;

fn word(t: &[Token]) -> Option<String> {
    match t {
        [Token::Ident(w)] => Some(w.to_ascii_lowercase()),
        _ => None,
    }
}
fn is(t: &[Token], w: &str) -> bool {
    matches!(t, [token] if token.is_ident(w))
}
/// A length or a part, and not below 0.
fn positive(t: &[Token], c: &Context) -> Option<Len> {
    length(t, c).filter(|l| !matches!(l, Len::Px(n) | Len::Part(n) if *n < 0.0))
}
fn size(t: &[Token], c: &Context) -> Option<Len> {
    if let Some((name, inside)) = function(t) {
        if name == "fit-content" {
            return Some(Len::FitContent(Some(Rc::new(positive(inside, c)?))));
        }
    }
    match word(t).as_deref() {
        Some("auto") => Some(Len::Auto),
        Some("min-content" | "-webkit-min-content" | "-moz-min-content") => Some(Len::MinContent),
        Some("max-content" | "-webkit-max-content" | "-moz-max-content" | "intrinsic") => Some(Len::MaxContent),
        Some("fit-content" | "-webkit-fit-content" | "-moz-fit-content") => Some(Len::FitContent(None)),
        Some("stretch" | "-webkit-fill-available" | "-moz-available") => Some(Len::Stretch),
        Some(_) => None,
        None => positive(t, c),
    }
}
fn border_width(t: &[Token], c: &Context) -> Option<f32> {
    Some(match word(t).as_deref() {
        Some("thin") => 1.0,
        Some("medium") => 3.0,
        Some("thick") => 5.0,
        Some(_) => return None,
        None => pixels(t, c).filter(|n| *n >= 0.0)?,
    })
}

fn families(t: &[Token]) -> Option<Rc<[Family]>> {
    commas(t).into_iter().map(|f| {
        if let [Token::Str(name)] = f {
            return Some(Family::Name(name.clone()));
        }
        let names: Option<Vec<&str>> = f.iter().filter(|t| **t != Token::Space).map(|t| if let Token::Ident(n) = t { Some(&**n) } else { None }).collect();
        let name = names.filter(|n| !n.is_empty())?.join(" ");
        Some(match &*name.to_ascii_lowercase() {
            "serif" | "-webkit-serif" => Family::Serif,
            "sans-serif" => Family::Sans,
            "system-ui" | "-apple-system" | "blinkmacsystemfont" | "ui-sans-serif" => Family::System,
            "ui-rounded" => Family::Rounded,
            "ui-serif" => Family::SystemSerif,
            "monospace" => Family::Mono,
            "ui-monospace" => Family::Code,
            "cursive" => Family::Cursive,
            "fantasy" => Family::Fantasy,
            "math" => Family::Math,
            "emoji" | "fangsong" => Family::Serif,
            _ => Family::Name(name.into()),
        })
    }).collect::<Option<Vec<_>>>().map(Rc::from)
}

fn place(t: &[Token]) -> Option<Place> {
    let all: Vec<&[Token]> = words(t).into_iter().filter(|w| !is(w, "safe") && !is(w, "unsafe") && !is(w, "first") && !is(w, "legacy")).collect();
    let safe = words(t).iter().any(|w| is(w, "safe"));
    match all[..] {
        [one] => Place::read(one).map(|p| match p {
            Place::Center if safe => Place::SafeCenter,
            Place::End | Place::SelfEnd | Place::Right if safe => Place::SafeEnd,
            Place::FlexEnd if safe => Place::SafeFlexEnd,
            p => p,
        }),
        [last, base] if is(last, "last") && is(base, "baseline") => Some(Place::LastBaseline),
        [] if !t.is_empty() => Some(Place::Normal),
        _ => None,
    }
}

/// One side of a place, such as `right 10px` or `50%`.
fn side(t: &[Token], c: &Context, ends: [&str; 2]) -> Option<Len> {
    let all = words(t);
    let (base, move_by) = match all[..] {
        [one] => (one, None),
        [one, by] => (one, Some(length(by, c)?)),
        _ => return None,
    };
    let base = match word(base).as_deref() {
        Some("center") if move_by.is_none() => return Some(Len::Part(0.5)),
        Some(w) if w == ends[0] => 0.0,
        Some(w) if w == ends[1] => 1.0,
        Some(_) => return None,
        None => return if move_by.is_none() { length(base, c) } else { None },
    };
    Some(match (base == 1.0, move_by) {
        (false, None) => Len::Part(0.0),
        (true, None) => Len::Part(1.0),
        (false, Some(by)) => by,
        (true, Some(Len::Px(n))) => Len::Mix(-n, 1.0),
        (true, Some(Len::Part(p))) => Len::Part(1.0 - p),
        (true, Some(Len::Mix(n, p))) => Len::Mix(-n, 1.0 - p),
        (true, Some(_)) => return None,
    })
}
/// A place as its two sides.
fn sides(t: &[Token]) -> Option<(Vec<Token>, Vec<Token>)> {
    let all = words(t);
    let (x, y) = (["left", "right", "x-start", "x-end"], ["top", "bottom", "y-start", "y-end"]);
    let across = |w: &[Token]| word(w).is_some_and(|w| x.contains(&&*w));
    let down = |w: &[Token]| word(w).is_some_and(|w| y.contains(&&*w));
    let center = || vec![Token::Ident("center".into())];
    let pair = |a: &[Token], b: &[Token]| [a, &[Token::Space], b].concat();
    Some(match all[..] {
        [one] if down(one) => (center(), one.to_vec()),
        [one] => (one.to_vec(), center()),
        [a, b] if down(a) || across(b) => {
            if across(a) || down(b) {
                return None;
            }
            (b.to_vec(), a.to_vec())
        }
        [a, b] => (a.to_vec(), b.to_vec()),
        [a, by, b] if across(a) => (pair(a, by), b.to_vec()),
        [a, by, b] if down(a) && (across(b) || is(b, "center")) => (b.to_vec(), pair(a, by)),
        [a, p, b, q] if across(a) && down(b) => (pair(a, p), pair(b, q)),
        [a, p, b, q] if down(a) && across(b) => (pair(b, q), pair(a, p)),
        _ => return None,
    })
}

/// The shape, the size, and the place of a round gradient, or the start and the place of one that goes around.
fn spread(t: &[Token], around: bool, c: &Context) -> Option<(Spread, f32)> {
    let all = words(t);
    let end = all.iter().position(|w| is(w, "at")).unwrap_or(all.len());
    let at = match all.get(end + 1..) {
        Some(rest) if !rest.is_empty() => {
            let (x, y) = sides(&rest.join(&Token::Space))?;
            (side(&x, c, ["left", "right"])?, side(&y, c, ["top", "bottom"])?)
        }
        _ => (Len::Part(0.5), Len::Part(0.5)),
    };
    let before = &all[..end];
    if around {
        return match before {
            [] => Some((Spread::Around { at }, 0.0)),
            [from, turn] if is(from, "from") => Some((Spread::Around { at }, angle(turn, c)?)),
            _ => None,
        };
    }
    let (mut circle, mut reach, mut sizes) = (None, None, Vec::new());
    for w in before {
        match word(w).as_deref() {
            Some("circle") => circle = Some(true),
            Some("ellipse") => circle = Some(false),
            Some(w @ ("closest-side" | "closest-corner" | "farthest-side" | "farthest-corner")) => reach = Some(Reach::To { far: w.starts_with('f'), corner: w.ends_with("corner") }),
            Some(_) => return None,
            None => sizes.push(positive(w, c)?),
        }
    }
    let reach = match &sizes[..] {
        [] => reach.unwrap_or(Reach::To { far: true, corner: true }),
        [r] => { circle = Some(true); Reach::Is(r.clone(), r.clone()) }
        [x, y] => Reach::Is(x.clone(), y.clone()),
        _ => return None,
    };
    Some((Spread::Round { circle: circle.unwrap_or(false), reach, at }, 0.0))
}

fn gradient(name: &str, t: &[Token], c: &Context) -> Option<Gradient> {
    let around = name.ends_with("conic-gradient");
    let (round, repeats) = match name {
        "conic-gradient" => (false, false),
        "repeating-conic-gradient" => (false, true),
        "linear-gradient" | "-webkit-linear-gradient" | "-moz-linear-gradient" => (false, false),
        "repeating-linear-gradient" => (false, true),
        "radial-gradient" | "-webkit-radial-gradient" => (true, false),
        "repeating-radial-gradient" => (true, true),
        _ => return None,
    };
    let mut parts = commas(t);
    let mut out = Gradient { shape: Spread::Straight, angle: 180.0, corner: None, repeats, stops: Vec::new() };
    // The colors are mixed as they are, wherever the page wants to have them mixed.
    let mut first = *parts.first()?;
    let mix = words(first).iter().scan(0, |at, w| { let own = *at; *at += w.len() + 1; Some((own, is(w, "in"))) }).find(|w| w.1).map(|w| w.0);
    if let Some(n) = mix {
        first = trim(&first[..n]);
        if first.is_empty() {
            parts.remove(0);
        }
    }
    if round || around {
        let old = name.starts_with('-');
        let usual = Spread::Round { circle: false, reach: Reach::To { far: true, corner: true }, at: (Len::Part(0.5), Len::Part(0.5)) };
        (out.shape, out.angle) = (if around { Spread::Around { at: (Len::Part(0.5), Len::Part(0.5)) } } else { usual }, 0.0);
        if words(first).first().is_some_and(|w| color(w, c).is_none()) {
            if let Some(s) = spread(first, around, c).map_or_else(|| old.then_some(None), |s| Some(Some(s)))? {
                (out.shape, out.angle) = s;
            }
            parts.remove(0);
        }
    } else if first.is_empty() {
    } else if let Some(turn) = angle(first, c).filter(|_| first.len() == 1 || function(first).is_some()) {
        out.angle = if name.starts_with('-') { 90.0 - turn } else { turn };
        parts.remove(0);
    } else {
        let mut ws: Vec<String> = words(first).into_iter().filter_map(word).collect();
        let old = name.starts_with('-');
        if ws.first().is_some_and(|w| w == "to") && !old || old && ws.iter().any(|w| ["top", "left", "right", "bottom"].contains(&&**w)) {
            ws.retain(|w| w != "to");
            let has = |w: &str| ws.iter().any(|o| o == w);
            let (mut x, mut y) = (f32::from(has("right")) - f32::from(has("left")), f32::from(has("bottom")) - f32::from(has("top")));
            if old {
                (x, y) = (-x, -y);
            }
            match (x == 0.0, y == 0.0) {
                (true, _) => out.angle = if y < 0.0 { 0.0 } else { 180.0 },
                (_, true) => out.angle = if x < 0.0 { 270.0 } else { 90.0 },
                _ => out.corner = Some((x, y)),
            }
            parts.remove(0);
        }
    }
    for stop in parts {
        let all = words(stop);
        // A place alone moves the middle between two colors, which is left where it is.
        let place = |w: &[Token]| if around { angle(w, c).map(|a| Len::Part(a / 360.0)).or_else(|| part(w, c).map(Len::Part)) } else { length(w, c) };
        if all.len() == 1 && place(all[0]).is_some() {
            continue;
        }
        let is = all.iter().find_map(|w| color(w, c))?;
        let places: Vec<Len> = all.iter().filter_map(|w| place(w)).collect();
        if places.len() + 1 != all.len() || places.len() > 2 {
            return None;
        }
        if places.is_empty() {
            out.stops.push((is, None));
        }
        out.stops.extend(places.into_iter().map(|p| (is, Some(p))));
    }
    (out.stops.len() >= 2).then_some(out)
}

fn image(t: &[Token], c: &Context) -> Option<Image> {
    match t {
        [Token::Url(u)] => return Some(Image::Url(u.clone())),
        t if is(t, "none") => return Some(Image::None),
        _ => {}
    }
    let (name, inside) = function(t)?;
    match name {
        "url" | "src" => match inside {
            [Token::Str(u)] | [Token::Url(u)] => Some(Image::Url(u.clone())),
            _ => None,
        },
        "image-set" | "-webkit-image-set" => {
            let first = *commas(inside).first()?;
            match words(first).first()? {
                [Token::Str(u)] => Some(Image::Url(u.clone())),
                w => image(w, c),
            }
        }
        name => gradient(name, inside, c).map(|g| Image::Gradient(Rc::new(g))),
    }
}

fn each<T>(t: &[Token], read: impl Fn(&[Token]) -> Option<T>) -> Option<Rc<[T]>> {
    commas(t).into_iter().map(read).collect::<Option<Vec<T>>>().map(Rc::from)
}

fn shadow(t: &[Token], c: &Context) -> Option<Shadow> {
    let (mut inset, mut is_color, mut sizes) = (false, None, Vec::new());
    for w in words(t) {
        if is(w, "inset") {
            inset = true;
        } else if let Some(px) = pixels(w, c) {
            sizes.push(px);
        } else {
            is_color = Some(color(w, c).filter(|_| is_color.is_none())?);
        }
    }
    if !(2..=4).contains(&sizes.len()) {
        return None;
    }
    let get = |n: usize| sizes.get(n).copied().unwrap_or(0.0);
    Some(Shadow { inset, x: get(0), y: get(1), blur: get(2).max(0.0), spread: get(3), color: is_color.unwrap_or(Color::Current) })
}

fn transforms(t: &[Token], c: &Context) -> Option<Rc<[Transform]>> {
    if is(t, "none") {
        return Some(Rc::new([]));
    }
    words(t).into_iter().map(|w| {
        let (name, inside) = function(w)?;
        let args = commas(inside);
        let (x, y) = (*args.first()?, args.get(1).copied());
        let n = |n: usize| args.get(n).and_then(|a| part(a, c));
        Some(match name {
            "translate" | "translate3d" => Transform::Move(length(x, c)?, y.map_or(Some(Len::ZERO), |y| length(y, c))?),
            "translatex" => Transform::Move(length(x, c)?, Len::ZERO),
            "translatey" => Transform::Move(Len::ZERO, length(x, c)?),
            "scale" | "scale3d" => Transform::Scale(n(0)?, if y.is_some() { n(1)? } else { n(0)? }),
            "scalex" => Transform::Scale(n(0)?, 1.0),
            "scaley" => Transform::Scale(1.0, n(0)?),
            "rotate" | "rotatez" => Transform::Turn(angle(x, c)?),
            "matrix" if args.len() == 6 => Transform::Matrix([n(0)?, n(1)?, n(2)?, n(3)?, n(4)?, n(5)?]),
            "translatez" | "perspective" => Transform::Move(Len::ZERO, Len::ZERO),
            "skewx" | "skew" if y.is_none() => Transform::Matrix([1.0, 0.0, angle(x, c)?.to_radians().tan(), 1.0, 0.0, 0.0]),
            "skewy" => Transform::Matrix([1.0, angle(x, c)?.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            "skew" | "rotatex" | "rotatey" | "rotate3d" | "scalez" | "matrix3d" => Transform::Turn(0.0),
            _ => return None,
        })
    }).collect::<Option<Vec<_>>>().map(Rc::from)
}

/// The steps of `filter` (Filter Effects 1, section 12.1).
fn filters(t: &[Token], c: &Context) -> Option<Rc<[Filter]>> {
    if is(t, "none") {
        return Some(Rc::new([]));
    }
    words(t).into_iter().map(|w| {
        if matches!(w, [Token::Url(_)]) {
            return Some(Filter::Nothing);
        }
        let (name, inside) = function(w)?;
        let n = || if trim(inside).is_empty() { Some(1.0) } else { part(inside, c).map(|n| n.max(0.0)) };
        let same = |k: f32, add: f32| Filter::Colors([k, 0.0, 0.0, add, 0.0, k, 0.0, add, 0.0, 0.0, k, add]);
        // Between a picture and what it becomes.
        let blend = |to: [f32; 9], a: f32| {
            let one = |r: usize, k: usize| to[r * 3 + k] * a + if r == k { 1.0 - a } else { 0.0 };
            Filter::Colors([one(0, 0), one(0, 1), one(0, 2), 0.0, one(1, 0), one(1, 1), one(1, 2), 0.0, one(2, 0), one(2, 1), one(2, 2), 0.0])
        };
        Some(match name {
            "brightness" => same(n()?, 0.0),
            "contrast" => { let n = n()?; same(n, 0.5 - 0.5 * n) }
            "invert" => { let n = n()?.min(1.0); same(1.0 - 2.0 * n, n) }
            "opacity" => Filter::Opacity(n()?.min(1.0)),
            "grayscale" => { let g = [0.2126, 0.7152, 0.0722]; blend([g[0], g[1], g[2], g[0], g[1], g[2], g[0], g[1], g[2]], n()?.min(1.0)) }
            "sepia" => blend([0.393, 0.769, 0.189, 0.349, 0.686, 0.168, 0.272, 0.534, 0.131], n()?.min(1.0)),
            "saturate" => { let g = [0.213, 0.715, 0.072]; blend([g[0], g[1], g[2], g[0], g[1], g[2], g[0], g[1], g[2]], 1.0 - n()?) }
            "hue-rotate" => {
                let (sin, cos) = if trim(inside).is_empty() { (0.0, 1.0) } else { angle(inside, c)?.to_radians().sin_cos() };
                Filter::Colors([
                    0.213 + cos * 0.787 - sin * 0.213, 0.715 - cos * 0.715 - sin * 0.715, 0.072 - cos * 0.072 + sin * 0.928, 0.0,
                    0.213 - cos * 0.213 + sin * 0.143, 0.715 + cos * 0.285 + sin * 0.140, 0.072 - cos * 0.072 - sin * 0.283, 0.0,
                    0.213 - cos * 0.213 - sin * 0.787, 0.715 - cos * 0.715 + sin * 0.715, 0.072 + cos * 0.928 + sin * 0.072, 0.0,
                ])
            }
            "blur" | "drop-shadow" => Filter::Nothing,
            _ => return None,
        })
    }).collect::<Option<Vec<_>>>().map(Rc::from)
}

fn content(t: &[Token]) -> Option<Content> {
    match word(t).as_deref() {
        Some("normal") => return Some(Content::Normal),
        Some("none") => return Some(Content::None),
        _ => {}
    }
    // What stands behind a `/` is for those who do not see.
    let shown = *split(t, |t| *t == Token::Delim('/')).first()?;
    let parts = words(shown).into_iter().map(|w| Some(match w {
        [Token::Str(s)] => ContentPart::Text(s.clone()),
        [Token::Url(u)] => ContentPart::Image(u.clone()),
        [Token::Ident(w)] => match &*w.to_ascii_lowercase() {
            "open-quote" => ContentPart::OpenQuote,
            "close-quote" => ContentPart::CloseQuote,
            "no-open-quote" => ContentPart::NoOpenQuote,
            "no-close-quote" => ContentPart::NoCloseQuote,
            _ => return None,
        },
        w => {
            let (name, inside) = function(w)?;
            let args = commas(inside);
            let ident = |n: usize| args.get(n).and_then(|a| if let [Token::Ident(w)] = a { Some(w.clone()) } else { None });
            let decimal = || Rc::from("decimal");
            match name {
                "attr" => ContentPart::Attr(Atom::new(&ident(0)?.to_ascii_lowercase())),
                "counter" => ContentPart::Counter(ident(0)?, None, ident(1).unwrap_or_else(decimal)),
                "counters" => {
                    let Some([Token::Str(between)]) = args.get(1) else { return None };
                    ContentPart::Counter(ident(0)?, Some(between.clone()), ident(2).unwrap_or_else(decimal))
                }
                "url" => match inside {
                    [Token::Str(u)] => ContentPart::Image(u.clone()),
                    _ => return None,
                },
                "linear-gradient" | "image-set" => ContentPart::Text("".into()),
                _ => return None,
            }
        }
    })).collect::<Option<Vec<_>>>()?;
    (!parts.is_empty()).then(|| Content::Parts(parts.into()))
}

fn counters(t: &[Token], c: &Context, missing: i32) -> Option<Rc<[(Rc<str>, i32)]>> {
    if is(t, "none") {
        return Some(Rc::new([]));
    }
    let mut out: Vec<(Rc<str>, i32)> = Vec::new();
    for w in words(t) {
        match w {
            [Token::Ident(name)] => out.push((name.clone(), missing)),
            w => out.last_mut()?.1 = whole(w, c)?,
        }
    }
    Some(out.into())
}

fn track_size(t: &[Token], c: &Context) -> Option<TrackSize> {
    if let [Token::Dim(n, unit)] = t {
        if &**unit == "fr" {
            return (*n >= 0.0).then_some(TrackSize::Fr(*n));
        }
    }
    size(t, c).filter(|l| !matches!(l, Len::FitContent(_) | Len::Stretch)).map(TrackSize::Len)
}
fn track(t: &[Token], c: &Context) -> Option<Track> {
    match function(t) {
        Some(("minmax", inside)) => {
            let [low, high] = commas(inside)[..] else { return None };
            let low = track_size(low, c).filter(|l| !matches!(l, TrackSize::Fr(_)))?;
            Some(Track::Size(low, track_size(high, c)?))
        }
        Some(("fit-content", inside)) => Some(Track::Fit(positive(inside, c)?)),
        _ => {
            let size = track_size(t, c)?;
            let low = if let TrackSize::Fr(_) = size { TrackSize::Len(Len::Auto) } else { size.clone() };
            Some(Track::Size(low, size))
        }
    }
}
fn line_names(t: &[Token]) -> Option<Vec<Rc<str>>> {
    let [Token::Open('['), inside @ .., Token::Close(']')] = t else { return None };
    words(inside).into_iter().map(|w| if let [Token::Ident(n)] = w { Some(n.clone()) } else { None }).collect()
}
fn tracks(t: &[Token], c: &Context, nested: bool) -> Option<Tracks> {
    let mut out = Tracks { names: vec![Vec::new()], ..Tracks::default() };
    if is(t, "none") || words(t).first().is_some_and(|w| is(w, "subgrid") || is(w, "masonry")) {
        return Some(out);
    }
    for w in words(t) {
        if let Some(names) = line_names(w) {
            out.names.last_mut()?.extend(names);
            continue;
        }
        let Some(("repeat", inside)) = function(w) else {
            out.tracks.push(track(w, c)?);
            out.names.push(Vec::new());
            continue;
        };
        let comma = inside.iter().position(|t| *t == Token::Comma)?;
        let (count, what) = (trim(&inside[..comma]), &inside[comma + 1..]);
        if nested {
            return None;
        }
        let what = tracks(what, c, true)?;
        if what.tracks.is_empty() {
            return None;
        }
        match word(count).as_deref() {
            Some(how @ ("auto-fill" | "auto-fit")) => {
                if out.repeat.is_some() {
                    return None;
                }
                out.repeat = Some((out.tracks.len(), Box::new(what), how == "auto-fit"));
                out.names.push(Vec::new());
            }
            _ => {
                let times = whole(count, c).filter(|n| *n > 0)?.min(1000);
                for _ in 0..times {
                    out.names.last_mut()?.extend(what.names[0].iter().cloned());
                    out.tracks.extend(what.tracks.iter().cloned());
                    out.names.extend(what.names[1..].iter().cloned());
                }
            }
        }
    }
    (!out.tracks.is_empty() || out.repeat.is_some()).then_some(out)
}
fn grid_line(t: &[Token], c: &Context) -> Option<GridLine> {
    if is(t, "auto") {
        return Some(GridLine::Auto);
    }
    let (mut span, mut n, mut name) = (false, None, None);
    for w in words(t) {
        match w {
            w if is(w, "span") => span = true,
            [Token::Ident(own)] if name.is_none() => name = Some(own.clone()),
            w if n.is_none() => n = Some(whole(w, c).filter(|n| *n != 0)?.clamp(-1000, 1000)),
            _ => return None,
        }
    }
    if span {
        return Some(GridLine::Span(n.unwrap_or(1).max(1), name));
    }
    (n.is_some() || name.is_some()).then(|| GridLine::At(n.unwrap_or(1), name))
}

fn list_style(t: &[Token]) -> Option<ListStyle> {
    Some(match t {
        [Token::Str(s)] => ListStyle::Text(s.clone()),
        t if is(t, "none") => ListStyle::None,
        [Token::Ident(name)] => ListStyle::Name(name.to_ascii_lowercase().into()),
        [Token::Function(f), ..] if &**f == "symbols" => ListStyle::Name("disc".into()),
        _ => return None,
    })
}

/// Put a value into a style. False says that it is none for this property.
pub fn set(s: &mut Style, parent: &Style, prop: Prop, t: &[Token], c: &Context) -> bool {
    try_set(s, parent, prop, trim(t), c).is_some()
}

fn try_set(s: &mut Style, parent: &Style, prop: Prop, t: &[Token], c: &Context) -> Option<()> {
    use Prop as P;
    /// Each word as an enum of this name.
    macro_rules! read {
        ($kind:ident) => {
            $kind::read(t)?
        };
    }
    let w = word(t);
    let w = w.as_deref();
    match prop {
        P::Color => s.color = color(t, c)?.with(parent.color),
        P::FontFamily => s.font_family = families(t)?,
        P::FontSize => {
            s.exact_size = match w {
                Some("smaller" | "larger" | "math") => parent.exact_size,
                Some(_) => false,
                None => parent.exact_size || t.iter().any(|t| matches!(t, Token::Dim(_, unit) if !matches!(&**unit, "em" | "ex" | "ch"))),
            };
            s.font_size = match w {
                Some("xx-small") => 9.0,
                Some("x-small") => 10.0,
                Some("small") => 13.0,
                Some("medium") => 16.0,
                Some("large") => 18.0,
                Some("x-large") => 24.0,
                Some("xx-large") => 32.0,
                Some("xxx-large") => 48.0,
                Some("smaller") => parent.font_size / 1.2,
                Some("larger") => parent.font_size * 1.2,
                Some("math") => parent.font_size,
                Some(_) => return None,
                None => positive(t, c)?.exact(Some(parent.font_size))?,
            }.clamp(0.0, 10_000.0);
        }
        P::FontWeight => {
            s.font_weight = match w {
                Some("normal") => 400,
                Some("bold") => 700,
                Some("bolder") => match parent.font_weight { 0..350 => 400, 350..550 => 700, _ => 900 },
                Some("lighter") => match parent.font_weight { 0..550 => 100, 550..750 => 400, _ => 700 },
                Some(_) => return None,
                None => number(t, c).filter(|n| (1.0..=1000.0).contains(n))? as u16,
            }
        }
        P::FontStyle => s.italic = match words(t).first().copied().and_then(word).as_deref() {
            Some("normal") => false,
            Some("italic" | "oblique") => true,
            _ => return None,
        },
        P::FontVariant => s.variant = Variant::read(t).unwrap_or_default(),
        P::FontNumeric => {
            let mut all = Vec::new();
            for w in t.iter().filter(|t| **t != Token::Space) {
                let Token::Ident(w) = w else { return None };
                all.push((match &*w.to_ascii_lowercase() {
                    "normal" => continue,
                    "tabular-nums" => *b"tnum",
                    "proportional-nums" => *b"pnum",
                    "lining-nums" => *b"lnum",
                    "oldstyle-nums" => *b"onum",
                    "slashed-zero" => *b"zero",
                    "ordinal" => *b"ordn",
                    // These need more than one letter for another.
                    "diagonal-fractions" | "stacked-fractions" => continue,
                    _ => return None,
                }, 1));
            }
            s.numeric = all.into();
        }
        P::FontAlternates => {
            let mut all = Vec::new();
            let mut n = 0;
            while n < t.len() {
                if let Token::Function(f) = &t[n] {
                    let end = crate::syntax::past_block(t, n);
                    let kind = crate::FormKind::read(f)?;
                    all.extend(t[n + 1..end].iter().filter_map(|t| if let Token::Ident(name) = t { Some((kind, name.clone())) } else { None }));
                    n = end;
                } else {
                    n += 1;
                }
            }
            s.alternates = all.into();
        }
        P::FontLigatures => {
            s.separate = match w? {
                "none" | "no-common-ligatures" => true,
                "normal" | "common-ligatures" | "no-discretionary-ligatures" | "discretionary-ligatures" | "no-historical-ligatures" | "historical-ligatures" | "no-contextual" | "contextual" => false,
                _ => return None,
            };
        }
        P::FontFeatures => {
            let mut all = Vec::new();
            for one in t.split(|t| *t == Token::Comma).filter(|_| w != Some("normal")) {
                let mut parts = one.iter().filter(|t| **t != Token::Space);
                let Some(Token::Str(name)) = parts.next() else { return None };
                let value = match parts.next() {
                    None => 1,
                    Some(Token::Number(n, true)) if *n >= 0.0 => *n as u16,
                    Some(Token::Ident(w)) if w.eq_ignore_ascii_case("on") => 1,
                    Some(Token::Ident(w)) if w.eq_ignore_ascii_case("off") => 0,
                    _ => return None,
                };
                all.push((name.as_bytes().try_into().ok()?, value));
            }
            s.features = all.into();
        }
        P::FontVariations => {
            let mut weight = None;
            for one in t.split(|t| *t == Token::Comma).filter(|_| w != Some("normal")) {
                let parts: Vec<&Token> = one.iter().filter(|t| **t != Token::Space).collect();
                let [Token::Str(name), value @ ..] = &parts[..] else { return None };
                let value = number(&value.iter().map(|t| (*t).clone()).collect::<Vec<_>>(), c)?;
                if name.len() != 4 {
                    return None;
                }
                if &**name == "wght" {
                    weight = Some(value.clamp(1.0, 1000.0) as u16);
                }
            }
            s.axis_weight = weight;
        }
        P::LineHeight => s.line_height = match w {
            Some("normal") => LineHeight::Normal,
            Some(_) => return None,
            None => match number(t, c) {
                Some(n) => LineHeight::Times(Some(n).filter(|n| *n >= 0.0)?),
                None => LineHeight::Px(positive(t, c)?.exact(Some(s.font_size))?),
            },
        },
        P::LetterSpacing | P::WordSpacing => {
            let n = if w == Some("normal") { 0.0 } else { length(t, c)?.exact(Some(s.font_size))? };
            *(if prop == P::LetterSpacing { &mut s.letter_spacing } else { &mut s.word_spacing }) = n;
        }
        P::TextAlign => s.text_align = match w {
            // What the parent's start is stays so for text that runs the other way.
            Some("match-parent") => match (parent.text_align, parent.is_rtl()) {
                (TextAlign::Start, false) | (TextAlign::End, true) => TextAlign::Left,
                (TextAlign::Start, true) | (TextAlign::End, false) => TextAlign::Right,
                (own, _) => own,
            },
            // The head of a table's column, which stands in the middle where nothing else is asked for.
            Some("-breener-head") => if parent.text_align == TextAlign::Start { TextAlign::Center } else { parent.text_align },
            _ => read!(TextAlign),
        },
        P::TextAlignLast => s.text_align_last = read!(TextAlignLast),
        P::TextIndent => s.text_indent = length(words(t).first()?, c)?,
        P::TextTransform => s.text_transform = read!(TextTransform),
        P::WhiteSpaceCollapse => s.collapse = read!(Collapse),
        P::TextWrapMode => s.wrap = read!(Wrap),
        P::OverflowWrap => s.overflow_wrap = read!(OverflowWrap),
        P::WordBreak => s.word_break = if matches!(w, Some("auto-phrase")) { WordBreak::Normal } else { read!(WordBreak) },
        P::LineBreak => s.line_break = read!(LineBreak),
        P::Hyphens => s.hyphens = read!(Hyphens),
        P::HyphenateCharacter => s.hyphen = match t {
            [Token::Str(own)] => Some(own.clone()),
            _ if w == Some("auto") => None,
            _ => return None,
        },
        P::TabSize => s.tab_size = match number(t, c) {
            Some(n) if n >= 0.0 => (n, false),
            _ => (pixels(t, c).filter(|n| *n >= 0.0)?, true),
        },
        P::Direction => s.direction = read!(Direction),
        P::Visibility => s.visibility = read!(Visibility),
        P::Cursor => {
            let last = *commas(t).last()?;
            s.cursor = Cursor::read(last).or_else(|| word(last).map(|_| Cursor::Default))?;
        }
        P::Appearance => s.plain = w? == "none",
        P::ContainerType => s.container = {
            let mut out = Container::No;
            for t in t.iter().filter(|t| **t != Token::Space) {
                match t {
                    t if t.is_ident("size") => out = Container::Both,
                    t if t.is_ident("inline-size") => out = Container::Width,
                    t if t.is_ident("normal") || t.is_ident("scroll-state") => {}
                    _ => return None,
                }
            }
            out
        },
        P::ContainerName => {
            let names: Option<Vec<Rc<str>>> = t.iter().filter(|t| **t != Token::Space).map(|t| if let Token::Ident(n) = t { Some(n.clone()) } else { None }).collect();
            s.container_name = names.filter(|n| !n.is_empty())?.into_iter().filter(|n| !n.eq_ignore_ascii_case("none")).collect();
        }
        P::PointerEvents => s.pointer_events = if w == Some("none") { PointerEvents::None } else { w.map(|_| PointerEvents::Auto)? },
        P::ListStyleType => s.list_style = list_style(t)?,
        P::ListStylePosition => s.list_position = read!(ListPosition),
        P::ListStyleImage => s.list_image = image(t, c)?,
        P::BorderCollapse => s.border_collapse = read!(BorderCollapse),
        P::BorderSpacing => {
            let all = words(t);
            let x = pixels(all.first()?, c).filter(|n| *n >= 0.0)?;
            let y = all.get(1).map_or(Some(x), |y| pixels(y, c)).filter(|n| *n >= 0.0 && all.len() <= 2)?;
            s.border_spacing = (x, y);
        }
        P::CaptionSide => s.caption_side = match w {
            Some("block-start") => CaptionSide::Top,
            Some("block-end") => CaptionSide::Bottom,
            _ => read!(CaptionSide),
        },
        P::EmptyCells => s.empty_cells = read!(EmptyCells),
        P::Quotes => s.quotes = match w {
            Some("auto") => Quotes::Auto,
            Some("none") => Quotes::None,
            Some(_) => return None,
            None => {
                let all: Vec<Rc<str>> = words(t).into_iter().map(|w| if let [Token::Str(q)] = w { Some(q.clone()) } else { None }).collect::<Option<_>>()?;
                if all.is_empty() || all.len() % 2 != 0 {
                    return None;
                }
                Quotes::Pairs(all.chunks(2).map(|p| (p[0].clone(), p[1].clone())).collect())
            }
        },
        P::ColorScheme => {
            let has = |name: &str| t.iter().any(|t| t.is_ident(name));
            s.dark_scheme = (has("dark"), has("dark") && !has("light"));
        }
        P::Display => {
            s.old_box = matches!(w, Some("-webkit-box" | "-webkit-inline-box"));
            s.display = match w {
            Some("-webkit-box" | "-webkit-flex") => Display::Flex,
            Some("-webkit-inline-box" | "-webkit-inline-flex") => Display::InlineFlex,
            Some("flow" | "run-in") => Display::Block,
            Some("grid-lanes") => Display::Grid,

            Some("ruby-base") => Display::Inline,
            Some("ruby-base-container" | "ruby-text-container") => Display::RubyText,
            Some(_) => read!(Display),
            None => {
                // The long way: outside, inside, and whether it is an item of a list.
                let has = |name: &str| t.iter().any(|t| t.is_ident(name));
                if !t.iter().all(|t| matches!(t, Token::Ident(_) | Token::Space)) || t.is_empty() {
                    return None;
                }
                let inline = has("inline");
                match (has("list-item"), has("flex"), has("grid"), has("table"), has("flow-root")) {
                    (true, ..) => Display::ListItem,
                    (_, true, ..) => if inline { Display::InlineFlex } else { Display::Flex },
                    (_, _, true, ..) => if inline { Display::InlineGrid } else { Display::Grid },
                    (_, _, _, true, _) => if inline { Display::InlineTable } else { Display::Table },
                    (.., true) => if inline { Display::InlineBlock } else { Display::FlowRoot },
                    _ if has("ruby") => Display::Ruby,
                    _ if has("math") => if has("block") { Display::Math } else { Display::InlineMath },
                    _ if has("flow") && (inline || has("block")) => if inline { Display::Inline } else { Display::Block },
                    _ => return None,
                }
            }
        }}
        P::Position => s.position = if w == Some("-webkit-sticky") { Position::Sticky } else { read!(Position) },
        P::Float => s.float = match w {
            Some("inline-start") => if s.is_rtl() { Float::Right } else { Float::Left },
            Some("inline-end") => if s.is_rtl() { Float::Left } else { Float::Right },
            _ => read!(Float),
        },
        P::Clear => s.clear = match w {
            Some("inline-start") => if s.is_rtl() { Clear::Right } else { Clear::Left },
            Some("inline-end") => if s.is_rtl() { Clear::Left } else { Clear::Right },
            _ => read!(Clear),
        },
        P::Top | P::Right | P::Bottom | P::Left | P::InsetInlineStart | P::InsetInlineEnd => {
            let at = match prop { P::Top => 0, P::Right | P::InsetInlineEnd => 1, P::Bottom => 2, _ => 3 };
            s.inset[at] = if w == Some("auto") { Len::Auto } else { length(t, c)? };
        }
        P::ZIndex => s.z_index = if w == Some("auto") { None } else { Some(whole(t, c)?) },
        P::Width => s.width = size(t, c)?,
        P::Height => s.height = size(t, c)?,
        P::MinWidth => s.min_width = size(t, c)?,
        P::MinHeight => s.min_height = size(t, c)?,
        P::MaxWidth => s.max_width = if w == Some("none") { Len::None } else { size(t, c).filter(|l| !l.is_auto())? },
        P::MaxHeight => s.max_height = if w == Some("none") { Len::None } else { size(t, c).filter(|l| !l.is_auto())? },
        P::BoxSizing => s.box_sizing = read!(BoxSizing),
        P::AspectRatio => {
            let auto = t.iter().any(|t| t.is_ident("auto"));
            let rest: Vec<Token> = t.iter().filter(|t| !t.is_ident("auto")).cloned().collect();
            let rest = trim(&rest);
            s.aspect_ratio = if rest.is_empty() { None } else {
                let both = split(rest, |t| *t == Token::Delim('/'));
                let x = number(both[0], c).filter(|n| *n >= 0.0)?;
                let y = both.get(1).map_or(Some(1.0), |y| number(y, c)).filter(|n| *n >= 0.0)?;
                (x > 0.0 && y > 0.0).then_some(((x / y).clamp(1e-5, 1e5), auto))
            };
        }
        P::MarginTop | P::MarginRight | P::MarginBottom | P::MarginLeft | P::MarginInlineStart | P::MarginInlineEnd => {
            let at = match prop { P::MarginTop => 0, P::MarginRight | P::MarginInlineEnd => 1, P::MarginBottom => 2, _ => 3 };
            s.margin[at] = if w == Some("auto") { Len::Auto } else { length(t, c)? };
        }
        P::PaddingTop | P::PaddingRight | P::PaddingBottom | P::PaddingLeft | P::PaddingInlineStart | P::PaddingInlineEnd => {
            let at = match prop { P::PaddingTop => 0, P::PaddingRight | P::PaddingInlineEnd => 1, P::PaddingBottom => 2, _ => 3 };
            s.padding[at] = positive(t, c)?;
        }
        P::BorderTopWidth => s.border_width[0] = border_width(t, c)?,
        P::BorderRightWidth | P::BorderInlineEndWidth => s.border_width[1] = border_width(t, c)?,
        P::BorderBottomWidth => s.border_width[2] = border_width(t, c)?,
        P::BorderLeftWidth | P::BorderInlineStartWidth => s.border_width[3] = border_width(t, c)?,
        P::BorderTopStyle => s.border_style[0] = read!(BorderStyle),
        P::BorderRightStyle | P::BorderInlineEndStyle => s.border_style[1] = read!(BorderStyle),
        P::BorderBottomStyle => s.border_style[2] = read!(BorderStyle),
        P::BorderLeftStyle | P::BorderInlineStartStyle => s.border_style[3] = read!(BorderStyle),
        P::BorderTopColor => s.border_color[0] = color(t, c)?,
        P::BorderRightColor | P::BorderInlineEndColor => s.border_color[1] = color(t, c)?,
        P::BorderBottomColor => s.border_color[2] = color(t, c)?,
        P::BorderLeftColor | P::BorderInlineStartColor => s.border_color[3] = color(t, c)?,
        P::BorderTopLeftRadius | P::BorderTopRightRadius | P::BorderBottomRightRadius | P::BorderBottomLeftRadius => {
            let all = words(t);
            let x = positive(all.first()?, c)?;
            let y = all.get(1).map_or(Some(x.clone()), |y| positive(y, c))?;
            let at = match prop { P::BorderTopLeftRadius => 0, P::BorderTopRightRadius => 1, P::BorderBottomRightRadius => 2, _ => 3 };
            s.radius[at] = (x, y);
        }
        P::OutlineWidth => s.outline_width = border_width(t, c)?,
        P::OutlineStyle => s.outline_style = if w == Some("auto") { BorderStyle::Solid } else { read!(BorderStyle) },
        P::OutlineColor => s.outline_color = if w == Some("invert") { Color::Current } else { color(t, c)? },
        P::OutlineOffset => s.outline_offset = pixels(t, c)?,
        P::OverflowX | P::OverflowY => {
            s.overflow[usize::from(prop == P::OverflowY)] = if w == Some("overlay") { Overflow::Auto } else { read!(Overflow) };
        }
        P::TextOverflow => s.ellipsis = match words(t).last()? {
            w if is(w, "clip") => false,
            w if is(w, "ellipsis") || matches!(w, [Token::Str(_)]) => true,
            _ => return None,
        },
        P::VerticalAlign => s.vertical_align = match w {
            Some("baseline") => VerticalAlign::Baseline,
            Some("sub") => VerticalAlign::Sub,
            Some("super") => VerticalAlign::Super,
            Some("top") => VerticalAlign::Top,
            Some("bottom") => VerticalAlign::Bottom,
            Some("middle" | "-webkit-baseline-middle") => VerticalAlign::Middle,
            Some("text-top") => VerticalAlign::TextTop,
            Some("text-bottom") => VerticalAlign::TextBottom,
            Some(_) => return None,
            None => VerticalAlign::Up(length(t, c)?),
        },
        P::UnicodeBidi => s.unicode_bidi = read!(UnicodeBidi),
        P::BackgroundColor => s.bg_color = color(t, c)?,
        P::BackgroundImage => s.bg_image = each(t, |t| image(t, c))?,
        P::BackgroundPositionX => s.bg_x = each(t, |t| side(t, c, ["left", "right"]))?,
        P::BackgroundPositionY => s.bg_y = each(t, |t| side(t, c, ["top", "bottom"]))?,
        P::BackgroundSize => s.bg_size = each(t, |t| picture_size(t, c))?,
        P::BackgroundRepeat => s.bg_repeat = each(t, picture_repeat)?,
        P::MaskImage => s.mask_image = each(t, |t| image(t, c))?,
        P::MaskPositionX => s.mask_x = each(t, |t| side(t, c, ["left", "right"]))?,
        P::MaskPositionY => s.mask_y = each(t, |t| side(t, c, ["top", "bottom"]))?,
        P::MaskSize => s.mask_size = each(t, |t| picture_size(t, c))?,
        P::MaskRepeat => s.mask_repeat = each(t, picture_repeat)?,
        P::BackgroundOrigin => s.bg_origin = each(t, |t| BoxPart::read(t).filter(|p| *p != BoxPart::Text))?,
        P::BackgroundClip => s.bg_clip = each(t, BoxPart::read)?,
        P::BackgroundAttachment => s.bg_fixed = each(t, |t| match &*word(t)? {
            "fixed" => Some(true),
            "scroll" | "local" => Some(false),
            _ => None,
        })?,
        P::Filter => s.filter = filters(t, c)?,
        P::Rotate => s.rotate = if w == Some("none") { 0.0 } else { angle(t, c).unwrap_or(0.0) },
        P::Scale => s.scale = if w == Some("none") { (1.0, 1.0) } else {
            let all = words(t);
            let x = part(all.first()?, c)?;
            (x, all.get(1).map_or(Some(x), |y| part(y, c))?)
        },
        P::BreakInside => s.whole = match w? { "avoid" | "avoid-column" => true, "auto" | "avoid-page" | "avoid-region" => false, _ => return None },
        P::Opacity => s.opacity = part(t, c)?.clamp(0.0, 1.0),
        P::Transform => s.transform = transforms(t, c)?,
        P::Translate => s.translate = if w == Some("none") { None } else {
            let all = words(t);
            Some((length(all.first()?, c)?, all.get(1).map_or(Some(Len::ZERO), |y| length(y, c))?))
        },
        P::TransformOrigin => {
            let (x, y) = sides(words(t).get(..2).map_or(t, |_| t))?;
            s.transform_origin = (side(&x, c, ["left", "right"])?, side(&y, c, ["top", "bottom"])?);
        }
        P::BoxShadow => s.shadows = if w == Some("none") { Rc::new([]) } else { each(t, |t| shadow(t, c))? },
        P::Isolation => s.isolation = read!(Isolation),
        P::Contain => {
            let mut out = (false, false);
            for word in t.iter().filter(|t| !matches!(t, Token::Space)) {
                let Token::Ident(word) = word else { return None };
                match &*word.to_ascii_lowercase() {
                    "content" | "strict" => out = (true, true),
                    "layout" => out.0 = true,
                    "paint" => out.1 = true,
                    "none" | "style" | "size" | "inline-size" => {}
                    _ => return None,
                }
            }
            s.contain = out;
        }
        P::Clip => s.clip = if w == Some("auto") { None } else {
            let ("rect", inside) = function(t)? else { return None };
            let all = if inside.contains(&Token::Comma) { commas(inside) } else { words(inside) };
            let all: Vec<Len> = all.into_iter().map(|t| if is(t, "auto") { Some(Len::Auto) } else { length(t, c) }).collect::<Option<_>>()?;
            Some(all.try_into().ok()?)
        },
        P::ClipPath => s.clip_path = if w == Some("none") { None } else {
            match function(t) {
                Some(("inset", inside)) => {
                    let inside = split(inside, |t| t.is_ident("round"))[0];
                    Some(four(words(inside))?.map(|t| length(t, c).unwrap_or(Len::ZERO)))
                }
                // Another shape is not drawn, so all of the box shows.
                Some((_, _)) => None,
                None => matches!(t, [Token::Url(_)]).then_some(None)?,
            }
        },
        P::Content => s.content = content(t)?,
        P::CounterReset => s.counter_reset = counters(t, c, 0)?,
        P::CounterIncrement => s.counter_increment = counters(t, c, 1)?,
        P::CounterSet => s.counter_set = counters(t, c, 0)?,
        P::TextDecorationLine => {
            let mut lines = [false; 3];
            for w in words(t) {
                match &*word(w)? {
                    "none" | "blink" => {}
                    "underline" => lines[0] = true,
                    "overline" => lines[1] = true,
                    "line-through" => lines[2] = true,
                    _ => return None,
                }
            }
            s.decoration = lines;
        }
        P::TextDecorationStyle => s.decoration_style = read!(LineStyle),
        P::TextDecorationColor => s.decoration_color = color(t, c)?,
        P::TextDecorationThickness => s.decoration_width = if matches!(w, Some("auto" | "from-font")) { Len::Auto } else { length(t, c)? },
        P::TextUnderlineOffset => s.underline_offset = if w == Some("auto") { None } else { Some(length(t, c)?) },
        P::TableLayout => s.table_layout = read!(TableLayout),
        P::FlexDirection => s.flex_direction = read!(FlexDirection),
        P::FlexWrap => s.flex_wrap = read!(FlexWrap),
        P::FlexGrow => s.flex_grow = number(t, c).filter(|n| *n >= 0.0)?,
        P::FlexShrink => s.flex_shrink = number(t, c).filter(|n| *n >= 0.0)?,
        P::FlexBasis => s.flex_basis = if w == Some("content") { Len::Content } else { size(t, c)? },
        P::Order => s.order = whole(t, c)?,
        P::JustifyContent => s.justify_content = place(t)?,
        P::JustifyItems => s.justify_items = place(t)?,
        P::JustifySelf => s.justify_self = place(t)?,
        P::AlignContent => s.align_content = place(t)?,
        P::AlignItems => s.align_items = place(t)?,
        P::AlignSelf => s.align_self = place(t)?,
        P::RowGap | P::ColumnGap => {
            let gap = if w == Some("normal") { Len::Content } else { positive(t, c)? };
            *(if prop == P::RowGap { &mut s.row_gap } else { &mut s.column_gap }) = gap;
        }
        P::GridTemplateColumns => s.grid_columns = Rc::new(tracks(t, c, false)?),
        P::GridTemplateRows => s.grid_rows = Rc::new(tracks(t, c, false)?),
        P::GridTemplateAreas => s.grid_areas = if w == Some("none") { Rc::new([]) } else {
            let rows: Vec<Vec<Rc<str>>> = words(t).into_iter().map(|row| match row {
                [Token::Str(names)] => Some(names.split_ascii_whitespace().map(|n| Rc::from(if n.starts_with('.') { "." } else { n })).collect()),
                _ => None,
            }).collect::<Option<_>>()?;
            if rows.is_empty() || rows[0].is_empty() || rows.iter().any(|r| r.len() != rows[0].len()) {
                return None;
            }
            rows.into()
        },
        P::GridAutoColumns => s.grid_auto_columns = words(t).into_iter().map(|w| track(w, c)).collect::<Option<Vec<_>>>().filter(|l| !l.is_empty())?.into(),
        P::GridAutoRows => s.grid_auto_rows = words(t).into_iter().map(|w| track(w, c)).collect::<Option<Vec<_>>>().filter(|l| !l.is_empty())?.into(),
        P::GridAutoFlow => {
            let has = |name: &str| t.iter().any(|t| t.is_ident(name));
            if !(has("row") || has("column") || has("dense")) {
                return None;
            }
            s.grid_flow = GridFlow { columns: has("column"), dense: has("dense") };
        }
        P::GridRowStart => s.grid_lines[0] = grid_line(t, c)?,
        P::GridColumnStart => s.grid_lines[1] = grid_line(t, c)?,
        P::GridRowEnd => s.grid_lines[2] = grid_line(t, c)?,
        P::GridColumnEnd => s.grid_lines[3] = grid_line(t, c)?,
        P::ObjectFit => s.object_fit = read!(ObjectFit),
        P::ObjectPosition => {
            let (x, y) = sides(t)?;
            s.object_position = (side(&x, c, ["left", "right"])?, side(&y, c, ["top", "bottom"])?);
        }
        P::ColumnCount => s.column_count = if w == Some("auto") { None } else { Some(whole(t, c).filter(|n| *n > 0)? as u32) },
        P::ColumnWidth => s.column_width = if w == Some("auto") { None } else { Some(pixels(t, c).filter(|n| *n >= 0.0)?) },
        P::ScrollbarWidth => s.bar_width = match w? { "auto" => false, "thin" | "none" => true, _ => return None },
        P::ScrollbarColor => s.bar_color = if w == Some("auto") {
            false
        } else {
            let [thumb, track] = words(t)[..] else { return None };
            color(thumb, c).and(color(track, c))?;
            true
        },
        P::ColumnSpan => s.column_span = match w? { "all" => true, "none" => false, _ => return None },
        P::ColumnRuleWidth => s.rule_width = border_width(t, c)?,
        P::ColumnRuleStyle => s.rule_style = read!(BorderStyle),
        P::ColumnRuleColor => s.rule_color = color(t, c)?,
        P::Control => s.control = w? == "yes",
        P::FieldLines => s.field_lines = Some(crate::values::number(t, c)?),
        P::FieldWidth => s.field = Some(length(t, c)?.of(None)?),
        P::LineClamp => s.line_clamp = if w == Some("none") { None } else { Some(whole(t, c).filter(|n| *n > 0)? as u32) },
        P::Fill => s.fill = if w == Some("none") { Color::Is(Rgba::CLEAR) } else { color(t, c).or(Some(Color::Current).filter(|_| matches!(t, [Token::Url(_), ..])))? },
    }
    Some(())
}

/// One to four values as the four sides.
fn four<T: Clone>(all: Vec<T>) -> Option<[T; 4]> {
    Some(match &all[..] {
        [a] => [a.clone(), a.clone(), a.clone(), a.clone()],
        [a, b] => [a.clone(), b.clone(), a.clone(), b.clone()],
        [a, b, c] => [a.clone(), b.clone(), c.clone(), b.clone()],
        [a, b, c, d] => [a.clone(), b.clone(), c.clone(), d.clone()],
        _ => return None,
    })
}

type Parts = Vec<(Prop, Vec<Token>)>;
fn initial() -> Vec<Token> {
    vec![Token::Ident("initial".into())]
}

/// The longhands of a shorthand, each with its value. None for a name that is no shorthand, and for a bad value.
fn picture_size(t: &[Token], c: &Context) -> Option<BgSize> {
    if is(t, "cover") {
        return Some(BgSize::Cover);
    }
    if is(t, "contain") {
        return Some(BgSize::Contain);
    }
    let all = words(t);
    let read = |t: &[Token]| if is(t, "auto") { Some(Len::Auto) } else { positive(t, c) };
    Some(BgSize::Is(read(all.first()?)?, all.get(1).map_or(Some(Len::Auto), |y| read(y))?))
}
fn picture_repeat(t: &[Token]) -> Option<(Repeat, Repeat)> {
    let one = |t: &[Token]| Some(match &*word(t)? {
        "repeat" => Repeat::Repeat,
        "no-repeat" => Repeat::No,
        "space" => Repeat::Space,
        "round" => Repeat::Round,
        _ => return None,
    });
    Some(match words(t)[..] {
        [w] if is(w, "repeat-x") => (Repeat::Repeat, Repeat::No),
        [w] if is(w, "repeat-y") => (Repeat::No, Repeat::Repeat),
        [w] => (one(w)?, one(w)?),
        [x, y] => (one(x)?, one(y)?),
        _ => return None,
    })
}

pub fn expand(name: &str, t: &[Token]) -> Option<Parts> {
    let t = trim(t);
    let props = longhands(name)?;
    let wide = matches!(word(t).as_deref(), Some("inherit" | "initial" | "unset" | "revert" | "revert-layer"));
    if wide {
        return Some(props.into_iter().map(|p| (p, t.to_vec())).collect());
    }
    // A mask is written as a background is, with a few words of its own.
    if let Some(rest) = name.strip_prefix("mask") {
        let own = ["alpha", "luminance", "match-source", "add", "subtract", "intersect", "exclude", "no-clip"];
        let mut all: Vec<Token> = Vec::new();
        for w in words(t).into_iter().filter(|w| !own.iter().any(|o| is(w, o))) {
            all.extend_from_slice(w);
            all.push(Token::Space);
        }
        let parts = expand(&format!("background{rest}"), &all)?;
        return Some(parts.into_iter().filter_map(|(p, v)| Some((match p {
            Prop::BackgroundImage => Prop::MaskImage,
            Prop::BackgroundPositionX => Prop::MaskPositionX,
            Prop::BackgroundPositionY => Prop::MaskPositionY,
            Prop::BackgroundSize => Prop::MaskSize,
            Prop::BackgroundRepeat => Prop::MaskRepeat,
            _ => return None,
        }, v))).collect());
    }
    let (c, base) = (Context::default(), Style::initial(false));
    let good = |p: Prop, t: &[Token]| set(&mut base.clone(), &base, p, t, &c);
    let all = words(t);
    // Give each word to the first property that takes it and has none yet.
    let assign = |props: &[Prop], all: &[&[Token]]| -> Option<Parts> {
        let mut out: Parts = props.iter().map(|p| (*p, Vec::new())).collect();
        for w in all {
            let slot = out.iter_mut().find(|(p, v)| v.is_empty() && good(*p, w))?;
            slot.1 = w.to_vec();
        }
        for (_, v) in &mut out {
            if v.is_empty() {
                *v = initial();
            }
        }
        (!all.is_empty()).then_some(out)
    };
    let zip = |values: Vec<Vec<Token>>| props.iter().copied().zip(values).collect::<Parts>();
    match name {
        "margin" | "padding" | "inset" | "border-width" | "border-style" | "border-color" => Some(zip(four(all)?.map(<[Token]>::to_vec).into())),
        "margin-block" | "margin-inline" | "padding-block" | "padding-inline" | "inset-block" | "inset-inline" | "overflow" | "gap" | "grid-gap"
        | "border-block-width" | "border-block-style" | "border-block-color" | "border-inline-width" | "border-inline-style" | "border-inline-color"
        | "place-items" | "place-self" | "place-content" => {
            let (x, y) = match all[..] {
                [x] => (x, x),
                [x, y] => (x, y),
                _ => return None,
            };
            Some(zip(vec![x.to_vec(), y.to_vec()]))
        }
        "border-radius" => {
            let both = split(t, |t| *t == Token::Delim('/'));
            let x = four(words(both[0]))?;
            let y = both.get(1).map_or(Some(x), |y| four(words(y)))?;
            Some(zip(x.iter().zip(y).map(|(x, y)| [x, &[Token::Space][..], y].concat()).collect()))
        }
        "border" => {
            let parts = assign(&[Prop::BorderTopWidth, Prop::BorderTopStyle, Prop::BorderTopColor], &all)?;
            Some(props.iter().enumerate().map(|(n, p)| (*p, parts[n / 4].1.clone())).collect())
        }
        "border-top" | "border-right" | "border-bottom" | "border-left" | "border-inline-start" | "border-inline-end" | "border-block-start"
        | "border-block-end" | "outline" | "column-rule" | "flex-flow" | "columns" | "text-decoration" => assign(&props, &all),
        "border-block" | "border-inline" => {
            let parts = assign(&props[..3], &all)?;
            Some(props.iter().enumerate().map(|(n, p)| (*p, parts[n % 3].1.clone())).collect())
        }
        "list-style" => {
            // `none` can be the sign, the picture, or both.
            let nones = all.iter().filter(|w| is(w, "none")).count();
            let rest: Vec<&[Token]> = all.iter().filter(|w| !is(w, "none")).copied().collect();
            let mut out: Parts = props.iter().map(|p| (*p, Vec::new())).collect();
            for w in rest {
                out.iter_mut().find(|(p, v)| v.is_empty() && good(*p, w))?.1 = w.to_vec();
            }
            for (p, v) in &mut out {
                if v.is_empty() {
                    *v = if nones > 0 && *p != Prop::ListStylePosition { vec![Token::Ident("none".into())] } else { initial() };
                }
            }
            (nones <= 2 && !all.is_empty()).then_some(out)
        }
        "font" => {
            if matches!(word(t).as_deref(), Some("caption" | "icon" | "menu" | "message-box" | "small-caption" | "status-bar")) {
                let mut out: Parts = props.iter().map(|p| (*p, initial())).collect();
                out.iter_mut().find(|(p, _)| *p == Prop::FontFamily)?.1 = vec![Token::Ident("system-ui".into())];
                return Some(out);
            }
            let at = all.iter().position(|w| good(Prop::FontSize, w) && !good(Prop::FontWeight, w))?;
            let mut out: Parts = props.iter().map(|p| (*p, initial())).collect();
            let mut put = |p: Prop, v: &[Token]| out.iter_mut().filter(|(own, _)| *own == p).for_each(|(_, own)| *own = v.to_vec());
            for w in &all[..at] {
                if is(w, "normal") || matches!(w, [Token::Percent(_)]) {
                    continue;
                }
                match &*word(w).unwrap_or_default() {
                    "italic" | "oblique" => put(Prop::FontStyle, w),
                    "small-caps" => put(Prop::FontVariant, w),
                    word if word.contains("condensed") || word.contains("expanded") => {}
                    _ if good(Prop::FontWeight, w) => put(Prop::FontWeight, w),
                    _ => return None,
                }
            }
            put(Prop::FontSize, all[at]);
            let mut next = at + 1;
            if matches!(all.get(next), Some([Token::Delim('/')])) {
                put(Prop::LineHeight, all.get(next + 1).filter(|w| good(Prop::LineHeight, w))?);
                next += 2;
            }
            let family: Vec<Token> = all.get(next..)?.join(&Token::Space);
            put(Prop::FontFamily, Some(&family[..]).filter(|f| good(Prop::FontFamily, f))?);
            Some(out)
        }
        "font-variant" => {
            let digits: Vec<Token> = t.iter().filter(|t| matches!(t, Token::Ident(w) if w.ends_with("-nums") || &**w == "slashed-zero" || &**w == "ordinal")).cloned().collect();
            let none = t.iter().any(|t| t.is_ident("none") || t.is_ident("no-common-ligatures"));
            let caps: Vec<Token> = t.iter().filter(|t| t.is_ident("small-caps") || t.is_ident("all-small-caps")).cloned().collect();
            let forms = t.iter().any(|t| matches!(t, Token::Function(_)));
            Some(vec![
                (Prop::FontVariant, if caps.is_empty() { initial() } else { caps }),
                (Prop::FontAlternates, if forms { t.to_vec() } else { initial() }),
                (Prop::FontNumeric, if digits.is_empty() { initial() } else { digits }),
                (Prop::FontLigatures, if none { vec![Token::Ident("none".into())] } else { initial() }),
            ])
        }
        "container" => {
            let at = t.iter().position(|t| *t == Token::Delim('/'));
            let kind = at.map_or_else(initial, |n| trim(&t[n + 1..]).to_vec());
            Some(vec![(Prop::ContainerName, trim(&t[..at.unwrap_or(t.len())]).to_vec()), (Prop::ContainerType, kind)])
        }
        "white-space" => {
            let (collapse, wrap) = match word(t).as_deref() {
                Some("normal") => ("collapse", "wrap"),
                Some("nowrap") => ("collapse", "nowrap"),
                Some("pre") => ("preserve", "nowrap"),
                Some("pre-wrap" | "-moz-pre-wrap") => ("preserve", "wrap"),
                Some("pre-line") => ("preserve-breaks", "wrap"),
                Some("break-spaces") => ("break-spaces", "wrap"),
                _ => return assign(&props, &all),
            };
            Some(zip(vec![vec![Token::Ident(collapse.into())], vec![Token::Ident(wrap.into())]]))
        }
        "text-wrap" => good(Prop::TextWrapMode, t).then(|| vec![(Prop::TextWrapMode, t.to_vec())]),
        "flex" => {
            let (mut grow, mut shrink, mut basis) = (None, None, None);
            match word(t).as_deref() {
                Some("none") => (grow, shrink, basis) = (Some(0.0), Some(0.0), Some(vec![Token::Ident("auto".into())])),
                _ => {
                    for (n, w) in all.iter().enumerate() {
                        match number(w, &c) {
                            Some(x) if grow.is_none() => grow = Some(x),
                            Some(x) if shrink.is_none() && number(all[n - 1], &c).is_some() => shrink = Some(x),
                            _ if basis.is_none() && good(Prop::FlexBasis, w) => basis = Some(w.to_vec()),
                            _ => return None,
                        }
                    }
                    if all.is_empty() || all.len() > 3 {
                        return None;
                    }
                }
            }
            let bare = grow.is_some() || shrink.is_some();
            let n = |x: f32| vec![Token::Number(x, false)];
            let basis = basis.unwrap_or_else(|| if bare { vec![Token::Percent(0.0)] } else { vec![Token::Ident("auto".into())] });
            Some(zip(vec![n(grow.unwrap_or(1.0)), n(shrink.unwrap_or(1.0)), basis]))
        }
        "grid-row" | "grid-column" | "grid-area" => {
            let parts = split(t, |t| *t == Token::Delim('/'));
            let auto = || vec![Token::Ident("auto".into())];
            // A name alone is the name of the other lines too.
            let like = |t: &[Token]| if matches!(t, [Token::Ident(w)] if !w.eq_ignore_ascii_case("auto") && !w.eq_ignore_ascii_case("span")) { t.to_vec() } else { auto() };
            let first = parts.first()?.to_vec();
            if name != "grid-area" {
                let second = parts.get(1).map_or_else(|| like(&first), |t| t.to_vec());
                return Some(zip(vec![first, second]));
            }
            let second = parts.get(1).map_or_else(|| like(&first), |t| t.to_vec());
            let third = parts.get(2).map_or_else(|| like(&first), |t| t.to_vec());
            let fourth = parts.get(3).map_or_else(|| like(&second), |t| t.to_vec());
            Some(zip(vec![first, second, third, fourth]))
        }
        "grid-template" | "grid" => {
            let mut out: Parts = props.iter().map(|p| (*p, initial())).collect();
            let mut put = |p: Prop, v: Vec<Token>| out.iter_mut().filter(|(own, _)| *own == p).for_each(|(_, own)| own.clone_from(&v));
            if is(t, "none") {
                return Some(out);
            }
            let parts = split(t, |t| *t == Token::Delim('/'));
            if parts.len() > 2 {
                return None;
            }
            let (rows, columns) = (parts[0], parts.get(1).copied());
            let flow = |t: &[Token]| t.iter().any(|t| t.is_ident("auto-flow"));
            let without = |t: &[Token]| t.iter().filter(|t| !t.is_ident("auto-flow") && !t.is_ident("dense")).cloned().collect::<Vec<Token>>();
            let dense = t.iter().any(|t| t.is_ident("dense"));
            let way = |w: &str| {
                let mut v = vec![Token::Ident(w.into())];
                if dense {
                    v.extend([Token::Space, Token::Ident("dense".into())]);
                }
                v
            };
            let auto_or = |v: Vec<Token>| if trim(&v).is_empty() { initial() } else { v };
            if name == "grid" && flow(rows) {
                put(Prop::GridAutoFlow, way("row"));
                put(Prop::GridAutoRows, auto_or(without(rows)));
                put(Prop::GridTemplateColumns, columns?.to_vec());
                return Some(out);
            }
            if name == "grid" && columns.is_some_and(flow) {
                put(Prop::GridAutoFlow, way("column"));
                put(Prop::GridAutoColumns, auto_or(without(columns?)));
                put(Prop::GridTemplateRows, rows.to_vec());
                return Some(out);
            }
            if rows.iter().any(|t| matches!(t, Token::Str(_))) {
                let (mut areas, mut sizes, mut sized) = (Vec::new(), Vec::new(), true);
                let auto = || [Token::Ident("auto".into()), Token::Space];
                for w in words(rows) {
                    match w {
                        [Token::Str(_)] => {
                            if !sized {
                                sizes.extend(auto());
                            }
                            sized = false;
                            areas.extend([w[0].clone(), Token::Space]);
                        }
                        [Token::Open('['), ..] => {
                            // Names before a row without a size stand behind its size.
                            if !sized && !areas.is_empty() {
                                sizes.extend(auto());
                                sized = true;
                            }
                            sizes.extend_from_slice(w);
                            sizes.push(Token::Space);
                        }
                        w => {
                            sizes.extend_from_slice(w);
                            sizes.push(Token::Space);
                            sized = true;
                        }
                    }
                }
                if !sized {
                    sizes.extend(auto());
                }
                put(Prop::GridTemplateAreas, areas);
                put(Prop::GridTemplateRows, sizes);
            } else {
                put(Prop::GridTemplateRows, rows.to_vec());
                columns?;
            }
            if let Some(columns) = columns {
                put(Prop::GridTemplateColumns, columns.to_vec());
            }
            Some(out)
        }
        "background-position" => {
            let (mut xs, mut ys) = (Vec::new(), Vec::new());
            for (n, layer) in commas(t).into_iter().enumerate() {
                let (x, y) = sides(layer)?;
                if n > 0 {
                    xs.push(Token::Comma);
                    ys.push(Token::Comma);
                }
                xs.extend(x);
                ys.extend(y);
            }
            Some(zip(vec![xs, ys]))
        }
        "background" => {
            let layers = commas(t);
            let mut out: Parts = props.iter().map(|p| (*p, Vec::new())).collect();
            for (n, layer) in layers.iter().enumerate() {
                let last = n + 1 == layers.len();
                let mut own: Parts = props.iter().map(|p| (*p, Vec::new())).collect();
                let (mut place, mut size, mut behind) = (Vec::new(), Vec::new(), false);
                for w in words(layer) {
                    let slot = |own: &mut Parts, p: Prop| own.iter_mut().find(|(o, v)| *o == p && v.is_empty()).map(|(_, v)| *v = w.to_vec());
                    if let [Token::Delim('/')] = w {
                        behind = true;
                        continue;
                    }
                    let sized = is(w, "auto") || is(w, "cover") || is(w, "contain") || length(w, &c).is_some();
                    if behind && sized && size.len() < 3 {
                        size = if size.is_empty() { w.to_vec() } else { [&size[..], &[Token::Space], w].concat() };
                        continue;
                    }
                    behind = false;
                    if good(Prop::BackgroundImage, w) {
                        slot(&mut own, Prop::BackgroundImage)?;
                    } else if good(Prop::BackgroundRepeat, w) {
                        let old = own.iter_mut().find(|(p, _)| *p == Prop::BackgroundRepeat)?;
                        old.1 = if old.1.is_empty() { w.to_vec() } else { [&old.1[..], &[Token::Space], w].concat() };
                    } else if good(Prop::BackgroundAttachment, w) {
                        slot(&mut own, Prop::BackgroundAttachment)?;
                    } else if good(Prop::BackgroundOrigin, w) {
                        if slot(&mut own, Prop::BackgroundOrigin).is_none() {
                            own.iter_mut().find(|(p, _)| *p == Prop::BackgroundClip)?.1 = w.to_vec();
                        } else {
                            slot(&mut own, Prop::BackgroundClip);
                        }
                    } else if is(w, "text") {
                        slot(&mut own, Prop::BackgroundClip)?;
                    } else if length(w, &c).is_some() || ["left", "right", "top", "bottom", "center"].iter().any(|s| is(w, s)) {
                        if !place.is_empty() {
                            place.push(Token::Space);
                        }
                        place.extend_from_slice(w);
                    } else if last && good(Prop::BackgroundColor, w) {
                        slot(&mut own, Prop::BackgroundColor)?;
                    } else {
                        return None;
                    }
                }
                if !place.is_empty() {
                    let (x, y) = sides(&place)?;
                    for (p, v) in [(Prop::BackgroundPositionX, x), (Prop::BackgroundPositionY, y)] {
                        own.iter_mut().find(|(o, _)| *o == p)?.1 = v;
                    }
                }
                own.iter_mut().find(|(p, _)| *p == Prop::BackgroundSize)?.1 = size;
                for ((p, whole), (_, mut v)) in out.iter_mut().zip(own) {
                    if *p == Prop::BackgroundColor {
                        if last {
                            *whole = if v.is_empty() { initial() } else { v };
                        }
                        continue;
                    }
                    if v.is_empty() {
                        let text = match p {
                            Prop::BackgroundImage => "none",
                            Prop::BackgroundRepeat => "repeat",
                            Prop::BackgroundOrigin => "padding-box",
                            Prop::BackgroundClip => "border-box",
                            Prop::BackgroundAttachment => "scroll",
                            Prop::BackgroundSize => "auto",
                            Prop::BackgroundPositionX => "left",
                            _ => "top",
                        };
                        v = vec![Token::Ident(text.into())];
                    }
                    if !whole.is_empty() {
                        whole.push(Token::Comma);
                    }
                    whole.extend(v);
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// The properties that a shorthand stands for.
pub fn longhands(name: &str) -> Option<Vec<Prop>> {
    use Prop as P;
    Some(match name {
        "margin" => vec![P::MarginTop, P::MarginRight, P::MarginBottom, P::MarginLeft],
        "margin-block" => vec![P::MarginTop, P::MarginBottom],
        "margin-inline" => vec![P::MarginInlineStart, P::MarginInlineEnd],
        "padding" => vec![P::PaddingTop, P::PaddingRight, P::PaddingBottom, P::PaddingLeft],
        "padding-block" => vec![P::PaddingTop, P::PaddingBottom],
        "padding-inline" => vec![P::PaddingInlineStart, P::PaddingInlineEnd],
        "inset" => vec![P::Top, P::Right, P::Bottom, P::Left],
        "inset-block" => vec![P::Top, P::Bottom],
        "inset-inline" => vec![P::InsetInlineStart, P::InsetInlineEnd],
        "border-width" => vec![P::BorderTopWidth, P::BorderRightWidth, P::BorderBottomWidth, P::BorderLeftWidth],
        "border-style" => vec![P::BorderTopStyle, P::BorderRightStyle, P::BorderBottomStyle, P::BorderLeftStyle],
        "border-color" => vec![P::BorderTopColor, P::BorderRightColor, P::BorderBottomColor, P::BorderLeftColor],
        "border" => [longhands("border-width")?, longhands("border-style")?, longhands("border-color")?].concat(),
        "border-top" | "border-block-start" => vec![P::BorderTopWidth, P::BorderTopStyle, P::BorderTopColor],
        "border-right" => vec![P::BorderRightWidth, P::BorderRightStyle, P::BorderRightColor],
        "border-bottom" | "border-block-end" => vec![P::BorderBottomWidth, P::BorderBottomStyle, P::BorderBottomColor],
        "border-left" => vec![P::BorderLeftWidth, P::BorderLeftStyle, P::BorderLeftColor],
        "border-inline-start" => vec![P::BorderInlineStartWidth, P::BorderInlineStartStyle, P::BorderInlineStartColor],
        "border-inline-end" => vec![P::BorderInlineEndWidth, P::BorderInlineEndStyle, P::BorderInlineEndColor],
        "border-block" => [longhands("border-top")?, longhands("border-bottom")?].concat(),
        "border-inline" => [longhands("border-inline-start")?, longhands("border-inline-end")?].concat(),
        "border-block-width" => vec![P::BorderTopWidth, P::BorderBottomWidth],
        "border-block-style" => vec![P::BorderTopStyle, P::BorderBottomStyle],
        "border-block-color" => vec![P::BorderTopColor, P::BorderBottomColor],
        "border-inline-width" => vec![P::BorderInlineStartWidth, P::BorderInlineEndWidth],
        "border-inline-style" => vec![P::BorderInlineStartStyle, P::BorderInlineEndStyle],
        "border-inline-color" => vec![P::BorderInlineStartColor, P::BorderInlineEndColor],
        "border-radius" => vec![P::BorderTopLeftRadius, P::BorderTopRightRadius, P::BorderBottomRightRadius, P::BorderBottomLeftRadius],
        "outline" => vec![P::OutlineWidth, P::OutlineStyle, P::OutlineColor],
        "overflow" => vec![P::OverflowX, P::OverflowY],
        "list-style" => vec![P::ListStylePosition, P::ListStyleImage, P::ListStyleType],
        "font" => vec![P::FontStyle, P::FontVariant, P::FontNumeric, P::FontAlternates, P::FontLigatures, P::FontFeatures, P::FontVariations, P::FontWeight, P::FontSize, P::LineHeight, P::FontFamily],
        "font-variant" => vec![P::FontVariant, P::FontNumeric, P::FontAlternates, P::FontLigatures],
        "container" => vec![P::ContainerName, P::ContainerType],
        "white-space" => vec![P::WhiteSpaceCollapse, P::TextWrapMode],
        "text-wrap" => vec![P::TextWrapMode],
        "text-decoration" => vec![P::TextDecorationLine, P::TextDecorationStyle, P::TextDecorationThickness, P::TextDecorationColor],
        "flex" => vec![P::FlexGrow, P::FlexShrink, P::FlexBasis],
        "flex-flow" => vec![P::FlexDirection, P::FlexWrap],
        "gap" | "grid-gap" => vec![P::RowGap, P::ColumnGap],
        "place-content" => vec![P::AlignContent, P::JustifyContent],
        "place-items" => vec![P::AlignItems, P::JustifyItems],
        "place-self" => vec![P::AlignSelf, P::JustifySelf],
        "grid-row" => vec![P::GridRowStart, P::GridRowEnd],
        "grid-column" => vec![P::GridColumnStart, P::GridColumnEnd],
        "grid-area" => vec![P::GridRowStart, P::GridColumnStart, P::GridRowEnd, P::GridColumnEnd],
        "grid-template" => vec![P::GridTemplateRows, P::GridTemplateColumns, P::GridTemplateAreas],
        "grid" => vec![P::GridTemplateRows, P::GridTemplateColumns, P::GridTemplateAreas, P::GridAutoRows, P::GridAutoColumns, P::GridAutoFlow],
        "columns" => vec![P::ColumnWidth, P::ColumnCount],
        "column-rule" => vec![P::ColumnRuleWidth, P::ColumnRuleStyle, P::ColumnRuleColor],
        "background-position" => vec![P::BackgroundPositionX, P::BackgroundPositionY],
        "mask-position" => vec![P::MaskPositionX, P::MaskPositionY],
        "mask" => vec![P::MaskImage, P::MaskPositionX, P::MaskPositionY, P::MaskSize, P::MaskRepeat],
        "background" => vec![
            P::BackgroundColor, P::BackgroundImage, P::BackgroundPositionX, P::BackgroundPositionY, P::BackgroundSize, P::BackgroundRepeat,
            P::BackgroundOrigin, P::BackgroundClip, P::BackgroundAttachment,
        ],
        "all" => Prop::ALL.iter().copied().filter(|p| !matches!(p, P::Direction | P::UnicodeBidi)).collect(),
        _ => return None,
    })
}

/// The name that a property has now.
pub fn modern(name: &str) -> &str {
    match name {
        "word-wrap" => "overflow-wrap",
        "grid-row-gap" => "row-gap",
        "grid-column-gap" => "column-gap",
        "margin-block-start" => "margin-top",
        "margin-block-end" => "margin-bottom",
        "padding-block-start" => "padding-top",
        "padding-block-end" => "padding-bottom",
        "inset-block-start" => "top",
        "inset-block-end" => "bottom",
        "border-block-start-width" => "border-top-width",
        "border-block-start-style" => "border-top-style",
        "border-block-start-color" => "border-top-color",
        "border-block-end-width" => "border-bottom-width",
        "border-block-end-style" => "border-bottom-style",
        "border-block-end-color" => "border-bottom-color",
        "border-start-start-radius" => "border-top-left-radius",
        "border-start-end-radius" => "border-top-right-radius",
        "border-end-end-radius" => "border-bottom-right-radius",
        "border-end-start-radius" => "border-bottom-left-radius",
        "inline-size" => "width",
        "block-size" => "height",
        "min-inline-size" => "min-width",
        "min-block-size" => "min-height",
        "max-inline-size" => "max-width",
        "max-block-size" => "max-height",
        "overflow-inline" => "overflow-x",
        "overflow-block" => "overflow-y",
        "line-clamp" => "-webkit-line-clamp",
        "-webkit-appearance" | "-moz-appearance" => "appearance",
        "-moz-tab-size" => "tab-size",
        "-moz-column-count" => "column-count",
        "-moz-column-width" => "column-width",
        "-moz-columns" => "columns",
        "-webkit-hyphens" | "-moz-hyphens" => "hyphens",
        "-webkit-column-break-inside" | "page-break-inside" => "break-inside",
        "text-wrap-style" => "text-wrap",
        own => own.strip_prefix("-webkit-").filter(|rest| {
            matches!(*rest, "box-sizing" | "transform" | "border-radius" | "box-shadow" | "flex" | "flex-direction" | "flex-wrap" | "flex-flow"
                | "flex-grow" | "flex-shrink" | "flex-basis" | "order" | "justify-content" | "align-items" | "align-self" | "align-content"
                | "mask" | "mask-image" | "mask-size" | "mask-position" | "mask-position-x" | "mask-position-y" | "mask-repeat"
                | "background-size" | "background-clip" | "background-origin" | "column-count" | "column-width" | "columns" | "column-gap"
                | "column-rule" | "clip-path" | "opacity" | "filter" | "hyphenate-character" | "transform-origin" | "text-decoration" | "text-decoration-line")
        }).unwrap_or(own),
    }
}
