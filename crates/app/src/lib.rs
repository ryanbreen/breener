//! The parts of Breener outside of its pages. They are a library so that the tests draw with them too.
#![forbid(unsafe_code)]

pub mod browser;
pub mod child;
pub mod draw;
mod icons;
pub mod picture;
pub mod remote;
pub mod script;
pub mod window;
mod words;
