//! A style sheet as rules. Blocks inside blocks are taken apart here, so that the cascade sees one flat list:
//! each rule with the media it needs and the layer it is in.

use crate::media::{Around, Cond, Media};
use crate::properties::{expand, longhands, modern, set};
use crate::selector::{Reader, Selector, Space};
use crate::style::{Prop, Style};
use crate::syntax::{commas, past_block, split, tokens, trim, Token};
use crate::values::Context;
use breener_dom::Ns;
use std::rc::Rc;

/// The value of a declaration before any element is known.
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Is(Rc<[Token]>),
    /// One with `var()`, which is checked when that is known.
    Later(Rc<[Token]>),
    /// A short property with `var()`, whose parts are known only then.
    Short(Rc<(Box<str>, Vec<Token>)>),
    Inherit,
    Initial,
    Unset,
    Revert,
    RevertLayer,
}
#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Prop(Prop),
    /// A custom property, by its name with the two dashes.
    Custom(Rc<str>),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Decl {
    pub what: What,
    pub value: Value,
    pub important: bool,
}
pub type Block = Vec<Decl>;

#[derive(Debug)]
pub struct Rule {
    pub selectors: Rc<[Selector]>,
    pub block: Rc<Block>,
    /// The place of its media in `Sheet::media`.
    pub media: Option<usize>,
    /// The place of what it asks of the boxes around in `Sheet::around`.
    pub around: Option<usize>,
    /// The place of its layer in `Sheet::layers`.
    pub layer: Option<usize>,
}
#[derive(Debug)]
pub struct Import {
    pub url: Rc<str>,
    pub media: Option<usize>,
    pub layer: Option<usize>,
}
/// A font of the page's own.
#[derive(Clone, Debug)]
pub struct FontFace {
    pub family: Rc<str>,
    pub urls: Vec<Rc<str>>,
    pub weight: (u16, u16),
    pub italic: bool,
    pub ranges: Vec<(u32, u32)>,
    /// How much larger all of it is drawn.
    pub adjust: f32,
    /// How far its lines go up and down and how far they are apart, as parts of its size, in place of what the font says.
    pub lines: [Option<f32>; 3],
    pub media: Option<usize>,
}
/// A name that a sheet gives to other forms of letters of a font, as in `@font-feature-values`.
#[derive(Clone, Debug)]
pub struct NamedForms {
    pub family: Rc<str>,
    pub kind: FormKind,
    pub name: Rc<str>,
    pub numbers: Vec<u16>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FormKind {
    Stylistic,
    Set,
    Character,
    Swash,
}
impl FormKind {
    pub(crate) fn read(word: &str) -> Option<Self> {
        Some(match &*word.to_ascii_lowercase() {
            "stylistic" => Self::Stylistic,
            "styleset" => Self::Set,
            "character-variant" => Self::Character,
            "swash" => Self::Swash,
            _ => return None,
        })
    }
    /// What the font calls them, and with which value.
    pub fn features(self, numbers: &[u16]) -> Vec<([u8; 4], u16)> {
        let two = |a: u8, b: u8, n: u16| [a, b, b'0' + (n / 10 % 10) as u8, b'0' + (n % 10) as u8];
        match (self, numbers) {
            (Self::Set, all) => all.iter().filter(|n| (1..=20).contains(*n)).map(|n| (two(b's', b's', *n), 1)).collect(),
            (Self::Character, [n, rest @ ..]) if (1..=99).contains(n) => vec![(two(b'c', b'v', *n), rest.first().copied().unwrap_or(1))],
            (Self::Stylistic, [n, ..]) => vec![(*b"salt", *n)],
            (Self::Swash, [n, ..]) => vec![(*b"swsh", *n), (*b"cswh", *n)],
            _ => Vec::new(),
        }
    }
}
#[derive(Debug, Default)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub imports: Vec<Import>,
    pub fonts: Vec<FontFace>,
    pub forms: Vec<NamedForms>,
    /// Media, each with the one around it.
    pub media: Vec<(Media, Option<usize>)>,
    /// What rules ask of the boxes around, each with the one that is around it.
    pub around: Vec<(Around, Option<usize>)>,
    /// Layers by their whole names, in the order in which they are first named.
    pub layers: Vec<Vec<Rc<str>>>,
}

