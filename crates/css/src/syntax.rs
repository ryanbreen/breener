//! Style sheets into tokens (section 4 of CSS Syntax 3).

use std::rc::Rc;

#[derive(Clone, PartialEq, Debug)]
pub enum Token {
    /// A name as it is written. The names of CSS itself are compared without regard to case.
    Ident(Rc<str>),
    /// A name and its `(`, in small letters.
    Function(Rc<str>),
    At(Rc<str>),
    /// A name behind `#`, and whether it can be an ID.
    Hash(Rc<str>, bool),
    Str(Rc<str>),
    Url(Rc<str>),
    /// A string or an address that is broken. Nothing takes one.
    Bad,
    Delim(char),
    /// A number, and whether it was written without a dot and an exponent.
    Number(f32, bool),
    Percent(f32),
    /// A number with its unit in small letters.
    Dim(f32, Rc<str>),
    Space,
    Cdo,
    Cdc,
    Colon,
    Semicolon,
    Comma,
    /// `(`, `[`, or `{`.
    Open(char),
    Close(char),
}

/// Values as text again, for those who read them in another way.
pub fn spell(t: &[Token]) -> String {
    let mut out = String::new();
    for t in t {
        match t {
            Token::Ident(w) => out.push_str(w),
            Token::Function(w) => { out.push_str(w); out.push('(') }
            Token::Hash(w, _) => { out.push('#'); out.push_str(w) }
            Token::Url(w) => { out.push_str("url("); out.push_str(w); out.push(')') }
            Token::Number(n, _) => out.push_str(&n.to_string()),
            Token::Percent(n) => { out.push_str(&n.to_string()); out.push('%') }
            Token::Dim(n, unit) => { out.push_str(&n.to_string()); out.push_str(unit) }
            Token::Space => out.push(' '),
            Token::Comma => out.push(','),
            Token::Delim(c) | Token::Open(c) | Token::Close(c) => out.push(*c),
            _ => {}
        }
    }
    out
}

impl Token {
    /// What closes this, if it opens something.
    pub fn closer(&self) -> Option<char> {
        match self {
            Self::Open('(') | Self::Function(_) => Some(')'),
            Self::Open('[') => Some(']'),
            Self::Open(_) => Some('}'),
            _ => None,
        }
    }
    pub fn is_ident(&self, name: &str) -> bool {
        matches!(self, Self::Ident(own) if own.eq_ignore_ascii_case(name))
    }
}

struct Scanner<'a> {
    text: &'a str,
    at: usize,
}

fn starts_name(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c >= '\u{80}'
}
fn in_name(c: char) -> bool {
    starts_name(c) || c.is_ascii_digit() || c == '-'
}
fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// The tokens of a sheet or of a part of one.
/// The tokens of a text, and where in it each one begins. The text has no carriage returns.
pub(crate) fn tokens_at(text: &str) -> (Vec<Token>, Vec<usize>) {
    let mut scanner = Scanner { text, at: 0 };
    let (mut out, mut places) = (vec![], vec![]);
    loop {
        places.push(scanner.at);
        match scanner.token() {
            Some(t) => out.push(t),
            None => return (out, places),
        }
    }
}
pub fn tokens(text: &str) -> Vec<Token> {
    let clean;
    let text = if text.contains(['\r', '\x0c', '\0']) {
        clean = text.replace("\r\n", "\n").replace(['\r', '\x0c'], "\n").replace('\0', "\u{fffd}");
        &clean
    } else {
        text
    };
    let mut scanner = Scanner { text, at: 0 };
    let mut out = Vec::with_capacity(text.len() / 4);
    while let Some(token) = scanner.token() {
        out.push(token);
    }
    out
}

