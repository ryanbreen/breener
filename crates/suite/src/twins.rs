//! Pages that change by chance, each beside one that is made anew after every step.

use crate::damage::{attributes, declarations, many, page as wild, Chance, WORDS};
use breener_dom::{a, AttrNs, Atom, Change, Document, Kind, NodeId, Ns, Shadow};
use breener_html::Parser;
use breener_page::scene::View;
use breener_page::twin::Twin;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};

const TAGS: &[&str] = &["div", "div", "div", "p", "span", "span", "b", "a href=x", "ul", "li", "li", "table", "tr", "td", "td", "h2", "img src=x.svg", "img src=y.svg width=20", "input", "input type=checkbox", "button", "section", "ol", "br", "details open", "summary", "label", "em", "pre", "select", "option", "textarea", "svg viewBox='0 0 9 9'", "circle r=4"];
const CLASSES: &[&str] = &["a", "b", "c", "d", "e", "f"];
/// What sheets of real pages say.
const CALM: &[&str] = &[
    "display:flex", "display:inline-flex", "display:grid", "display:none", "display:inline-block", "display:block", "display:table", "display:contents", "display:flow-root", "display:inline", "display:table-cell", "float:left", "float:right", "clear:both", "clear:left",
    "position:relative", "position:absolute", "position:fixed", "position:sticky", "top:0", "left:10px", "right:0", "bottom:5px", "inset:0", "overflow:hidden", "overflow:auto", "width:50%", "width:120px", "width:auto", "height:40px", "height:50%", "min-height:30px", "max-width:200px",
    "min-width:0", "margin:10px", "margin:0 auto", "margin-top:20px", "margin-top:-10px", "margin-bottom:1em", "padding:5px", "padding:0", "padding-top:10px", "border:1px solid red", "border-top:3px dashed", "border-radius:6px", "color:blue", "color:red", "background:#eee", "background:linear-gradient(red,blue)",
    "background:url(x.svg)", "font-size:20px", "font-size:.8em", "font-weight:bold", "font-family:monospace", "font-style:italic", "line-height:1.2", "line-height:30px", "text-align:center", "text-align:right", "text-align:justify", "text-decoration:underline", "white-space:nowrap", "white-space:pre-wrap",
    "vertical-align:top", "vertical-align:middle", "flex:1", "flex:none", "flex-direction:column", "flex-wrap:wrap", "gap:8px", "align-items:center", "align-items:baseline", "align-self:end", "justify-content:space-between", "order:-1", "order:2", "grid-template-columns:1fr 2fr", "grid-template-columns:repeat(3,1fr)", "grid-column:span 2",
    "z-index:1", "z-index:-1", "opacity:.5", "opacity:0", "transform:translate(5px,5px)", "transform:rotate(10deg)", "visibility:hidden", "visibility:visible", "box-sizing:border-box", "list-style:decimal", "list-style:none", "list-style-position:inside", "columns:2", "--x:5px", "--x:red", "width:var(--x,30px)", "color:var(--x)",
    "counter-increment:k", "counter-reset:k", "direction:rtl", "text-transform:uppercase", "letter-spacing:1px", "border-collapse:collapse", "table-layout:fixed", "height:100%", "aspect-ratio:2", "font-size:2rem", "width:10em", "text-indent:1em", "text-overflow:ellipsis", "outline:1px solid", "filter:grayscale(1)", "width:min-content", "width:max-content", "height:20vh",
    "-webkit-line-clamp:2", "background:inherit", "display:inherit", "width:inherit", "margin:inherit", "border:inherit", "all:unset", "fill:red",
];
const SIMPLE: &[&str] = &["div", "span", "p", "li", "td", "*", ":first-child", ":last-child", ":only-child", ":nth-child(2n)", ":nth-child(3)", ":nth-last-child(2)", ":first-of-type", ":nth-of-type(2n+1)", ":last-of-type", ":empty", ":not(.a)", ":not(:first-child)", ":is(.a,.b)", ":hover", ":focus", ":focus-visible", ":active", ":checked", ":focus-within", ":target", "[title]", "[title=t]", "[class~=b]", "#i", "#j", ":has(.a)", ":has(> .b)", ":has(+ .c)", ":has(:checked)", ":lang(de)", ":disabled", ":placeholder-shown", ":nth-child(2 of .a)", ":root", "body", ":open", "table", "input", "img", "svg", "circle"];

