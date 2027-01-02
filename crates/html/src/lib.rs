//! HTML into a document, after the WHATWG standard. Text can come in parts, and the tree is there to look at
//! while it grows.

mod builder;
mod encode;
pub mod encoding;
mod entities;
pub mod xml;
pub mod tokenizer;

use breener_dom::{Atom, Attr, Document, Ns, Quirks};
use builder::Builder;
use tokenizer::{State, Token, Tokenizer};

pub struct Parser {
    tokens: Tokenizer,
    builder: Builder,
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
    /// For what a person changes in it while the rest is still on its way.
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.builder.doc
    }
    /// No more text comes.
    pub fn end(mut self) -> Document {
        self.tokens.end();
        self.run();
        self.builder.doc
    }
    fn run(&mut self) {
        while let Some(token) = self.tokens.next(self.builder.foreign()) {
            let last = token == Token::Eof;
            self.builder.token(token);
            if let Some(state) = self.builder.state.take() {
                self.tokens.state = state;
            }
            if last {
                break;
            }
        }
    }
}

/// The document of a whole text.
pub fn parse(text: &str) -> Document {
    let mut parser = Parser::new(false);
    parser.feed(text);
    parser.end()
}