impl Scanner<'_> {
    fn peek(&self, n: usize) -> Option<char> {
        self.text[self.at..].chars().nth(n)
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.text[self.at..].chars().next()?;
        self.at += c.len_utf8();
        Some(c)
    }
    fn take(&mut self, c: char) -> bool {
        let found = self.peek(0) == Some(c);
        self.at += if found { c.len_utf8() } else { 0 };
        found
    }

    fn escape_at(&self, n: usize) -> bool {
        self.peek(n) == Some('\\') && self.peek(n + 1) != Some('\n') && self.peek(n + 1).is_some()
    }
    fn name_at(&self, n: usize) -> bool {
        match self.peek(n) {
            Some('-') => self.peek(n + 1).is_some_and(|c| starts_name(c) || c == '-') || self.escape_at(n + 1),
            Some(c) if starts_name(c) => true,
            _ => self.escape_at(n),
        }
    }
    fn number_at(&self, n: usize) -> bool {
        let n = n + usize::from(matches!(self.peek(n), Some('+' | '-')));
        let n = n + usize::from(self.peek(n) == Some('.'));
        self.peek(n).is_some_and(|c| c.is_ascii_digit())
    }

    /// The character of an escape, whose backslash is read.
    fn escape(&mut self) -> char {
        let Some(first) = self.bump() else { return '\u{fffd}' };
        let Some(mut code) = first.to_digit(16) else { return first };
        for _ in 0..5 {
            let Some(digit) = self.peek(0).and_then(|c| c.to_digit(16)) else { break };
            code = code * 16 + digit;
            self.at += 1;
        }
        if self.peek(0).is_some_and(blank) {
            self.at += 1;
        }
        char::from_u32(code).filter(|&c| c != '\0').unwrap_or('\u{fffd}')
    }
    fn name(&mut self) -> String {
        let rest = &self.text[self.at..];
        let plain = rest.find(|c| !in_name(c)).unwrap_or(rest.len());
        let mut name = rest[..plain].to_owned();
        self.at += plain;
        loop {
            match self.peek(0) {
                Some(c) if in_name(c) => {
                    name.push(c);
                    self.at += c.len_utf8();
                }
                Some('\\') if self.escape_at(0) => {
                    self.at += 1;
                    name.push(self.escape());
                }
                _ => return name,
            }
        }
    }

    fn string(&mut self, quote: char) -> Token {
        let mut out = String::new();
        loop {
            match self.peek(0) {
                None => break,
                Some('\n') => return Token::Bad,
                Some('\\') => {
                    self.at += 1;
                    match self.peek(0) {
                        None => {}
                        Some('\n') => self.at += 1,
                        _ => out.push(self.escape()),
                    }
                }
                Some(c) => {
                    self.at += c.len_utf8();
                    if c == quote {
                        break;
                    }
                    out.push(c);
                }
            }
        }
        Token::Str(out.into())
    }

    fn number(&mut self) -> Token {
        let start = self.at;
        let bytes = self.text.as_bytes();
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        self.at = digits(self.at + usize::from(matches!(bytes[self.at], b'+' | b'-')));
        let mut whole = true;
        if bytes.get(self.at) == Some(&b'.') && bytes.get(self.at + 1).is_some_and(u8::is_ascii_digit) {
            whole = false;
            self.at = digits(self.at + 1);
        }
        if matches!(bytes.get(self.at), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(self.at + 1), Some(b'+' | b'-')));
            if bytes.get(self.at + 1 + sign).is_some_and(u8::is_ascii_digit) {
                whole = false;
                self.at = digits(self.at + 1 + sign);
            }
        }
        let value: f32 = self.text[start..self.at].parse().unwrap_or(0.0);
        // A number too large to be one is the largest there is, so that sums with it stay numbers.
        let value = if value.is_finite() { value } else { f32::MAX.copysign(value) };
        if self.name_at(0) {
            let unit = self.name().to_ascii_lowercase();
            return Token::Dim(value, unit.into());
        }
        if self.take('%') { Token::Percent(value) } else { Token::Number(value, whole) }
    }

    fn url(&mut self) -> Token {
        let mut out = String::new();
        loop {
            match self.bump() {
                None | Some(')') => return Token::Url(out.into()),
                Some(c) if blank(c) => {
                    while self.peek(0).is_some_and(blank) {
                        self.at += 1;
                    }
                    if out.is_empty() && self.peek(0).is_some_and(|c| c != ')') {
                        continue;
                    }
                    if self.peek(0).is_none() || self.take(')') {
                        return Token::Url(out.into());
                    }
                    break;
                }
                Some('\\') if self.peek(0).is_some_and(|c| c != '\n') => out.push(self.escape()),
                Some('"' | '\'' | '(' | '\\' | '\x01'..='\x08' | '\x0b' | '\x0e'..='\x1f' | '\x7f') => break,
                Some(c) => out.push(c),
            }
        }
        // The rest of a broken address, up to its end.
        while let Some(c) = self.bump() {
            match c {
                ')' => break,
                '\\' if self.peek(0).is_some_and(|c| c != '\n') => {
                    self.escape();
                }
                _ => {}
            }
        }
        Token::Bad
    }

    fn token(&mut self) -> Option<Token> {
        while self.text[self.at..].starts_with("/*") {
            self.at = self.text[self.at + 2..].find("*/").map_or(self.text.len(), |n| self.at + 2 + n + 2);
        }
        let c = self.peek(0)?;
        if blank(c) {
            while self.peek(0).is_some_and(blank) {
                self.at += 1;
            }
            return Some(Token::Space);
        }
        if self.name_at(0) && !(c == '-' && self.text[self.at..].starts_with("-->")) {
            let name = self.name();
            if !self.take('(') {
                return Some(Token::Ident(name.into()));
            }
            let lower = name.to_ascii_lowercase();
            if lower == "url" {
                let rest = self.text[self.at..].trim_start_matches(blank);
                if !rest.starts_with(['"', '\'']) {
                    return Some(self.url());
                }
            }
            return Some(Token::Function(lower.into()));
        }
        if self.number_at(0) {
            return Some(self.number());
        }
        if self.text[self.at..].starts_with("-->") {
            self.at += 3;
            return Some(Token::Cdc);
        }
        if self.text[self.at..].starts_with("<!--") {
            self.at += 4;
            return Some(Token::Cdo);
        }
        self.at += c.len_utf8();
        Some(match c {
            '"' | '\'' => self.string(c),
            '#' if self.peek(0).is_some_and(in_name) || self.escape_at(0) => {
                let id = self.name_at(0);
                Token::Hash(self.name().into(), id)
            }
            '@' if self.name_at(0) => Token::At(self.name().to_ascii_lowercase().into()),
            ':' => Token::Colon,
            ';' => Token::Semicolon,
            ',' => Token::Comma,
            '(' | '[' | '{' => Token::Open(c),
            ')' | ']' | '}' => Token::Close(c),
            c => Token::Delim(c),
        })
    }
}

