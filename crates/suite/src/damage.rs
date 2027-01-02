//! Small pages made by chance, and files that are damaged. None of them may end the program, or keep it for ever.

use breener_dom::Document;
use breener_page::scene::{FromPage, ToPage, View};
use breener_wire::Bytes;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const STACK: usize = 256 << 20;

/// Numbers by chance, the same for the same start (xorshift64*).
pub struct Chance(u64);
impl Chance {
    pub fn new(seed: u64) -> Self {
        Self((seed.wrapping_add(1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) % n.max(1) as u64) as usize
    }
    pub fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
    pub fn is(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

const TAGS: &[&str] = &[
    "div", "div", "div", "span", "span", "p", "a", "b", "i", "u", "em", "table", "tr", "td", "th", "tbody", "thead", "tfoot", "caption", "col", "colgroup", "ul", "ol", "li", "dl", "dt", "dd", "h1", "h6",
    "img", "br", "hr", "pre", "sup", "sub", "button", "input", "select", "option", "textarea", "form", "fieldset", "legend", "details", "summary", "center", "font", "nobr", "template", "svg", "g", "path", "text", "foreignObject",
    "math", "mi", "mo", "mn", "mrow", "mfrac", "msqrt", "mroot", "msub", "msubsup", "munderover", "mtable", "mtr", "mtd", "mover", "mpadded", "mspace", "ruby", "rt", "iframe", "video", "canvas", "object", "noscript", "title", "wbr", "bdo", "bdi",
    "marquee", "frameset", "body", "html", "head", "x-own", "blockquote", "article", "section", "address", "picture", "source", "label", "small", "big", "code", "progress", "meter",
];
pub const WORDS: &[&str] = &[
    "a", "word", "some words in a row", " ", "\n", "\t", "  two  ", "supercalifragilisticexpialidocious", "\u{645}\u{631}\u{62d}\u{628}\u{627}", "\u{5e9}\u{5c1}\u{5dc}\u{5d5}\u{5dd} (abc) 12", "\u{6771}\u{4eac}\u{3078}\u{884c}\u{304d}\u{307e}\u{3057}\u{3087}\u{3046}\u{3002}",
    "e\u{301}\u{302}\u{303}", "\u{ad}soft\u{ad}hyphen", "\u{200b}", "\u{200d}", "\u{202e}turned", "\u{2067}x\u{2069}", "&amp;", "&nbsp;", "&#0;", "&#x110000;", "&notanentity", "&lt;", "1,234.5", "-", "--", "(", ")", "\u{201c}quote\u{201d}", "\u{1f600}", "\u{3000}", "\u{feff}", "\u{0}", "\u{1}", "<", ">", "</", "<!", "<?", "]]>",
];
const LENGTHS: &[&str] = &[
    "0", "1px", "3px", "10px", "50px", "-5px", "200px", "1em", "2.5em", "-1em", "50%", "100%", "-20%", "300%", "auto", "1e9px", "3e38%", "-1e9px", "1e30px", "1e38em", "calc(100% - 20px)", "calc(1px / 0)", "calc(0px * infinity)", "min(10px, 5%)", "clamp(1px, 50%, 3em)", "10vw",
    "min-content", "max-content", "fit-content", "0.1px", "0.49px", "thin", "thick", "var(--a)", "var(--b, 7px)", "1rem", "7ex", "3ch", "NaN", "inherit", "none", "1fr", "fit-content(10px)", "stretch",
];
const COLORS: &[&str] = &["red", "#123", "#12345678", "rgb(1,2,3)", "hsl(20deg 50% 50% / .5)", "transparent", "currentcolor", "oklch(50% .2 30)", "color-mix(in srgb, red, blue 30%)", "Canvas", "var(--c)", "light-dark(red, blue)"];
/// Properties, and the values that they have besides lengths and colors.
const OWN: &[(&str, &[&str])] = &[
    ("display", &["block", "inline", "inline-block", "flex", "inline-flex", "grid", "inline-grid", "table", "inline-table", "table-row", "table-cell", "table-row-group", "table-header-group", "table-footer-group", "table-column", "table-column-group", "table-caption", "list-item", "none", "contents", "flow-root", "ruby", "math"]),
    ("position", &["static", "relative", "absolute", "fixed", "sticky"]),
    ("float", &["left", "right", "none", "inline-start"]),
    ("clear", &["left", "right", "both", "none"]),
    ("overflow", &["hidden", "scroll", "auto", "visible", "clip", "hidden visible"]),
    ("white-space", &["pre", "pre-wrap", "pre-line", "nowrap", "normal", "break-spaces"]),
    ("direction", &["rtl", "ltr"]),
    ("unicode-bidi", &["bidi-override", "isolate", "embed", "plaintext", "isolate-override"]),
    ("text-align", &["left", "right", "center", "justify", "start", "end"]),
    ("vertical-align", &["top", "bottom", "middle", "super", "sub", "text-top", "text-bottom", "5px", "-50%", "1e20px"]),
    ("box-sizing", &["border-box", "content-box"]),
    ("flex", &["1", "1 1 0", "none", "0 1 auto", "1e30 1e30 1px", "calc(infinity) calc(infinity) 1px", "3e38", "auto"]),
    ("flex-direction", &["row", "column", "row-reverse", "column-reverse"]),
    ("flex-wrap", &["wrap", "nowrap", "wrap-reverse"]),
    ("align-items", &["center", "stretch", "baseline", "safe end", "flex-end", "last baseline", "start"]),
    ("justify-content", &["center", "space-between", "space-around", "space-evenly", "unsafe end", "flex-end", "stretch"]),
    ("align-content", &["center", "space-between", "stretch", "end"]),
    ("order", &["1", "-1", "99999999999"]),
    ("grid-template-columns", &["1fr 2fr", "repeat(3, 1fr)", "repeat(auto-fill, 10px)", "repeat(auto-fit, minmax(20px, 1fr))", "[a] 10px [b] auto [a]", "repeat(100000, 1px)", "minmax(0, 0) 1e30fr", "3e38fr 3e38fr minmax(1px, 3e38fr)", "repeat(auto-fill, 0px)", "fit-content(20px) max-content", "subgrid", "none"]),
    ("grid-template-rows", &["10px 20px", "1fr 1fr", "repeat(2, auto)", "repeat(auto-fill, 5%)"]),
    ("grid-template-areas", &["'a b' 'c c'", "'a a' 'a b'", "'.'"]),
    ("grid-auto-flow", &["column", "dense", "row dense", "column dense"]),
    ("grid-area", &["a", "1 / 2 / 3 / 4", "-1 / -1", "100000 / 100000", "span 3 / span 1000000", "b / span 2", "2147483647 / 1"]),
    ("grid-column", &["1 / -1", "span 2", "3", "a / b", "-5 / 5"]),
    ("columns", &["2", "100px", "3 20px", "100000", "1e-9px"]),
    ("column-span", &["all"]),
    ("border", &["1px solid", "medium double red", "1e9px solid", "3px groove #888", "none", "5px dashed blue", "thin dotted"]),
    ("border-collapse", &["collapse", "separate"]),
    ("border-spacing", &["5px", "0", "1e9px 3px"]),
    ("border-radius", &["5px", "50%", "1e9px", "10px 20px / 5px"]),
    ("table-layout", &["fixed", "auto"]),
    ("font", &["16px/1.5 serif", "bold 2em sans-serif", "0/0 a", "italic 1e9px monospace", "small-caps 12px/0 serif", "caption"]),
    ("line-height", &["0", "1", "normal", "1e9", "-1", "50%"]),
    ("font-variant-caps", &["small-caps", "all-small-caps"]),
    ("text-transform", &["uppercase", "lowercase", "capitalize", "full-width"]),
    ("word-break", &["break-all", "keep-all", "break-word"]),
    ("overflow-wrap", &["anywhere", "break-word"]),
    ("line-break", &["anywhere", "loose", "strict"]),
    ("text-overflow", &["ellipsis", "clip"]),
    ("-webkit-line-clamp", &["2", "0", "99999999999"]),
    ("list-style", &["decimal", "upper-roman inside", "disc", "none", "lower-greek outside", "'x'", "hebrew", "armenian"]),
    ("counter-increment", &["a", "a 2147483647", "b -5", "list-item 99"]),
    ("counter-reset", &["a 2147483647", "a b", "a -2147483648"]),
    ("content", &["'x'", "counter(a)", "counters(a, '.', lower-roman)", "open-quote", "close-quote", "attr(class)", "none", "url(x.png)", "'\\a' '\\110000'"]),
    ("background", &["red", "url(x.png) no-repeat 50% / cover", "linear-gradient(red, blue)", "radial-gradient(circle at 1e9px, red, blue 1e9px)", "repeating-linear-gradient(45deg, red 0, blue 1e-9px)", "conic-gradient(red, blue)", "linear-gradient(red) 0 0 / 1px 1px"]),
    ("box-shadow", &["0 0 5px red", "1e9px 0 1e9px 1e9px blue", "inset 0 0 3px"]),
    ("transform", &["translate(50%, 10px)", "rotate(45deg)", "scale(0)", "scale(1e20)", "matrix(1,2,3,4,1e30,6)", "translateX(-1e30px)"]),
    ("opacity", &["0", ".5", "2", "-1"]),
    ("z-index", &["1", "-1", "auto", "2147483648"]),
    ("clip-path", &["inset(50%)", "inset(0)", "inset(-10px 5px)"]),
    ("clip", &["rect(0, 0, 0, 0)", "rect(auto, 5px, 9px, auto)"]),
    ("aspect-ratio", &["1", "16 / 9", "0 / 1", "1 / 0", "1e30 / 1e-30", "auto 2", "calc(infinity)"]),
    ("object-fit", &["cover", "contain", "none"]),
    ("visibility", &["hidden", "collapse", "visible"]),
    ("zoom", &["2", "0"]),
    ("text-decoration", &["underline", "line-through red wavy", "overline dotted 1e9px"]),
    ("mask", &["url(x.svg)", "none"]),
    ("all", &["initial", "unset", "inherit"]),
    ("--a", &["5px", "var(--b)", "var(--a)", ""]),
    ("--b", &["var(--a)", "var(--c) var(--c)", "x y z"]),
    ("--c", &["var(--b)", "red"]),
    ("writing-mode", &["vertical-rl", "horizontal-tb"]),
    ("tab-size", &["0", "4", "1e9", "10px"]),
];
const LONG: &[&str] = &[
    "width", "height", "min-width", "max-width", "min-height", "max-height", "margin", "margin-left", "margin-top", "margin-bottom", "padding", "padding-left", "padding-top", "top", "left", "right", "bottom", "inset", "font-size", "letter-spacing", "word-spacing", "text-indent", "gap", "flex-basis", "border-width",
    "outline-width", "column-gap", "line-height", "vertical-align", "background-size", "background-position", "margin-inline", "padding-block", "inline-size", "border-spacing", "border-radius",
];
const COLORED: &[&str] = &["color", "background-color", "border-color", "outline-color", "text-decoration-color", "fill", "stroke"];
const SELECTORS: &[&str] = &[
    "*", "div", "span", "td", ".a", ".b", "#c", "div > *", "* + *", "* ~ .a", "div div", ":first-child", ":nth-child(2n+1)", ":nth-child(-n+3 of .a)", ":not(.a)", ":is(div, span) b", ":has(> .a)", ":has(+ *)", "::before", "*::after", "p::first-letter", "div::first-line", "li::marker", "[class]", "[class~='b' i]", ":root", "body", ":empty",
    ":where(.a)", "a:hover", ":nth-last-of-type(99999999999)", "&", ":host", "..", "div,", "*|*", "svg|g", "::-webkit-thing", "table *", "tr:nth-child(odd) td",
];

fn declarations(c: &mut Chance, most: usize) -> String {
    let mut out = String::new();
    for _ in 0..1 + c.below(most) {
        let (name, value) = match c.below(10) {
            0..=4 => { let p = &OWN[c.below(OWN.len())]; (p.0, c.one(p.1)) }
            5..=7 => (c.one(LONG), c.one(LENGTHS)),
            8 => (c.one(COLORED), c.one(COLORS)),
            // A value that belongs to something else.
            _ => { let (p, q) = (&OWN[c.below(OWN.len())], &OWN[c.below(OWN.len())]); (p.0, c.one(q.1)) }
        };
        out.push_str(name);
        out.push(':');
        out.push_str(value);
        if c.is(6) {
            out.push_str(c.one(&[" !important", " !", "(", "}", "\"", "/*", "\\"]));
        }
        out.push_str(if c.is(97) { ";" } else { "" });
    }
    out
}
fn sheet(c: &mut Chance) -> String {
    let mut out = String::new();
    for _ in 0..1 + c.below(6) {
        let around = c.is(12);
        if around {
            out.push_str(c.one(&["@media (min-width: 100px) {", "@media print, screen and (width < 1e9px) {", "@layer a, b; @layer a {", "@supports (display: grid) {", "@container (width > 1px) {", "@scope (.a) {", "@nothing x {", "@media not all {", "@import 'x.css';", "@font-face {", "@keyframes x {"]));
        }
        let (one, other) = (c.one(SELECTORS), c.one(SELECTORS));
        let between = c.one(&["", ",", " ", ">", "::before, "]);
        out.push_str(&format!("{one}{between}{}{{{}", if between.is_empty() { "" } else { other }, declarations(c, 5)));
        if c.is(8) {
            out.push_str(&format!("&:hover, {}{{{}}}", c.one(SELECTORS), declarations(c, 2)));
        }
        out.push_str(if c.is(96) { "}" } else { "" });
        out.push_str(if around && c.is(90) { "}" } else { "" });
    }
    out
}
fn attributes(c: &mut Chance) -> String {
    let mut out = String::new();
    while c.is(45) {
        match c.below(8) {
            0..=3 => out.push_str(&format!(" style=\"{}\"", declarations(c, 4).replace('"', "'"))),
            4 => out.push_str(&format!(" class=\"{}\"", c.one(&["a", "b", "a b", "", "A"]))),
            5 => out.push_str(" id=c"),
            6 => {
                let name = c.one(&["width", "height", "colspan", "rowspan", "span", "size", "border", "cellpadding", "value", "start", "viewBox", "d", "x", "r", "max", "rows", "cols"]);
                let value = c.one(&["0", "1", "3", "-1", "50%", "99999999999", "1000", "x", "", "0 0 10 10", "M0 0L10 10A1 2 3 0 1 5 5z", "M0,0c1e30,1,2,3,4,5", "1e-30"]);
                out.push_str(&format!(" {name}=\"{value}\""));
            }
            _ => {
                let pair = c.one(&["dir=rtl", "dir=auto", "src=x.png", "href='#c'", "hidden", "open", "align=right", "valign=top", "bgcolor=#1", "type=checkbox", "stretchy=true", "displaystyle=true", "lang=ja", "srcset='a.png 2x, b.png 1e9w'", "loading=lazy", "=", "\"", "a='"]);
                out.push(' ');
                out.push_str(pair);
            }
        }
    }
    out
}
pub fn page(seed: u64) -> String {
    let c = &mut Chance::new(seed);
    let mut out = String::from(if c.is(70) { "<!doctype html>" } else { "" });
    let mut open: Vec<&str> = Vec::new();
    for _ in 0..3 + c.below(30) {
        match c.below(20) {
            0..=8 => {
                let t = c.one(TAGS);
                out.push_str(&format!("<{t}{}>", attributes(c)));
                open.push(t);
            }
            9..=12 => out.push_str(c.one(WORDS)),
            13..=16 => if let Some(t) = open.pop() { out.push_str(&format!("</{t}>")) },
            17 => out.push_str(&format!("</{}>", c.one(TAGS))),
            18 => out.push_str(&format!("<style>{}</style>", sheet(c))),
            _ => out.push_str(c.one(&["<!-- x -->", "<!--", "-->", "<![CDATA[x]]>", "<br/>", "<table><td>", "</p>", "</br>", "<a><a>", "<script>x</script>", "<b><p></b>", "<svg><p>", "<select><div>"])),
        }
    }
    out
}

/// Lay a page out and say what to draw. The answer is how many things there are.
fn show(text: Vec<u8>, kind: &str) -> usize {
    let (to, from) = channel();
    let view = View { w: 800.0, h: 600.0, scale: 1.0, dark: false };
    for m in [ToPage::Open { url: "http://wpt.test/x".into(), view }, ToPage::Head { id: 0, url: "http://wpt.test/x".into(), status: 200, kind: kind.into() }, ToPage::Body { id: 0, part: Bytes(text) }, ToPage::End { id: 0, error: None }] {
        let _ = to.send(m);
    }
    let count = Rc::new(Cell::new(0));
    let (own, mut to) = (count.clone(), Some(to));
    breener_page::run(from, Box::new(move |m| {
        let Some(line) = &to else { return };
        match m {
            FromPage::Fetch { id, .. } if id > 0 => drop(line.send(ToPage::End { id, error: Some("nothing".into()) })),
            FromPage::Font { number, much } => drop(line.send(ToPage::Font { number, bytes: crate::reftest::font(number, &much) })),
            FromPage::Scene { scene } => {
                own.set(scene.items.len());
                if scene.done {
                    to = None;
                }
            }
            FromPage::Still { done: true } => to = None,
            _ => {}
        }
    }));
    count.get()
}

struct Work {
    next: AtomicU64,
    /// What each thread is at, and since when, in milliseconds.
    at: Vec<(AtomicU64, AtomicU64)>,
    slowest: Mutex<(Duration, u64)>,
    bad: Mutex<BTreeMap<String, (u64, u32)>>,
}

/// Do EACH for the numbers from FIRST to END on all processors. A panic is noted, and an endless loop ends it all.
fn many(most: usize, first: u64, end: u64, each: impl Fn(u64) + Send + Sync + 'static) -> bool {
    thread_local! { static PLACE: Cell<Option<String>> = const { Cell::new(None) } }
    std::panic::set_hook(Box::new(|i| PLACE.set(i.location().map(|l| format!("{l}: {}", i.payload().downcast_ref::<String>().map(String::as_str).or(i.payload().downcast_ref::<&str>().copied()).unwrap_or(""))))));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(most));
    let start = Instant::now();
    let work = Arc::new(Work { next: AtomicU64::new(first), at: (0..threads).map(|_| Default::default()).collect(), slowest: Mutex::default(), bad: Mutex::default() });
    let each = Arc::new(each);
    let all: Vec<_> = (0..threads).map(|n| {
        let (work, each) = (work.clone(), each.clone());
        std::thread::Builder::new().stack_size(STACK).spawn(move || loop {
            let seed = work.next.fetch_add(1, Ordering::Relaxed);
            if seed >= end {
                work.at[n].1.store(u64::MAX, Ordering::Relaxed);
                return;
            }
            work.at[n].0.store(seed, Ordering::Relaxed);
            work.at[n].1.store(start.elapsed().as_millis() as u64, Ordering::Relaxed);
            let own = Instant::now();
            if catch_unwind(AssertUnwindSafe(|| each(seed))).is_err() {
                let place = PLACE.take().unwrap_or_default();
                let mut bad = work.bad.lock().unwrap_or_else(PoisonError::into_inner);
                bad.entry(place.chars().take(200).collect()).or_insert((seed, 0)).1 += 1;
            }
            let mut slowest = work.slowest.lock().unwrap_or_else(PoisonError::into_inner);
            *slowest = (*slowest).max((own.elapsed(), seed));
        })
    }).collect();
    let mut said = 0;
    while work.at.iter().any(|a| a.1.load(Ordering::Relaxed) != u64::MAX) {
        std::thread::sleep(Duration::from_millis(200));
        let now = start.elapsed().as_millis() as u64;
        for a in &work.at {
            let since = a.1.load(Ordering::Relaxed);
            if since != u64::MAX && now.saturating_sub(since) > 30_000 {
                println!("number {} does not end", a.0.load(Ordering::Relaxed));
                std::process::exit(1);
            }
        }
        if now / 60_000 > said {
            said = now / 60_000;
            eprintln!("{} after {said} min", work.next.load(Ordering::Relaxed) - first);
        }
    }
    all.into_iter().flatten().for_each(|t| drop(t.join()));
    let bad = work.bad.lock().unwrap_or_else(PoisonError::into_inner);
    for (place, (seed, count)) in bad.iter() {
        println!("{count} panics, first at number {seed}: {place}");
    }
    let (time, seed) = *work.slowest.lock().unwrap_or_else(PoisonError::into_inner);
    println!("{} in {:.0} s, {} panics; the slowest took {:.2} s, number {seed}", end - first, start.elapsed().as_secs_f32(), bad.values().map(|b| b.1).sum::<u32>(), time.as_secs_f32());
    bad.is_empty()
}

pub fn pages(first: u64, count: u64) -> bool {
    many(10, first, first + count, |n| {
        show(page(n).into_bytes(), "text/html; charset=utf-8");
    })
}

/// Each file of a folder, COUNT times with something wrong: bytes changed, lost, or put twice, and the end cut off.
pub fn files(folder: &Path, count: u64) -> bool {
    let mut all: Vec<(String, Vec<u8>)> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| Some((e.file_name().into_string().ok()?, std::fs::read(e.path()).ok()?))).collect();
    all.sort();
    if all.is_empty() {
        println!("no files");
        return false;
    }
    println!("{} files", all.len());
    many(10, 0, count * all.len() as u64, move |n| {
        let (name, bytes) = &all[(n % all.len() as u64) as usize];
        let mut bytes = bytes.clone();
        let c = &mut Chance::new(n);
        for _ in 0..1 + c.below(8) {
            if bytes.is_empty() {
                break;
            }
            // Most of what steers a decoder is at the start.
            let most = if c.is(60) { bytes.len().min(600) } else { bytes.len() };
            let at = c.below(most);
            let end = (at + 1 + c.below(40)).min(bytes.len());
            match c.below(7) {
                0 | 1 => bytes[at] = c.next() as u8,
                2 => bytes[at] ^= 1 << c.below(8),
                3 => bytes[at] = [0, 0xff, 0x7f, 0x80][c.below(4)],
                4 => drop(bytes.drain(at..end)),
                5 => { let twice = bytes[at..end].to_vec(); bytes.splice(at..at, twice); }
                _ => if c.is(30) { bytes.truncate(at) },
            }
        }
        if name.ends_with(".html") || name.ends_with(".xml") {
            show(bytes, if name.ends_with(".html") { "text/html" } else { "application/xhtml+xml" });
            return;
        }
        if let Some((w, h)) = breener_picture::size(&bytes) {
            let _ = breener_picture::decode(&bytes, 50_000_000, (w.min(300), h.min(300)));
        } else if let Some((doc, root)) = breener_picture::svg::read(&bytes) {
            let _: &Document = &doc;
            breener_picture::svg::draw(&doc, root, (200, 200), &Rc::new(breener_css::Style::initial(false)), None, None);
        }
    })
}

/// A hundred thousand tags in each other, of several kinds.
pub fn deep(only: Option<&str>) -> bool {
    let own: Vec<(&str, String)> = [
        ("div", "<div>"), ("b", "<b>"), ("span", "<span>"), ("table", "<table><td>"), ("list", "<ul><li>"), ("svg", "<svg><g>"), ("math", "<math><mrow>"), ("links", "<a href=x><div>"), ("inline-block", "<div style=display:inline-block>"),
        ("flex", "<div style=display:flex>"), ("grid", "<div style=display:grid>"), ("float", "<div style=float:left>"), ("fractions", "<math><mfrac><mi>x</mi>"), ("font", "<p><font>"), ("template", "<template>"), ("select", "<select><option>"), ("button", "<object><button>"),
    ].into_iter().map(|(name, tag)| (name, format!("<!doctype html>{}x", tag.repeat(100_000)))).chain([
        ("sheet", format!("<style>{}</style>x", "@media all{".repeat(100_000))),
        ("selector", format!("<style>{}{{color:red}}</style>x", ":not(".repeat(100_000))),
        ("calc", format!("<p style='width:{}1px'>x", "calc(".repeat(100_000))),
        ("parentheses", format!("<p style='--a:{}'>x", "(".repeat(100_000))),
        ("siblings", format!("<style>p~p{{color:red}} p+p{{margin:1px}}</style>{}", "<p>x".repeat(100_000))),
    ]).filter(|o| only.is_none_or(|n| n == o.0)).collect();
    let count = own.len() as u64;
    many(1, 0, count, move |n| {
        let start = Instant::now();
        let (name, text) = &own[n as usize];
        let items = show(text.clone().into_bytes(), "text/html");
        println!("{name}: {items} things to draw after {:.2} s", start.elapsed().as_secs_f32());
    })
}

/// One page from a file, which is enough to see it fail.
pub fn one(path: &str) {
    let text = std::fs::read(path).unwrap_or_default();
    let all = std::thread::Builder::new().stack_size(STACK).spawn(move || show(text, "text/html; charset=utf-8"));
    match all.map(std::thread::JoinHandle::join) {
        Ok(Ok(n)) => println!("{n} things to draw"),
        _ => std::process::exit(1),
    }
}

/// Cut a page that fails down to what it takes to fail.
pub fn least(seed: u64) {
    let fails = |text: &str| -> bool {
        let file = format!("least-{seed}.html");
        let Ok(program) = std::env::current_exe() else { return false };
        if std::fs::write(&file, text).is_err() {
            return false;
        }
        let Ok(mut child) = std::process::Command::new(program).args(["show", &file]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() else { return false };
        let end = Instant::now() + Duration::from_secs(2);
        let failed = loop {
            match child.try_wait() {
                Ok(Some(status)) => break !status.success(),
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(2)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break true;
                }
            }
        };
        let _ = std::fs::remove_file(&file);
        failed
    };
    let mut text: Vec<char> = page(seed).chars().collect();
    if !fails(&text.iter().collect::<String>()) {
        println!("number {seed} does not fail");
        return;
    }
    let mut size = text.len() / 2;
    while size > 0 {
        let mut at = 0;
        while at < text.len() {
            let less: Vec<char> = text[..at].iter().chain(text.iter().skip(at + size)).copied().collect();
            if fails(&less.iter().collect::<String>()) {
                text = less;
            } else {
                at += size;
            }
        }
        size /= 2;
    }
    println!("{seed}: {}", text.iter().collect::<String>());
}
