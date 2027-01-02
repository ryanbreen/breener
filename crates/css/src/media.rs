//! Media queries level 4.

use crate::syntax::{commas, past_block, trim, Token};
use crate::values::{length, number, part, Context};

/// The window and the screen that a page is shown on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Env {
    pub viewport: (f32, f32),
    /// Whether the reader wants dark pages.
    pub dark: bool,
    /// Pixels of the screen in one of CSS.
    pub scale: f32,
    /// Whether the page's scripts run.
    pub scripts: bool,
}
impl Default for Env {
    fn default() -> Self {
        Self { viewport: (1000.0, 800.0), dark: false, scale: 1.0, scripts: false }
    }
}

/// A condition that holds, does not, or cannot be known.
#[derive(Clone, PartialEq, Debug)]
pub enum Cond {
    Not(Box<Cond>),
    And(Vec<Cond>),
    Or(Vec<Cond>),
    Feature(Vec<Token>),
}
#[derive(Clone, PartialEq, Debug)]
struct Query {
    not: bool,
    /// Whether the kind of medium is ours.
    kind: bool,
    cond: Option<Cond>,
}
/// A list of queries, of which one has to hold. An empty one always does.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Media(Vec<Query>);

impl Media {
    pub fn read(t: &[Token]) -> Self {
        if trim(t).is_empty() {
            return Self::default();
        }
        Self(commas(t).into_iter().map(|t| query(t).unwrap_or(Query { not: true, kind: true, cond: None })).collect())
    }
    pub fn holds(&self, env: &Env) -> bool {
        self.0.is_empty() || self.0.iter().any(|q| {
            let inside = q.cond.as_ref().map_or(Some(true), |c| c.holds(&|t| feature(t, env)));
            match (q.kind, inside) {
                (true, None) => false,
                (kind, inside) => (kind && inside == Some(true)) != q.not,
            }
        })
    }
}

fn query(t: &[Token]) -> Option<Query> {
    let mut t = trim(t);
    let mut not = false;
    if let [Token::Ident(w), rest @ ..] = t {
        let keyword = w.eq_ignore_ascii_case("not") || w.eq_ignore_ascii_case("only");
        if !keyword || matches!(trim(rest).first(), Some(Token::Ident(_))) {
            if keyword {
                not = w.eq_ignore_ascii_case("not");
                t = trim(rest);
            }
            let (Token::Ident(kind), rest) = t.split_first()? else { return None };
            if ["and", "or", "not", "only", "layer"].iter().any(|w| kind.eq_ignore_ascii_case(w)) {
                return None;
            }
            let kind = kind.eq_ignore_ascii_case("all") || kind.eq_ignore_ascii_case("screen");
            let rest = trim(rest);
            let cond = match rest {
                [] => None,
                [and, rest @ ..] if and.is_ident("and") => Some(Cond::read(rest, false)?),
                _ => return None,
            };
            return Some(Query { not, kind, cond });
        }
    }
    Some(Query { not, kind: true, cond: Some(Cond::read(t, true)?) })
}

