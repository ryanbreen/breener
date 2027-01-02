//! A style as scripts read it: each property as a text (CSSOM, section 9, "resolved values").

use crate::sheet::{declaration, Block, Value, What};
use crate::style::*;
use crate::syntax::{tokens, trim, write, Token};
use crate::values::{color, Color, Context, Len, Rgba};
use std::rc::Rc;

/// The sizes that a box has, where there is one: the width, the height, its margins, its paddings, and its insets.
#[derive(Clone, Copy, Debug)]
pub struct Used {
    pub size: (f32, f32),
    pub margin: [f32; 4],
    pub padding: [f32; 4],
    pub inset: Option<[f32; 4]>,
}

pub fn number(n: f32) -> String {
    let n = (f64::from(n) * 10_000.0).round() / 10_000.0;
    format!("{}", if n == 0.0 { 0.0 } else { n })
}
fn px(n: f32) -> String {
    format!("{}px", number(n))
}
pub fn rgba(c: Rgba) -> String {
    let [r, g, b, a] = c.0;
    if a == 255 {
        return format!("rgb({r}, {g}, {b})");
    }
    // As few digits as lead back to the same byte.
    let part = f32::from(a) / 255.0;
    let two = (part * 100.0).round() / 100.0;
    let part = if (two * 255.0).round() as u8 == a { two } else { (part * 1000.0).round() / 1000.0 };
    format!("rgba({r}, {g}, {b}, {part})")
}
fn len(l: &Len) -> String {
    match l {
        Len::Auto => "auto".into(),
        Len::Px(n) => px(*n),
        Len::Part(n) => format!("{}%", number(n * 100.0)),
        Len::Mix(p, n) if *p < 0.0 => format!("calc({}% - {})", number(n * 100.0), px(-p)),
        Len::Mix(p, n) => format!("calc({}% + {})", number(n * 100.0), px(*p)),
        Len::MinContent => "min-content".into(),
        Len::MaxContent => "max-content".into(),
        Len::FitContent(_) => "fit-content".into(),
        Len::Stretch => "stretch".into(),
        Len::None => "none".into(),
        Len::Content => "content".into(),
        Len::Calc(_) => "auto".into(),
    }
}
/// Four sides as few as say the same.
pub fn sides(all: [String; 4]) -> String {
    let [t, r, b, l] = all;
    if r != l {
        format!("{t} {r} {b} {l}")
    } else if t != b {
        format!("{t} {r} {b}")
    } else if t != r {
        format!("{t} {r}")
    } else {
        t
    }
}
fn list<T>(all: &[T], f: impl Fn(&T) -> String) -> String {
    all.iter().map(f).collect::<Vec<_>>().join(", ")
}
fn image(i: &Image) -> String {
    match i {
        Image::None => "none".into(),
        Image::Url(u) => format!("url({u:?})"),
        Image::Gradient(g) => {
            let stops = list(&g.stops, |(c, at)| {
                let c = rgba(c.with(Rgba::BLACK));
                at.as_ref().map_or(c.clone(), |a| format!("{c} {}", len(a)))
            });
            let head = if g.repeats { "repeating-" } else { "" };
            if g.round { format!("{head}radial-gradient({stops})") } else if g.angle == 180.0 { format!("{head}linear-gradient({stops})") } else { format!("{head}linear-gradient({}deg, {stops})", number(g.angle)) }
        }
    }
}
fn track(t: &Track) -> String {
    let size = |s: &TrackSize| match s {
        TrackSize::Len(l) => len(l),
        TrackSize::Fr(n) => format!("{}fr", number(*n)),
    };
    match t {
        Track::Size(a, b) if a == b => size(a),
        Track::Size(a, b) => format!("minmax({}, {})", size(a), size(b)),
        Track::Fit(l) => format!("fit-content({})", len(l)),
    }
}
fn tracks(t: &Tracks) -> String {
    if t.tracks.is_empty() { "none".into() } else { t.tracks.iter().map(track).collect::<Vec<_>>().join(" ") }
}
fn line(l: &GridLine) -> String {
    let named = |n: &Option<Rc<str>>| n.as_ref().map_or(String::new(), |n| format!(" {n}"));
    match l {
        GridLine::Auto => "auto".into(),
        GridLine::At(n, name) => format!("{n}{}", named(name)),
        GridLine::Span(n, name) => format!("span {n}{}", named(name)),
    }
}

