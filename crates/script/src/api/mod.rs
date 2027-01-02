//! What the members of the interfaces do. A function here is a member as soon as `scripts/idl.py` has seen it.

pub mod document;
pub mod element;
pub mod event;
pub mod html;
pub mod list;
pub mod node;
pub mod prelude;
pub mod style;
pub mod top;
pub mod window;

pub use crate::custom::html_constructor;
pub use {document::*, element::*, event::*, html::*, list::*, node::*, style::*, top::*, window::*};
