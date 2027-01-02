//! What scripts ask of the picture: where things are, and how they look. The page's process answers, and lays out
//! first if anything changed since the last time.

use breener_dom::NodeId;

/// The left edge, the top, the width, and the height, from the corner of the page.
pub type Box4 = [f32; 4];

/// The sizes of one box, in pixels of CSS.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Sizes {
    /// The edge of the border.
    pub at: Box4,
    /// Top, right, bottom, and left.
    pub border: [f32; 4],
    pub padding: [f32; 4],
    /// The size of what is in it, for scrolling, and how far it is scrolled.
    pub inside: (f32, f32),
    pub scrolled: (f32, f32),
    pub is_inline: bool,
    pub positioned: bool,
    /// It stays where it is while the page scrolls.
    pub fixed: bool,
}

/// What a script wants of a canvas.
pub struct Order<'a> {
    pub name: &'a str,
    pub numbers: &'a [f64],
    pub text: &'a str,
    /// Pixels to put there.
    pub bytes: &'a [u8],
    /// Another canvas, whose pixels are used.
    pub from: Option<NodeId>,
}

pub trait Show {
    /// The boxes of a node, one for each line that it is on.
    fn boxes(&self, n: NodeId) -> Vec<Box4>;
    fn sizes(&self, n: NodeId) -> Option<Sizes>;
    /// The places of a part of a text, in bytes.
    fn text_boxes(&self, n: NodeId, from: usize, to: usize) -> Vec<Box4>;
    /// What a property is in the end. PSEUDO is `before`, `after`, or nothing.
    fn computed(&self, n: NodeId, pseudo: &str, name: &str) -> Option<String>;
    /// The elements at a place of the window, the uppermost first.
    fn at(&self, x: f32, y: f32) -> Vec<NodeId>;
    fn media(&self, query: &str) -> bool;
    /// The text of the sheet that an element brings, if it is there.
    fn sheet(&self, n: NodeId) -> Option<String>;
    /// A number that is another one once that text is.
    fn sheet_mark(&self, n: NodeId) -> Option<f64>;
    fn scroll_page(&self, x: f32, y: f32);
    fn scroll(&self) -> (f32, f32);
    /// The size of the whole page.
    fn page(&self) -> (f32, f32);
    fn window(&self) -> (f32, f32, f32);
    fn is_dark(&self) -> bool;
    fn scroll_part(&self, n: NodeId, x: f32, y: f32);
    /// How large a picture is by itself, and whether it is there, or failed.
    fn picture(&self, url: &str) -> (Option<(f32, f32)>, bool);
    /// Something for the canvas that N is, or what it has. None if there is no such thing to do.
    fn canvas(&self, n: NodeId, order: &Order) -> Option<Vec<u8>>;
}