fn simple(c: &mut Chance) -> String {
    if c.is(55) { format!(".{}", c.one(CLASSES)) } else { c.one(SIMPLE).to_owned() }
}
fn selector(c: &mut Chance) -> String {
    let mut out = simple(c);
    while c.is(40) {
        out.push_str(c.one(&[" ", " ", " > ", " + ", " ~ ", ""]));
        // A name of an element stands only at the start.
        let next = simple(c);
        if next.starts_with(|c: char| c.is_ascii_alphabetic() || c == '*') && out.ends_with(|c: char| !c.is_whitespace()) {
            continue;
        }
        out.push_str(&next);
    }
    let out = out.trim_end_matches([' ', '>', '+', '~']).to_owned();
    if c.is(12) { format!("{out}{}", c.one(&["::before", "::after", "::first-letter", "::marker"])) } else { out }
}
fn calm(c: &mut Chance, most: usize) -> String {
    (0..1 + c.below(most)).map(|_| format!("{};", c.one(CALM))).collect()
}
fn rules(c: &mut Chance) -> String {
    let mut out = String::new();
    for _ in 0..1 + c.below(8) {
        let content = if c.is(20) { c.one(&["content:'x';", "content:counter(k);", "content:open-quote;", "content:attr(title);"]) } else { "" };
        let rule = format!("{}{{{content}{}}}", selector(c), calm(c, 4));
        match c.below(12) {
            0 => out.push_str(&format!("@media (min-width:{}px){{{rule}}}", c.one(&["500", "700", "900"]))),
            1 => out.push_str(&format!("@layer {}{{{rule}}}", c.one(&["p", "q"]))),
            _ => out.push_str(&rule),
        }
    }
    out
}
fn own(c: &mut Chance) -> String {
    let mut out = String::new();
    if c.is(55) {
        out.push_str(&format!(" class='{} {}'", c.one(CLASSES), if c.is(40) { c.one(CLASSES) } else { "" }));
    }
    if c.is(15) {
        out.push_str(&format!(" style='{}'", calm(c, 3)));
    }
    if c.is(8) {
        out.push_str(c.one(&[" id=i", " id=j", " title=t", " hidden", " lang=de", " dir=rtl", " checked", " disabled", " width=50", " colspan=2", " rowspan=2", " placeholder=p"]));
    }
    out
}
fn parts(c: &mut Chance, most: usize) -> String {
    let mut out = String::new();
    let mut open: Vec<&str> = Vec::new();
    for _ in 0..1 + c.below(most) {
        match c.below(10) {
            0..=4 => {
                let t = c.one(TAGS);
                out.push_str(&format!("<{t}{}>", own(c)));
                open.push(t.split(' ').next().unwrap_or(t));
            }
            5..=7 => out.push_str(c.one(&["some words in a row that are so many that they take more than a line of a narrow box ", "word ", "two words", " ", "\n", "a", "supercalifragilistic "])),
            _ => if let Some(t) = open.pop() { out.push_str(&format!("</{t}>")) },
        }
    }
    out
}
fn page(c: &mut Chance, n: u64) -> String {
    if n % 4 == 3 {
        return wild(n);
    }
    let sheets: String = (0..1 + c.below(2)).map(|_| format!("<style>{}</style>", rules(c))).collect();
    format!("{}{sheets}<body{}>{}", if c.is(90) { "<!doctype html>" } else { "" }, own(c), parts(c, 50))
}

fn parse(text: &str) -> Document {
    let mut p = Parser::new(true);
    p.feed(text);
    p.end()
}

