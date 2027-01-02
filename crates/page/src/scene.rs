//! What a page looks like, as a list of things to draw, and the messages around it. All places are in pixels of CSS
//! from the corner of the page, and the window turns them into those of the screen.

use breener_wire::{wire, Bytes};
use std::sync::Arc;

pub type Color = [u8; 4];
/// The left edge, the top, the width, and the height.
pub type Rect = [f32; 4];

wire! {
    enum Item {
        Rect { at: Rect, color: Color } = 0,
        /// A rectangle with round corners, from the upper left one on.
        Round { at: Rect, radius: [f32; 4], color: Color } = 1,
        /// The line around such a one: top, right, bottom, and left.
        Ring { at: Rect, radius: [f32; 4], width: [f32; 4], color: Color } = 2,
        /// Any shape without holes.
        Shape { points: Vec<(f32, f32)>, color: Color } = 3,
        Text { text: Text } = 4,
        /// A picture, as many times as it takes to fill AREA. FIRST is where one of them stands, and STEP how far it is
        /// to the next one.
        Picture { id: u32, area: Rect, first: Rect, step: (f32, f32) } = 5,
        /// The soft shadow of a round rectangle.
        Shadow { at: Rect, radius: f32, blur: f32, color: Color } = 6,
        /// What comes up to the matching `End` is drawn in this way.
        Begin { layer: Layer } = 7,
        End = 8,
        /// Whoever clicks here goes there. It is the place in the list of addresses.
        Link { at: Rect, to: u32 } = 9,
        /// A click here means something in the page, which has this number there. OWN says that the page wants all that
        /// the mouse does here, as in a field for text, and that nothing is chosen by it.
        Press { at: Rect, what: u32, own: bool, look: Look } = 10,
        /// The line where the next letter comes. The window lets it blink.
        Caret { at: Rect, color: Color } = 11,
    }
}
wire! {
    /// How the mouse looks over something.
    enum Look {
        Arrow = 0,
        Hand = 1,
        Text = 2,
    }
}
wire! {
    struct Text {
        x: f32,
        /// The line that the letters stand on.
        y: f32,
        w: f32,
        size: f32,
        font: u16,
        /// Made bold by hand, and leaned by hand.
        bold: bool,
        slant: bool,
        color: Color,
        /// What is added behind each letter.
        spacing: f32,
        /// Marks that stand where no pen would put them: which character, and its place from X and Y.
        pinned: Vec<(u32, (f32, f32))>,
        shown: Arc<str>,
        /// What it says, if that is not what is drawn.
        says: Option<Arc<str>>,
        /// Whether a blank follows, and not a new line.
        blank: bool,
    }
}
wire! {
    enum Layer {
        Clip { at: Rect, radius: [f32; 4] } = 0,
        /// A part that scrolls by itself: its number, the room, and the size of what is in it.
        Scroll { id: u32, at: Rect, size: (f32, f32) } = 1,
        /// It stays where it is while the page scrolls.
        Fixed = 2,
        /// It moves with the page until it is this near to an edge of the window (top, and bottom), and inside LIMIT.
        Sticky { at: Rect, top: Option<f32>, bottom: Option<f32>, limit: Rect } = 3,
    }
}
wire! {
    struct Scene {
        w: f32,
        h: f32,
        canvas: Color,
        items: Vec<Item>,
        links: Vec<Arc<str>>,
        /// The links that are not like most: 1 for one that opens beside the page, and 2 for one whose page does not
        /// learn where the reader came from.
        apart: Vec<(u32, u8)>,
        /// Whether nothing more is on its way.
        done: bool,
        /// How many boxes and elements there are, for the figures.
        boxes: u32,
        nodes: u32,
    }
}

