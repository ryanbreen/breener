//! What a cause has to do with: a property and its value, a kind of element, or a font. Causes with the same answer are one
//! line of the list of what to do next.

use crate::places::Kind;
use libjson::Value;

/// Elements that a browser draws by itself, or that have rules of their own in every browser.
const OWN: [&str; 30] = [
    "input", "button", "select", "textarea", "meter", "progress", "img", "video", "audio", "iframe", "canvas", "svg", "object", "embed", "fieldset", "legend", "details", "summary",
    "hr", "marquee", "math", "ruby", "rt", "rp", "br", "wbr", "picture", "dialog", "sub", "sup",
];
/// Properties that change where something stands, the rarest first, with the value that says nothing.
const RARE: [(&str, &str); 46] = [
    ("writing-mode", "horizontal-tb"),
    ("zoom", "1"),
    ("-webkit-line-clamp", "none"),
    ("initial-letter", "normal"),
    ("text-box-trim", "none"),
    ("content-visibility", "visible"),
    ("container-type", "normal"),
    ("contain", "none"),
    ("column-count", "auto"),
    ("column-width", "auto"),
    ("aspect-ratio", "auto"),
    ("rotate", "none"),
    ("scale", "none"),
    ("translate", "none"),
    ("transform", "none"),
    ("grid-template-areas", "none"),
    ("grid-auto-flow", "row"),
    ("position", "static"),
    ("float", "none"),
    ("clear", "none"),
    ("caption-side", "top"),
    ("table-layout", "auto"),
    ("justify-self", "auto"),
    ("align-self", "auto"),
    ("order", "0"),
    ("flex-wrap", "nowrap"),
    ("flex-direction", "row"),
    ("flex-basis", "auto"),
    ("vertical-align", "baseline"),
    ("min-width", "auto"),
    ("max-width", "none"),
    ("min-height", "auto"),
    ("max-height", "none"),
    ("text-indent", "0px"),
    ("text-wrap-style", "auto"),
    ("white-space-collapse", "collapse"),
    ("text-wrap-mode", "wrap"),
    ("word-break", "normal"),
    ("overflow-wrap", "normal"),
    ("hyphens", "manual"),
    ("list-style-position", "outside"),
    ("direction", "ltr"),
    ("unicode-bidi", "normal"),
    ("overflow-x", "visible"),
    ("overflow-y", "visible"),
    ("box-sizing", "content-box"),
];
/// What changes how wide a text is, apart from its font.
const TEXT: [(&str, &str); 12] = [
    ("letter-spacing", "normal"),
    ("word-spacing", "0px"),
    ("text-transform", "none"),
    ("font-variant-caps", "normal"),
    ("font-variant-numeric", "normal"),
    ("font-feature-settings", "normal"),
    ("font-variation-settings", "normal"),
    ("font-stretch", "100%"),
    ("font-kerning", "auto"),
    ("font-style", "normal"),
    ("hyphens", "manual"),
    ("text-align", "start"),
];

fn of<'a>(look: &'a Value, name: &str) -> &'a str {
    look["style"][name].as_str().unwrap_or("")
}
/// Numbers say less than what kind of value it is.
fn plain(name: &str, value: &str) -> String {
    let has_number = value.chars().any(|c| c.is_ascii_digit());
    let keeps = matches!(name, "column-count" | "zoom" | "order") || !has_number;
    if keeps { value.to_owned() } else { "a length".to_owned() }
}
fn rare(look: &Value, list: &[(&str, &str)]) -> Option<String> {
    list.iter().find_map(|(name, usual)| {
        let v = of(look, name);
        let nothing = v.is_empty() || v == *usual || matches!((*name, v), ("min-width" | "min-height", "0px") | ("justify-self" | "align-self", "normal") | ("unicode-bidi", "isolate") | ("vertical-align", "middle") | ("grid-auto-flow", "normal") | ("word-break" | "overflow-wrap", "break-word"));
        (!nothing).then(|| format!("{name}: {}", plain(name, v)))
    })
}
fn font(look: &Value) -> String {
    let family = of(look, "font-family").split(',').next().unwrap_or("").trim().trim_matches('"').to_owned();
    let mut out = format!("font {family}");
    let weight = of(look, "font-weight");
    if !matches!(weight, "400" | "normal" | "") {
        out += &format!(", weight {weight}");
    }
    if of(look, "font-style") == "italic" {
        out += ", italic";
    }
    out
}

/// LOOK is what the sheets made of the element, and AROUND of its parent, as another browser says it.
pub fn group(kind: Kind, look: &Value, around: &Value) -> String {
    let name = look["name"].as_str().unwrap_or("").split(['.', '#']).next().unwrap_or("").to_owned();
    if kind == Kind::TextWidth || kind == Kind::Lines {
        return rare(look, &TEXT[..9]).unwrap_or_else(|| font(look));
    }
    if kind == Kind::TextHeight {
        return format!("height of {}", font(look));
    }
    if OWN.contains(&&*name) {
        let t = look["type"].as_str().unwrap_or("");
        return if name == "input" && !t.is_empty() { format!("element {name}, {t}") } else { format!("element {name}") };
    }
    let outside = of(around, "display");
    let item = ["flex", "grid"].iter().find(|d| outside.contains(*d));
    if let Some(r) = rare(look, &RARE[..25]) {
        return match item {
            Some(d) => format!("{r}, in a {d} box"),
            None => r,
        };
    }
    if let Some(d) = item {
        return format!("item of a {d} box");
    }
    let display = of(look, "display");
    if !matches!(display, "block" | "inline" | "") {
        return format!("display: {display}");
    }
    if kind == Kind::Pitch {
        return if of(look, "line-height") == "normal" { format!("line-height: normal, {}", font(look)) } else { rare(look, &RARE[28..29]).unwrap_or_else(|| "line-height: a length".into()) };
    }
    rare(look, &RARE[25..]).unwrap_or_else(|| format!("{} of a {display} element {name}", kind.name()))
}
