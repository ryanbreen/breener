//! Lengths, colors, and what is computed from them (CSS Values 4 and CSS Color 4).

use crate::syntax::{commas, function, split, trim, words, Token};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

/// What lengths are measured by.
#[derive(Clone, Debug)]
pub struct Context {
    /// The size of the element's own font, or of its parent's while that size itself is read.
    pub em: f32,
    pub rem: f32,
    /// The height of a small letter and the width of a zero, as parts of the font's size.
    pub ex: f32,
    pub ch: f32,
    pub line: f32,
    pub viewport: (f32, f32),
    /// The container around, or the window where there is none.
    pub near: (f32, f32),
    pub dark: bool,
    /// Whether a length asked for one of the three that only the font itself knows.
    pub asked: Cell<bool>,
}
impl Context {
    fn of_font(&self, n: f32) -> f32 {
        self.asked.set(true);
        n
    }
}
impl Default for Context {
    fn default() -> Self {
        Self { em: 16.0, rem: 16.0, ex: 0.5, ch: 0.5, line: 19.2, viewport: (1000.0, 800.0), near: (1000.0, 800.0), dark: false, asked: Cell::new(false) }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Len {
    Auto,
    Px(f32),
    /// A part of what the property is measured by: 1 is the whole.
    Part(f32),
    /// Pixels and a part.
    Mix(f32, f32),
    Calc(Rc<Calc>),
    MinContent,
    MaxContent,
    /// As wide as the content, and no wider than there is room, or than the length.
    FitContent(Option<Rc<Len>>),
    Stretch,
    /// No limit, for `max-width` and its like.
    None,
    /// What `flex-basis` calls `content`, and `gap` calls `normal`.
    Content,
}
#[derive(PartialEq, Debug)]
pub enum Calc {
    Least(Vec<Len>),
    Most(Vec<Len>),
    Sum(Len, Len),
    Times(Len, f32),
}

impl Len {
    pub const ZERO: Self = Self::Px(0.0);

    /// The length in pixels, where a part is of WHOLE. None for a word, and for a part of something unknown.
    pub fn exact(&self, whole: Option<f32>) -> Option<f32> {
        Some(bounded(match self {
            Self::Px(px) => *px,
            Self::Part(part) => part * whole?,
            Self::Mix(px, part) => px + part * whole?,
            Self::Calc(calc) => match &**calc {
                Calc::Least(all) => all.iter().map(|l| l.exact(whole)).try_fold(f32::INFINITY, |m, l| Some(m.min(l?)))?,
                Calc::Most(all) => all.iter().map(|l| l.exact(whole)).try_fold(f32::NEG_INFINITY, |m, l| Some(m.max(l?)))?,
                Calc::Sum(x, y) => x.exact(whole)? + y.exact(whole)?,
                Calc::Times(x, n) => x.exact(whole)? * n,
            },
            _ => return None,
        }))
    }
    /// The same as boxes have it: other browsers count in parts of 64 of a pixel and leave out what is less, which adds
    /// up to some pixels in a long list.
    pub fn of(&self, whole: Option<f32>) -> Option<f32> {
        self.exact(whole).map(whole_parts)
    }
    /// The same with 0 where there is no length.
    pub fn or_zero(&self, whole: f32) -> f32 {
        self.of(Some(whole)).unwrap_or(0.0)
    }
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
    /// Whether it depends on what the property is measured by.
    pub fn has_part(&self) -> bool {
        matches!(self, Self::Part(_) | Self::Mix(..)) || matches!(self, Self::Calc(_)) && self.of(None).is_none()
    }
    fn times(self, n: f32) -> Self {
        match self {
            Self::Px(px) => Self::Px(px * n),
            Self::Part(part) => Self::Part(part * n),
            Self::Mix(px, part) => Self::Mix(px * n, part * n),
            other => Self::Calc(Rc::new(Calc::Times(other, n))),
        }
    }
    fn plus(self, other: Self) -> Self {
        let parts = |l: &Self| match *l {
            Self::Px(px) => Some((px, None)),
            Self::Part(part) => Some((0.0, Some(part))),
            Self::Mix(px, part) => Some((px, Some(part))),
            _ => None,
        };
        match (parts(&self), parts(&other)) {
            (Some((a, None)), Some((b, None))) => Self::Px(a + b),
            (Some((a, p)), Some((b, q))) => Self::Mix(a + b, p.unwrap_or(0.0) + q.unwrap_or(0.0)),
            _ => Self::Calc(Rc::new(Calc::Sum(self, other))),
        }
    }
}

/// A value of a sum: a number, a length, or an angle in degrees.
#[derive(Clone, PartialEq, Debug)]
enum Math {
    Number(f32),
    Length(Len),
    Angle(f32),
}

fn unit(n: f32, unit: &str, c: &Context) -> Option<Math> {
    let (w, h) = (c.viewport.0 / 100.0, c.viewport.1 / 100.0);
    let (near_w, near_h) = (c.near.0 / 100.0, c.near.1 / 100.0);
    Some(Math::Length(Len::Px(n * match unit {
        "px" => 1.0,
        "em" => c.em,
        "rem" => c.rem,
        "ex" | "rex" => c.of_font(c.ex) * c.em,
        "ch" | "rch" => c.of_font(c.ch) * c.em,
        "cap" | "rcap" => 0.7 * c.em,
        "ic" | "ric" => c.em,
        "lh" | "rlh" => c.of_font(c.line),
        "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" => w,
        "cqw" | "cqi" => near_w,
        "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" => h,
        "cqh" | "cqb" => near_h,
        "vmin" | "svmin" | "lvmin" | "dvmin" => w.min(h),
        "cqmin" => near_w.min(near_h),
        "vmax" | "svmax" | "lvmax" | "dvmax" => w.max(h),
        "cqmax" => near_w.max(near_h),
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "deg" => return Some(Math::Angle(n)),
        "rad" => return Some(Math::Angle(n.to_degrees())),
        "grad" => return Some(Math::Angle(n * 0.9)),
        "turn" => return Some(Math::Angle(n * 360.0)),
        _ => return None,
    })))
}

fn math(t: &[Token], c: &Context, deep: usize) -> Option<Math> {
    if deep > 32 {
        return None;
    }
    match t {
        [Token::Number(n, _)] => return Some(Math::Number(*n)),
        [Token::Percent(p)] => return Some(Math::Length(Len::Part(p / 100.0))),
        [Token::Dim(n, u)] => return unit(*n, u, c),
        [Token::Ident(name)] => return Some(Math::Number(match &*name.to_ascii_lowercase() {
            "pi" => std::f32::consts::PI,
            "e" => std::f32::consts::E,
            "infinity" => f32::MAX,
            "-infinity" => f32::MIN,
            "nan" => 0.0,
            _ => return None,
        })),
        [Token::Open('('), inside @ .., Token::Close(')')] => return sum(inside, c, deep + 1),
        _ => {}
    }
    let (name, inside) = function(t)?;
    let arguments = || commas(inside).into_iter().map(|a| sum(a, c, deep + 1)).collect::<Option<Vec<Math>>>();
    let numbers = || arguments()?.into_iter().map(|a| match a {
        Math::Number(n) | Math::Angle(n) | Math::Length(Len::Px(n)) => Some(n),
        Math::Length(_) => None,
    }).collect::<Option<Vec<f32>>>();
    let turn = || match sum(inside, c, deep + 1)? {
        Math::Number(n) => Some(n),
        Math::Angle(n) => Some(n.to_radians()),
        Math::Length(_) => None,
    };
    match name {
        "calc" | "-webkit-calc" | "-moz-calc" => sum(inside, c, deep + 1),
        "min" | "max" | "clamp" => {
            let mut all = arguments()?;
            if name == "clamp" {
                let [low, value, high]: [Math; 3] = all.try_into().ok()?;
                return most(vec![low, most(vec![value, high], false)?], true);
            }
            if all.len() == 1 { all.pop() } else { most(all, name == "max") }
        }
        "sin" => Some(Math::Number(turn()?.sin())),
        "cos" => Some(Math::Number(turn()?.cos())),
        "tan" => Some(Math::Number(turn()?.tan())),
        "asin" | "acos" | "atan" => {
            let n = numbers()?;
            let &[n] = n.as_slice() else { return None };
            Some(Math::Angle(match name { "asin" => n.asin(), "acos" => n.acos(), _ => n.atan() }.to_degrees()))
        }
        "atan2" => if let [y, x] = numbers()?[..] { Some(Math::Angle(y.atan2(x).to_degrees())) } else { None },
        "pow" => if let [x, y] = numbers()?[..] { Some(Math::Number(x.powf(y))) } else { None },
        "sqrt" => Some(Math::Number(numbers()?.first()?.sqrt())),
        "exp" => Some(Math::Number(numbers()?.first()?.exp())),
        "log" => {
            let n = numbers()?;
            Some(Math::Number(n.get(1).map_or_else(|| n.first().map(|n| n.ln()), |base| n.first().map(|n| n.log(*base)))?))
        }
        "hypot" => like(arguments()?.first()?, numbers()?.iter().map(|n| n * n).sum::<f32>().sqrt()),
        "abs" => like(arguments()?.first()?, numbers()?.first()?.abs()),
        "sign" => Some(Math::Number({
            let n = *numbers()?.first()?;
            if n == 0.0 { 0.0 } else { n.signum() }
        })),
        "mod" | "rem" => {
            let n = numbers()?;
            let (&x, &y) = (n.first()?, n.get(1)?);
            like(arguments()?.first()?, if name == "mod" { x - y * (x / y).floor() } else { x % y })
        }
        "round" => {
            let mut parts = commas(inside);
            let how = match parts.first()? {
                [Token::Ident(word)] => {
                    parts.remove(0);
                    word.to_ascii_lowercase()
                }
                _ => "nearest".into(),
            };
            let value = sum(parts.first()?, c, deep + 1)?;
            let step = parts.get(1).map_or(Some(Math::Number(1.0)), |s| sum(s, c, deep + 1))?;
            let plain = |m: &Math| match m {
                Math::Number(n) | Math::Angle(n) | Math::Length(Len::Px(n)) => Some(*n),
                Math::Length(_) => None,
            };
            let (x, y) = (plain(&value)?, plain(&step)?);
            let n = x / y;
            like(&value, y * match &*how { "up" => n.ceil(), "down" => n.floor(), "to-zero" => n.trunc(), _ => (n + 0.5).floor() })
        }
        _ => None,
    }
}
fn like(kind: &Math, n: f32) -> Option<Math> {
    Some(match kind {
        Math::Number(_) => Math::Number(n),
        Math::Length(_) => Math::Length(Len::Px(n)),
        Math::Angle(_) => Math::Angle(n),
    })
}
fn most(all: Vec<Math>, largest: bool) -> Option<Math> {
    let pick = |x: f32, y: f32| if largest { x.max(y) } else { x.min(y) };
    let numbers: Option<Vec<f32>> = all.iter().map(|m| if let Math::Number(n) = m { Some(*n) } else { None }).collect();
    if let Some(numbers) = numbers {
        return numbers.into_iter().reduce(pick).map(Math::Number);
    }
    let lengths: Vec<Len> = all.into_iter().map(|m| match m {
        Math::Length(l) => Some(l),
        _ => None,
    }).collect::<Option<_>>()?;
    let plain: Option<Vec<f32>> = lengths.iter().map(|l| if let Len::Px(px) = l { Some(*px) } else { None }).collect();
    Some(Math::Length(match plain {
        Some(plain) => Len::Px(plain.into_iter().reduce(pick)?),
        None => Len::Calc(Rc::new(if largest { Calc::Most(lengths) } else { Calc::Least(lengths) })),
    }))
}

/// A sum of products, whose `+` and `-` stand between blanks.
fn sum(t: &[Token], c: &Context, deep: usize) -> Option<Math> {
    if deep > 32 {
        return None;
    }
    let (words, mut at) = (words(t), 0);
    let mut total = product(&words, &mut at, c, deep)?;
    while let Some(word) = words.get(at) {
        let [Token::Delim(sign @ ('+' | '-'))] = word else { return None };
        at += 1;
        let other = product(&words, &mut at, c, deep)?;
        let other = if *sign == '-' { scaled(other, -1.0) } else { other };
        total = match (total, other) {
            (Math::Number(x), Math::Number(y)) => Math::Number(x + y),
            (Math::Angle(x), Math::Angle(y)) => Math::Angle(x + y),
            (Math::Length(x), Math::Length(y)) => Math::Length(x.plus(y)),
            _ => return None,
        };
    }
    Some(total)
}
fn product(words: &[&[Token]], at: &mut usize, c: &Context, deep: usize) -> Option<Math> {
    let mut value = math(words.get(*at)?, c, deep + 1)?;
    *at += 1;
    while let Some([Token::Delim(sign @ ('*' | '/'))]) = words.get(*at) {
        let other = math(words.get(*at + 1)?, c, deep + 1)?;
        *at += 2;
        value = match (value, other, *sign) {
            (Math::Number(x), Math::Number(y), '*') => Math::Number(x * y),
            (x, Math::Number(n), '/') if n != 0.0 => scaled(x, 1.0 / n),
            (x, Math::Number(n), '*') | (Math::Number(n), x, '*') => scaled(x, n),
            (Math::Length(Len::Px(x)), Math::Length(Len::Px(y)), '/') => Math::Number(x / y),
            _ => return None,
        };
    }
    Some(value)
}
fn scaled(m: Math, n: f32) -> Math {
    match m {
        Math::Number(x) => Math::Number(x * n),
        Math::Angle(x) => Math::Angle(x * n),
        Math::Length(l) => Math::Length(l.times(n)),
    }
}

/// A length without what is less than a part of 64 of a pixel.
pub fn whole_parts(n: f32) -> f32 {
    (n * 64.0).trunc() / 64.0
}

fn bounded(n: f32) -> f32 {
    // A length beyond this is no length of a page, and sums of these stay exact enough.
    if n.is_nan() { 0.0 } else { n.clamp(-3.3e7, 3.3e7) }
}

/// A length or a part. A bare 0 is one too.
pub fn length(t: &[Token], c: &Context) -> Option<Len> {
    match math(trim(t), c, 0)? {
        Math::Length(Len::Px(px)) => Some(Len::Px(bounded(px))),
        Math::Length(l) => Some(l),
        Math::Number(0.0) if t.len() == 1 => Some(Len::ZERO),
        _ => None,
    }
}
/// A length in pixels, which has no parts.
pub fn pixels(t: &[Token], c: &Context) -> Option<f32> {
    match length(t, c)? {
        Len::Px(px) => Some(px),
        _ => None,
    }
}
pub fn number(t: &[Token], c: &Context) -> Option<f32> {
    match math(trim(t), c, 0)? {
        Math::Number(n) => Some(n),
        _ => None,
    }
}
pub fn whole(t: &[Token], c: &Context) -> Option<i32> {
    match trim(t) {
        [Token::Number(n, true)] => Some(*n as i32),
        [Token::Function(_), ..] => Some((number(t, c)? + 0.5).floor() as i32),
        _ => None,
    }
}
/// A number, or a part as one.
pub fn part(t: &[Token], c: &Context) -> Option<f32> {
    match math(trim(t), c, 0)? {
        Math::Number(n) => Some(n),
        Math::Length(Len::Part(p)) => Some(p),
        _ => None,
    }
}
pub fn angle(t: &[Token], c: &Context) -> Option<f32> {
    match math(trim(t), c, 0)? {
        Math::Angle(n) => Some(n),
        Math::Number(0.0) => Some(0.0),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rgba(pub [u8; 4]);
impl Rgba {
    pub const BLACK: Self = Self([0, 0, 0, 255]);
    pub const WHITE: Self = Self([255; 4]);
    pub const CLEAR: Self = Self([0; 4]);
    pub fn alpha(self) -> u8 {
        self.0[3]
    }
    /// This color over an opaque one.
    pub fn over(self, below: Self) -> Self {
        let a = u32::from(self.0[3]);
        let mix = |n: usize| ((u32::from(self.0[n]) * a + u32::from(below.0[n]) * (255 - a) + 127) / 255) as u8;
        Self([mix(0), mix(1), mix(2), 255])
    }
    pub fn faded(self, part: f32) -> Self {
        let [r, g, b, a] = self.0;
        Self([r, g, b, (f32::from(a) * part.clamp(0.0, 1.0)).round() as u8])
    }
}

/// A color, or the word that means the color of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    Current,
    Is(Rgba),
}
impl Color {
    pub fn with(self, text: Rgba) -> Rgba {
        match self {
            Self::Current => text,
            Self::Is(c) => c,
        }
    }
}

fn named(name: &str) -> Option<Rgba> {
    static NAMES: OnceLock<HashMap<&'static str, u32>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        include_str!("colors.txt").lines().filter_map(|l| l.split_once(' ')).filter_map(|(n, v)| Some((n, u32::from_str_radix(v, 16).ok()?))).collect()
    });
    let [_, r, g, b] = names.get(name)?.to_be_bytes();
    Some(Rgba([r, g, b, 255]))
}

pub fn color(t: &[Token], c: &Context) -> Option<Color> {
    let t = trim(t);
    match t {
        [Token::Hash(hex, _)] => return from_hex(hex).map(Color::Is),
        [Token::Ident(name)] => {
            let name = name.to_ascii_lowercase();
            let light = |x: u32, y: u32| {
                let [_, r, g, b] = (if c.dark { y } else { x }).to_be_bytes();
                Color::Is(Rgba([r, g, b, 255]))
            };
            return Some(match &*name {
                "currentcolor" => Color::Current,
                "transparent" => Color::Is(Rgba::CLEAR),
                "canvas" | "field" | "window" => light(0xffffff, 0x1c1c1e),
                "canvastext" | "fieldtext" | "windowtext" | "buttontext" | "captiontext" | "menutext" | "infotext" => light(0, 0xffffff),
                "linktext" => light(0x0000ee, 0x9e9eff),
                "visitedtext" => light(0x551a8b, 0xd0adf0),
                "activetext" => light(0xff0000, 0xff9e9e),
                "buttonface" | "threedface" | "menu" => light(0xefefef, 0x6b6b6b),
                "buttonborder" | "threedshadow" => light(0x767676, 0x858585),
                "graytext" => light(0x808080, 0x808080),
                "highlight" | "selecteditem" => light(0xb4d5fe, 0x3f638b),
                "highlighttext" | "selecteditemtext" => light(0, 0xffffff),
                "mark" => light(0xffff00, 0x7a6a00),
                "marktext" => light(0, 0xffffff),
                "accentcolor" => light(0x0a84ff, 0x0a84ff),
                "accentcolortext" => light(0xffffff, 0xffffff),
                _ => return named(&name).map(Color::Is),
            });
        }
        _ => {}
    }
    let (name, inside) = function(t)?;
    if name == "light-dark" {
        let all = commas(inside);
        return if let [light, dark] = all[..] { color(if c.dark { dark } else { light }, c) } else { None };
    }
    if name == "color-mix" {
        return mix(inside, c);
    }
    // Both ways to write the numbers: with commas, and with blanks and a `/`.
    let (numbers, alpha) = if inside.contains(&Token::Comma) {
        let mut all = commas(inside);
        let alpha = if all.len() == 4 { all.pop() } else { None };
        // In the old way all three of `rgb` are of one kind.
        let parts = all.iter().filter(|n| matches!(trim(n), [Token::Percent(..)])).count();
        if matches!(&*name, "rgb" | "rgba") && parts != 0 && parts != 3 {
            return None;
        }
        (all, alpha)
    } else {
        let parts = split(inside, |t| *t == Token::Delim('/'));
        (words(parts.first()?), parts.get(1).copied())
    };
    let alpha = match alpha {
        None => 1.0,
        Some([Token::Ident(none)]) if none.eq_ignore_ascii_case("none") => 0.0,
        Some(a) => part(a, c)?.clamp(0.0, 1.0),
    };
    // A number as it is, and a part as one of WHOLE.
    let get = |n: usize, whole: f32| -> Option<f32> {
        let t = numbers.get(n)?;
        match math(t, c, 0) {
            Some(Math::Number(x)) => Some(x),
            Some(Math::Length(Len::Part(p))) => Some(p * whole),
            None if matches!(t, [Token::Ident(none)] if none.eq_ignore_ascii_case("none")) => Some(0.0),
            _ => None,
        }
    };
    let hue = |n: usize| angle(numbers.get(n)?, c).or_else(|| get(n, 360.0));
    if numbers.len() != if name == "color" { 4 } else { 3 } {
        return None;
    }
    let rgb = match name {
        "rgb" | "rgba" => [get(0, 255.0)? / 255.0, get(1, 255.0)? / 255.0, get(2, 255.0)? / 255.0],
        "hsl" | "hsla" => hsl(hue(0)?, (get(1, 100.0)? / 100.0).clamp(0.0, 1.0), (get(2, 100.0)? / 100.0).clamp(0.0, 1.0)),
        "hwb" => {
            let (w, b) = (get(1, 100.0)? / 100.0, get(2, 100.0)? / 100.0);
            if w + b >= 1.0 { [w / (w + b); 3] } else { hsl(hue(0)?, 1.0, 0.5).map(|x| x * (1.0 - w - b) + w) }
        }
        "lab" => from_lab(get(0, 100.0)?, get(1, 125.0)?, get(2, 125.0)?),
        "lch" => {
            let (chroma, h) = (get(1, 150.0)?, hue(2)?.to_radians());
            from_lab(get(0, 100.0)?, chroma * h.cos(), chroma * h.sin())
        }
        "oklab" => from_oklab([get(0, 1.0)?, get(1, 0.4)?, get(2, 0.4)?]),
        "oklch" => {
            let (chroma, h) = (get(1, 0.4)?, hue(2)?.to_radians());
            from_oklab([get(0, 1.0)?, chroma * h.cos(), chroma * h.sin()])
        }
        "color" => {
            let [Token::Ident(space)] = numbers[0] else { return None };
            let rgb = [get(1, 1.0)?, get(2, 1.0)?, get(3, 1.0)?];
            match &*space.to_ascii_lowercase() {
                "srgb" => rgb,
                "srgb-linear" => rgb.map(curve),
                "display-p3" => {
                    let [r, g, b] = rgb.map(straight);
                    [1.2249 * r - 0.2247 * g, -0.0420 * r + 1.0419 * g, -0.0197 * r - 0.0786 * g + 1.0979 * b].map(curve)
                }
                "xyz" | "xyz-d65" => from_xyz(rgb),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Color::Is(pack(rgb, alpha)))
}

fn pack([r, g, b]: [f32; 3], alpha: f32) -> Rgba {
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba([byte(r), byte(g), byte(b), byte(alpha)])
}
fn from_hex(hex: &str) -> Option<Rgba> {
    let digits: Vec<u8> = hex.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    Some(Rgba(match digits[..] {
        [r, g, b] => [r * 17, g * 17, b * 17, 255],
        [r, g, b, a] => [r * 17, g * 17, b * 17, a * 17],
        [r, s, g, h, b, c] => [r * 16 + s, g * 16 + h, b * 16 + c, 255],
        [r, s, g, h, b, c, a, d] => [r * 16 + s, g * 16 + h, b * 16 + c, a * 16 + d],
        _ => return None,
    }))
}
/// The color of an old attribute, which takes nearly any text (section 2.3.6 of HTML).
pub fn legacy_color(text: &str) -> Option<Rgba> {
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace());
    if text.is_empty() || text.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Some(c) = named(&text.to_ascii_lowercase()) {
        return Some(c);
    }
    if let (Some(hex), 4) = (text.strip_prefix('#'), text.len()) {
        if let Some(c) = from_hex(hex) {
            return Some(c);
        }
    }
    let mut digits: Vec<u8> = text.strip_prefix('#').unwrap_or(text).chars().take(128)
        .flat_map(|c| std::iter::repeat_n(c.to_digit(16).unwrap_or(0) as u8, if c > '\u{ffff}' { 2 } else { 1 })).collect();
    while digits.is_empty() || digits.len() % 3 != 0 {
        digits.push(0);
    }
    let length = digits.len() / 3;
    let mut parts: Vec<&[u8]> = digits.chunks(length).map(|p| &p[length.saturating_sub(8)..]).collect();
    while parts[0].len() > 2 && parts.iter().all(|p| p[0] == 0) {
        parts = parts.iter().map(|p| &p[1..]).collect();
    }
    let byte = |p: &[u8]| if p.len() == 1 { p[0] } else { p[0] * 16 + p[1] };
    Some(Rgba([byte(parts[0]), byte(parts[1]), byte(parts[2]), 255]))
}

fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0) / 30.0;
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}
/// From light to the numbers of sRGB, and back.
fn curve(x: f32) -> f32 {
    if x.abs() <= 0.003_130_8 { x * 12.92 } else { (1.055 * x.abs().powf(1.0 / 2.4) - 0.055).copysign(x) }
}
fn straight(x: f32) -> f32 {
    if x.abs() <= 0.040_45 { x / 12.92 } else { ((x.abs() + 0.055) / 1.055).powf(2.4).copysign(x) }
}
fn from_xyz([x, y, z]: [f32; 3]) -> [f32; 3] {
    [
        3.240_97 * x - 1.537_383 * y - 0.498_611 * z,
        -0.969_244 * x + 1.875_968 * y + 0.041_555 * z,
        0.055_63 * x - 0.203_977 * y + 1.056_971 * z,
    ].map(curve)
}
fn from_lab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let y = (l + 16.0) / 116.0;
    let back = |t: f32| if t > 6.0 / 29.0 { t * t * t } else { (116.0 * t - 16.0) * 27.0 / 24389.0 };
    // The white of paper, D50, brought to that of a screen, D65.
    let (x, y, z) = (0.9643 * back(a / 500.0 + y), back(y), 0.8251 * back(y - b / 200.0));
    from_xyz([0.955_473 * x - 0.023_099 * y + 0.063_259 * z, -0.028_37 * x + 1.009_995 * y + 0.021_041 * z, 0.012_314 * x - 0.020_508 * y + 1.330_366 * z])
}
fn from_oklab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let x = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let y = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z, -1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z,
        -0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z].map(curve)
}
fn to_oklab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(straight);
    let x = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b).cbrt();
    let y = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let z = (0.088_302_46 * r + 0.281_718_84 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * x + 0.793_617_8 * y - 0.004_072_047 * z, 1.977_998_5 * x - 2.428_592_2 * y + 0.450_593_7 * z,
        0.025_904_037 * x + 0.782_771_77 * y - 0.808_675_77 * z]
}
/// `color-mix()`. What is not sRGB mixes in Oklab here, which is close to what the others give.
fn mix(t: &[Token], c: &Context) -> Option<Color> {
    let all = commas(t);
    let [way, first, second] = all[..] else { return None };
    let in_rgb = way.iter().any(|t| t.is_ident("srgb"));
    let read = |t: &[Token]| {
        let words = words(t);
        let share = words.iter().find_map(|w| if let [Token::Percent(p)] = w { Some(p / 100.0) } else { None });
        let is = words.iter().find(|w| !matches!(w, [Token::Percent(_)])).and_then(|w| color(w, c))?;
        // The color of the text is not known here, and black or white is what it is mostly.
        Some((is.with(if c.dark { Rgba::WHITE } else { Rgba::BLACK }), share))
    };
    let ((x, p), (y, q)) = (read(first)?, read(second)?);
    let (p, q) = match (p, q) {
        (None, None) => (0.5, 0.5),
        (Some(p), None) => (p, 1.0 - p),
        (None, Some(q)) => (1.0 - q, q),
        (Some(p), Some(q)) => (p, q),
    };
    let total = p + q;
    if total <= 0.0 {
        return None;
    }
    let (p, q) = (p / total, q / total);
    let open = |c: Rgba| {
        let rgb = [0, 1, 2].map(|n| f32::from(c.0[n]) / 255.0);
        (if in_rgb { rgb } else { to_oklab(rgb) }, f32::from(c.0[3]) / 255.0)
    };
    let ((x, a), (y, b)) = (open(x), open(y));
    let alpha = a * p + b * q;
    let mixed = [0, 1, 2].map(|n| if alpha > 0.0 { (x[n] * a * p + y[n] * b * q) / alpha } else { 0.0 });
    Some(Color::Is(pack(if in_rgb { mixed } else { from_oklab(mixed) }, alpha * total.min(1.0))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokens;

    fn len(text: &str) -> Option<Len> {
        length(&tokens(text), &Context { em: 10.0, ..Context::default() })
    }

    #[test]
    fn sums_give_lengths() {
        assert_eq!(len("calc(1px + 2em * 3)"), Some(Len::Px(61.0)));
        assert_eq!(len("calc(50% - (1em + 2px))"), Some(Len::Mix(-12.0, 0.5)));
        assert_eq!(len("min(50%, 30px)").and_then(|l| l.of(Some(40.0))), Some(20.0));
        assert_eq!(len("clamp(1px, 5px, 3px)"), Some(Len::Px(3.0)));
        assert_eq!(len("calc(100% / 3)").and_then(|l| l.of(Some(30.0))).map(f32::round), Some(10.0));
        assert_eq!((len("1"), len("calc(1px+2px)"), len("calc(1px * 2px)"), len("0")), (None, None, None, Some(Len::ZERO)));
        assert_eq!(len(&format!("{}1px{}", "calc(".repeat(5000), ")".repeat(5000))), None);
    }

    #[test]
    fn colors_are_read_in_each_way() {
        let is = |text: &str| match color(&tokens(text), &Context::default()) {
            Some(Color::Is(Rgba(c))) => c,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(is("#0f08"), [0, 255, 0, 136]);
        assert_eq!(is("rgb(1 2 3 / 50%)"), [1, 2, 3, 128]);
        assert_eq!(is("rgba(100%, 0%, 0%, .5)"), [255, 0, 0, 128]);
        assert_eq!(is("hsl(120deg 100% 25%)"), [0, 128, 0, 255]);
        assert_eq!(is("RebeccaPurple"), [0x66, 0x33, 0x99, 255]);
        assert_eq!(is("oklch(62.8% 0.2577 29.23)"), [255, 0, 0, 255]);
        assert_eq!(is("lab(46.278% -47.552 48.586)"), [0, 128, 0, 255]);
        assert_eq!(is("color-mix(in srgb, red, blue 25%)"), [191, 0, 64, 255]);
        assert!(color(&tokens("rgb(1, 2)"), &Context::default()).is_none());
        assert_eq!(legacy_color("chucknorris"), Some(Rgba([0xc0, 0, 0, 255])));
    }
}