/// Whether a node is in another one, or in a shadow tree of something in it.
fn has(doc: &Document, top: NodeId, mut n: NodeId) -> bool {
    loop {
        if n == top {
            return true;
        }
        match doc.parent(n).or_else(|| doc.shadow(n).map(|s| s.host)) {
            Some(up) => n = up,
            None => return false,
        }
    }
}
/// Change something in the page. What was done comes back.
fn change(t: &Twin, c: &mut Chance) -> String {
    let mut doc = t.w.doc.borrow_mut();
    let doc = &mut *doc;
    let all = doc.every_shown();
    let elements: Vec<NodeId> = all.iter().copied().filter(|n| doc.el(*n).is_some()).collect();
    let texts: Vec<NodeId> = all.iter().copied().filter(|n| matches!(doc.kind(*n), Kind::Text(_))).collect();
    let pick = |c: &mut Chance, from: &[NodeId]| if from.is_empty() { None } else { Some(from[c.below(from.len())]) };
    let Some(n) = pick(c, &elements) else {
        let body = doc.element(Ns::Html, a::HTML, vec![]);
        let root = doc.root();
        doc.append(root, body);
        return "a new root".into();
    };
    let at = n.index();
    let head = [a::HTML, a::HEAD, a::BODY];
    let is_head = doc.el(n).is_some_and(|e| head.contains(&e.name));
    match c.below(24) {
        0..=3 => {
            let value = format!("{} {}", c.one(CLASSES), if c.is(40) { c.one(CLASSES) } else { "" });
            doc.set_plain(n, a::CLASS, &value);
            format!("class of {at}: {value}")
        }
        4 | 5 => {
            let value = if c.is(15) { declarations(c, 4) } else { calm(c, 3) };
            doc.set_plain(n, a::STYLE, &value);
            format!("style of {at}: {value}")
        }
        6 => {
            let name = doc.el(n).and_then(|e| e.attrs.get(c.below(e.attrs.len())).map(|a| a.name));
            if let Some(name) = name {
                doc.remove_attr(n, AttrNs::None, name);
            }
            format!("{at} without {name:?}")
        }
        7..=9 => {
            let text = if c.is(20) { c.one(WORDS).to_owned() } else { c.one(&["", " ", "one", "many words that will need more than one line in many of the boxes ", "x\ny", "two words"]).to_owned() };
            match pick(c, &texts) {
                Some(n) => {
                    doc.set_data(n, text.clone());
                    format!("text {}: {text:?}", n.index())
                }
                None => String::new(),
            }
        }
        10..=12 => {
            // Something new, from a page of its own.
            let text = if c.is(85) { parts(c, 6) } else { format!("<b{}>x", attributes(c)) };
            let other = parse(&format!("<!doctype html><body>{text}"));
            let mut made = vec![];
            if let Some(b) = other.body() {
                let all = doc.create(Kind::Fragment);
                doc.import(&other, b, all);
                made.extend(doc.children(all));
            }
            let kids: Vec<NodeId> = doc.children(n).collect();
            let before = if c.is(50) { pick(c, &kids) } else { None };
            for m in made {
                doc.detach(m);
                doc.insert(n, m, before);
            }
            format!("into {at} before {:?}: {text}", before.map(NodeId::index))
        }
        13 | 14 if !is_head => {
            doc.detach(n);
            format!("{at} is out")
        }
        15 if !is_head => {
            let to: Vec<NodeId> = elements.iter().copied().filter(|m| !has(doc, n, *m)).collect();
            let Some(to) = pick(c, &to) else { return String::new() };
            let kids: Vec<NodeId> = doc.children(to).filter(|k| *k != n).collect();
            let before = if c.is(60) { pick(c, &kids) } else { None };
            doc.detach(n);
            doc.insert(to, n, before);
            format!("{at} goes into {} before {:?}", to.index(), before.map(NodeId::index))
        }
        16 => {
            let pair = c.one(&["id=i", "id=j", "title=t", "title=u", "hidden=", "lang=de", "dir=rtl", "open=", "checked=", "disabled=", "width=50", "width=10%", "height=30", "colspan=2", "rowspan=2", "value=5", "type=checkbox", "type=text", "src=y.svg", "src=x.svg", "start=5", "href=#x", "placeholder=pp", "align=right", "bgcolor=red", "slot=s", "viewBox=0 0 30 9", "loading=lazy", "rows=5", "size=3", "selected=", "border=1", "cellpadding=9"]);
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            doc.set_plain(n, Atom::new(name), value);
            format!("{at}: {pair}")
        }
        17 => {
            let own = if c.is(80) { Some(n) } else { None };
            match c.below(4) {
                0 | 1 => t.w.hover.set(own),
                2 => t.w.active.set(own),
                _ => {
                    t.w.focus.set(own);
                    t.w.by_keys.set(c.is(50));
                }
            }
            format!("the pointer or the keys are at {:?}", own.map(NodeId::index))
        }
        18 => {
            let sheet = elements.iter().copied().find(|n| doc.is(*n, a::STYLE)).and_then(|s| doc.first(s));
            let text = rules(c);
            if let Some(s) = sheet {
                doc.set_data(s, text.clone());
            }
            format!("the sheet: {text}")
        }
        19 => {
            let text = rules(c);
            let top = doc.top(n);
            let mut all = t.w.adopted.borrow_mut();
            all.retain(|s| s.0 != top);
            if c.is(70) {
                all.push((top, text.as_str().into()));
            }
            doc.note(Change::Sheets(top));
            format!("a sheet of {} beside: {text}", top.index())
        }
        20 => {
            let fields: Vec<NodeId> = elements.iter().copied().filter(|n| doc.el(*n).is_some_and(|e| matches!(e.name, a::INPUT | a::TEXTAREA | a::SELECT | a::OPTION))).collect();
            let Some(n) = pick(c, &fields) else { return String::new() };
            let (on, value) = (c.is(50), c.one(&["", "abc", "1"]));
            if let Some(e) = doc.el_mut(n) {
                e.state().checked = Some(on);
                e.state().value = Some(value.into());
            }
            doc.note(Change::State(n));
            format!("field {}: {on} {value:?}", n.index())
        }
        21 if doc.el(n).is_some_and(|e| matches!(e.name.as_str(), "div" | "span" | "p" | "section") && e.shadow.is_none()) => {
            let root = doc.attach_shadow(n, Shadow::of(n));
            let text = format!("<style>{}:host{{{}}}:host(.a){{{}}}::slotted(.b){{{}}}</style><div>{}<slot></slot></div><slot name=s>{}</slot>", rules(c), calm(c, 2), calm(c, 2), calm(c, 2), parts(c, 5), parts(c, 3));
            let other = parse(&format!("<!doctype html><body>{text}"));
            if let Some(b) = other.body() {
                let all = doc.create(Kind::Fragment);
                doc.import(&other, b, all);
                for m in doc.children(all).collect::<Vec<_>>() {
                    doc.detach(m);
                    doc.append(root, m);
                }
            }
            format!("a shadow of {at}: {text}")
        }
        22 => {
            let view = View { w: [800.0, 600.0, 400.0, 1000.0][c.below(4)], h: [600.0, 300.0][c.below(2)], scale: [1.0, 2.0, 1.5][c.below(3)], dark: c.is(20) };
            let out = format!("{view:?}");
            t.view(view);
            out
        }
        23 => {
            t.target(Some(n).filter(|_| c.is(70)));
            format!("the target is {at} or nothing")
        }
        _ => String::new(),
    }
}