impl Cond {
    /// A condition of parts in parentheses. `@supports` has the same grammar.
    pub fn read(t: &[Token], or: bool) -> Option<Self> {
        Self::read_at(t, or, 0)
    }
    fn read_at(t: &[Token], or: bool, depth: u32) -> Option<Self> {
        let t = trim(t);
        if depth > 32 {
            return None;
        }
        if let [not, rest @ ..] = t {
            if not.is_ident("not") {
                return Some(Self::Not(Box::new(Self::inside(trim(rest), depth)?)));
            }
        }
        let (mut all, mut word, mut n) = (Vec::new(), None, 0);
        loop {
            let end = past_block(t, n);
            all.push(Self::inside(t.get(n..end)?, depth)?);
            n = end;
            while t.get(n) == Some(&Token::Space) {
                n += 1;
            }
            let Some(joint) = t.get(n) else { break };
            let is_or = joint.is_ident("or");
            if !is_or && !joint.is_ident("and") || is_or && !or || word.is_some_and(|w| w != is_or) {
                return None;
            }
            word = Some(is_or);
            n += 1;
            while t.get(n) == Some(&Token::Space) {
                n += 1;
            }
        }
        Some(match word {
            None => all.pop()?,
            Some(true) => Self::Or(all),
            Some(false) => Self::And(all),
        })
    }
    fn inside(t: &[Token], depth: u32) -> Option<Self> {
        if past_block(t, 0) != t.len() {
            return None;
        }
        match t {
            [Token::Open('('), inside @ .., Token::Close(')')] => {
                let inside = trim(inside);
                let nested = matches!(inside.first(), Some(Token::Open('('))) || inside.first().is_some_and(|t| t.is_ident("not"));
                if nested {
                    if let Some(cond) = Self::read_at(inside, true, depth + 1) {
                        return Some(cond);
                    }
                }
                Some(Self::Feature(inside.to_vec()))
            }
            [Token::Function(_), ..] => Some(Self::Feature(t.to_vec())),
            _ => None,
        }
    }
    pub fn holds(&self, feature: &dyn Fn(&[Token]) -> Option<bool>) -> Option<bool> {
        match self {
            Self::Not(c) => c.holds(feature).map(|b| !b),
            Self::And(all) => {
                let all: Vec<Option<bool>> = all.iter().map(|c| c.holds(feature)).collect();
                if all.contains(&Some(false)) { Some(false) } else if all.contains(&None) { None } else { Some(true) }
            }
            Self::Or(all) => {
                let all: Vec<Option<bool>> = all.iter().map(|c| c.holds(feature)).collect();
                if all.contains(&Some(true)) { Some(true) } else if all.contains(&None) { None } else { Some(false) }
            }
            Self::Feature(t) => feature(t),

        }
    }
}

