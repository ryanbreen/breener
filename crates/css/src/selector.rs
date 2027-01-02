//! Selectors level 4, without what only a script or a hand on the mouse could change.

use crate::syntax::{commas, past_block, trim, Token};
use breener_dom::{a, AttrNs, Atom, Document, Element, Kind, NodeId, Ns, Quirks};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Comb {
    Below,
    Child,
    Next,
    Later,
    /// From what a slot shows to the slot.
    Slot,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pseudo {
    Before,
    After,
    Marker,
    FirstLine,
    FirstLetter,
    Placeholder,
    Backdrop,
    /// One that is known, or belongs to another browser, and that nothing here has.
    Other,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrOp {
    Exists,
    Is,
    Word,
    Dash,
    Starts,
    Ends,
    Has,
}
/// The namespace that a name is asked to have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Space {
    Any,
    None,
    Is(Ns),
    /// One that nothing here knows.
    Unknown,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    Space(Space),
    /// The name in small letters, for HTML, and as it is written.
    Tag(Atom, Atom),
    Id(Rc<str>),
    Class(Rc<str>),
    Attr { lower: Atom, name: Atom, op: AttrOp, value: Rc<str>, fold: Option<bool> },
    /// Any of these. The weight is 0 for `:where`.
    Is(Rc<[Selector]>, bool),
    Not(Rc<[Selector]>),
    Has(Rc<[(Comb, Selector)]>),
    Nth { a: i32, b: i32, last: bool, of_type: bool, of: Option<Rc<[Selector]>> },
    Root,
    Scope,
    Empty,
    Link,
    Target,
    TargetWithin,
    Checked,
    Disabled,
    Enabled,
    Required,
    Optional,
    ReadOnly,
    ReadWrite,
    PlaceholderShown,
    Defined,
    Open,
    Modal,
    PopoverOpen,
    Heading(Vec<i32>),
    Lang(Vec<Rc<str>>),
    Dir(bool),
    Hover,
    Active,
    Focus,
    FocusVisible,
    FocusWithin,
    Indeterminate,
    /// What a shadow tree is in, if it is one of these; or is in one of these.
    Host(Option<Rc<[Selector]>>, bool),
    /// What a slot shows. It becomes a part of a selector of its own.
    Slotted(Vec<Part>),
    Never,
}
/// The parts of a selector from the last one on, and how each is joined to the one before it.
#[derive(Clone, PartialEq, Debug)]
pub struct Selector {
    pub parts: Vec<(Vec<Part>, Comb)>,
    pub pseudo: Option<Pseudo>,
    /// IDs, classes, and names, as one number that compares.
    pub weight: u32,
}

/// What a selector is read with.
#[derive(Clone, Default)]
pub struct Reader {
    /// Prefixes of namespaces. The one without a name is under "".
    pub spaces: HashMap<Rc<str>, Space>,
    /// What `&` stands for.
    pub parent: Option<Rc<[Selector]>>,
}

const DEEPEST: u32 = 16;

fn add(x: u32, y: u32) -> u32 {
    let part = |n: u32, shift: u32| ((n >> shift) & 0x3ff).min(0x3ff);
    let sum = |shift: u32| (part(x, shift) + part(y, shift)).min(0x3ff) << shift;
    sum(20) + sum(10) + sum(0)
}
const ID: u32 = 1 << 20;
const CLASS: u32 = 1 << 10;
const TAG: u32 = 1;

fn heaviest(all: &[Selector]) -> u32 {
    all.iter().map(|s| s.weight).max().unwrap_or(0)
}

impl Reader {
    /// A list of selectors. None if any of them is bad.
    pub fn list(&self, t: &[Token]) -> Option<Rc<[Selector]>> {
        self.list_at(t, 0)
    }
    fn list_at(&self, t: &[Token], depth: u32) -> Option<Rc<[Selector]>> {
        commas(t).into_iter().map(|t| self.complex(t, depth, false).map(|(_, s)| s)).collect::<Option<Vec<_>>>().map(Rc::from)
    }
    /// A list of which the bad ones are left out.
    fn forgiving(&self, t: &[Token], depth: u32) -> Rc<[Selector]> {
        commas(t).into_iter().filter_map(|t| self.complex(t, depth, false)).filter(|(_, s)| s.pseudo.is_none()).map(|(_, s)| s).collect()
    }
    /// The selectors of a rule inside another: each is below the outer one unless it speaks of it.
    pub fn nested(&self, t: &[Token]) -> Option<Rc<[Selector]>> {
        let parent = self.parent.clone()?;
        commas(t).into_iter().map(|t| {
            let (comb, mut s) = self.complex(t, 0, true)?;
            if !t.contains(&Token::Delim('&')) || comb != Comb::Below {
                s.parts.last_mut()?.1 = comb;
                s.weight = add(s.weight, heaviest(&parent));
                s.parts.push((vec![Part::Is(parent.clone(), true)], Comb::Below));
            }
            Some(s)
        }).collect::<Option<Vec<_>>>().map(Rc::from)
    }

    /// One selector, and how it hangs on what is before it, if RELATIVE.
    fn complex(&self, t: &[Token], depth: u32, relative: bool) -> Option<(Comb, Selector)> {
        let mut t = trim(t);
        if t.is_empty() || depth > DEEPEST {
            return None;
        }
        let comb_of = |t: &Token| Some(match t {
            Token::Delim('>') => Comb::Child,
            Token::Delim('+') => Comb::Next,
            Token::Delim('~') => Comb::Later,
            _ => return None,
        });
        let mut lead = Comb::Below;
        if let (true, Some(comb)) = (relative, comb_of(&t[0])) {
            lead = comb;
            t = trim(&t[1..]);
        }
        let (mut parts, mut pseudo, mut weight, mut joined) = (Vec::new(), None, 0, Comb::Below);
        loop {
            if pseudo.is_some() {
                return None;
            }
            let (mut own, heavy, element, used) = self.compound(t, depth)?;
            match own.iter().position(|p| matches!(p, Part::Slotted(_))) {
                Some(n) => {
                    let Part::Slotted(inner) = own.remove(n) else { return None };
                    parts.push((own, joined));
                    parts.push((inner, Comb::Slot));
                }
                None => parts.push((own, joined)),
            }
            (pseudo, weight) = (element, add(weight, heavy));
            t = &t[used..];
            let blank = t.first() == Some(&Token::Space);
            t = trim(t);
            let Some(first) = t.first() else { break };
            joined = match comb_of(first) {
                Some(comb) => {
                    t = trim(&t[1..]);
                    comb
                }
                None if blank => Comb::Below,
                None => return None,
            };
        }
        // From the last one on, each with what joins it to the one before it.
        parts.reverse();
        Some((lead, Selector { parts, pseudo, weight }))
    }

    fn compound(&self, t: &[Token], depth: u32) -> Option<(Vec<Part>, u32, Option<Pseudo>, usize)> {
        let (mut out, mut weight, mut pseudo, mut n) = (Vec::new(), 0, None, 0);
        let name_at = |n: usize| match t.get(n) {
            Some(Token::Ident(name)) => Some(Some(name.clone())),
            Some(Token::Delim('*')) => Some(None),
            _ => None,
        };
        // A name, with or without a namespace.
        let prefix = match (name_at(0), t.get(1)) {
            (Some(p), Some(Token::Delim('|'))) if t.get(2) != Some(&Token::Delim('=')) => {
                n = 2;
                Some(p.map_or(Some(Space::Any), |p| self.spaces.get(&p).copied())?)
            }
            _ if t.first() == Some(&Token::Delim('|')) => {
                n = 1;
                Some(Space::None)
            }
            _ => None,
        };
        let own = self.spaces.get("").copied();
        if let Some(name) = name_at(n) {
            n += 1;
            if let Some(space) = prefix.or(own).filter(|s| *s != Space::Any) {
                out.push(Part::Space(space));
            }
            if let Some(name) = name {
                out.push(Part::Tag(Atom::new(&name.to_ascii_lowercase()), Atom::new(&name)));
                weight = TAG;
            }
        } else if prefix.is_some() {
            return None;
        }
        let start = n;
        while let Some(token) = t.get(n) {
            if pseudo.is_some() && !matches!(token, Token::Colon) {
                break;
            }
            match token {
                Token::Hash(id, true) => {
                    out.push(Part::Id(id.clone()));
                    weight = add(weight, ID);
                    n += 1;
                }
                Token::Delim('.') => {
                    let Some(Token::Ident(class)) = t.get(n + 1) else { return None };
                    out.push(Part::Class(class.clone()));
                    weight = add(weight, CLASS);
                    n += 2;
                }
                Token::Delim('&') => {
                    match &self.parent {
                        Some(parent) => {
                            weight = add(weight, heaviest(parent));
                            out.push(Part::Is(parent.clone(), true));
                        }
                        None => out.push(Part::Scope),
                    }
                    n += 1;
                }
                Token::Open('[') => {
                    let end = past_block(t, n);
                    out.push(self.attr(trim(t.get(n + 1..end - 1)?))?);
                    weight = add(weight, CLASS);
                    n = end;
                }
                Token::Colon if t.get(n + 1) == Some(&Token::Colon) => {
                    let end = past_block(t, n + 2);
                    if let Some(Token::Function(name)) = t.get(n + 2).filter(|_| pseudo.is_none() && depth < DEEPEST) {
                        if name.eq_ignore_ascii_case("slotted") {
                            let inside = trim(t.get(n + 3..end - 1)?);
                            let (inner, heavy, element, used) = self.compound(inside, depth + 1)?;
                            if element.is_some() || used != inside.len() {
                                return None;
                            }
                            out.push(Part::Slotted(inner));
                            weight = add(weight, add(heavy, TAG));
                            n = end;
                            continue;
                        }
                    }
                    let found = element(t.get(n + 2..end)?)?;
                    // A part of a part of an element is none that is here.
                    pseudo = Some(if pseudo.is_some() { Pseudo::Other } else { found });
                    weight = add(weight, TAG);
                    n = end;
                }
                Token::Colon => {
                    let end = past_block(t, n + 1);
                    let what = t.get(n + 1..end)?;
                    if let [Token::Ident(name)] = what {
                        if matches!(&*name.to_ascii_lowercase(), "before" | "after" | "first-line" | "first-letter") {
                            pseudo = Some(if pseudo.is_some() { Pseudo::Other } else { element(what)? });
                            weight = add(weight, TAG);
                            n = end;
                            continue;
                        }
                    }
                    let (part, heavy) = self.class(what, depth)?;
                    out.push(part);
                    weight = add(weight, heavy);
                    n = end;
                }
                _ => break,
            }
        }
        if n == 0 || n == start && name_at(start.wrapping_sub(1)).is_none() {
            return None;
        }
        // The namespace that holds where none is named counts for a compound without a name too.
        if start == 0 {
            if let Some(space) = own.filter(|s| *s != Space::Any) {
                if !out.iter().any(|p| matches!(p, Part::Is(..) | Part::Not(_) | Part::Scope | Part::Root)) {
                    out.insert(0, Part::Space(space));
                }
            }
        }
        Some((out, weight, pseudo, n))
    }

    fn attr(&self, t: &[Token]) -> Option<Part> {
        let (name, rest) = match t {
            [Token::Ident(p), Token::Delim('|'), Token::Ident(name), rest @ ..] => {
                self.spaces.get(p)?;
                (name, rest)
            }
            [Token::Delim('*'), Token::Delim('|'), Token::Ident(name), rest @ ..] | [Token::Delim('|'), Token::Ident(name), rest @ ..] => (name, rest),
            [Token::Ident(name), rest @ ..] => (name, rest),
            _ => return None,
        };
        let (lower, name) = (Atom::new(&name.to_ascii_lowercase()), Atom::new(name));
        let rest = trim(rest);
        if rest.is_empty() {
            return Some(Part::Attr { lower, name, op: AttrOp::Exists, value: "".into(), fold: None });
        }
        let (op, used) = match rest {
            [Token::Delim('='), ..] => (AttrOp::Is, 1),
            [Token::Delim(c), Token::Delim('='), ..] => (match c {
                '~' => AttrOp::Word,
                '|' => AttrOp::Dash,
                '^' => AttrOp::Starts,
                '$' => AttrOp::Ends,
                '*' => AttrOp::Has,
                _ => return None,
            }, 2),
            _ => return None,
        };
        let rest = trim(&rest[used..]);
        let (Token::Ident(value) | Token::Str(value)) = rest.first()? else { return None };
        let fold = match trim(&rest[1..]) {
            [] => None,
            [t] if t.is_ident("i") => Some(true),
            [t] if t.is_ident("s") => Some(false),
            _ => return None,
        };
        Some(Part::Attr { lower, name, op, value: value.clone(), fold })
    }

    /// What stands behind one colon, and its weight.
    fn class(&self, t: &[Token], depth: u32) -> Option<(Part, u32)> {
        let plain = |p: Part| Some((p, CLASS));
        match t {
            [Token::Ident(name)] => {
                let nth = |b: i32, last: bool, of_type: bool| plain(Part::Nth { a: 0, b, last, of_type, of: None });
                match &*name.to_ascii_lowercase() {
                    "root" => plain(Part::Root),
                    "scope" => plain(Part::Scope),
                    "empty" => plain(Part::Empty),
                    "first-child" => nth(1, false, false),
                    "last-child" => nth(1, true, false),
                    "first-of-type" => nth(1, false, true),
                    "last-of-type" => nth(1, true, true),
                    "only-child" | "only-of-type" => {
                        let of_type = name.len() > "only-child".len();
                        let one = |last| Selector {
                            parts: vec![(vec![Part::Nth { a: 0, b: 1, last, of_type, of: None }], Comb::Below)],
                            pseudo: None,
                            weight: 0,
                        };
                        // Not one that is no first, or no last.
                        let not = |last| Selector { parts: vec![(vec![Part::Not(Rc::new([one(last)]))], Comb::Below)], pseudo: None, weight: 0 };
                        plain(Part::Not(Rc::new([not(false), not(true)])))
                    }
                    // No page is told which addresses were read: a visited link looks like any other.
                    "link" | "any-link" | "-webkit-any-link" | "-moz-any-link" => plain(Part::Link),
                    "target" => plain(Part::Target),
                    "target-within" => plain(Part::TargetWithin),
                    "checked" => plain(Part::Checked),
                    "disabled" => plain(Part::Disabled),
                    "enabled" => plain(Part::Enabled),
                    "required" => plain(Part::Required),
                    "optional" => plain(Part::Optional),
                    "read-only" => plain(Part::ReadOnly),
                    "read-write" => plain(Part::ReadWrite),
                    "placeholder-shown" => plain(Part::PlaceholderShown),
                    "defined" => plain(Part::Defined),
                    "open" => plain(Part::Open),
                    "modal" => plain(Part::Modal),
                    "popover-open" => plain(Part::PopoverOpen),
                    "heading" => plain(Part::Heading(Vec::new())),
                    "hover" => plain(Part::Hover),
                    "active" => plain(Part::Active),
                    "focus" => plain(Part::Focus),
                    "focus-visible" | "-moz-focusring" => plain(Part::FocusVisible),
                    "focus-within" => plain(Part::FocusWithin),
                    "indeterminate" => plain(Part::Indeterminate),
                    "visited" | "local-link" | "current" | "past" | "future" | "playing"
                    | "paused" | "seeking" | "buffering" | "stalled" | "muted" | "volume-locked" | "fullscreen" | "picture-in-picture"
                    | "autofill" | "-webkit-autofill" | "default" | "valid" | "invalid" | "in-range" | "out-of-range"
                    | "user-valid" | "user-invalid" | "blank" | "-webkit-full-screen" | "state" | "has-slotted" => plain(Part::Never),
                    "host" => plain(Part::Host(None, false)),
                    _ => None,
                }
            }
            [Token::Function(name), inside @ ..] => {
                let inside = trim(if inside.last() == Some(&Token::Close(')')) { &inside[..inside.len() - 1] } else { inside });
                match &**name {
                    "is" | "-webkit-any" | "-moz-any" | "matches" => {
                        let all = self.forgiving(inside, depth + 1);
                        let weight = heaviest(&all);
                        Some((Part::Is(all, true), weight))
                    }
                    "where" => Some((Part::Is(self.forgiving(inside, depth + 1), false), 0)),
                    "not" => {
                        let all = self.list_at(inside, depth + 1).filter(|l| l.iter().all(|s| s.pseudo.is_none()))?;
                        let weight = heaviest(&all);
                        Some((Part::Not(all), weight))
                    }
                    "has" => {
                        let all: Vec<(Comb, Selector)> = commas(inside).into_iter().map(|t| self.complex(t, depth + 1, true)).collect::<Option<_>>()?;
                        if all.iter().any(|(_, s)| s.pseudo.is_some() || s.parts.iter().any(|(p, _)| p.iter().any(|p| matches!(p, Part::Has(_))))) {
                            return None;
                        }
                        let weight = all.iter().map(|(_, s)| s.weight).max().unwrap_or(0);
                        Some((Part::Has(all.into()), weight))
                    }
                    "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                        let of_type = name.ends_with("type");
                        let of_at = inside.iter().position(|t| t.is_ident("of")).filter(|_| !of_type);
                        let of = of_at.map(|n| self.list_at(&inside[n + 1..], depth + 1)).map_or(Some(None), |l| l.map(Some))?;
                        let (a, b) = steps(trim(&inside[..of_at.unwrap_or(inside.len())]))?;
                        let weight = add(CLASS, of.as_deref().map_or(0, heaviest));
                        Some((Part::Nth { a, b, last: name.contains("last"), of_type, of }, weight))
                    }
                    "heading" => plain(Part::Heading(commas(inside).into_iter().map(|t| match t {
                        [Token::Number(n, true)] => Some(*n as i32),
                        _ => None,
                    }).collect::<Option<_>>()?)),
                    "lang" => plain(Part::Lang(commas(inside).into_iter().map(|t| match t {
                        [Token::Ident(l) | Token::Str(l)] => Some(l.clone()),
                        _ => None,
                    }).collect::<Option<_>>()?)),
                    "dir" => match inside {
                        [Token::Ident(d)] => plain(match &*d.to_ascii_lowercase() {
                            "ltr" => Part::Dir(false),
                            "rtl" => Part::Dir(true),
                            _ => Part::Never,
                        }),
                        _ => None,
                    },
                    "host" | "host-context" => {
                        let all = self.list_at(inside, depth + 1).filter(|l| l.iter().all(|s| s.pseudo.is_none() && s.parts.len() == 1))?;
                        let weight = add(CLASS, heaviest(&all));
                        Some((Part::Host(Some(all), name.len() > 4), weight))
                    }
                    "state" | "active-view-transition-type" => plain(Part::Never),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn element(t: &[Token]) -> Option<Pseudo> {
    Some(match t {
        [Token::Ident(name)] => match &*name.to_ascii_lowercase() {
            "before" => Pseudo::Before,
            "after" => Pseudo::After,
            "marker" => Pseudo::Marker,
            "first-line" => Pseudo::FirstLine,
            "first-letter" => Pseudo::FirstLetter,
            "placeholder" => Pseudo::Placeholder,
            "backdrop" => Pseudo::Backdrop,
            "selection" | "cue" | "file-selector-button" | "target-text" | "spelling-error" | "grammar-error" | "details-content" | "checkmark"
            | "picker-icon" | "view-transition" | "scroll-marker" | "scroll-marker-group" | "column" | "search-text" => Pseudo::Other,
            other if other.starts_with("-webkit-") => Pseudo::Other,
            _ => return None,
        },
        [Token::Function(name), ..] if matches!(&**name, "part" | "cue" | "highlight" | "picker" | "view-transition-group"
            | "view-transition-image-pair" | "view-transition-old" | "view-transition-new" | "scroll-button") => Pseudo::Other,
        _ => return None,
    })
}

/// The `2n+1` of `:nth-child` and its like.
fn steps(t: &[Token]) -> Option<(i32, i32)> {
    let t: Vec<&Token> = t.iter().collect();
    // Numbers that are too large to be anybody's place.
    let n = |x: f32| x.clamp(-1e6, 1e6) as i32;
    let tail = |t: &[&Token]| -> Option<i32> {
        let t: Vec<&Token> = t.iter().copied().filter(|t| **t != Token::Space).collect();
        Some(match t[..] {
            [] => 0,
            [Token::Number(b, true)] => n(*b),
            [Token::Delim(sign @ ('+' | '-')), Token::Number(b, true)] if *b >= 0.0 => if *sign == '-' { -n(*b) } else { n(*b) },
            _ => return None,
        })
    };
    let signed = |t: &[&Token]| t.iter().find(|t| ***t != Token::Space).is_none_or(|t| matches!(t, Token::Delim(_)) || matches!(t, Token::Number(..)));
    // What is behind the n of a unit or of a name: nothing, a dash, or a dash and a number.
    let behind = |word: &str, rest: &[&Token]| -> Option<i32> {
        let word = word.strip_prefix('n')?;
        match word {
            "" => tail(rest).filter(|_| signed(rest)),
            "-" => match rest.iter().find(|t| ***t != Token::Space)? {
                Token::Number(b, true) if *b >= 0.0 => Some(-n(*b)),
                _ => None,
            },
            _ => {
                let digits = word.strip_prefix('-')?;
                (rest.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse::<i32>().ok()).flatten().map(|b: i32| -b.min(1_000_000))
            }
        }
    };
    match &t[..] {
        [Token::Ident(w)] if w.eq_ignore_ascii_case("odd") => Some((2, 1)),
        [Token::Ident(w)] if w.eq_ignore_ascii_case("even") => Some((2, 0)),
        [Token::Number(b, true)] => Some((0, n(*b))),
        [Token::Dim(x, unit), rest @ ..] => Some((n(*x), behind(unit, rest)?)),
        [Token::Delim('+'), Token::Ident(w), rest @ ..] if !w.starts_with('-') => Some((1, behind(&w.to_ascii_lowercase(), rest)?)),
        [Token::Ident(w), rest @ ..] => {
            let w = w.to_ascii_lowercase();
            match w.strip_prefix('-') {
                Some(w) => Some((-1, behind(w, rest)?)),
                None => Some((1, behind(&w, rest)?)),
            }
        }
        _ => None,
    }
}

/// How a try to match ended. What is not found above will not be found from a lower start either.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Yes,
    No,
    NoneAbove,
}

/// A document that selectors are asked about, with the places of children that were counted already.
pub struct Matcher<'a> {
    pub doc: &'a Document,
    pub target: Option<NodeId>,
    /// What `:scope` is, where that is not the root.
    pub scope: Option<NodeId>,
    /// The innermost elements below the mouse, pressed by it, and with the focus.
    pub hover: Option<NodeId>,
    pub active: Option<NodeId>,
    pub focus: Option<NodeId>,
    /// The element with the focus, if somebody has to see that it has it.
    pub visible: Option<NodeId>,
    /// What the shadow tree is in whose sheet is asked.
    host: Cell<Option<NodeId>>,
    places: [RefCell<HashMap<NodeId, i32>>; 4],
    directions: RefCell<HashMap<NodeId, bool>>,
}

/// The attributes whose values HTML compares without regard to case.
const FOLDED: &[&str] = &[
    "accept", "accept-charset", "align", "alink", "axis", "bgcolor", "charset", "checked", "clear", "codetype", "color", "compact", "declare", "defer",
    "dir", "direction", "disabled", "enctype", "face", "frame", "hreflang", "http-equiv", "lang", "language", "link", "media", "method", "multiple",
    "nohref", "noresize", "noshade", "nowrap", "readonly", "rel", "rev", "rules", "scope", "scrolling", "selected", "shape", "target", "text", "type",
    "valign", "valuetype", "vlink",
];

/// What is different about some elements without being in the document.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Seen {
    pub target: Option<NodeId>,
    pub hover: Option<NodeId>,
    pub active: Option<NodeId>,
    pub focus: Option<NodeId>,
    pub visible: Option<NodeId>,
}

impl<'a> Matcher<'a> {
    pub fn new(doc: &'a Document, target: Option<NodeId>) -> Self {
        Self::with(doc, &Seen { target, ..Seen::default() })
    }
    pub fn with(doc: &'a Document, seen: &Seen) -> Self {
        let Seen { target, hover, active, focus, visible } = *seen;
        Self { doc, target, scope: None, hover, active, focus, visible, host: Cell::new(None), places: Default::default(), directions: RefCell::default() }
    }

    /// The same for a selector in a sheet of a shadow tree, with what that is in.
    pub(crate) fn matches_in(&self, s: &Selector, id: NodeId, host: Option<NodeId>) -> bool {
        self.host.set(host);
        let out = self.matches(s, id);
        self.host.set(None);
        out
    }
    pub fn matches(&self, s: &Selector, id: NodeId) -> bool {
        self.from(s, 0, id, None) == Found::Yes
    }
    fn any(&self, all: &[Selector], id: NodeId) -> bool {
        all.iter().any(|s| self.matches(s, id))
    }

    fn up(&self, id: NodeId) -> Option<NodeId> {
        // Nothing around the host is seen from inside its tree.
        if self.host.get() == Some(id) {
            return None;
        }
        let p = self.doc.parent(id)?;
        if self.doc.el(p).is_some() {
            return Some(p);
        }
        self.host.get().filter(|h| self.doc.shadow_of(*h) == Some(p))
    }
    fn before(&self, id: NodeId) -> Option<NodeId> {
        std::iter::successors(self.doc.prev(id), |&n| self.doc.prev(n)).find(|&n| self.doc.el(n).is_some())
    }
    fn after(&self, id: NodeId) -> Option<NodeId> {
        std::iter::successors(self.doc.next(id), |&n| self.doc.next(n)).find(|&n| self.doc.el(n).is_some())
    }

    /// Whether the selector from its part N on ends at ID. ANCHOR is what the first part hangs on, for `:has`.
    fn from(&self, s: &Selector, n: usize, id: NodeId, anchor: Option<(NodeId, Comb)>) -> Found {
        let (parts, _) = &s.parts[n];
        // From inside its tree a host is seen only by who asks for it as one.
        if self.host.get() == Some(id) && !parts.iter().any(|p| matches!(p, Part::Host(..))) || !self.all(parts, id) {
            return Found::No;
        }
        let comb = s.parts[n].1;
        if n + 1 == s.parts.len() {
            let Some((anchor, comb)) = anchor else { return Found::Yes };
            let holds = match comb {
                Comb::Below => self.doc.ancestors(id).any(|n| n == anchor),
                Comb::Child | Comb::Slot => self.up(id) == Some(anchor),
                Comb::Next => self.before(id) == Some(anchor),
                Comb::Later => std::iter::successors(self.before(id), |&n| self.before(n)).any(|n| n == anchor),
            };
            return if holds { Found::Yes } else { Found::No };
        }
        // `joined` of a part tells how it hangs on the part that stands before it in the text.
        let mut here = id;
        loop {
            let next = match comb {
                Comb::Below | Comb::Child => self.up(here),
                Comb::Next | Comb::Later => self.before(here),
                Comb::Slot => self.doc.slot_of(here),
            };
            let Some(next) = next else {
                return if comb == Comb::Below { Found::NoneAbove } else { Found::No };
            };
            here = next;
            match self.from(s, n + 1, here, anchor) {
                Found::Yes => return Found::Yes,
                Found::NoneAbove => return Found::NoneAbove,
                Found::No if matches!(comb, Comb::Child | Comb::Next | Comb::Slot) => return Found::No,
                Found::No => {}
            }
        }
    }

    fn all(&self, parts: &[Part], id: NodeId) -> bool {
        let Some(e) = self.doc.el(id) else { return false };
        // From inside, nothing of the host is seen but what the sheet asks of it as the host.
        if self.host.get() == Some(id) && !parts.iter().any(|p| matches!(p, Part::Host(..))) {
            return false;
        }
        parts.iter().all(|p| self.part(p, id, e))
    }

    fn part(&self, part: &Part, id: NodeId, e: &Element) -> bool {
        let html = e.ns == Ns::Html;
        match part {
            Part::Space(space) => match space {
                Space::Any => true,
                Space::Is(ns) => e.ns == *ns,
                Space::None => e.ns == Ns::Other(a::EMPTY),
                Space::Unknown => false,
            },
            Part::Tag(lower, name) => e.name == if html { *lower } else { *name },
            Part::Id(own) => e.attr(a::ID).is_some_and(|v| self.same_name(v, own)),
            Part::Class(own) => e.attr(a::CLASS).is_some_and(|v| v.split(breener_dom::is_space).any(|c| self.same_name(c, own))),
            Part::Attr { lower, name, op, value, fold } => {
                let name = if html { *lower } else { *name };
                let fold = fold.unwrap_or_else(|| html && FOLDED.contains(&name.as_str()));
                e.attrs.iter().filter(|at| at.name == name && at.ns != AttrNs::Xmlns).any(|at| holds(&at.value, *op, value, fold))
            }
            Part::Is(all, _) => self.any(all, id),
            Part::Not(all) => !self.any(all, id),
            Part::Has(all) => all.iter().any(|(comb, s)| self.has(*comb, s, id)),
            Part::Nth { a, b, last, of_type, of } => {
                let n = match of {
                    Some(of) => {
                        if !self.any(of, id) {
                            return false;
                        }
                        let step = |n: NodeId| if *last { self.after(n) } else { self.before(n) };
                        1 + std::iter::successors(step(id), |&n| step(n)).filter(|&n| self.any(of, n)).count() as i32
                    }
                    None => self.place(id, *last, *of_type),
                };
                let off = n - b;
                if *a == 0 { off == 0 } else { off % a == 0 && off / a >= 0 }
            }
            Part::Scope if self.scope.is_some() => self.scope == Some(id),
            Part::Root | Part::Scope => self.doc.parent(id) == Some(self.doc.root()),
            Part::Hover => self.is_in(self.hover, id),
            Part::Active => self.is_in(self.active, id),
            Part::Focus => self.focus == Some(id),
            Part::FocusVisible => self.visible == Some(id),
            Part::FocusWithin => self.is_in(self.focus, id),
            Part::Indeterminate => html && (e.state.as_ref().is_some_and(|s| s.indeterminate) || e.name == Atom::new("progress") && e.attr(a::VALUE).is_none()),
            Part::Empty => !self.doc.children(id).any(|n| match self.doc.kind(n) {
                Kind::Text(t) => !t.is_empty(),
                Kind::Element(_) => true,
                _ => false,
            }),
            Part::Link => is_link(e),
            Part::Target => self.target == Some(id),
            Part::TargetWithin => self.target.is_some_and(|t| t == id || self.doc.ancestors(t).any(|n| n == id)),
            Part::Checked => html && (e.name == a::INPUT && e.is_checked() || e.name == a::OPTION && e.attr(a::SELECTED).is_some()),
            Part::Disabled => can_be_disabled(e) && self.disabled(id, e),
            Part::Enabled => can_be_disabled(e) && !self.disabled(id, e),
            Part::Required => fillable(e) && e.attr(Atom::new("required")).is_some(),
            Part::Optional => fillable(e) && e.attr(Atom::new("required")).is_none(),
            Part::ReadWrite => self.writable(id, e),
            Part::ReadOnly => !self.writable(id, e),
            Part::PlaceholderShown => {
                let hint = e.attr(Atom::new("placeholder")).is_some();
                html && hint && (e.name == a::INPUT && e.attr(a::VALUE).is_none_or(str::is_empty) || e.name == a::TEXTAREA && self.doc.first(id).is_none())
            }
            Part::Defined => !html || !e.name.as_str().contains('-'),
            Part::Open => html && matches!(e.name, a::DETAILS | a::DIALOG) && e.attr(a::OPEN).is_some(),
            Part::Modal => e.state.as_ref().is_some_and(|s| s.modal),
            Part::PopoverOpen => e.state.as_ref().is_some_and(|s| s.popover),
            Part::Heading(levels) => {
                html && level(e.name).is_some_and(|l| levels.is_empty() || levels.contains(&l))
            }
            Part::Lang(wanted) => {
                let own = self.language(id);
                wanted.iter().any(|w| own.is_some_and(|own| in_range(own, w)))
            }
            Part::Dir(rtl) => self.is_rtl(id) == *rtl,
            Part::Host(all, above) => {
                let host = self.host.get();
                if host != Some(id) {
                    return false;
                }
                self.host.set(None);
                let fits = match all {
                    None => true,
                    Some(all) if *above => std::iter::successors(Some(id), |n| self.doc.parent(*n).map(|p| self.doc.shadow(p).map_or(p, |s| s.host))).any(|n| self.any(all, n)),
                    Some(all) => self.any(all, id),
                };
                self.host.set(host);
                fits
            }
            Part::Slotted(_) => false,
            Part::Never => false,
        }
    }

    /// Whether the element INNER is, or is in, the one with ID. What is in a shadow tree is in its host.
    fn is_in(&self, inner: Option<NodeId>, id: NodeId) -> bool {
        let mut at = inner.and_then(|n| self.doc.alive(n));
        while let Some(n) = at {
            if n == id {
                return true;
            }
            at = self.doc.parent(n).or_else(|| self.doc.shadow(n).map(|s| s.host));
        }
        false
    }
    fn same_name(&self, x: &str, y: &str) -> bool {
        if self.doc.quirks == Quirks::Yes { x.eq_ignore_ascii_case(y) } else { x == y }
    }

    fn has(&self, comb: Comb, s: &Selector, id: NodeId) -> bool {
        let found = |n: NodeId| self.from(s, 0, n, Some((id, comb))) == Found::Yes;
        match comb {
            Comb::Below | Comb::Child | Comb::Slot => self.doc.all(id).skip(1).any(found),
            Comb::Next | Comb::Later => {
                let single = s.parts.len() == 1;
                std::iter::successors(self.after(id), |&n| self.after(n)).take(if single && comb == Comb::Next { 1 } else { usize::MAX })
                    .any(|n| if single { found(n) } else { self.doc.all(n).any(found) })
            }
        }
    }

    /// The number of an element among its siblings, from 1 on. Each is counted once.
    fn place(&self, id: NodeId, last: bool, of_type: bool) -> i32 {
        let table = &self.places[usize::from(last) + 2 * usize::from(of_type)];
        if let Some(&n) = table.borrow().get(&id) {
            return n;
        }
        let name = |n: NodeId| self.doc.el(n).map(|e| (e.ns, e.name));
        let own = name(id);
        let mut steps = vec![id];
        let mut n = 0;
        let mut here = id;
        while let Some(next) = if last { self.after(here) } else { self.before(here) } {
            here = next;
            if of_type && name(here) != own {
                continue;
            }
            if let Some(&known) = table.borrow().get(&here) {
                n = known;
                break;
            }
            steps.push(here);
        }
        let mut table = table.borrow_mut();
        for id in steps.into_iter().rev() {
            n += 1;
            table.insert(id, n);
        }
        n
    }

    fn disabled(&self, id: NodeId, e: &Element) -> bool {
        e.attr(a::DISABLED).is_some()
            || e.name == a::OPTION && self.up(id).is_some_and(|p| self.doc.is(p, a::OPTGROUP) && self.doc.el(p).is_some_and(|p| p.attr(a::DISABLED).is_some()))
            || e.name != a::OPTION && self.doc.ancestors(id).any(|n| self.doc.is(n, a::FIELDSET) && self.doc.el(n).is_some_and(|e| e.attr(a::DISABLED).is_some()))
    }
    fn writable(&self, id: NodeId, e: &Element) -> bool {
        let free = || e.attr(Atom::new("readonly")).is_none() && !self.disabled(id, e);
        let text = || !matches!(&*e.attr(a::TYPE).unwrap_or("").to_ascii_lowercase(),
            "hidden" | "range" | "color" | "checkbox" | "radio" | "file" | "submit" | "image" | "reset" | "button");
        match e.ns == Ns::Html {
            true if e.name == a::INPUT => text() && free(),
            true if e.name == a::TEXTAREA => free(),
            true => std::iter::once(id).chain(self.doc.ancestors(id)).find_map(|n| self.doc.el(n)?.attr(Atom::new("contenteditable")))
                .is_some_and(|v| !v.eq_ignore_ascii_case("false")),
            false => false,
        }
    }

    /// The language that an element's text is in, as the nearest `lang` above it says.
    pub fn language(&self, id: NodeId) -> Option<&'a str> {
        std::iter::once(id).chain(self.doc.ancestors(id)).find_map(|n| self.doc.el(n)?.any_attr(a::LANG))
    }

    /// Whether an element's text runs from the right, by `dir` and by the first letter where `dir` is `auto`.
    pub fn is_rtl(&self, id: NodeId) -> bool {
        if let Some(&known) = self.directions.borrow().get(&id) {
            return known;
        }
        let mut steps = Vec::new();
        let mut here = Some(id);
        let mut found = false;
        while let Some(n) = here {
            if let Some(&known) = self.directions.borrow().get(&n) {
                found = known;
                break;
            }
            steps.push(n);
            if let Some(e) = self.doc.el(n) {
                let dir = e.attr(a::DIR).filter(|_| e.ns == Ns::Html).unwrap_or("");
                if dir.eq_ignore_ascii_case("ltr") || dir.eq_ignore_ascii_case("rtl") {
                    found = dir.eq_ignore_ascii_case("rtl");
                    break;
                }
                if dir.eq_ignore_ascii_case("auto") || e.is(a::BDI) {
                    if let Some(rtl) = self.first_strong(n) {
                        found = rtl;
                    }
                    break;
                }
            }
            here = self.up(n);
        }
        self.directions.borrow_mut().extend(steps.into_iter().map(|n| (n, found)));
        found
    }
    fn first_strong(&self, top: NodeId) -> Option<bool> {
        let mut here = Some(top);
        while let Some(n) = here {
            let skip = n != top && self.doc.el(n).is_some_and(|e| {
                e.ns == Ns::Html && (matches!(e.name, a::BDI | a::SCRIPT | a::STYLE | a::TEXTAREA) || e.attr(a::DIR).is_some())
            });
            if let Kind::Text(t) = self.doc.kind(n) {
                if let Some(rtl) = t.chars().find_map(strong) {
                    return Some(rtl);
                }
            }
            here = if skip { self.doc.beyond(n, top) } else { self.doc.following(n, top) };
        }
        None
    }
}

/// Whether a letter runs from the right, or None for what has no direction. By blocks, as Unicode sets them aside.
fn strong(c: char) -> Option<bool> {
    match c {
        '\u{200f}' => Some(true),
        '\u{200e}' => Some(false),
        '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}' => {
            c.is_alphabetic().then_some(true)
        }
        c => c.is_alphabetic().then_some(false),
    }
}

pub fn level(name: Atom) -> Option<i32> {
    [a::H1, a::H2, a::H3, a::H4, a::H5, a::H6].iter().position(|h| *h == name).map(|n| n as i32 + 1)
}
pub fn is_link(e: &Element) -> bool {
    match e.ns {
        Ns::Html => matches!(e.name, a::A | a::AREA) && e.attr(a::HREF).is_some(),
        Ns::Svg => e.name == a::A && e.any_attr(a::HREF).is_some(),
        Ns::MathMl | Ns::Other(_) => false,
    }
}
fn can_be_disabled(e: &Element) -> bool {
    e.ns == Ns::Html && matches!(e.name, a::BUTTON | a::INPUT | a::SELECT | a::TEXTAREA | a::OPTGROUP | a::OPTION | a::FIELDSET)
}
fn fillable(e: &Element) -> bool {
    e.ns == Ns::Html && matches!(e.name, a::INPUT | a::SELECT | a::TEXTAREA)
}

fn holds(own: &str, op: AttrOp, value: &str, fold: bool) -> bool {
    let same = |x: &str, y: &str| if fold { x.eq_ignore_ascii_case(y) } else { x == y };
    let (o, v) = (own.as_bytes(), value.as_bytes());
    let same_bytes = |x: &[u8], y: &[u8]| if fold { x.eq_ignore_ascii_case(y) } else { x == y };
    match op {
        AttrOp::Exists => true,
        AttrOp::Is => same(own, value),
        AttrOp::Word => !value.is_empty() && own.split(breener_dom::is_space).any(|w| same(w, value)),
        AttrOp::Dash => o.len() >= v.len() && same_bytes(&o[..v.len()], v) && matches!(o.get(v.len()), None | Some(b'-')),
        AttrOp::Starts => !v.is_empty() && o.len() >= v.len() && same_bytes(&o[..v.len()], v),
        AttrOp::Ends => !v.is_empty() && o.len() >= v.len() && same_bytes(&o[o.len() - v.len()..], v),
        AttrOp::Has => !v.is_empty() && o.windows(v.len()).any(|w| same_bytes(w, v)),
    }
}

/// The extended filtering of RFC 4647, section 3.3.2.
fn in_range(own: &str, range: &str) -> bool {
    if range.is_empty() || own.is_empty() {
        return range.is_empty() && own.is_empty();
    }
    let mut own = own.split('-');
    let mut range = range.split('-');
    let (first, want) = (own.next().unwrap_or(""), range.next().unwrap_or(""));
    if want != "*" && !want.eq_ignore_ascii_case(first) {
        return false;
    }
    for want in range.filter(|w| *w != "*") {
        loop {
            match own.next() {
                None => return false,
                Some(o) if o.eq_ignore_ascii_case(want) => break,
                Some(o) if o.len() == 1 => return false,
                Some(_) => {}
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::tokens;

    fn weight(s: &str) -> Option<(u32, u32, u32)> {
        let all = Reader::default().list(&tokens(s))?;
        let w = all[0].weight;
        Some((w >> 20, (w >> 10) & 0x3ff, w & 0x3ff))
    }

    #[test]
    fn weights_and_what_is_bad() {
        assert_eq!(weight("ul li.a#b"), Some((1, 1, 2)));
        assert_eq!(weight(":is(#a, b) > *|*"), Some((1, 0, 0)));
        assert_eq!(weight(":where(#a) p::before"), Some((0, 0, 2)));
        assert_eq!(weight(":nth-child(2n+1 of .a)"), Some((0, 2, 0)));
        for bad in ["", "a,", "a >", "> a", "a b::before c", ":nonsense", "a..b", "[a=]", "#1a", "::nonsense", "a|b"] {
            assert_eq!(weight(bad), None, "{bad}");
        }
    }

    #[test]
    fn steps_in_every_spelling() {
        for (text, is) in [("odd", (2, 1)), ("2n + 1", (2, 1)), ("-n+3", (-1, 3)), ("n", (1, 0)), ("+n-2", (1, -2)), ("3n-2", (3, -2)), ("5", (0, 5)), ("2n- 1", (2, -1))] {
            assert_eq!(steps(&tokens(text)), Some(is), "{text}");
        }
        // `2n 1` is taken too: a token does not say whether a number was written with its sign.
        for bad in ["n+", "+ n", "a", ""] {
            assert_eq!(steps(&tokens(bad)), None, "{bad}");
        }
    }
}