/// Where the block that starts at AT ends: the place behind its last token.
pub fn past_block(t: &[Token], at: usize) -> usize {
    let mut open: Vec<char> = Vec::new();
    for (n, token) in t.iter().enumerate().skip(at) {
        if let Some(closer) = token.closer() {
            open.push(closer);
        } else if let Token::Close(c) = token {
            if open.last() == Some(c) {
                open.pop();
            }
        }
        if open.is_empty() {
            return n + 1;
        }
    }
    t.len()
}

/// The same tokens without blanks at either end.
pub fn trim(mut t: &[Token]) -> &[Token] {
    while let [Token::Space, rest @ ..] = t {
        t = rest;
    }
    while let [rest @ .., Token::Space] = t {
        t = rest;
    }
    t
}

/// The parts between commas that are in no block.
pub fn commas(t: &[Token]) -> Vec<&[Token]> {
    split(t, |t| *t == Token::Comma)
}
/// The parts between tokens that are in no block.
pub fn split(t: &[Token], at: impl Fn(&Token) -> bool) -> Vec<&[Token]> {
    let (mut out, mut start, mut n) = (Vec::new(), 0, 0);
    while n < t.len() {
        if at(&t[n]) {
            out.push(trim(&t[start..n]));
            start = n + 1;
            n += 1;
        } else {
            n = past_block(t, n);
        }
    }
    out.push(trim(&t[start..]));
    out
}
/// The values between blanks: each is one token, or a function with all that is in it.
pub fn words(t: &[Token]) -> Vec<&[Token]> {
    let (mut out, mut n) = (Vec::new(), 0);
    while n < t.len() {
        let end = past_block(t, n);
        if t[n] != Token::Space {
            out.push(&t[n..end]);
        }
        n = end;
    }
    out
}
/// The name of a function and its arguments, if the value is one.
pub fn function(t: &[Token]) -> Option<(&str, &[Token])> {
    let (Token::Function(name), rest) = t.split_first()? else { return None };
    let inside = if rest.last() == Some(&Token::Close(')')) && past_block(t, 0) == t.len() { &rest[..rest.len() - 1] } else { rest };
    Some((name, trim(inside)))
}

/// Tokens as text again, for the value of a custom property and for messages.
pub fn write(t: &[Token]) -> String {
    let mut out = String::new();
    for token in t {
        match token {
            Token::Ident(s) => out += s,
            Token::Function(s) => out += &format!("{s}("),
            Token::At(s) => out += &format!("@{s}"),
            Token::Hash(s, _) => out += &format!("#{s}"),
            Token::Str(s) => out += &format!("{s:?}"),
            Token::Url(s) => out += &format!("url({s:?})"),
            Token::Bad => {}
            Token::Delim(c) | Token::Open(c) | Token::Close(c) => out.push(*c),
            Token::Number(n, _) => out += &n.to_string(),
            Token::Percent(n) => out += &format!("{n}%"),
            Token::Dim(n, unit) => out += &format!("{n}{unit}"),
            Token::Space => out.push(' '),
            Token::Cdo => out += "<!--",
            Token::Cdc => out += "-->",
            Token::Colon => out.push(':'),
            Token::Semicolon => out.push(';'),
            Token::Comma => out.push(','),
        }
    }
    out
}