/// How deep blocks may be inside each other.
const DEEPEST: usize = 32;
/// More rules than this are not read: nesting with lists of selectors could make any number.
const MOST_RULES: usize = 400_000;

/// What makes a whole address of one in a sheet.
pub type Resolve<'a> = &'a dyn Fn(&str) -> String;

struct Builder<'a> {
    sheet: Sheet,
    resolve: Resolve<'a>,
    reader: Reader,
    imports_done: bool,
    nameless: usize,
}
#[derive(Clone, Default)]
struct Place {
    media: Option<usize>,
    around: Option<usize>,
    layer: Option<usize>,
    depth: usize,
}

pub fn parse(text: &str, resolve: Resolve) -> Sheet {
    parse_with(text, resolve, Media::default())
}
/// Read a sheet that holds only for some media, as a `link` or a `style` says.
pub fn parse_with(text: &str, resolve: Resolve, media: Media) -> Sheet {
    let mut b = Builder { sheet: Sheet::default(), resolve, reader: Reader::default(), imports_done: false, nameless: 0 };
    let t = absolute(tokens(text), resolve);
    let mut place = Place::default();
    if media != Media::default() {
        b.sheet.media.push((media, None));
        place.media = Some(0);
    }
    b.rules(&t, &place, true);
    b.sheet
}

/// The declarations of a `style` attribute.
pub fn parse_inline(text: &str, resolve: Resolve) -> Block {
    let t = absolute(tokens(text), resolve);
    let mut out = Block::new();
    items(&t, &mut |item| {
        if let Item::Decl(t) = item {
            declaration(t, &mut out);
        }
    });
    out
}

/// Whole addresses in every `url()`.
fn absolute(mut t: Vec<Token>, resolve: Resolve) -> Vec<Token> {
    for n in 0..t.len() {
        match &t[n] {
            Token::Url(u) if !u.starts_with('#') => t[n] = Token::Url(resolve(u).into()),
            Token::Function(f) if matches!(&**f, "url" | "src" | "image-set" | "-webkit-image-set") => {
                let end = past_block(&t, n);
                for item in &mut t[n + 1..end] {
                    if let Token::Str(u) = item {
                        *item = Token::Str(resolve(u).into());
                    }
                }
            }
            _ => {}
        }
    }
    t
}

