//! The scripts of a page. The engine is bu-js; this gives it the document, and runs what the page says when it says so.
//!
//! An object of the engine has only the number of a node. The glue between the two (`glue`) is made from the standards'
//! own descriptions of their interfaces by `scripts/idl.py`, and calls the functions of `api`.

#![recursion_limit = "256"]

pub mod api;
pub mod bind;
mod clock;
pub mod custom;
pub mod events;
mod faces;
pub mod forms;
pub mod glue;
mod hash;
pub mod href;
pub mod markup;
mod observe;
mod ops;
pub mod policy;
mod ranges;
pub mod scripts;
pub mod show;
mod worker;
pub mod world;

pub use api::{style, top};
pub use bu_js::Handle;
pub use scripts::{Engine, Load, LoadKind, Loaded, Pause};
pub use show::Show;
pub use world::{Ask, World};