wire! {
    /// The window as a page sees it.
    struct View {
        w: f32,
        h: f32,
        /// How many pixels of the screen are in one of CSS, with the zoom.
        scale: f32,
        dark: bool,
    }
}
wire! {
    enum Want {
        Document = 0,
        Style = 1,
        Picture = 2,
        Font = 3,
    }
}
wire! {
    enum Move {
        Move = 0,
        Down = 1,
        Up = 2,
        Leave = 3,
    }
}
wire! {
    /// The keys that are held: shift, control, alt, and the one of the system.
    struct Held {
        shift: bool,
        ctrl: bool,
        alt: bool,
        logo: bool,
    }
}
wire! {
    /// What is done with the text of a field by a menu or by its keys.
    enum Edit {
        Copy = 0,
        Cut = 1,
        Delete = 2,
        All = 3,
        Undo = 4,
        Redo = 5,
    }
}
wire! {
    /// A file that somebody chose. Its bytes stay with the window, under this number.
    struct File {
        id: u32,
        name: String,
        kind: String,
        size: u64,
    }
}
wire! {
    /// A part of what a form sends.
    enum Piece {
        Bytes { bytes: Bytes } = 0,
        File { id: u32 } = 1,
    }
}
wire! {
    /// What the window says to a page.
    enum ToPage {
        Open { url: String, view: View } = 0,
        View { view: View } = 1,
        /// Which part of the page is seen, so that it has the pictures there ready.
        Scroll { x: f32, y: f32 } = 2,
        /// The answer to a `Fetch`: where it came from in the end, its state, and its type.
        Head { id: u32, url: String, status: u16, kind: String } = 3,
        Body { id: u32, part: Bytes } = 4,
        End { id: u32, error: Option<String> } = 5,
        Font { number: u16, bytes: Option<Bytes> } = 6,
        /// Go to a place in the page by its name.
        Anchor { name: String } = 7,
        /// A key that went down, with its name as scripts know it, or the letters that it writes.
        Key { down: bool, key: String, code: String, held: Held, again: bool } = 12,
        /// Somebody looks at the page, and its window has the keyboard, or not any more.
        Seen { shown: bool, focus: bool } = 13,
        /// A part of the page was scrolled.
        Part { id: u32, to: (f32, f32) } = 14,
        /// Somebody pastes this.
        Insert { text: String } = 17,
        /// What the mouse does over a `Press`, at a place as the list of things to draw has it. MANY is 2 for the second
        /// of two clicks. What is pressed goes on until `Up`, and that one names what is under the mouse then.
        Touch { what: u32, on: Move, at: (f32, f32), many: u8, held: Held } = 20,
        /// What an input method has not finished yet, and where its caret is in it.
        Marked { text: String, at: u32 } = 21,
        /// The Tab key came from the window into the page, or back into it.
        Enter { back: bool } = 22,
        Files { what: u32, files: Vec<File> } = 23,
        Do { what: Edit } = 24,
        /// A name and a password that somebody wants to have in the form of this field. TO is where they were told that the
        /// form goes, and it gets nothing if it goes elsewhere by now.
        Fill { what: u32, to: String, name: String, password: String } = 25,
        /// What the page said with `Kept` when somebody was here before.
        Back { fields: Bytes } = 26,
    }
}
wire! {
    enum FromPage {
        Fetch { id: u32, url: String, what: Want } = 0,
        /// The bytes of a font, or so many of them from some place on.
        Font { number: u16, part: Option<(u32, u32)> } = 1,
        /// A font that the page brought, and the number that it has from now on.
        OwnFont { number: u16, bytes: Bytes } = 2,
        Title { text: String } = 3,
        Scene { scene: Scene } = 4,
        Picture { id: u32, w: u32, h: u32, opaque: bool, pixels: Bytes } = 5,
        Forget { id: u32 } = 6,
        ScrollTo { y: f32 } = 7,
        /// How long the parts of the work took, in microseconds: HTML, styles, boxes with their places, and the list.
        Times { parts: [u32; 4] } = 8,
        /// What the page wants to hear of: the mouse over what can be pressed, and every key because a field has the
        /// keyboard. WRITES says that it has a text in it, and WHAT is its number.
        Hears { pointer: bool, field: bool, writes: bool, what: u32 } = 9,
        /// A link was opened by the keyboard.
        Go { url: String, aside: bool, quiet: bool } = 10,
        /// A part of the page scrolls to a place.
        PartTo { id: u32, to: (f32, f32) } = 14,
        /// The answer to each key: whether the page did something with it. If not, the window does what it does alone.
        Taken { taken: bool } = 17,
        Copy { text: String } = 19,
        /// Somebody chooses files for a field, of these types.
        Pick { what: u32, many: bool, accept: String } = 20,
        /// The Tab key went out of the page at its end, or at its start.
        Leave { back: bool } = 21,
        /// A form goes out. Its type and its parts are there if it is sent with `POST`. QUIET says that the next page
        /// does not learn where it came from. KEEP is a name with a password that somebody wrote, and SECRET says that there
        /// was a field for one.
        Submit { url: String, post: Option<(String, Vec<Piece>)>, target: String, quiet: bool, keep: Option<(String, String)>, secret: bool } = 22,
        /// The keyboard came to the field AT, which is the one for a password, WHAT, or the one for the name with it. The
        /// form goes to the address TO, and SEEN says that the field for the password is drawn so that a person sees it.
        Asks { at: u32, what: u32, to: String, seen: bool } = 23,
        /// How much the page wants others to learn of its address.
        Policy { text: String } = 24,
        /// The page asks for a password. It comes before the page is complete.
        Secret {} = 25,
        /// What somebody wrote into the page, for when they come back to it. Only a page reads that.
        Kept { fields: Bytes } = 26,
    }
}

/// Leave out what comes after so many bytes, as they are in the window's memory.
pub fn shorten(items: &mut Vec<Item>, links: &mut Vec<Arc<str>>, most: usize) {
    let mut left = most;
    let mut open = 0usize;
    let mut take = |n: usize| {
        left = left.saturating_sub(n);
        left > 0
    };
    let kept = links.iter().take_while(|l| take(32 + l.len())).count();
    links.truncate(kept);
    let end = items.iter().position(|i| {
        match i {
            Item::Begin { .. } => open += 1,
            Item::End => open = open.saturating_sub(1),
            _ => {}
        }
        let more = match i {
            Item::Text { text } => 32 + text.shown.len() + text.says.as_ref().map_or(0, |s| 16 + s.len()) + text.pinned.len() * 12,
            Item::Shape { points, .. } => points.len() * 8,
            _ => 0,
        };
        !take(size_of::<Item>() + more)
    });
    if let Some(end) = end {
        // The one at the end is left out, and what is open is closed.
        match items.get(end) {
            Some(Item::Begin { .. }) => open -= 1,
            Some(Item::End) => open += 1,
            _ => {}
        }
        items.truncate(end);
        items.extend(std::iter::repeat_n(Item::End, open));
    }
}

#[test]
fn a_list_that_is_too_long_ends_well() {
    let begin = || Item::Begin { layer: Layer::Fixed };
    let rect = || Item::Rect { at: [0.0; 4], color: [0; 4] };
    let mut items = vec![begin(), rect(), begin(), rect(), rect(), Item::End, Item::End];
    let whole = items.clone();
    shorten(&mut items, &mut Vec::new(), 1 << 20);
    assert_eq!(items, whole);
    shorten(&mut items, &mut Vec::new(), 4 * size_of::<Item>() + 1);
    assert_eq!(items, [begin(), rect(), begin(), rect(), Item::End, Item::End]);
}