enum Item<'a> {
    Decl(&'a [Token]),
    /// A rule's head and its block.
    Rule(&'a [Token], &'a [Token]),
    /// A rule with `@`: its name, its head, and its block if it has one.
    At(&'a str, &'a [Token], Option<&'a [Token]>),
}

/// Where a run of tokens up to one of these ends. Blocks are passed over.
fn until(t: &[Token], mut n: usize, stop: impl Fn(&Token) -> bool) -> usize {
    while n < t.len() && !stop(&t[n]) {
        n = past_block(t, n);
    }
    n
}
fn block_of(t: &[Token], at: usize) -> (&[Token], usize) {
    let end = past_block(t, at);
    let closed = end > at + 1 && t[end - 1] == Token::Close('}');
    (&t[at + 1..if closed { end - 1 } else { end }.max(at + 1)], end)
}

/// The declarations and rules in a block (section 5.5.4 of CSS Syntax).
fn items<'a>(t: &'a [Token], each: &mut dyn FnMut(Item<'a>)) {
    let mut n = 0;
    while n < t.len() {
        match &t[n] {
            Token::Space | Token::Semicolon => n += 1,
            Token::At(name) => {
                let end = until(t, n + 1, |t| matches!(t, Token::Semicolon | Token::Open('{')));
                let head = &t[n + 1..end];
                if t.get(end) == Some(&Token::Open('{')) {
                    let (block, past) = block_of(t, end);
                    each(Item::At(name, head, Some(block)));
                    n = past;
                } else {
                    each(Item::At(name, head, None));
                    n = end;
                }
            }
            first => {
                // A name and a colon make a declaration, unless a block comes before the semicolon.
                let mut colon = n + 1;
                while t.get(colon) == Some(&Token::Space) {
                    colon += 1;
                }
                let named = matches!(first, Token::Ident(_)) && t.get(colon) == Some(&Token::Colon);
                let custom = matches!(first, Token::Ident(w) if w.starts_with("--")) && named;
                let semicolon = until(t, n, |t| *t == Token::Semicolon);
                let brace = until(&t[..semicolon], n, |t| *t == Token::Open('{'));
                let good = custom || named && {
                    let mut trial = Block::new();
                    brace == semicolon || { declaration(&t[n..semicolon], &mut trial); !trial.is_empty() }
                };
                if good || brace == semicolon {
                    if named {
                        each(Item::Decl(&t[n..semicolon]));
                    }
                    n = semicolon;
                } else {
                    let (block, past) = block_of(t, brace);
                    each(Item::Rule(&t[n..brace], block));
                    n = past;
                }
            }
        }
    }
}

impl Builder<'_> {
    fn media(&mut self, media: Media, place: &Place) -> usize {
        self.sheet.media.push((media, place.media));
        self.sheet.media.len() - 1
    }
    fn layer(&mut self, name: &[Token], place: &Place) -> Option<usize> {
        let mut whole = place.layer.map_or_else(Vec::new, |n| self.sheet.layers[n].clone());
        if trim(name).is_empty() {
            self.nameless += 1;
            whole.push(format!(" {}", self.nameless).into());
        } else {
            for (n, part) in trim(name).iter().enumerate() {
                match (n % 2, part) {
                    (0, Token::Ident(part)) => whole.push(part.clone()),
                    (1, Token::Delim('.')) => {}
                    _ => return None,
                }
            }
        }
        // The layers around it are there from now on too.
        for n in 1..=whole.len() {
            if !self.sheet.layers.iter().any(|l| l[..] == whole[..n]) {
                self.sheet.layers.push(whole[..n].to_vec());
            }
        }
        self.sheet.layers.iter().position(|l| *l == whole)
    }

    fn rules(&mut self, t: &[Token], place: &Place, top: bool) {
        let mut n = 0;
        while n < t.len() && self.sheet.rules.len() < MOST_RULES {
            match &t[n] {
                Token::Space | Token::Cdo | Token::Cdc => n += 1,
                Token::At(name) => {
                    let end = until(t, n + 1, |t| matches!(t, Token::Semicolon | Token::Open('{')));
                    let head = &t[n + 1..end];
                    if t.get(end) == Some(&Token::Open('{')) {
                        let (block, past) = block_of(t, end);
                        self.at(name, head, Some(block), place, None);
                        n = past;
                    } else {
                        if top && &**name == "import" && !self.imports_done {
                            self.import(head, place);
                        } else {
                            self.at(name, head, None, place, None);
                        }
                        n = end + 1;
                    }
                    // A rule that nobody knows is as if it were not there.
                    self.imports_done |= matches!(&**name, "media" | "supports" | "font-face" | "font-feature-values" | "namespace" | "page" | "keyframes" | "counter-style" | "container" | "property" | "scope") || &**name == "layer" && t.get(end) == Some(&Token::Open('{'));
                }
                _ => {
                    self.imports_done = true;
                    let end = until(t, n, |t| *t == Token::Open('{'));
                    if end == t.len() {
                        return;
                    }
                    let (block, past) = block_of(t, end);
                    if let Some(selectors) = self.reader.list(&t[n..end]) {
                        self.style(selectors, block, place);
                    }
                    n = past;
                }
            }
        }
    }

    /// A rule with selectors, and the rules inside it.
    fn style(&mut self, selectors: Rc<[Selector]>, t: &[Token], place: &Place) {
        if place.depth > DEEPEST {
            return;
        }
        let mut block = Block::new();
        let mut list: Vec<Item> = Vec::new();
        items(t, &mut |item| list.push(item));
        for item in list {
            match item {
                Item::Decl(t) => declaration(t, &mut block),
                Item::Rule(head, inside) => {
                    self.push(&selectors, &mut block, place);
                    let outer = self.reader.parent.replace(selectors.clone());
                    if let Some(own) = self.reader.nested(head) {
                        self.style(own, inside, &Place { depth: place.depth + 1, ..place.clone() });
                    }
                    self.reader.parent = outer;
                }
                Item::At(name, head, inside) => {
                    self.push(&selectors, &mut block, place);
                    self.at(name, head, inside, place, Some(&selectors));
                }
            }
        }
        self.push(&selectors, &mut block, place);
    }
    fn push(&mut self, selectors: &Rc<[Selector]>, block: &mut Block, place: &Place) {
        if !block.is_empty() && self.sheet.rules.len() < MOST_RULES {
            let block = Rc::new(std::mem::take(block));
            self.sheet.rules.push(Rule { selectors: selectors.clone(), block, media: place.media, around: place.around, layer: place.layer });
        }
    }

    /// What is in the block of an `@` rule: rules, or declarations for the rule around it.
    fn inside(&mut self, t: &[Token], place: Place, around: Option<&Rc<[Selector]>>) {
        if place.depth > DEEPEST {
            return;
        }
        match around {
            Some(selectors) => self.style(selectors.clone(), t, &place),
            None => self.rules(t, &place, false),
        }
    }

    fn at(&mut self, name: &str, head: &[Token], block: Option<&[Token]>, place: &Place, around: Option<&Rc<[Selector]>>) {
        let deeper = Place { depth: place.depth + 1, ..place.clone() };
        match (name, block) {
            ("media", Some(block)) => {
                let media = self.media(Media::read(head), place);
                self.inside(block, Place { media: Some(media), ..deeper }, around);
            }
            ("container", Some(block)) => {
                self.sheet.around.push((Around::read(head), place.around));
                let own = self.sheet.around.len() - 1;
                self.inside(block, Place { around: Some(own), ..deeper }, around);
            }
            ("supports", Some(block)) => {
                let reader = self.reader.clone();
                if Cond::read(head, true).and_then(|c| c.holds(&|t| supports(t, &reader))) == Some(true) {
                    self.inside(block, deeper, around);
                }
            }
            ("layer", Some(block)) => {
                if let Some(layer) = self.layer(head, place) {
                    self.inside(block, Place { layer: Some(layer), ..deeper }, around);
                }
            }
            ("layer", None) => {
                for name in commas(head) {
                    self.layer(name, place);
                }
            }
            ("scope", Some(block)) => {
                // The start alone is kept: the rules inside hang below it.
                let start = trim(head);
                if let [Token::Open('('), inside @ ..] = start {
                    let end = past_block(start, 0);
                    if let (Some(selectors), true) = (self.reader.list(inside.get(..end.saturating_sub(2)).unwrap_or(&[])), end == start.len()) {
                        let outer = self.reader.parent.replace(selectors.clone());
                        let mut list: Vec<Item> = Vec::new();
                        items(block, &mut |item| list.push(item));
                        for item in list {
                            if let Item::Rule(head, block) = item {
                                if let Some(own) = self.reader.nested(head) {
                                    self.style(own, block, &deeper);
                                }
                            }
                        }
                        self.reader.parent = outer;
                    }
                }
            }
            ("namespace", None) => {
                let (prefix, url) = match trim(head) {
                    [Token::Ident(p), rest @ ..] => (p.clone(), trim(rest)),
                    t => (Rc::from(""), t),
                };
                let url = match url {
                    [Token::Str(u) | Token::Url(u)] => u.clone(),
                    [Token::Function(_), Token::Str(u), ..] => u.clone(),
                    _ => return,
                };
                let space = match &*url {
                    "http://www.w3.org/1999/xhtml" => Space::Is(Ns::Html),
                    "http://www.w3.org/2000/svg" => Space::Is(Ns::Svg),
                    "http://www.w3.org/1998/Math/MathML" => Space::Is(Ns::MathMl),
                    "" => Space::None,
                    _ => Space::Unknown,
                };
                self.reader.spaces.insert(prefix, space);
            }
            ("font-face", Some(block)) => self.font(block, place),
            ("font-feature-values", Some(block)) => {
                let families: Vec<Rc<str>> = commas(head).into_iter().map(|t| match trim(t) {
                    [Token::Str(f)] => f.clone(),
                    t => t.iter().filter_map(|t| if let Token::Ident(w) = t { Some(&**w) } else { None }).collect::<Vec<&str>>().join(" ").into(),
                }).collect();
                let mut n = 0;
                while n < block.len() {
                    let Token::At(kind) = &block[n] else { n += 1; continue };
                    let open = until(block, n + 1, |t| *t == Token::Open('{'));
                    if open >= block.len() {
                        break;
                    }
                    let (inside, past) = block_of(block, open);
                    n = past;
                    let Some(kind) = FormKind::read(kind) else { continue };
                    for one in inside.split(|t| *t == Token::Semicolon) {
                        let [Token::Ident(name), rest @ ..] = trim(one) else { continue };
                        let [Token::Colon, numbers @ ..] = trim(rest) else { continue };
                        let numbers: Vec<u16> = numbers.iter().filter_map(|t| if let Token::Number(n, true) = t { Some(*n as u16) } else { None }).collect();
                        self.sheet.forms.extend(families.iter().map(|f| NamedForms { family: f.clone(), kind, name: name.clone(), numbers: numbers.clone() }));
                    }
                }
            }
            _ => {}
        }
    }

    fn import(&mut self, head: &[Token], place: &Place) {
        let head = trim(head);
        let (url, mut rest) = match head {
            [Token::Str(u), rest @ ..] => ((self.resolve)(u).into(), rest),
            [Token::Url(u), rest @ ..] => (u.clone(), rest),
            [Token::Function(f), Token::Str(u), Token::Close(')'), rest @ ..] if &**f == "url" => (u.clone(), rest),
            _ => return,
        };
        let mut layer = None;
        rest = trim(rest);
        if rest.first().is_some_and(|t| t.is_ident("layer")) {
            layer = self.layer(&[], place);
            rest = trim(&rest[1..]);
        } else if matches!(rest.first(), Some(Token::Function(f)) if &**f == "layer") {
            let end = past_block(rest, 0);
            layer = self.layer(&rest[1..end - 1], place);
            rest = trim(&rest[end..]);
        }
        if matches!(rest.first(), Some(Token::Function(f)) if &**f == "supports") {
            let end = past_block(rest, 0);
            let inside = trim(&rest[1..end - 1]);
            let reader = self.reader.clone();
            let cond = if matches!(inside.first(), Some(Token::Ident(_))) && !inside[0].is_ident("not") { Some(Cond::Feature(inside.to_vec())) } else { Cond::read(inside, true) };
            if cond.and_then(|c| c.holds(&|t| supports(t, &reader))) != Some(true) {
                return;
            }
            rest = trim(&rest[end..]);
        }
        let media = if rest.is_empty() { place.media } else { Some(self.media(Media::read(rest), place)) };
        self.sheet.imports.push(Import { url, media, layer });
    }

    fn font(&mut self, t: &[Token], place: &Place) {
        let mut out = FontFace { family: "".into(), urls: Vec::new(), weight: (400, 400), italic: false, ranges: Vec::new(), adjust: 1.0, lines: [None; 3], media: place.media };
        let c = Context::default();
        let mut list: Vec<Item> = Vec::new();
        items(t, &mut |item| list.push(item));
        for item in list {
            let Item::Decl([Token::Ident(name), rest @ ..]) = item else { continue };
            let Some(colon) = rest.iter().position(|t| *t == Token::Colon) else { continue };
            let value = trim(&rest[colon + 1..]);
            match &*name.to_ascii_lowercase() {
                "font-family" => match value {
                    [Token::Str(f)] => out.family = f.clone(),
                    value => {
                        let words: Vec<&str> = value.iter().filter_map(|t| if let Token::Ident(w) = t { Some(&**w) } else { None }).collect();
                        out.family = words.join(" ").into();
                    }
                },
                "src" => {
                    out.urls.clear();
                    for one in commas(value) {
                        // The kinds of files that nothing here reads are left out.
                        let kind = one.iter().position(|t| matches!(t, Token::Function(f) if &**f == "format")).and_then(|n| one.get(n + 1)).and_then(|t| match t {
                            Token::Str(s) | Token::Ident(s) => Some(s.to_ascii_lowercase()),
                            _ => None,
                        });
                        if kind.is_some_and(|k| !matches!(&*k, "truetype" | "opentype" | "woff" | "woff2" | "truetype-variations")) {
                            continue;
                        }
                        match one {
                            [Token::Url(u), ..] => out.urls.push(u.clone()),
                            [Token::Function(f), Token::Str(u), ..] if &**f == "url" => out.urls.push(u.clone()),
                            [Token::Function(f), Token::Str(u) | Token::Ident(u), ..] if &**f == "local" => out.urls.push(format!("local:{u}").into()),
                            _ => {}
                        }
                    }
                }
                "font-weight" => {
                    let all: Vec<u16> = crate::syntax::words(value).into_iter().filter_map(|w| match w {
                        [t] if t.is_ident("normal") => Some(400),
                        [t] if t.is_ident("bold") => Some(700),
                        w => crate::values::number(w, &c).map(|n| n.clamp(1.0, 1000.0) as u16),
                    }).collect();
                    if let Some(first) = all.first() {
                        out.weight = (*first, *all.last().unwrap_or(first));
                    }
                }
                "font-style" => out.italic = value.first().is_some_and(|t| t.is_ident("italic") || t.is_ident("oblique")),
                "unicode-range" => out.ranges = ranges(value),
                "size-adjust" | "ascent-override" | "descent-override" | "line-gap-override" => {
                    let part = match value {
                        [Token::Percent(p)] if *p >= 0.0 => Some(p / 100.0),
                        _ => None,
                    };
                    match name.as_ref() {
                        "ascent-override" => out.lines[0] = part,
                        "descent-override" => out.lines[1] = part,
                        "line-gap-override" => out.lines[2] = part,
                        _ => out.adjust = part.filter(|p| *p > 0.0).unwrap_or(1.0),
                    }
                }
                _ => {}
            }
        }
        if !out.family.is_empty() && !out.urls.is_empty() {
            self.sheet.fonts.push(out);
        }
    }
}