fn font(n: u16) -> Option<Vec<u8>> {
    crate::reftest::font(n).map(|b| b.0)
}

thread_local! { static LAST: RefCell<Option<Twin>> = const { RefCell::new(None) } }

/// Do the steps of a page one after the other. The first that fails comes back with what was done and what was wrong.
fn run(text: &str, steps: &[u64], say: bool) -> Result<(), (usize, String)> {
    let doc = parse(text);
    let t = Twin::new(doc, LAST.take(), font);
    let out = (|| {
        t.compare().map_err(|e| (0, format!("FAILS {e}")))?;
        for (n, s) in steps.iter().enumerate() {
            let c = &mut Chance::new(*s);
            let mut done = String::new();
            for _ in 0..1 + c.below(3) {
                done.push_str(&change(&t, c));
                done.push_str("\n    ");
            }
            if c.is(30) {
                for u in t.wanted() {
                    let bytes: Option<&[u8]> = if u.contains("x.svg") || u.contains("x.png") { Some(b"<svg xmlns='http://www.w3.org/2000/svg' width='40' height='30'><path d='M0 0h9v9z'/></svg>") } else { None };
                    t.picture(&u, bytes);
                    done.push_str(&format!("picture {u}: {}\n    ", bytes.is_some()));
                }
            }
            if say {
                println!("{n}: {done}");
            }
            t.compare().map_err(|e| (n + 1, format!("after {done}\nFAILS {e}")))?;
        }
        Ok(())
    })();
    LAST.set(Some(t));
    out
}