/// What a property is for an element, or None for one that nobody knows. USED has what the layout made of it.
pub fn computed(s: &Style, name: &str, used: Option<&Used>) -> Option<String> {
    if let Some(custom) = name.strip_prefix("--").map(|_| s.custom.get(name)) {
        return Some(custom.map_or(String::new(), |t| write(trim(t))));
    }
    let name = crate::properties::modern(name);
    let side = |names: [&str; 4]| names.iter().position(|n| *n == name);
    let c = |c: Color| rgba(c.with(s.color));
    if let Some(n) = side(["margin-top", "margin-right", "margin-bottom", "margin-left"]) {
        return Some(used.map_or_else(|| len(&s.margin[n]), |u| px(u.margin[n])));
    }
    if let Some(n) = side(["padding-top", "padding-right", "padding-bottom", "padding-left"]) {
        return Some(used.map_or_else(|| len(&s.padding[n]), |u| px(u.padding[n])));
    }
    if let Some(n) = side(["top", "right", "bottom", "left"]) {
        return Some(used.and_then(|u| u.inset).map_or_else(|| len(&s.inset[n]), |i| px(i[n])));
    }
    if let Some(n) = side(["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"]) {
        return Some(px(if matches!(s.border_style[n], BorderStyle::None | BorderStyle::Hidden) { 0.0 } else { s.border_width[n] }));
    }
    if let Some(n) = side(["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"]) {
        return Some(s.border_style[n].word().into());
    }
    if let Some(n) = side(["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"]) {
        return Some(c(s.border_color[n]));
    }
    if let Some(n) = side(["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"]) {
        let (a, b) = &s.radius[n];
        return Some(if a == b { len(a) } else { format!("{} {}", len(a), len(b)) });
    }
    let w = |w: &str| Some(w.to_owned());
    let size = |l: &Len, n: f32| used.map_or_else(|| len(l), |_| px(n));
    match name {
        "color" => Some(rgba(s.color)),
        "background-color" => Some(c(s.bg_color)),
        "display" => w(if s.display == Display::Math { "block math" } else { s.display.word() }),
        "position" => w(s.position.word()),
        "float" => w(s.float.word()),
        "clear" => w(s.clear.word()),
        "visibility" => w(s.visibility.word()),
        "overflow-x" => w(s.overflow[0].word()),
        "overflow-y" => w(s.overflow[1].word()),
        "box-sizing" => w(s.box_sizing.word()),
        "width" => Some(size(&s.width, used.map_or(0.0, |u| u.size.0))),
        "height" => Some(size(&s.height, used.map_or(0.0, |u| u.size.1))),
        "min-width" => Some(len(&s.min_width)),
        "min-height" => Some(len(&s.min_height)),
        "max-width" => Some(len(&s.max_width)),
        "max-height" => Some(len(&s.max_height)),
        "z-index" => Some(s.z_index.map_or("auto".into(), |n| n.to_string())),
        "opacity" => Some(number(s.opacity)),
        "font-size" => Some(px(s.font_size)),
        "font-weight" => Some(s.font_weight.to_string()),
        "font-style" => w(if s.italic { "italic" } else { "normal" }),
        "font-variant" => w(s.variant.word()),
        "font-family" => Some(list(&s.font_family, |f| match f {
            Family::Name(n) if n.contains(|c: char| !c.is_alphanumeric() && c != '-') => format!("{n:?}"),
            Family::Name(n) => n.to_string(),
            Family::Serif => "serif".into(),
            Family::Sans => "sans-serif".into(),
            Family::Mono => "monospace".into(),
            Family::Cursive => "cursive".into(),
            Family::Fantasy => "fantasy".into(),
            Family::Math => "math".into(),
        })),
        "line-height" => Some(match s.line_height {
            LineHeight::Normal => "normal".into(),
            LineHeight::Times(n) => px(n * s.font_size),
            LineHeight::Px(n) => px(n),
        }),
        "letter-spacing" => Some(if s.letter_spacing == 0.0 { "normal".into() } else { px(s.letter_spacing) }),
        "word-spacing" => Some(px(s.word_spacing)),
        "text-align" => w(s.text_align.word()),
        "text-align-last" => w(s.text_align_last.word()),
        "text-indent" => Some(len(&s.text_indent)),
        "text-transform" => w(s.text_transform.word()),
        "white-space-collapse" => w(s.collapse.word()),
        "text-wrap-mode" | "text-wrap" => w(s.wrap.word()),
        "white-space" => w(match (s.collapse, s.wrap) {
            (Collapse::Preserve, Wrap::NoWrap) => "pre",
            (Collapse::Preserve, _) => "pre-wrap",
            (Collapse::PreserveBreaks, _) => "pre-line",
            (Collapse::BreakSpaces, _) => "break-spaces",
            (_, Wrap::NoWrap) => "nowrap",
            _ => "normal",
        }),
        "overflow-wrap" => w(s.overflow_wrap.word()),
        "word-break" => w(s.word_break.word()),
        "line-break" => w(s.line_break.word()),
        "hyphens" => w(s.hyphens.word()),
        "direction" => w(s.direction.word()),
        "unicode-bidi" => w(s.unicode_bidi.word()),
        "cursor" => w(s.cursor.word()),
        "pointer-events" => w(s.pointer_events.word()),
        "list-style-position" => w(s.list_position.word()),
        "list-style-type" => Some(match &s.list_style {
            ListStyle::None => "none".into(),
            ListStyle::Text(t) => format!("{t:?}"),
            ListStyle::Name(n) => n.to_string(),
        }),
        "list-style-image" => Some(image(&s.list_image)),
        "border-collapse" => w(s.border_collapse.word()),
        "border-spacing" => Some(format!("{} {}", px(s.border_spacing.0), px(s.border_spacing.1))),
        "caption-side" => w(s.caption_side.word()),
        "empty-cells" => w(s.empty_cells.word()),
        "table-layout" => w(s.table_layout.word()),
        "outline-width" => Some(px(if s.outline_style == BorderStyle::None { 0.0 } else { s.outline_width })),
        "outline-style" => w(s.outline_style.word()),
        "outline-color" => Some(c(s.outline_color)),
        "outline-offset" => Some(px(s.outline_offset)),
        "vertical-align" => Some(match &s.vertical_align {
            VerticalAlign::Baseline => "baseline".into(),
            VerticalAlign::Sub => "sub".into(),
            VerticalAlign::Super => "super".into(),
            VerticalAlign::Top => "top".into(),
            VerticalAlign::Bottom => "bottom".into(),
            VerticalAlign::Middle => "middle".into(),
            VerticalAlign::TextTop => "text-top".into(),
            VerticalAlign::TextBottom => "text-bottom".into(),
            VerticalAlign::Up(l) => len(l),
        }),
        "background-image" => Some(if s.bg_image.is_empty() { "none".into() } else { list(&s.bg_image, image) }),
        "background-position-x" => Some(list(&s.bg_x, len)),
        "background-position-y" => Some(list(&s.bg_y, len)),
        "background-position" => Some(s.bg_x.iter().zip(s.bg_y.iter()).map(|(x, y)| format!("{} {}", len(x), len(y))).collect::<Vec<_>>().join(", ")),
        "background-size" => Some(list(&s.bg_size, |b| match b {
            BgSize::Cover => "cover".into(),
            BgSize::Contain => "contain".into(),
            BgSize::Is(a, b) if b.is_auto() => len(a),
            BgSize::Is(a, b) => format!("{} {}", len(a), len(b)),
        })),
        "background-repeat" => {
            let one = |r: Repeat| match r {
                Repeat::Repeat => "repeat",
                Repeat::No => "no-repeat",
                Repeat::Space => "space",
                Repeat::Round => "round",
            };
            Some(list(&s.bg_repeat, |(x, y)| match (x, y) {
                (Repeat::Repeat, Repeat::No) => "repeat-x".into(),
                (Repeat::No, Repeat::Repeat) => "repeat-y".into(),
                (x, y) if x == y => one(*x).into(),
                (x, y) => format!("{} {}", one(*x), one(*y)),
            }))
        }
        "background-origin" => Some(list(&s.bg_origin, |b| b.word().into())),
        "background-clip" => Some(list(&s.bg_clip, |b| b.word().into())),
        "background-attachment" => Some(list(&s.bg_fixed, |f| if *f { "fixed" } else { "scroll" }.into())),
        "box-shadow" => Some(if s.shadows.is_empty() { "none".into() } else {
            list(&s.shadows, |x| format!("{} {} {} {} {}{}", rgba(x.color.with(s.color)), px(x.x), px(x.y), px(x.blur), px(x.spread), if x.inset { " inset" } else { "" }))
        }),
        "transform" => Some(transform(s, used.map_or((0.0, 0.0), |u| u.size))),
        "transform-origin" => Some({
            let size = used.map_or((0.0, 0.0), |u| u.size);
            format!("{} {}", px(s.transform_origin.0.or_zero(size.0)), px(s.transform_origin.1.or_zero(size.1)))
        }),
        "rotate" => Some(if s.rotate == 0.0 { "none".into() } else { format!("{}deg", number(s.rotate)) }),
        "scale" => Some(if s.scale == (1.0, 1.0) { "none".into() } else { format!("{} {}", number(s.scale.0), number(s.scale.1)) }),
        "translate" => Some(s.translate.as_ref().map_or("none".into(), |(a, b)| format!("{} {}", len(a), len(b)))),
        "isolation" => w(s.isolation.word()),
        "content" => Some(match &s.content {
            Content::Normal => "normal".into(),
            Content::None => "none".into(),
            Content::Parts(p) => p.iter().map(|p| match p {
                ContentPart::Text(t) => format!("{t:?}"),
                ContentPart::Attr(a) => format!("attr({a})"),
                ContentPart::Counter(n, None, _) => format!("counter({n})"),
                ContentPart::Counter(n, Some(t), _) => format!("counters({n}, {t:?})"),
                ContentPart::Image(u) => format!("url({u:?})"),
                ContentPart::OpenQuote => "open-quote".into(),
                ContentPart::CloseQuote => "close-quote".into(),
                ContentPart::NoOpenQuote => "no-open-quote".into(),
                ContentPart::NoCloseQuote => "no-close-quote".into(),
            }).collect::<Vec<_>>().join(" "),
        }),
        "text-decoration-line" => Some({
            let all: Vec<&str> = ["underline", "overline", "line-through"].into_iter().zip(s.decoration).filter(|d| d.1).map(|d| d.0).collect();
            if all.is_empty() { "none".into() } else { all.join(" ") }
        }),
        "text-decoration-style" => w(s.decoration_style.word()),
        "text-decoration-color" => Some(c(s.decoration_color)),
        "text-decoration-thickness" => Some(len(&s.decoration_width)),
        "text-decoration" => computed(s, "text-decoration-line", used),
        "flex-direction" => w(s.flex_direction.word()),
        "flex-wrap" => w(s.flex_wrap.word()),
        "flex-grow" => Some(number(s.flex_grow)),
        "flex-shrink" => Some(number(s.flex_shrink)),
        "flex-basis" => Some(len(&s.flex_basis)),
        "order" => Some(s.order.to_string()),
        "justify-content" => Some(s.justify_content.word().to_owned()),
        "justify-items" => Some(s.justify_items.word().to_owned()),
        "justify-self" => Some(s.justify_self.word().to_owned()),
        "align-content" => Some(s.align_content.word().to_owned()),
        "align-items" => Some(s.align_items.word().to_owned()),
        "align-self" => Some(s.align_self.word().to_owned()),
        "row-gap" => Some(gap(&s.row_gap)),
        "column-gap" => Some(gap(&s.column_gap)),
        "grid-template-columns" => Some(tracks(&s.grid_columns)),
        "grid-template-rows" => Some(tracks(&s.grid_rows)),
        "grid-auto-columns" => Some(s.grid_auto_columns.iter().map(track).collect::<Vec<_>>().join(" ")),
        "grid-auto-rows" => Some(s.grid_auto_rows.iter().map(track).collect::<Vec<_>>().join(" ")),
        "grid-auto-flow" => w(match (s.grid_flow.columns, s.grid_flow.dense) {
            (false, false) => "row",
            (false, true) => "dense",
            (true, false) => "column",
            (true, true) => "column dense",
        }),
        "grid-row-start" => Some(line(&s.grid_lines[0])),
        "grid-column-start" => Some(line(&s.grid_lines[1])),
        "grid-row-end" => Some(line(&s.grid_lines[2])),
        "grid-column-end" => Some(line(&s.grid_lines[3])),
        "object-fit" => w(s.object_fit.word()),
        "object-position" => Some(format!("{} {}", len(&s.object_position.0), len(&s.object_position.1))),
        "column-count" => Some(s.column_count.map_or("auto".into(), |n| n.to_string())),
        "column-width" => Some(s.column_width.map_or("auto".into(), px)),
        "column-rule-width" => Some(px(s.rule_width)),
        "column-rule-style" => w(s.rule_style.word()),
        "column-rule-color" => Some(c(s.rule_color)),
        "aspect-ratio" => Some(s.aspect_ratio.map_or("auto".into(), |(n, auto)| format!("{}{} / 1", if auto { "auto " } else { "" }, number(n)))),
        "tab-size" => Some(if s.tab_size.1 { px(s.tab_size.0) } else { number(s.tab_size.0) }),
        "text-overflow" => w(if s.ellipsis { "ellipsis" } else { "clip" }),
        "fill" => Some(c(s.fill)),
        "color-scheme" => w(match s.dark_scheme { (true, true) => "light dark", (true, false) => "dark", _ => "normal" }),
        "filter" => w(if s.filter.is_empty() { "none" } else { "opacity(1)" }),
        "cssFloat" => w(s.float.word()),
        // What Breener does not do is as if nobody had said it.
        "transition" => w("all"),
        "transition-duration" | "transition-delay" | "animation-duration" | "animation-delay" => w("0s"),
        "transition-property" => w("all"),
        "transition-timing-function" | "animation-timing-function" => w("ease"),
        "animation-name" | "animation" | "backdrop-filter" | "perspective" | "clip-path" | "mask" | "mask-image" | "appearance" | "will-change" if name != "will-change" => w("none"),
        "animation-iteration-count" => w("1"),
        "animation-play-state" => w("running"),
        "animation-fill-mode" => w("none"),
        "animation-direction" => w("normal"),
        "user-select" | "-webkit-user-select" | "touch-action" | "scroll-behavior" | "resize" | "will-change" | "overscroll-behavior" | "clip" | "zoom" | "overflow-anchor" => w(match name {
            "resize" => "none",
            "zoom" => "1",
            _ => "auto",
        }),
        "scroll-snap-type" => w("none"),
        "scroll-margin-top" | "scroll-margin-bottom" | "scroll-margin-left" | "scroll-margin-right" => w("0px"),
        "scroll-padding-top" | "scroll-padding-bottom" | "scroll-padding-left" | "scroll-padding-right" => w("auto"),
        "writing-mode" => w("horizontal-tb"),
        "contain" => w("none"),
        "content-visibility" => w("visible"),
        "font-stretch" => w("100%"),
        "font-feature-settings" | "font-variation-settings" | "font-kerning" => w(if name == "font-kerning" { "auto" } else { "normal" }),
        "text-shadow" => w("none"),
        "text-rendering" => w("auto"),
        _ => short(s, name, used),
    }
}
fn gap(l: &Len) -> String {
    if matches!(l, Len::Auto) { "normal".into() } else { len(l) }
}
fn transform(s: &Style, (w, h): (f32, f32)) -> String {
    if s.transform.is_empty() {
        return "none".into();
    }
    let mut m = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
    for t in s.transform.iter() {
        let own = match t {
            Transform::Move(a, b) => [1.0, 0.0, 0.0, 1.0, a.or_zero(w), b.or_zero(h)],
            Transform::Scale(a, b) => [*a, 0.0, 0.0, *b, 0.0, 0.0],
            Transform::Turn(d) => { let (sin, cos) = d.to_radians().sin_cos(); [cos, sin, -sin, cos, 0.0, 0.0] }
            Transform::Matrix(m) => *m,
        };
        m = [
            m[0] * own[0] + m[2] * own[1], m[1] * own[0] + m[3] * own[1], m[0] * own[2] + m[2] * own[3], m[1] * own[2] + m[3] * own[3],
            m[0] * own[4] + m[2] * own[5] + m[4], m[1] * own[4] + m[3] * own[5] + m[5],
        ];
    }
    format!("matrix({})", list(&m, |n| number(*n)))
}
/// A short property from those that it stands for.
fn short(s: &Style, name: &str, used: Option<&Used>) -> Option<String> {
    let all: Vec<String> = crate::properties::longhands(name)?.into_iter().map(|p| computed(s, p.name(), used)).collect::<Option<_>>()?;
    Some(join(name, &all))
}
/// The values of the properties that a short one stands for as one text. Empty where no text says it.
pub fn join(name: &str, all: &[String]) -> String {
    let same = |a: &[String]| a.iter().all(|v| *v == a[0]);
    match (name, all) {
        ("margin" | "padding" | "inset" | "border-width" | "border-style" | "border-color", [t, r, b, l]) => sides([t.clone(), r.clone(), b.clone(), l.clone()]),
        ("border-radius", [a, b, c, d]) if !all.iter().any(|v| v.contains(' ')) => sides([a.clone(), b.clone(), c.clone(), d.clone()]),
        ("border", all) if all.len() == 12 => if all.chunks(4).all(same) { format!("{} {} {}", all[0], all[4], all[8]) } else { String::new() },
        ("overflow" | "gap" | "grid-gap" | "place-content" | "place-items" | "place-self" | "margin-block" | "margin-inline" | "padding-block" | "padding-inline" | "inset-block" | "inset-inline", [a, b]) => {
            if a == b { a.clone() } else { format!("{a} {b}") }
        }
        ("grid-row" | "grid-column", [a, b]) => if b == "auto" { a.clone() } else { format!("{a} / {b}") },
        ("grid-area", [a, b, c, d]) => if same(all) { a.clone() } else { format!("{a} / {b} / {c} / {d}") },
        ("background", [color, image, x, y, size, repeat, origin, clip, fixed]) => {
            let plain = image == "none" && matches!(&**x, "0%" | "initial") && matches!(&**y, "0%" | "initial");
            if plain { color.clone() } else { format!("{color} {image} {repeat} {fixed} {x} {y} / {size} {origin} {clip}") }
        }
        ("font", [style, variant, weight, size, height, family]) => {
            let mut out = String::new();
            for v in [style, variant, weight] {
                if !matches!(&**v, "normal" | "400" | "initial") {
                    out += v;
                    out.push(' ');
                }
            }
            out + size + &if matches!(&**height, "normal" | "initial") { String::new() } else { format!(" / {height}") } + " " + family
        }
        _ => all.join(" "),
    }
}