/// `U+26, U+0-7F, U+4??`, which the tokens of CSS cut up in odd places.
fn ranges(t: &[Token]) -> Vec<(u32, u32)> {
    let text: String = crate::syntax::write(t);
    // A number with a plus sign loses it as a number, and `U+1e3` must not become 1000: such a range is left out.
    text.split(',').filter_map(|one| {
        let one = one.trim().to_ascii_lowercase();
        let one = one.strip_prefix('u')?;
        let one = one.strip_prefix('+').unwrap_or(one);
        let (from, to) = match one.split_once('-') {
            Some((x, y)) => (x.to_owned(), y.to_owned()),
            None => (one.replace('?', "0"), one.replace('?', "f")),
        };
        Some((u32::from_str_radix(from.trim(), 16).ok()?, u32::from_str_radix(to.trim(), 16).ok()?))
    }).collect()
}

/// What a page can say of the fine look of its letters. Fonts are drawn here as they are by themselves, and a page that
/// asks whether these are known has nothing better to offer if they are not.
const DETAILS: &[&str] = &["font-variant-east-asian", "font-variant-position", "font-kerning", "font-optical-sizing", "text-rendering"];

fn supports(t: &[Token], reader: &Reader) -> Option<bool> {
    match t {
        [Token::Function(f), inside @ ..] => {
            let inside = if inside.last() == Some(&Token::Close(')')) { &inside[..inside.len() - 1] } else { inside };
            match &**f {
                "selector" => Some(reader.list(inside).is_some_and(|l| l.len() == 1)),
                "font-format" => Some(matches!(trim(inside), [Token::Ident(w)] if matches!(&**w, "truetype" | "opentype" | "woff" | "woff2"))),
                _ => Some(false),
            }
        }
        [Token::Ident(_), ..] => {
            let mut out = Block::new();
            declaration(t, &mut out);
            Some(!out.is_empty() || matches!(t, [Token::Ident(name), Token::Colon, _, ..] if DETAILS.contains(&&**name)))
        }
        _ => Some(false),
    }
}