fn steps(n: u64, count: u64) -> Vec<u64> {
    (0..count).map(|k| n * 1000 + k).collect()
}

pub fn all(first: u64, pages: u64, count: u64) -> bool {
    let done = std::sync::Arc::new(AtomicU64::new(0));
    let own = done.clone();
    let good = many(10, first, first + pages, move |n| {
        let text = page(&mut Chance::new(n), n);
        if let Err((_, e)) = run(&text, &steps(n, count), false) {
            // The kind of failure, and not each one.
            let kind: String = e.rsplit("FAILS ").next().unwrap_or("").chars().filter(|c| !c.is_ascii_digit()).take_while(|c| !matches!(c, ':' | '<' | '(' | '{')).take(60).collect();
            panic!("{kind}");
        }
        own.fetch_add(count, Ordering::Relaxed);
    });
    println!("{} steps were the same", done.load(Ordering::Relaxed));
    good
}

/// One page with each step written down.
pub fn say(n: u64, count: u64) {
    let text = page(&mut Chance::new(n), n);
    println!("{text}");
    match run(&text, &steps(n, count), true) {
        Ok(()) => println!("the same after all steps"),
        Err((_, e)) => println!("{e}"),
    }
}

/// One page cut down to what it takes to fail.
pub fn least(n: u64, count: u64) {
    std::panic::set_hook(Box::new(|_| {}));
    let fails = |text: &str, steps: &[u64]| catch_unwind(AssertUnwindSafe(|| run(text, steps, false))).map_or(Some((usize::MAX, "a panic".to_owned())), |r| r.err());
    let mut text = page(&mut Chance::new(n), n);
    let mut list = steps(n, count);
    let Some((at, _)) = fails(&text, &list) else {
        println!("number {n} does not fail");
        return;
    };
    list.truncate(at);
    for _ in 0..2 {
        let mut k = list.len();
        while k > 0 {
            k -= 1;
            let mut less = list.clone();
            less.remove(k);
            if fails(&text, &less).is_some() {
                list = less;
            }
        }
        let mut chars: Vec<char> = text.chars().collect();
        let mut size = chars.len() / 2;
        while size > 0 {
            let mut at = 0;
            while at < chars.len() {
                let less: Vec<char> = chars[..at].iter().chain(chars.iter().skip(at + size)).copied().collect();
                if fails(&less.iter().collect::<String>(), &list).is_some() {
                    chars = less;
                } else {
                    at += size;
                }
            }
            size /= 2;
        }
        text = chars.into_iter().collect();
    }
    println!("{list:?}\n{text}");
    let hook = std::panic::take_hook();
    drop(hook);
    match run(&text, &list, false) {
        Err((_, e)) => println!("{e}"),
        Ok(()) => println!("does not fail now"),
    }
}
