//! HTML into a document, after the WHATWG standard. Text can come in parts, and the tree is there to look at
//! while it grows.

mod builder;
pub mod encoding;
mod entities;
pub mod xml;
pub mod tokenizer;

use breener_dom::{Atom, Attr, Document, NodeId, Ns, Quirks};
use builder::Builder;
use tokenizer::{State, Token, Tokenizer};

pub struct Parser {
    tokens: Tokenizer,
    builder: Builder,
}

/// Why a parser came to rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// It wants more text.
    More,
    /// This script is whole. It may run before anything else is read.
    Script(NodeId),
    End,
}

impl Parser {
    /// SCRIPTING says whether scripts run, which decides what `noscript` is.
    pub fn new(scripting: bool) -> Self {
        Self { tokens: Tokenizer::new(State::Data, ""), builder: Builder::new(scripting) }
    }
    /// A parser for what is inside an element.
    pub fn fragment(ns: Ns, name: Atom, attrs: Vec<Attr>, quirks: Quirks, scripting: bool) -> Self {
        let state = Builder::first_state(ns, name, scripting);
        Self { tokens: Tokenizer::new(state, ""), builder: Builder::fragment(ns, name, attrs, quirks, scripting) }
    }
    pub fn feed(&mut self, text: &str) {
        self.tokens.feed(text);
        self.run();
    }
    /// The document as far as it is there.
    pub fn document(&self) -> &Document {
        &self.builder.doc
    }
    /// The same, for somebody who keeps it while the parser does nothing.
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.builder.doc
    }
    /// Text from the network. `go` reads it.
    pub fn add(&mut self, text: &str) {
        self.tokens.feed_last(text);
    }
    pub fn add_end(&mut self) {
        self.tokens.end();
    }
    /// Read up to the end of the next script or of the text.
    pub fn go(&mut self) -> Stop {
        loop {
            match self.step() {
                Some(false) => match self.builder.script.take() {
                    Some(script) => return Stop::Script(script),
                    None => continue,
                },
                Some(true) => return Stop::End,
                None => return Stop::More,
            }
        }
    }
    /// A script begins: what is fed from now on comes before the rest. `release` is its end.
    pub fn hold(&mut self) {
        self.tokens.hold();
    }
    pub fn write(&mut self, text: &str) {
        self.tokens.feed(text);
    }
    pub fn release(&mut self) {
        self.tokens.release();
    }
    pub fn is_held(&self) -> bool {
        self.tokens.is_held()
    }
    /// No more text comes.
    pub fn end(mut self) -> Document {
        self.tokens.end();
        self.run();
        self.builder.doc
    }
    fn run(&mut self) {
        while self.step() == Some(false) {}
    }
    /// One token. Whether it was the last one, or None when there is none.
    fn step(&mut self) -> Option<bool> {
        let token = self.tokens.next(self.builder.foreign())?;
        let last = token == Token::Eof;
        self.builder.token(token);
        if let Some(state) = self.builder.state.take() {
            self.tokens.state = state;
        }
        Some(last)
    }
}

/// What a text is inside of an element, as the children of an element in a document of their own.
pub fn fragment(text: &str, ns: Ns, name: Atom, attrs: Vec<Attr>, quirks: Quirks, scripting: bool, declares: bool) -> (Document, NodeId) {
    let mut parser = Parser::fragment(ns, name, attrs, quirks, scripting);
    parser.builder.declares = declares;
    parser.feed(text);
    let doc = parser.end();
    let top = doc.html().unwrap_or_else(|| doc.root());
    (doc, top)
}

/// The document of a whole text.
pub fn parse(text: &str) -> Document {
    let mut parser = Parser::new(false);
    parser.feed(text);
    parser.end()
}