/// What only drawings in a page have, by the name under which a style keeps it.
pub const DRAWN: &[(&str, &str)] = &[
    ("--breener-fill", "fill"), ("--breener-stroke", "stroke"), ("--breener-stroke-width", "stroke-width"), ("--breener-stroke-linecap", "stroke-linecap"),
    ("--breener-stroke-linejoin", "stroke-linejoin"), ("--breener-stroke-miterlimit", "stroke-miterlimit"), ("--breener-stroke-dasharray", "stroke-dasharray"),
    ("--breener-stroke-dashoffset", "stroke-dashoffset"), ("--breener-fill-rule", "fill-rule"), ("--breener-clip-rule", "clip-rule"),
    ("--breener-fill-opacity", "fill-opacity"), ("--breener-stroke-opacity", "stroke-opacity"), ("--breener-text-anchor", "text-anchor"),
];
/// Read one declaration and put what it says behind the others. A bad one leaves nothing.
pub(crate) fn declaration(t: &[Token], out: &mut Block) {
    let Some((Token::Ident(name), rest)) = t.split_first() else { return };
    let Some(colon) = rest.iter().position(|t| *t != Token::Space).filter(|&n| rest[n] == Token::Colon) else { return };
    let mut value = trim(&rest[colon + 1..]);
    let mut important = false;
    if let Some((last, before)) = value.split_last() {
        let before = trim(before);
        if last.is_ident("important") && before.last() == Some(&Token::Delim('!')) {
            important = true;
            value = trim(&before[..before.len() - 1]);
        }
    }
    if value.contains(&Token::Bad) || !balanced(value) {
        return;
    }
    let wide = match value {
        [Token::Ident(w)] => match &*w.to_ascii_lowercase() {
            "inherit" => Some(Value::Inherit),
            "initial" => Some(Value::Initial),
            "unset" => Some(Value::Unset),
            "revert" => Some(Value::Revert),
            "revert-layer" => Some(Value::RevertLayer),
            _ => None,
        },
        _ => None,
    };
    if name.starts_with("--") {
        if name.len() > 2 && !split(value, |t| matches!(t, Token::Semicolon | Token::Delim('!'))).get(1).is_some() {
            out.push(Decl { what: What::Custom(name.clone()), value: wide.unwrap_or_else(|| Value::Is(value.into())), important });
        }
        return;
    }
    if value.is_empty() {
        return;
    }
    let lower = name.to_ascii_lowercase();
    let name = modern(&lower);
    if let Some((own, _)) = DRAWN.iter().find(|(_, n)| *n == name) {
        // Who draws the pictures of SVG reads these, and they go down like custom properties.
        out.push(Decl { what: What::Custom((*own).into()), value: wide.clone().unwrap_or_else(|| Value::Is(value.into())), important });
    }
    let prop = Prop::of(name);
    let later = value.iter().any(|t| matches!(t, Token::Function(f) if matches!(&**f, "var" | "env")));
    if let Some(wide) = wide {
        let all = prop.map(|p| vec![p]).or_else(|| longhands(name)).unwrap_or_default();
        out.extend(all.into_iter().map(|p| Decl { what: What::Prop(p), value: wide.clone(), important }));
        return;
    }
    if let Some(prop) = prop {
        let value = if later { Value::Later(value.into()) } else if good(prop, value) { Value::Is(value.into()) } else { return };
        out.push(Decl { what: What::Prop(prop), value, important });
        return;
    }
    if later {
        let Some(all) = longhands(name) else { return };
        let short = Rc::new((Box::from(name), value.to_vec()));
        out.extend(all.into_iter().map(|p| Decl { what: What::Prop(p), value: Value::Short(short.clone()), important }));
        return;
    }
    let Some(all) = expand(name, value) else { return };
    if all.iter().all(|(p, v)| matches!(&v[..], [t] if t.is_ident("initial")) || good(*p, v)) {
        out.extend(all.into_iter().map(|(p, v)| {
            let value = if matches!(&v[..], [t] if t.is_ident("initial")) { Value::Initial } else { Value::Is(v.into()) };
            Decl { what: What::Prop(p), value, important }
        }));
    }
}

