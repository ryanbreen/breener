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
        /// A click here changes something in the page, which has this number there.
        Press { at: Rect, what: u32 } = 10,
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
        /// Whether nothing more is on its way.
        done: bool,
        /// How many boxes and elements there are, for the figures.
        boxes: u32,
        nodes: u32,
        /// Nobody but a script scrolls it, across and down.
        still: [bool; 2],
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
        Script = 4,
        /// What a script asked for.
        Data = 5,
    }
}
wire! {
    /// How a script asks for something. The network's process decides by it what the page may get.
    struct How {
        method: String,
        headers: Vec<(String, String)>,
        body: Option<Bytes>,
        /// `cors`, `no-cors`, or `same-origin`.
        mode: String,
        /// `omit`, `same-origin`, or `include`.
        credentials: String,
        /// `follow`, `error`, or `manual`.
        redirect: String,
        /// The address that the server hears as the one that asks, or nothing for that of the page, and a word of
        /// Referrer Policy for how much of it.
        referrer: String,
        policy: String,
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
    /// What the window says to a page.
    enum ToPage {
        Open { url: String, view: View } = 0,
        View { view: View } = 1,
        /// How far down the page is, so that it has the pictures there ready.
        Scroll { x: f32, y: f32 } = 2,
        /// The answer to a `Fetch`: where it came from in the end, its state, its type, and what scripts may know.
        Head { id: u32, url: String, status: u16, kind: String, headers: Vec<(String, String)> } = 3,
        Body { id: u32, part: Bytes } = 4,
        End { id: u32, error: Option<String> } = 5,
        Font { number: u16, bytes: Option<Bytes> } = 6,
        /// Go to a place in the page by its name.
        Anchor { name: String } = 7,
        /// There was a click on a `Press`.
        Press { what: u32 } = 9,
        /// What the pointer does, from the corner of the part of the page that is seen. MANY is 2 for the second of two
        /// clicks. Only a page that `Hears` gets this and the next two.
        Pointer { what: Move, at: (f32, f32), button: u8, buttons: u8, many: u8, held: Held } = 10,
        /// How far the wheel or the fingers went. The page has scrolled already when it hears of it.
        Wheel { at: (f32, f32), by: (f32, f32), held: Held } = 11,
        /// A key, with its name and its place as scripts know them.
        Key { down: bool, key: String, code: String, held: Held, again: bool } = 12,
        /// Somebody looks at the page, and its window has the keyboard, or not any more.
        Seen { shown: bool, focus: bool } = 13,
        /// A part of the page was scrolled.
        Part { id: u32, to: (f32, f32) } = 14,
        /// The window went to another step of this page.
        Step { at: u32 } = 15,
        /// The places in the history before this page.
        History { before: u32 } = 16,
        /// Somebody pastes this.
        Insert { text: String } = 17,
        /// The answer to `Choose`, if anything was chosen.
        Chose { option: Option<u32> } = 18,
    }
}
wire! {
    enum FromPage {
        Fetch { id: u32, url: String, what: Want, how: Option<How> } = 0,
        /// The bytes of a font, or so many of them from some place on.
        Font { number: u16, part: Option<(u32, u32)> } = 1,
        /// A font that the page brought, and the number that it has from now on.
        OwnFont { number: u16, bytes: Bytes } = 2,
        Title { text: String } = 3,
        Scene { scene: Scene } = 4,
        Picture { id: u32, w: u32, h: u32, opaque: bool, pixels: Bytes } = 5,
        Forget { id: u32 } = 6,
        ScrollTo { x: Option<f32>, y: f32 } = 7,
        /// How long the parts of the work took, in microseconds: HTML, styles, boxes with their places, and the list.
        Times { parts: [u32; 4] } = 8,
        /// Scripts run in the page, so what a click does is for it to say; whether a field in it has the keyboard; and
        /// whether it has to be asked before anything scrolls, and before a menu opens.
        Hears { pointer: bool, field: bool, wheel: bool, menu: bool } = 9,
        /// Go to another page, here or aside.
        Go { url: String, replace: bool, aside: bool, post: Option<(String, Bytes)> } = 10,
        /// Go so far in the history. 0 loads the page again.
        Travel { by: i32 } = 11,
        /// The page has another address from now on, which is another step of the history or not. STEP is its number.
        Address { url: String, replace: bool, step: u32 } = 12,
        /// A line for the console.
        Say { text: String } = 13,
        /// A part of the page scrolls to a place.
        PartTo { id: u32, to: (f32, f32) } = 14,
        /// What a script asked for is not wanted any more.
        Stop { id: u32 } = 15,
        /// The shape of the pointer where it is now, by its name in CSS.
        Cursor { name: String } = 16,
        /// The answer to each key that went down, and to each wheel that was asked about: whether the page did
        /// something with it. If not, the window does what it does without a page.
        Taken { key: bool, taken: bool } = 17,
        /// Show the options of a list at a place of the window: what each says, whether it is chosen, and whether it
        /// can be.
        Choose { at: Rect, options: Vec<(String, (bool, bool))> } = 18,
        Copy { text: String } = 19,
        /// As `Scene`, but for its lists: GONE items from FROM on make room for those that are in it, and the addresses
        /// are as before unless LINKS.
        Change { scene: Scene, from: u32, gone: u32, links: bool } = 20,
        /// The answer to a press of the second button, if the page hears of menus: whether it has one of its own.
        Menu { taken: bool } = 21,
    }
}

/// How many bytes an item takes in the window's memory.
fn weight(i: &Item) -> usize {
    size_of::<Item>() + match i {
        Item::Text { text } => 32 + text.shown.len() + text.says.as_ref().map_or(0, |s| 16 + s.len()) + text.pinned.len() * 12,
        Item::Shape { points, .. } => points.len() * 8,
        _ => 0,
    }
}
impl Scene {
    /// How many bytes it takes in the window's memory.
    pub fn weight(&self) -> usize {
        self.items.iter().map(weight).sum::<usize>() + self.links.iter().map(|l| 32 + l.len()).sum::<usize>()
    }
    /// Become the next scene: everything of REST but its lists, and these items in the place of those that go. Nothing
    /// if that makes no sense.
    pub fn change(&mut self, rest: Self, from: u32, gone: u32, links: bool) -> Option<()> {
        let (from, end) = (from as usize, (from as usize).checked_add(gone as usize)?);
        if end > self.items.len() {
            return None;
        }
        let Self { items, links: new, w, h, canvas, done, boxes, nodes, still } = rest;
        self.items.splice(from..end, items);
        if links {
            self.links = new;
        }
        (self.w, self.h, self.canvas, self.done, self.boxes, self.nodes, self.still) = (w, h, canvas, done, boxes, nodes, still);
        Some(())
    }
}

/// What changed from the list before, if that is much less than the whole: from where, how many items go, and how many come.
pub fn since(new: &[Item], old: &[Item]) -> Option<(usize, usize, usize)> {
    let head = new.iter().zip(old).take_while(|(a, b)| a == b).count();
    let most = new.len().min(old.len()) - head;
    let tail = new.iter().rev().zip(old.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    let (go, come) = (old.len() - head - tail, new.len() - head - tail);
    (come * 2 < new.len()).then_some((head, go, come))
}

/// Leave out what comes after so many bytes, as they are in the window's memory. Whether there was anything.
pub fn shorten(items: &mut Vec<Item>, links: &mut Vec<Arc<str>>, most: usize) -> bool {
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
        !take(weight(i))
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
    end.is_some()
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