// Declarations as texts, for `style` and for the rules of a sheet.

/// One declaration as a script sees it.
#[derive(Clone, PartialEq, Debug)]
pub struct Said {
    pub name: Rc<str>,
    pub value: String,
    pub important: bool,
    /// A short property with `var()` in it, whose parts nobody knows yet.
    pub whole: bool,
}
/// What a name and a value say. Empty if that makes no sense.
pub fn said(name: &str, value: &[Token], important: bool) -> Vec<Said> {
    let mut block = Block::new();
    let mut t = vec![Token::Ident(name.into()), Token::Colon];
    t.extend_from_slice(value);
    declaration(&t, &mut block);
    let mut out = said_all(&block);
    if out.is_empty() && OTHERS.contains(&name) && !trim(value).is_empty() && !value.iter().any(|t| matches!(t, Token::Delim('!') | Token::Bad | Token::Semicolon)) {
        out.push(Said { name: name.into(), value: nice(trim(value), name), important, whole: false });
    }
    out.iter_mut().for_each(|s| s.important |= important);
    out
}
fn said_all(block: &Block) -> Vec<Said> {
    let mut out: Vec<Said> = vec![];
    for d in block {
        let name: Rc<str> = match &d.what {
            What::Prop(p) => p.name().into(),
            What::Custom(n) if n.starts_with("--breener-") => match crate::sheet::DRAWN.iter().find(|x| x.0 == &**n) {
                Some((_, own)) if *own != "fill" => (*own).into(),
                _ => continue,
            },
            What::Custom(n) => n.clone(),
        };
        let word = |w: &str| (name.clone(), w.to_owned(), false);
        let (name, value, whole) = match &d.value {
            Value::Is(t) => (name.clone(), if name.starts_with("--") { write(t) } else { nice(t, &name) }, false),
            Value::Later(t) => (name.clone(), write(t), false),
            Value::Short(s) => (Rc::from(&*s.0), write(&s.1), true),
            Value::Inherit => word("inherit"),
            Value::Initial => word("initial"),
            Value::Unset => word("unset"),
            Value::Revert => word("revert"),
            Value::RevertLayer => word("revert-layer"),
        };
        if whole && out.iter().any(|o| o.name == name) {
            continue;
        }
        out.push(Said { name, value, important: d.important, whole });
    }
    out
}
/// The declarations of a text, where a later one takes the place of an earlier one.
pub fn read(text: &str) -> Vec<Said> {
    let text = &text.replace("\r\n", "\n").replace(['\r', '\x0c'], "\n");
    let (all, places) = crate::syntax::tokens_at(text);
    let place = |t: &Token| places[(std::ptr::from_ref(t) as usize - all.as_ptr() as usize) / size_of::<Token>()];
    let mut out: Vec<Said> = vec![];
    crate::sheet::each_declaration(&all, &mut |t| {
        let Some((Token::Ident(name), rest)) = t.split_first() else { return };
        let Some(colon) = rest.iter().position(|t| *t != Token::Space).filter(|&n| rest[n] == Token::Colon) else { return };
        let name: Rc<str> = if name.starts_with("--") { name.clone() } else { name.to_ascii_lowercase().into() };
        let mut value = trim(&rest[colon + 1..]);
        let mut important = false;
        if let Some((last, before)) = value.split_last() {
            let before = trim(before);
            if last.is_ident("important") && before.last() == Some(&Token::Delim('!')) {
                important = true;
                value = trim(&before[..before.len() - 1]);
            }
        }
        for mut s in said(&name, value, important) {
            // What somebody wrote for a property of their own comes back letter by letter.
            if let (true, Some(first)) = (name.starts_with("--"), value.first()) {
                let from = place(first);
                let n = places.partition_point(|p| *p <= from) - 1 + value.len();
                s.value = text[from..places[n]].trim_end().to_owned();
            }
            if out.iter().any(|o| o.name == s.name && o.important && !s.important) {
                continue;
            }
            out.retain(|o| o.name != s.name);
            out.push(s);
        }
    });
    out
}
/// A value in the form that CSSOM gives it: small letters, one blank where there can be one, and colors by numbers.
fn nice(t: &[Token], name: &str) -> String {
    let c = Context::default();
    let mut out = String::new();
    let mut n = 0;
    let colors = name.contains("color") || matches!(name, "fill" | "stroke" | "box-shadow" | "text-shadow" | "background-image");
    while n < t.len() {
        let end = if t[n].closer().is_some() { crate::syntax::past_block(t, n) } else { n + 1 };
        match &t[n] {
            Token::Hash(..) | Token::Function(_) if colors => {
                if let Some(Color::Is(own)) = color(&t[n..end], &c) {
                    out += &rgba(own);
                    n = end;
                    continue;
                }
                out += &write(&t[n..n + 1]);
            }
            Token::Ident(w) if !matches!(name, "font-family" | "content" | "counter-reset" | "counter-increment" | "animation" | "animation-name" | "grid-template-areas") && !w.starts_with("--") => {
                let low = w.to_ascii_lowercase();
                out += if low == "currentcolor" { "currentcolor" } else { &low };
            }
            Token::Comma => out += ", ",
            Token::Space if out.ends_with(", ") || t.get(n + 1) == Some(&Token::Comma) => {}
            Token::Dim(v, unit) => out += &format!("{}{}", number32(*v), unit.to_ascii_lowercase()),
            Token::Percent(v) => out += &format!("{}%", number32(*v)),
            // A length without a unit can only be none at all.
            Token::Number(v, _) if *v == 0.0 && t.len() == 1 && takes_length(name) => out += "0px",
            Token::Number(v, _) => out += &number32(*v),
            other => out += &write(std::slice::from_ref(other)),
        }
        n += 1;
    }
    out
}
fn number32(n: f32) -> String {
    format!("{}", if n == 0.0 { 0.0 } else { (f64::from(n) * 1e6).round() / 1e6 })
}
fn takes_length(name: &str) -> bool {
    matches!(name, "top" | "right" | "bottom" | "left" | "width" | "height" | "letter-spacing" | "word-spacing" | "text-indent" | "font-size" | "flex-basis" | "outline-offset")
        || name.starts_with("margin") || name.starts_with("padding") || name.starts_with("min-") || name.starts_with("max-") || name.ends_with("-width") || name.ends_with("-gap") || name.ends_with("-radius")
        || name.starts_with("inset")
}
/// Properties that Breener knows by name and does nothing with.
pub const OTHERS: &[&str] = &[
    "accent-color", "align-tracks", "animation", "animation-delay", "animation-direction", "animation-duration", "animation-fill-mode", "animation-iteration-count",
    "animation-name", "animation-play-state", "animation-timing-function", "appearance", "-webkit-appearance", "backdrop-filter", "-webkit-backdrop-filter", "backface-visibility",
    "background-blend-mode", "break-after", "break-before", "caret-color", "clip-path", "contain", "contain-intrinsic-size", "container", "container-name",
    "container-type", "content-visibility", "cursor", "font-display", "font-feature-settings", "font-kerning", "font-optical-sizing", "font-stretch", "font-synthesis",
    "font-variant-caps", "font-variant-ligatures", "font-variant-numeric", "font-variation-settings", "forced-color-adjust", "image-rendering", "mask-clip", "mask-composite",
    "mask-mode", "mask-origin", "mix-blend-mode", "orphans", "overflow-anchor", "overscroll-behavior", "overscroll-behavior-x", "overscroll-behavior-y", "page-break-after",
    "page-break-before", "page-break-inside", "paint-order", "perspective", "perspective-origin", "print-color-adjust", "resize", "scroll-behavior", "scroll-margin",
    "scroll-margin-bottom", "scroll-margin-left", "scroll-margin-right", "scroll-margin-top", "scroll-padding", "scroll-padding-bottom", "scroll-padding-left",
    "scroll-padding-right", "scroll-padding-top", "scroll-snap-align", "scroll-snap-stop", "scroll-snap-type", "scrollbar-color", "scrollbar-gutter", "scrollbar-width",
    "shape-image-threshold", "shape-margin", "shape-outside", "text-decoration-skip-ink", "text-emphasis", "text-orientation", "text-rendering", "text-shadow",
    "text-size-adjust", "-webkit-text-size-adjust", "-webkit-text-fill-color", "-webkit-text-stroke", "-webkit-text-stroke-color", "-webkit-text-stroke-width",
    "-webkit-font-smoothing", "-webkit-tap-highlight-color", "-webkit-overflow-scrolling", "-webkit-user-select", "-webkit-box-orient", "text-underline-position",
    "text-wrap-style", "touch-action", "transform-box", "transform-style", "transition", "transition-behavior", "transition-delay", "transition-duration",
    "transition-property", "transition-timing-function", "user-select", "vector-effect", "view-transition-name", "widows", "will-change", "writing-mode", "zoom",
    "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "fill-rule", "clip-rule", "fill-opacity",
    "stroke-opacity", "text-anchor", "dominant-baseline", "alignment-baseline", "stop-color", "stop-opacity", "flood-color", "flood-opacity", "src", "unicode-range",
    "size", "speak", "ruby-position", "image-orientation", "initial-letter", "offset-path", "offset-distance", "filter", "pointer-events",
];
/// Whether a property has this name, or a short one.
pub fn is_known(name: &str) -> bool {
    let m = crate::properties::modern(name);
    Prop::of(m).is_some() && !m.starts_with("-breener") || crate::properties::longhands(name).is_some() || OTHERS.contains(&name) || name == "background-position"
}
/// The properties that a short one stands for, by their names.
pub fn parts_of(name: &str) -> Option<Vec<&'static str>> {
    crate::properties::longhands(name).map(|all| all.into_iter().map(Prop::name).collect())
}
pub fn now_called(name: &str) -> &str {
    crate::properties::modern(name)
}
/// Every name that a resolved style has.
pub fn all_names() -> impl Iterator<Item = &'static str> {
    Prop::ALL.iter().map(|p| p.name()).filter(|n| !n.starts_with('-') && !n.contains("-inline-"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(t: &str) -> String {
        read(t).iter().map(|s| format!("{}: {}{};", s.name, s.value, if s.important { " !important" } else { "" })).collect::<Vec<_>>().join(" ")
    }
    #[test]
    fn declarations_come_back_as_cssom_writes_them() {
        assert_eq!(text("COLOR: #F00; width:0; margin-left:1.50px"), "color: rgb(255, 0, 0); width: 0px; margin-left: 1.5px;");
        assert_eq!(text("color: nonsense; --A: b  c; transition: all 1s"), "--A: b  c; transition: all 1s;");
        assert_eq!(text("margin: 1px 2px; margin-top: 3px !important; margin-top: 4px"), "margin-right: 2px; margin-bottom: 1px; margin-left: 2px; margin-top: 3px !important;");
        assert_eq!(join("margin", &["1px", "2px", "1px", "2px"].map(str::to_owned)), "1px 2px");
    }
}