/// Whether every bracket that closes was open, and no semicolon or `!` stands loose.
fn balanced(t: &[Token]) -> bool {
    let mut n = 0;
    while n < t.len() {
        if matches!(t[n], Token::Close(_) | Token::Semicolon) {
            return false;
        }
        n = past_block(t, n);
    }
    true
}

pub(crate) fn good(prop: Prop, t: &[Token]) -> bool {
    thread_local!(static BASE: Style = Style::initial(false));
    BASE.with(|base| set(&mut base.clone(), base, prop, t, &Context::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> Vec<(u32, Vec<String>)> {
        let sheet = parse(text, &|u| format!("x:{u}"));
        sheet.rules.iter().map(|r| {
            let names = r.block.iter().map(|d| match &d.what {
                What::Prop(p) => p.name().to_owned(),
                What::Custom(n) => n.to_string(),
            }).collect();
            (r.selectors[0].weight, names)
        }).collect()
    }

    #[test]
    fn a_bad_part_takes_nothing_else_along() {
        let all = rules("a { color: red; color: 12; width: ; nonsense: 1; height: 1px } b, ::x { color: red } @foo { a { color: red } } c { color: blue");
        assert_eq!(all, [(1, vec!["color".into(), "height".into()]), (1, vec!["color".into()])]);
    }

    #[test]
    fn short_ones_are_taken_apart() {
        let all = rules("a { margin: 1px 2px; border: 1px solid; font: italic bold 12px/2 a, serif; flex: 1; background: url(a) no-repeat left / cover, red }");
        // `font` has six parts of its own, and sets five back that it cannot name.
        assert_eq!(all[0].1.len(), 4 + 12 + 11 + 3 + 9);
        assert_eq!(rules("a { margin: 1px solid; font: 12px; background: red, blue }"), []);
        assert_eq!(rules("a { margin: var(--x) } ")[0].1.len(), 4);
    }

    #[test]
    fn forms_of_letters_have_names() {
        let sheet = parse("@font-feature-values Font One, Two { @styleset { nice-style: 12 3; bad } @swash { fancy: 2; } @other { a: 1 } } a { color: red }", &|u| u.to_owned());
        let all: Vec<_> = sheet.forms.iter().map(|f| (&*f.family, &*f.name, f.kind.features(&f.numbers))).collect();
        let (set, swash) = (vec![(*b"ss12", 1), (*b"ss03", 1)], vec![(*b"swsh", 2), (*b"cswh", 2)]);
        assert_eq!(all, [("Font One", "nice-style", set.clone()), ("Two", "nice-style", set), ("Font One", "fancy", swash.clone()), ("Two", "fancy", swash)]);
        assert_eq!(sheet.rules.len(), 1);
    }

    #[test]
    fn rules_inside_rules() {
        let all = rules(".a { color: red; &:hover { color: blue } .b & { color: red } > p { margin-top: 0 } @media screen { width: 1px } height: 1px }");
        let weights: Vec<u32> = all.iter().map(|r| r.0).collect();
        assert_eq!(weights, [1 << 10, 2 << 10, 2 << 10, (1 << 10) + 1, 1 << 10, 1 << 10]);
    }
}
