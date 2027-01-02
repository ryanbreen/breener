//! Text into tags, text, and comments (section 13.2.5 of the HTML standard).
//!
//! The standard gives a machine with eighty states, one character at a time. This reads a token at a time and
//! gives the same tokens. Text can arrive in parts: a token whose end is not there yet is read again from its
//! start when more is. Parse errors change nothing in a tree, so nobody is told of them.

use crate::entities;
use breener_dom::Atom;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Data,
    Rcdata,
    Rawtext,
    Script,
    Plaintext,
    Cdata,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tag {
    pub name: Atom,
    pub attrs: Vec<(Box<str>, Box<str>)>,
    pub closed: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Token {
    Doctype { name: Option<String>, public: Option<String>, system: Option<String>, quirks: bool },
    Start(Tag),
    End(Tag),
    Comment(String),
    Instruction(String, String),
    Text(String),
    Eof,
}

/// The text ends before the token does, and more can come.
struct More;
type Step<T> = Result<T, More>;

pub struct Tokenizer {
    text: String,
    at: usize,
    whole: bool,
    pub state: State,
    /// The name of the last start tag, which alone ends RCDATA and the like.
    last: String,
    /// A carriage return ended the last part.
    cr: bool,
    /// Whether a script's text is inside `<!--`, and there inside another `<script>`.
    escape: Escape,
    /// The text behind each script that runs now, which comes after what these scripts write.
    behind: Vec<(String, bool, bool)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Escape {
    No,
    Once,
    Twice,
}

fn blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0c')
}

impl Tokenizer {
    pub fn new(state: State, last: &str) -> Self {
        Self { text: String::new(), at: 0, whole: false, state, last: last.into(), cr: false, escape: Escape::No, behind: Vec::new() }
    }
    /// A script begins. What it writes is fed from now on, up to `release`.
    pub fn hold(&mut self) {
        let rest = self.text.split_off(self.at);
        self.behind.push((rest, std::mem::take(&mut self.whole), std::mem::take(&mut self.cr)));
    }
    pub fn release(&mut self) {
        if let Some((rest, whole, cr)) = self.behind.pop() {
            self.text.push_str(&rest);
            (self.whole, self.cr) = (whole, cr);
        }
    }
    pub fn is_held(&self) -> bool {
        !self.behind.is_empty()
    }

    /// More text. Line ends become line feeds here.
    pub fn feed(&mut self, part: &str) {
        // What was read already goes, once it is most of what is kept.
        if self.at > 1 << 16 && self.at * 2 > self.text.len() {
            self.text.drain(..self.at);
            self.at = 0;
        }
        let part = if std::mem::take(&mut self.cr) { part.strip_prefix('\n').unwrap_or(part) } else { part };
        self.cr = part.ends_with('\r');
        let mut lines = part.split('\r');
        self.text.push_str(lines.next().unwrap_or(""));
        for line in lines {
            self.text.push('\n');
            self.text.push_str(line.strip_prefix('\n').unwrap_or(line));
        }
    }
    /// More text from the network, which goes behind all that scripts write now.
    pub fn feed_last(&mut self, part: &str) {
        if self.behind.is_empty() {
            return self.feed(part);
        }
        let mut other = Self::new(State::Data, "");
        (other.text, _, other.cr) = std::mem::take(&mut self.behind[0]);
        other.feed(part);
        self.behind[0] = (other.text, false, other.cr);
    }
    /// No more text comes.
    pub fn end(&mut self) {
        match self.behind.first_mut() {
            Some(last) => last.1 = true,
            None => self.whole = true,
        }
    }

    /// The next token, or None while its end is not there.
    pub fn next(&mut self, foreign: bool) -> Option<Token> {
        let (start, escape) = (self.at, self.escape);
        let token = self.token(foreign);
        if token.is_err() {
            (self.at, self.escape) = (start, escape);
        }
        token.ok()
    }

    fn peek(&self, ahead: usize) -> Step<Option<u8>> {
        match self.text.as_bytes().get(self.at + ahead) {
            Some(&b) => Ok(Some(b)),
            None if self.whole => Ok(None),
            None => Err(More),
        }
    }
    fn rest(&self) -> &[u8] {
        &self.text.as_bytes()[self.at..]
    }
    /// Whether this text comes next, in letters of any case. Unknown while only a part of it is there.
    fn comes(&self, word: &str) -> Step<bool> {
        for (n, want) in word.bytes().enumerate() {
            match self.peek(n)? {
                Some(b) if b.eq_ignore_ascii_case(&want) => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    fn token(&mut self, foreign: bool) -> Step<Token> {
        if self.peek(0)?.is_none() {
            return Ok(Token::Eof);
        }
        match self.state {
            State::Data => self.data(foreign),
            State::Rcdata => self.raw(true),
            State::Rawtext => self.raw(false),
            State::Script => self.script(),
            State::Plaintext => {
                let text = self.text[self.at..].replace('\0', "\u{fffd}");
                self.at = self.text.len();
                Ok(Token::Text(text))
            }
            State::Cdata => self.cdata(),
        }
    }

    fn data(&mut self, foreign: bool) -> Step<Token> {
        if self.peek(0)? == Some(b'<') {
            if let Some(token) = self.markup(foreign)? {
                return Ok(token);
            }
            if self.peek(0)?.is_none() {
                return Ok(Token::Eof);
            }
        }
        let mut out = String::new();
        loop {
            let rest = self.rest();
            let run = rest.iter().position(|b| matches!(b, b'<' | b'&')).unwrap_or(rest.len());
            out.push_str(&self.text[self.at..self.at + run]);
            self.at += run;
            match self.rest().first() {
                Some(b'&') => {
                    let mark = self.at;
                    match self.reference(false, &mut out) {
                        Ok(()) => {}
                        Err(More) if out.is_empty() => return Err(More),
                        Err(More) => {
                            self.at = mark;
                            break;
                        }
                    }
                }
                // A `<` that starts nothing is text. What it starts is found when it is the first one.
                Some(_) if out.is_empty() => {
                    out.push('<');
                    self.at += 1;
                }
                _ => break,
            }
        }
        Ok(Token::Text(out))
    }

    /// What a `<` starts, or None if it is text. After `</>` the text goes on behind it.
    fn markup(&mut self, foreign: bool) -> Step<Option<Token>> {
        loop {
            match self.peek(1)? {
                Some(b'a'..=b'z' | b'A'..=b'Z') => {
                    self.at += 1;
                    return self.tag(false).map(Some);
                }
                Some(b'/') => match self.peek(2)? {
                    Some(b'a'..=b'z' | b'A'..=b'Z') => {
                        self.at += 2;
                        return self.tag(true).map(Some);
                    }
                    Some(b'>') => {
                        self.at += 3;
                        if self.peek(0)? != Some(b'<') {
                            return if self.peek(0)?.is_none() { Ok(None) } else { self.data(foreign).map(Some) };
                        }
                    }
                    None => {
                        self.at += 2;
                        return Ok(Some(Token::Text("</".into())));
                    }
                    _ => {
                        self.at += 2;
                        return self.bogus(String::new()).map(Some);
                    }
                },
                Some(b'!') => {
                    self.at += 2;
                    if self.comes("--")? {
                        self.at += 2;
                        return self.comment().map(Some);
                    }
                    if self.comes("doctype")? {
                        self.at += 7;
                        return self.doctype().map(Some);
                    }
                    if foreign && self.comes("[CDATA[")? && self.rest().starts_with(b"[CDATA[") {
                        self.at += 7;
                        return self.cdata().map(Some);
                    }
                    return self.bogus(String::new()).map(Some);
                }
                Some(b'?') => {
                    self.at += 2;
                    return self.instruction().map(Some);
                }
                _ => return Ok(None),
            }
        }
    }

    fn take(&mut self, end: impl Fn(u8) -> bool) -> Step<String> {
        let rest = self.rest();
        let run = match rest.iter().position(|&b| end(b)) {
            Some(run) => run,
            None if self.whole => rest.len(),
            None => return Err(More),
        };
        let text = self.text[self.at..self.at + run].replace('\0', "\u{fffd}");
        self.at += run;
        Ok(text)
    }
    fn skip_blanks(&mut self) -> Step<()> {
        while self.peek(0)?.is_some_and(blank) {
            self.at += 1;
        }
        Ok(())
    }

    fn tag(&mut self, end: bool) -> Step<Token> {
        let name = self.take(|b| blank(b) || b == b'/' || b == b'>')?.to_ascii_lowercase();
        let mut tag = Tag { name: Atom::new(""), attrs: Vec::new(), closed: false };
        loop {
            self.skip_blanks()?;
            match self.peek(0)? {
                None => return Ok(Token::Eof),
                Some(b'>') => {
                    self.at += 1;
                    break;
                }
                Some(b'/') => {
                    self.at += 1;
                    if self.peek(0)? == Some(b'>') {
                        self.at += 1;
                        tag.closed = true;
                        break;
                    }
                }
                _ => {
                    let (name, value) = self.attribute()?;
                    if !tag.attrs.iter().any(|(own, _)| **own == *name) {
                        tag.attrs.push((name.into(), value.into()));
                    }
                }
            }
        }
        tag.name = Atom::new(&name);
        if end {
            return Ok(Token::End(tag));
        }
        self.last = name;
        Ok(Token::Start(tag))
    }

    fn attribute(&mut self) -> Step<(String, String)> {
        // An `=` can only be the first character of a name.
        let first = self.peek(0)? == Some(b'=');
        self.at += usize::from(first);
        let mut name = self.take(|b| blank(b) || matches!(b, b'/' | b'>' | b'='))?.to_ascii_lowercase();
        if first {
            name.insert(0, '=');
        }
        self.skip_blanks()?;
        if self.peek(0)? != Some(b'=') {
            return Ok((name, String::new()));
        }
        self.at += 1;
        self.skip_blanks()?;
        let quote = match self.peek(0)? {
            Some(b @ (b'"' | b'\'')) => {
                self.at += 1;
                Some(b)
            }
            Some(b'>') => return Ok((name, String::new())),
            _ => None,
        };
        let mut value = String::new();
        loop {
            value += &match quote {
                Some(q) => self.take(|b| b == q || b == b'&')?,
                None => self.take(|b| blank(b) || b == b'>' || b == b'&')?,
            };
            match self.peek(0)? {
                Some(b'&') => self.reference(true, &mut value)?,
                Some(_) => break,
                // The tag has no end, so nobody sees it.
                None => return Ok((name, value)),
            }
        }
        self.at += usize::from(quote.is_some());
        Ok((name, value))
    }

    /// The text of a character reference, whose `&` comes next.
    fn reference(&mut self, attribute: bool, out: &mut String) -> Step<()> {
        self.at += 1;
        match self.peek(0)? {
            Some(b'#') => {
                let hex = matches!(self.peek(1)?, Some(b'x' | b'X'));
                let digits = self.at + 1 + usize::from(hex);
                let (mut end, mut number) = (digits, 0u32);
                while let Some(digit) = self.peek(end - self.at)?.and_then(|b| (b as char).to_digit(if hex { 16 } else { 10 })) {
                    number = number.saturating_mul(if hex { 16 } else { 10 }).saturating_add(digit).min(0x11_0000);
                    end += 1;
                }
                if end == digits {
                    out.push('&');
                    return Ok(());
                }
                self.at = end + usize::from(self.peek(end - self.at)? == Some(b';'));
                out.push(entities::number(number));
            }
            Some(b) if b.is_ascii_alphanumeric() => {
                let mut run = 0;
                while run < entities::LONGEST && self.peek(run)?.is_some_and(|b| b.is_ascii_alphanumeric()) {
                    run += 1;
                }
                let semicolon = usize::from(self.peek(run)? == Some(b';'));
                let Some((length, text)) = entities::find(&self.text[self.at..self.at + run + semicolon]) else {
                    out.push('&');
                    return Ok(());
                };
                let closed = self.rest()[length - 1] == b';';
                if attribute && !closed && self.peek(length)?.is_some_and(|b| b == b'=' || b.is_ascii_alphanumeric()) {
                    out.push('&');
                    return Ok(());
                }
                self.at += length;
                out.push_str(text);
            }
            _ => out.push('&'),
        }
        Ok(())
    }

    fn comment(&mut self) -> Step<Token> {
        for early in [">", "->"] {
            if self.comes(early)? {
                self.at += early.len();
                return Ok(Token::Comment(String::new()));
            }
        }
        let text = &self.text[self.at..];
        let bytes = text.as_bytes();
        let mut from = 0;
        let (end, length) = loop {
            match bytes[from..].iter().position(|&b| b == b'-') {
                Some(n) => {
                    from += n;
                    if bytes[from..].starts_with(b"-->") {
                        break (from, 3);
                    }
                    if bytes[from..].starts_with(b"--!>") {
                        break (from, 4);
                    }
                    from += 1;
                }
                None if self.whole => {
                    let end = ["--!", "--", "-"].iter().find(|tail| text.ends_with(**tail)).map_or(0, |tail| tail.len());
                    break (text.len() - end, end);
                }
                None => return Err(More),
            }
        };
        let text = text[..end].replace('\0', "\u{fffd}");
        self.at += end + length;
        Ok(Token::Comment(text))
    }

    fn bogus(&mut self, mut before: String) -> Step<Token> {
        before += &self.take(|b| b == b'>')?;
        self.at = (self.at + 1).min(self.text.len());
        Ok(Token::Comment(before))
    }

    fn instruction(&mut self) -> Step<Token> {
        let start = self.at;
        let target = self.take(|b| blank(b) || b == b'?' || b == b'>')?;
        let word = target.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && !target.starts_with(|c: char| c.is_ascii_digit() || c == '-');
        if self.peek(0)?.is_none() && word {
            return Ok(Token::Eof);
        }
        let good = word && !target.is_empty() && !target.eq_ignore_ascii_case("xml") && !target.eq_ignore_ascii_case("xml-stylesheet");
        if !good {
            self.at = start;
            return self.bogus("?".into());
        }
        self.skip_blanks()?;
        let mut data = self.take(|b| b == b'>')?;
        if self.peek(0)?.is_none() {
            return Ok(Token::Eof);
        }
        self.at += 1;
        if data.ends_with('?') {
            data.pop();
        }
        Ok(Token::Instruction(target, data))
    }

    fn doctype(&mut self) -> Step<Token> {
        let (mut name, mut public, mut system, mut quirks) = (None, None, None, false);
        self.skip_blanks()?;
        match self.peek(0)? {
            None | Some(b'>') => quirks = true,
            _ => name = Some(self.take(|b| blank(b) || b == b'>')?.to_ascii_lowercase()),
        }
        self.skip_blanks()?;
        let is_public = self.comes("public")?;
        if is_public || self.comes("system")? {
            self.at += 6;
            for (n, field) in if is_public { vec![&mut public, &mut system] } else { vec![&mut system] }.into_iter().enumerate() {
                self.skip_blanks()?;
                match self.peek(0)? {
                    Some(quote @ (b'"' | b'\'')) => {
                        self.at += 1;
                        *field = Some(self.take(|b| b == quote || b == b'>')?);
                        if self.peek(0)? == Some(quote) {
                            self.at += 1;
                        } else {
                            quirks = true;
                            break;
                        }
                    }
                    // A public name can stand alone.
                    Some(b'>') if n == 1 => break,
                    _ => {
                        quirks = true;
                        break;
                    }
                }
            }
            if is_public && public.is_none() {
                quirks = true;
            }
        } else if !matches!(self.peek(0)?, Some(b'>')) {
            quirks = true;
        }
        // Other text behind the names is dropped, and a file that ends in it is as good as one that does not.
        self.skip_blanks()?;
        quirks |= self.peek(0)?.is_none();
        self.take(|b| b == b'>')?;
        self.at = (self.at + 1).min(self.text.len());
        Ok(Token::Doctype { name, public, system, quirks })
    }

    fn cdata(&mut self) -> Step<Token> {
        let text = &self.text[self.at..];
        let (end, length) = match text.find("]]>") {
            Some(end) => (end, 3),
            None if self.whole => (text.len(), 0),
            None => return Err(More),
        };
        let text = text[..end].to_owned();
        self.at += end + length;
        self.state = State::Data;
        Ok(Token::Text(text))
    }

    /// Whether the element that the text is in ends at AHEAD.
    fn closes(&self, ahead: usize, name: &str) -> Step<bool> {
        for (n, want) in name.bytes().enumerate() {
            match self.peek(ahead + 2 + n)? {
                Some(b) if b.eq_ignore_ascii_case(&want) => {}
                _ => return Ok(false),
            }
        }
        Ok(self.peek(ahead + 2 + name.len())?.is_some_and(|b| blank(b) || b == b'/' || b == b'>'))
    }

    fn raw(&mut self, references: bool) -> Step<Token> {
        let mut out = String::new();
        loop {
            let rest = self.rest();
            let run = rest.iter().position(|&b| b == b'<' || references && b == b'&').unwrap_or(rest.len());
            out += &self.text[self.at..self.at + run].replace('\0', "\u{fffd}");
            self.at += run;
            let mark = self.at;
            let step = (|| match self.peek(0)? {
                None => Ok(true),
                Some(b'&') => self.reference(false, &mut out).map(|()| false),
                _ => {
                    if self.peek(1)? == Some(b'/') && !self.last.is_empty() && self.closes(0, &self.last)? {
                        return Ok(true);
                    }
                    out.push('<');
                    self.at += 1;
                    Ok(false)
                }
            })();
            match step {
                Ok(false) => {}
                Ok(true) => break,
                Err(More) => {
                    self.at = mark;
                    if out.is_empty() {
                        return Err(More);
                    }
                    return Ok(Token::Text(out));
                }
            }
        }
        if !out.is_empty() {
            return Ok(Token::Text(out));
        }
        self.close()
    }

    /// The end tag that comes next, after which the text is as anywhere.
    fn close(&mut self) -> Step<Token> {
        if self.peek(0)?.is_none() {
            return Ok(Token::Eof);
        }
        self.at += 2;
        let token = self.tag(true)?;
        self.state = State::Data;
        self.escape = Escape::No;
        Ok(token)
    }

    fn script(&mut self) -> Step<Token> {
        let start = self.at;
        let mut at = 0;
        let mut escape = self.escape;
        let end = loop {
            let rest = &self.text.as_bytes()[start + at..];
            let Some(run) = rest.iter().position(|&b| b == b'<' || b == b'-' && escape != Escape::No) else {
                at += rest.len();
                break at;
            };
            at += run;
            let step = (|| -> Step<Option<usize>> {
                if self.peek(at)? == Some(b'-') {
                    let mut dashes = 1;
                    while self.peek(at + dashes)? == Some(b'-') {
                        dashes += 1;
                    }
                    if dashes >= 2 && self.peek(at + dashes)? == Some(b'>') {
                        escape = Escape::No;
                        return Ok(Some(dashes + 1));
                    }
                    return Ok(Some(dashes));
                }
                match (escape, self.peek(at + 1)?) {
                    (Escape::No, Some(b'!')) if self.peek(at + 2)? == Some(b'-') && self.peek(at + 3)? == Some(b'-') => {
                        // The two dashes can also be those of its end.
                        escape = Escape::Once;
                        Ok(Some(2))
                    }
                    (Escape::No | Escape::Once, Some(b'/')) if !self.last.is_empty() && self.closes(at, &self.last)? => Ok(None),
                    (Escape::Once, Some(_)) => {
                        // `<script` is `</script` without the slash.
                        for (n, want) in b"script".iter().enumerate() {
                            if !self.peek(at + 1 + n)?.is_some_and(|b| b.eq_ignore_ascii_case(want)) {
                                return Ok(Some(1));
                            }
                        }
                        if self.peek(at + 7)?.is_some_and(|b| blank(b) || b == b'/' || b == b'>') {
                            escape = Escape::Twice;
                        }
                        Ok(Some(7))
                    }
                    (Escape::Twice, Some(b'/')) if self.closes(at, "script")? => {
                        escape = Escape::Once;
                        Ok(Some(8))
                    }
                    _ => Ok(Some(1)),
                }
            })();
            match step {
                Ok(Some(n)) => at += n,
                Ok(None) => break at,
                Err(More) if at == 0 => return Err(More),
                Err(More) => break at,
            }
        };
        self.escape = escape;
        if end > 0 {
            let text = self.text[start..start + end].replace('\0', "\u{fffd}");
            self.at = start + end;
            return Ok(Token::Text(text));
        }
        self.close()
    }
}