enum Value {
    Number(f32),
    Word(&'static str),
}
fn value_of(name: &str, env: &Env) -> Option<Value> {
    let (w, h) = env.viewport;
    Some(match name {
        "width" | "device-width" => Value::Number(w),
        "height" | "device-height" => Value::Number(h),
        "aspect-ratio" | "device-aspect-ratio" => Value::Number(w / h.max(1.0)),
        "resolution" | "-webkit-device-pixel-ratio" => Value::Number(env.scale),
        "color" => Value::Number(8.0),
        "color-index" | "monochrome" | "grid" => Value::Number(0.0),
        "orientation" => Value::Word(if h >= w { "portrait" } else { "landscape" }),
        "prefers-color-scheme" => Value::Word(if env.dark { "dark" } else { "light" }),
        "scripting" => Value::Word(if env.scripts { "enabled" } else { "none" }),
        "hover" | "any-hover" => Value::Word("hover"),
        "pointer" | "any-pointer" => Value::Word("fine"),
        "prefers-reduced-motion" => Value::Word("reduce"),
        "prefers-reduced-transparency" | "prefers-contrast" | "prefers-reduced-data" => Value::Word("no-preference"),
        "scan" => Value::Word("progressive"),
        "update" => Value::Word("fast"),
        "overflow-block" => Value::Word("scroll"),
        "overflow-inline" => Value::Word("scroll"),
        "color-gamut" | "dynamic-range" => Value::Word(if name == "color-gamut" { "srgb" } else { "standard" }),
        "forced-colors" | "inverted-colors" | "scripting" => Value::Word("none"),
        "display-mode" => Value::Word("browser"),
        _ => return None,
    })
}

fn amount(t: &[Token]) -> Option<f32> {
    let t = trim(t);
    let c = Context::default();
    if let [Token::Dim(n, unit)] = t {
        match &**unit {
            "dppx" | "x" => return Some(*n),
            "dpi" => return Some(n / 96.0),
            "dpcm" => return Some(n * 2.54 / 96.0),
            _ => {}
        }
    }
    if let Some(n) = number(t, &c) {
        return Some(n);
    }
    if let Some(at) = t.iter().position(|t| *t == Token::Delim('/')) {
        return Some(part(trim(&t[..at]), &c)? / number(trim(&t[at + 1..]), &c)?);
    }
    length(t, &c)?.of(None)
}

fn feature(t: &[Token], env: &Env) -> Option<bool> {
    let compare = |x: f32, op: &str, y: f32| match op {
        "<" => x < y,
        "<=" => x <= y,
        ">" => x > y,
        ">=" => x >= y,
        _ => (x - y).abs() < 0.001,
    };
    if let [Token::Ident(name), rest @ ..] = t {
        let name = name.to_ascii_lowercase();
        let rest = trim(rest);
        if rest.is_empty() {
            return Some(match value_of(&name, env)? {
                Value::Number(n) => n != 0.0,
                Value::Word(w) => w != "none" && w != "no-preference",
            });
        }
        if let [Token::Colon, value @ ..] = rest {
            let (least, name) = match (name.strip_prefix("min-"), name.strip_prefix("max-")) {
                (Some(n), _) => (Some(">="), n.to_owned()),
                (_, Some(n)) => (Some("<="), n.to_owned()),
                _ => match name.strip_prefix("-webkit-min-") {
                    Some(n) => (Some(">="), format!("-webkit-{n}")),
                    None => (None, name),
                },
            };
            return match value_of(&name, env)? {
                Value::Number(n) => Some(compare(n, least.unwrap_or("="), amount(value)?)),
                Value::Word(w) => match trim(value) {
                    [Token::Ident(v)] if least.is_none() => Some(v.eq_ignore_ascii_case(w)),
                    _ => None,
                },
            };
        }
    }
    // A range: sides with `<`, `>`, or `=` between them.
    let mut sides: Vec<Vec<Token>> = vec![Vec::new()];
    let mut ops: Vec<String> = Vec::new();
    for token in t {
        match token {
            Token::Delim(c @ ('<' | '>' | '=')) => match ops.last_mut() {
                Some(op) if sides.last().is_some_and(Vec::is_empty) && *c == '=' && op != "=" => op.push('='),
                _ => {
                    ops.push(c.to_string());
                    sides.push(Vec::new());
                }
            },
            other => sides.last_mut()?.push(other.clone()),
        }
    }
    if ops.is_empty() || ops.len() > 2 {
        return None;
    }
    let side = |t: &[Token]| match trim(t) {
        [Token::Ident(name)] => match value_of(&name.to_ascii_lowercase(), env)? {
            Value::Number(n) => Some(n),
            Value::Word(_) => None,
        },
        t => amount(t),
    };
    let sides: Vec<f32> = sides.iter().map(|t| side(t)).collect::<Option<_>>()?;
    Some(ops.iter().enumerate().all(|(n, op)| compare(sides[n], op, sides[n + 1])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokens;

    #[test]
    fn queries() {
        let env = Env { viewport: (800.0, 600.0), dark: true, scale: 2.0, scripts: false };
        for (text, holds) in [
            ("", true), ("screen", true), ("print", false), ("not print", true), ("only screen and (min-width: 800px)", true),
            ("(max-width: 50em)", true), ("(max-width: 49em)", false), ("(400px <= width < 800px)", false), ("(width > 30em) and (height <= 600px)", true),
            ("(prefers-color-scheme: dark)", true), ("(min-resolution: 1.5dppx)", true), ("(nonsense)", false), ("not (nonsense)", false),
            ("print, (orientation: landscape)", true), ("(min-width: 1px) or (min-width: 9999px)", true), ("screen and (a) or (b)", false), ("&", false),
            ("(hover)", true), ("(-webkit-min-device-pixel-ratio: 1.5)", true), ("not all and (monochrome)", true),
        ] {
            assert_eq!(Media::read(&tokens(text)).holds(&env), holds, "{text}");
        }
    }
}
