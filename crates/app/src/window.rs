//! The window: the address line, the tabs, and the page between them and the pointer.

use crate::browser::{Browser, Options, Said};
use crate::draw::{self, Mark, Place, Tools};
use crate::icons;
use crate::words::Words;
use breener_page::scene::{Held, Item, Layer, Move, Scene, ToPage};
use breener_url::Url;
use breengel::app::{self, App, Ui, UiEvent};
use breengel::tree::{Flag, Node, Role, Tree};
use breengel::{Handled, InputState, Phase, Rect, Surface, Theme};
use libbui::pointer::{self, Shape};
use libbui::shortcut::{standard, types_text, Shortcut};
use libbui::text::{self, Align};
use libbui::widget::button::{Button, Kind};
use libbui::widget::context_menu::ContextMenu;
use libbui::widget::group::draw_floating;
use libbui::widget::icon_button::IconButton;
use libbui::widget::menu_panel::{MenuEvent, MenuItem};
use libbui::widget::tab_bar::{TabBar, TabEvent};
use libbui::widget::text_field::{TextEvent, TextField};
use libbui::widget::tooltip::{Hint, Tooltip};
use libbui::widget::Widget;
use libbui::{drawing, Key, KeyInput, WidgetEvent};
use libgfx::surface::Rect as Area;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::rc::Rc;

/// The window's size at first, in logical units.
pub const SIZE: (i32, i32) = (1180, 820);
const BAR: i32 = 42;
const GAP: i32 = 6;
const TOOLTIP: u64 = 1;
const TOAST: u64 = 2;
const PROGRESS: u64 = 3;
const CHOSEN: [u8; 4] = [180, 213, 254, 255];
const CHOSEN_DARK: [u8; 4] = [58, 92, 142, 255];
const FOUND: [u8; 4] = [255, 236, 150, 255];
const FOUND_DARK: [u8; 4] = [104, 88, 24, 255];
const FOUND_HERE: [u8; 4] = [255, 173, 64, 255];
const FOUND_HERE_DARK: [u8; 4] = [172, 98, 10, 255];
const ZOOMS: [f32; 15] = [0.3, 0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Page,
    Address,
    Find,
}

/// What the line for finding shows, and what was found.
struct Find {
    field: TextField,
    up: IconButton,
    down: IconButton,
    close: IconButton,
    rect: Rect,
    found: Vec<Range<usize>>,
    at: usize,
}

/// A press in the page that is still held, or has just ended.
struct Press {
    at: (i32, i32),
    link: Option<String>,
    what: Option<u32>,
    /// Where the choosing of text began, and whether the pointer moved since.
    from: Range<usize>,
    moved: bool,
}

/// Where the keyboard can stop: a link by its number, or what can be pressed by its own.
fn stop_of(item: &Item) -> Option<(&[f32; 4], Result<u32, u32>)> {
    match item {
        Item::Link { at, to } => Some((at, Ok(*to))),
        Item::Press { at, what } => Some((at, Err(*what))),
        _ => None,
    }
}

/// What is under the pointer in the page.
#[derive(Default)]
struct Hit {
    link: Option<usize>,
    /// What the page changes when it is clicked.
    press: Option<u32>,
    text: bool,
    /// The innermost part that scrolls by itself, and how far it can.
    scroller: Option<(u32, (f32, f32))>,
}

enum Action {
    OpenLink(String),
    OpenBehind(String),
    Copy(String),
    Travel(isize),
    Reload,
    All,
    Choose(u32),
}

/// A key that the page was asked about.
struct Asked {
    key: Key,
    held: [bool; 4],
    text: String,
}
impl Asked {
    fn of(k: &KeyInput<'_>) -> Self {
        Self { key: k.key, held: [k.shift, k.ctrl, k.alt, k.logo], text: k.text.to_owned() }
    }
    fn input(&self) -> KeyInput<'_> {
        let [shift, ctrl, alt, logo] = self.held;
        KeyInput { text: &self.text, ..KeyInput::new(self.key).with_modifiers(shift, ctrl, alt, logo) }
    }
}
/// A key as scripts know it: what it says, and where it is.
fn named(k: &KeyInput<'_>) -> (String, String) {
    let same = |n: &str| (n.to_owned(), n.to_owned());
    match k.key {
        Key::Left => same("ArrowLeft"),
        Key::Right => same("ArrowRight"),
        Key::Up => same("ArrowUp"),
        Key::Down => same("ArrowDown"),
        Key::Home => same("Home"),
        Key::End => same("End"),
        Key::Enter => same("Enter"),
        Key::Escape => same("Escape"),
        Key::Tab => same("Tab"),
        Key::Space => (" ".into(), "Space".into()),
        Key::Backspace => same("Backspace"),
        Key::Insert => same("Insert"),
        Key::Delete => same("Delete"),
        Key::PageUp => same("PageUp"),
        Key::PageDown => same("PageDown"),
        Key::F(n) => same(&format!("F{n}")),
        Key::Char => {
            let c = k.text.chars().next().unwrap_or('\0');
            // The places are those of an American keyboard, as the window does not know others.
            const SIGNS: [(&str, &str); 11] = [
                ("-_", "Minus"), ("=+", "Equal"), ("[{", "BracketLeft"), ("]}", "BracketRight"), ("\\|", "Backslash"), (";:", "Semicolon"),
                ("'\"", "Quote"), ("`~", "Backquote"), (",<", "Comma"), (".>", "Period"), ("/?", "Slash"),
            ];
            let code = if c.is_ascii_alphabetic() {
                format!("Key{}", c.to_ascii_uppercase())
            } else if c.is_ascii_digit() {
                format!("Digit{c}")
            } else if let Some(n) = ")!@#$%^&*(".find(c) {
                format!("Digit{n}")
            } else {
                SIGNS.iter().find(|s| s.0.contains(c)).map_or(String::new(), |s| s.1.to_owned())
            };
            (k.text.to_owned(), code)
        }
    }
}
/// The shape of the pointer for a word of CSS.
fn shape_of(name: &str) -> Shape {
    match name {
        "pointer" => Shape::Hand,
        "text" | "vertical-text" => Shape::Text,
        "ew-resize" | "col-resize" | "e-resize" | "w-resize" => Shape::ResizeColumns,
        "ns-resize" | "row-resize" | "n-resize" | "s-resize" => Shape::ResizeRows,
        "nwse-resize" | "nw-resize" | "se-resize" => Shape::ResizeFalling,
        "nesw-resize" | "ne-resize" | "sw-resize" => Shape::ResizeRising,
        "none" => Shape::Hidden,
        _ => Shape::Arrow,
    }
}

pub struct Window {
    pub b: Browser,
    tools: Tools,
    size: (i32, i32),
    scale: i32,
    back: IconButton,
    forward: IconButton,
    reload: IconButton,
    add: IconButton,
    address: TextField,
    /// What the address line shows while nobody types in it.
    shown: String,
    /// A press gave it the keyboard: all of it is chosen when the button comes up.
    fresh: bool,
    bar: TabBar,
    numbers: Vec<u64>,
    /// The tab that is seen, and its scene, for what goes with them.
    seen: (u64, u64),
    again: Button,
    find: Option<Find>,
    focus: Focus,
    menu: Option<(ContextMenu, Vec<Action>)>,
    /// The keys and the turns of the wheel that the page has not answered yet.
    keys: std::collections::VecDeque<Asked>,
    wheels: std::collections::VecDeque<(f32, f32, Phase)>,
    /// Where a menu opens if the page does not mind.
    menu_at: Option<(i32, i32)>,
    /// Whether the pointer was over the page the last time.
    over: bool,
    tooltip: Tooltip,
    hover: Option<String>,
    press: Option<Press>,
    clicks: (u32, u64, (i32, i32)),
    /// Where the pointer is.
    at: (i32, i32),
    chosen: Option<(usize, usize)>,
    words: Option<Rc<Words>>,
    /// The link that the keyboard is at, by its place in the scene.
    stop: Option<usize>,
    /// What Enter pressed there, to find it again in the next list.
    pressed: Option<u32>,
    marks: Vec<Mark>,
    /// Where the page is scrolling to.
    goal: Option<f32>,
    /// Where on the thumb of the scroll bar it is held.
    thumb: Option<f32>,
    toast: Option<String>,
    title: String,
    dark: bool,
    focused: bool,
}

/// How much of an address is shown.
const LONGEST: usize = 2000;
/// An address in so many pixels, in which the end of its host is always seen.
fn short(url: &Url, wide: i32, theme: &Theme) -> String {
    let start = if url.host.is_empty() { String::new() } else { format!("{}://", url.scheme) };
    let fits = |t: &str| text::text_width_at(format!("{start}{t}").as_bytes(), theme.text.body, theme) <= wide;
    let (own, whole) = (url.named(&fits), url.authority());
    let all = readable(url);
    if own == whole { all } else { all.replacen(&whole, &own, 1) }
}
/// An address as people read it: what is in it that the standard writes with percent signs is shown as it is.
fn readable(url: &Url) -> String {
    let mut text = url.to_string();
    // Nobody reads more, and to measure it takes long.
    if text.len() > LONGEST {
        text.truncate(LONGEST);
        text.push('\u{2026}');
    }
    if url.scheme == "data" {
        return text.chars().take(200).collect();
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let mut bytes = Vec::new();
        while let Some(b) = rest.as_bytes().get(3 * bytes.len()..3 * bytes.len() + 3).filter(|b| b[0] == b'%').and_then(|b| std::str::from_utf8(&b[1..]).ok()).and_then(|b| u8::from_str_radix(b, 16).ok()) {
            bytes.push(b);
        }
        if bytes.is_empty() {
            out.push('%');
            rest = &rest[1..];
            continue;
        }
        let (own, after) = rest.split_at(3 * bytes.len());
        match std::str::from_utf8(&bytes) {
            // Signs that mean something, or that cannot be seen, stay hidden behind their numbers.
            Ok(t) if t.chars().all(|c| !c.is_ascii() && c.is_alphanumeric()) => out.push_str(t),
            _ => out.push_str(own),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn is_dark(theme: &Theme) -> bool {
    let c = theme.panel_bg;
    u32::from(c.r) + u32::from(c.g) + u32::from(c.b) < 384
}

impl Window {
    pub fn new(options: Options, addresses: &[String]) -> std::io::Result<Self> {
        breengel::look::apply();
        let theme = Theme::active();
        let none = Rect::new(0, 0, 0, 0);
        let dark = is_dark(theme);
        let mut b = Browser::new(options, (SIZE.0 as f32, (SIZE.1 - BAR) as f32), 1.0, dark)?;
        for a in addresses {
            b.open(breener_url::typed(a), false);
        }
        if b.tabs.is_empty() {
            b.open(None, true);
        }
        b.shown = 0;
        let focus = if b.tab().is_some_and(|t| t.url().is_none()) { Focus::Address } else { Focus::Page };
        Ok(Self {
            b,
            tools: Tools::in_haste(),
            size: (0, 0),
            scale: 1,
            back: IconButton::new(none, "Back", icons::back).shortcut(Shortcut::cmd(b'[')),
            forward: IconButton::new(none, "Forward", icons::forward).shortcut(Shortcut::cmd(b']')),
            reload: IconButton::new(none, "Reload", icons::reload).shortcut(Shortcut::cmd(b'r')),
            add: IconButton::new(none, "New Tab", icons::add).shortcut(Shortcut::cmd(b't')),
            address: TextField::new(none, 8000).name("Address").placeholder("Type an address"),
            shown: String::new(),
            fresh: false,
            bar: TabBar::new(none, Vec::new(), theme).closable().movable(),
            numbers: Vec::new(),
            seen: (0, 0),
            again: Button::new(none, "Load It Again").kind(Kind::Default),
            find: None,
            focus,
            menu: None,
            keys: std::collections::VecDeque::new(),
            wheels: std::collections::VecDeque::new(),
            menu_at: None,
            over: false,
            tooltip: Tooltip::new(none),
            hover: None,
            press: None,
            clicks: (0, 0, (0, 0)),
            at: (-1, -1),
            chosen: None,
            stop: None,
            pressed: None,
            words: None,
            marks: Vec::new(),
            goal: None,
            thumb: None,
            toast: None,
            title: String::new(),
            dark,
            focused: true,
        })
    }

    // ---- Places ----

    fn top(&self) -> i32 {
        BAR + if self.b.tabs.len() > 1 { Theme::active().strip.height } else { 0 }
    }
    /// The page's part of the window, in logical units.
    fn page(&self) -> Rect {
        let top = self.top();
        Rect::new(0, top, self.size.0, (self.size.1 - top).max(1))
    }
    fn port(&self) -> Area {
        let (r, s) = (self.page(), self.scale);
        Area::new(r.x * s, r.y * s, r.w * s, r.h * s)
    }
    fn page_scale(&self) -> f32 {
        self.b.scale * self.b.tab().map_or(1.0, |t| t.zoom)
    }

    fn lay_out(&mut self, ui: &Ui) {
        let theme = Theme::active();
        self.size = ui.size();
        self.scale = ui.scale() as i32;
        self.dark = is_dark(theme);
        let high = theme.control_height;
        let y = (BAR - high) / 2;
        let button = |n: i32| Rect::new(8 + n * (high + 2), y, high, high);
        self.back.set_rect(button(0));
        self.forward.set_rect(button(1));
        self.reload.set_rect(button(2));
        self.add.set_rect(Rect::new(self.size.0 - 8 - high, y, high, high));
        let (left, right) = (8 + 3 * (high + 2) + GAP, self.size.0 - 8 - high - GAP);
        // In a wide window the line stands in the middle.
        let wide = (right - left).clamp(60, 760.max(self.size.0 / 2));
        let x = ((self.size.0 - wide) / 2).clamp(left, (right - wide).max(left));
        self.address.set_theme(theme);
        self.address.set_rect(Rect::new(x, y, wide, high));
        self.bar.set_rect(Rect::new(0, BAR, self.size.0, theme.strip.height));
        self.bar.layout(theme);
        self.tooltip.set_rect(Rect::new(0, 0, self.size.0, self.size.1));
        let page = self.page();
        self.again.set_rect(Rect::new(page.center_x() - 70, page.center_y() + 24, 140, high));
        if let Some(f) = &mut self.find {
            let wide = 380.min(page.w - 16);
            f.rect = Rect::new(page.right() - wide - 20, page.y + 8, wide, high + 12);
            let inner = Rect::new(f.rect.x + 6, f.rect.y + 6, f.rect.w - 12, high);
            f.field.set_theme(theme);
            f.field.set_rect(Rect::new(inner.x, inner.y, inner.w - 3 * high - 80, high));
            f.close.set_rect(Rect::new(inner.right() - high, inner.y, high, high));
            f.down.set_rect(Rect::new(inner.right() - 2 * high, inner.y, high, high));
            f.up.set_rect(Rect::new(inner.right() - 3 * high, inner.y, high, high));
        }
        self.b.resize((page.w as f32, page.h as f32), self.scale as f32, self.dark);
    }

    /// Make everything around the page agree with the tab that is seen.
    fn sync(&mut self, ui: &mut Ui) {
        let theme = Theme::active();
        let numbers: Vec<u64> = self.b.tabs.iter().map(|t| t.number).collect();
        // About how many letters a tab has room for: an address loses its start there, and not the end of its host.
        let room = (self.size.0 / (7 * self.b.tabs.len().max(1) as i32) - 6).clamp(10, 30) as usize;
        let labels: Vec<String> = self.b.tabs.iter().map(|t| match (&t.title, t.url()) {
            (title, _) if !title.is_empty() => title.clone(),
            (_, Some(url)) => url.named(&|t| t.len() <= room),
            _ => "New Tab".into(),
        }).collect();
        if numbers != self.numbers {
            self.bar = TabBar::new(Rect::new(0, BAR, self.size.0, theme.strip.height), labels.iter().map(String::as_bytes).collect(), theme).closable().movable();
            self.numbers = numbers;
            self.lay_out(ui);
        } else {
            for (n, l) in labels.iter().enumerate() {
                self.bar.set_label(n, l);
            }
        }
        self.bar.set_selected(self.b.shown);
        self.b.tell_seen();
        let Some(t) = self.b.tab() else { return };
        if self.seen.0 != t.number {
            self.goal = None;
            (self.keys.clear(), self.wheels.clear());
            (self.chosen, self.press, self.hover) = (None, None, None);
            self.shown.push('\0');
        }
        if self.seen != (t.number, t.turn) {
            self.seen = (t.number, t.turn);
            self.words = None;
            (self.chosen, self.stop) = (None, None);
            // Another page can be under the pointer now.
            self.hover = self.hover.take().and_then(|_| self.link(&self.hit(self.at.0, self.at.1)));
            if let (Some(what), Some(scene)) = (self.pressed, self.scene()) {
                self.stop = scene.items.iter().position(|i| stop_of(i).is_some_and(|s| s.1 == Err(what)));
            }
            self.look();
        }
        let Some(t) = self.b.tab() else { return };
        self.back.set_enabled(t.at > 0);
        self.forward.set_enabled(t.at + 1 < t.history.len());
        self.reload.set_enabled(t.url().is_some());
        let loading = t.loading;
        let (rect, name, icon): (_, _, libbui::widget::icon_button::Drawing) = (self.reload.rect, if loading { "Stop" } else { "Reload" }, if loading { icons::stop } else { icons::reload });
        if self.reload.name() != name {
            self.reload = IconButton::new(rect, name, icon).shortcut(if loading { Shortcut::NONE } else { Shortcut::cmd(b'r') });
        }
        // Whoever writes there has all of it, and else the host comes first, with its end.
        let wide = self.address.rect().w - 40;
        let address = t.url().map(|u| if self.focus == Focus::Address { readable(u) } else { short(u, wide, theme) }).unwrap_or_default();
        if address != self.shown && (self.focus != Focus::Address || self.shown.ends_with('\0')) {
            self.address.clear();
            self.address.insert_str(&address);
            if self.focus == Focus::Address {
                self.address.select(self.address.len(), 0);
            } else {
                self.address.select(0, 0);
            }
            self.shown = address;
        }
        let title = labels.get(self.b.shown).filter(|_| t.url().is_some()).cloned().unwrap_or_else(|| "Breener".into());
        if title != self.title {
            ui.set_title(title.clone());
            self.title = title;
        }
        if loading {
            ui.timer(PROGRESS, 100, 0);
        }
        self.address.set_focused(self.focus == Focus::Address && self.focused);
        if let Some(f) = &mut self.find {
            f.field.set_focused(self.focus == Focus::Find && self.focused);
        }
        let caret = match (&self.find, self.focus) {
            (Some(f), Focus::Find) => f.field.caret(),
            (_, Focus::Address) => self.address.caret(),
            _ => Rect::new(0, 0, 0, 0),
        };
        ui.set_caret(caret.x, caret.y, caret.w, caret.h);
        self.animate(ui);
    }
    fn animate(&self, ui: &mut Ui) {
        ui.set_animating(self.goal.is_some() || self.press.as_ref().is_some_and(|p| p.moved) && !self.page().contains(self.at.0, self.at.1));
    }

    fn set_focus(&mut self, focus: Focus) {
        if focus == Focus::Address && self.focus != Focus::Address {
            if self.b.tab().and_then(|t| t.url()).is_some_and(|u| readable(u) != self.shown) {
                self.shown.push('\0');
            }
            self.address.select(self.address.len(), 0);
        }
        if self.focus == Focus::Address && focus != Focus::Address {
            // What was typed and not sent goes away.
            self.shown.push('\0');
        }
        self.focus = focus;
    }

    // ---- The page under the pointer ----

    fn walk<'s>(&self, scene: &'s Scene, each: impl FnMut(usize, &'s Item, &Place)) {
        let Some(t) = self.b.tab() else { return };
        draw::walk(scene, self.port(), self.page_scale(), t.scroll, &t.scrollers, each);
    }
    fn scene(&self) -> Option<Rc<Scene>> {
        self.b.tab().map(|t| t.scene.clone())
    }
    fn hit(&self, x: i32, y: i32) -> Hit {
        let mut hit = Hit::default();
        let Some(scene) = self.scene().filter(|_| self.page().contains(x, y)) else { return hit };
        let (x, y) = (x * self.scale, y * self.scale);
        let inside = |a: Area| x >= a.x && y >= a.y && x < a.x + a.w && y < a.y + a.h;
        self.walk(&scene, |_, item, place| {
            if !inside(place.clip) {
                return;
            }
            match item {
                Item::Link { at, to } if inside(place.area(at)) => (hit.link, hit.press) = (Some(*to as usize), None),
                Item::Press { at, what } if inside(place.area(at)) => (hit.link, hit.press) = (None, Some(*what)),
                Item::Text { text: t } => hit.text |= inside(place.area(&[t.x, t.y - t.size, t.w, t.size * 1.3])),
                Item::Begin { layer: Layer::Scroll { id, at, size } } => hit.scroller = Some((*id, (size.0 - at[2], size.1 - at[3]))),
                _ => {}
            }
        });
        hit
    }
    fn link(&self, hit: &Hit) -> Option<String> {
        let t = self.b.tab()?;
        let text = t.scene.links.get(hit.link?)?;
        Some(t.url()?.join(text)?.to_string())
    }

    fn words(&mut self) -> Rc<Words> {
        if let Some(w) = &self.words {
            return w.clone();
        }
        let w = Rc::new(self.scene().map(|s| Words::of(&s)).unwrap_or_default());
        self.words = Some(w.clone());
        w
    }
    /// The character of the page that is nearest to a place in the window.
    fn nearest(&mut self, x: i32, y: i32) -> Option<usize> {
        let scene = self.scene()?;
        let words = self.words();
        let (x, y) = (x * self.scale, y * self.scale);
        let mut best = (i64::MAX, 0, 0);
        self.walk(&scene, |n, item, place| {
            let Item::Text { text: t } = item else { return };
            let a = place.area(&[t.x, t.y - t.size, t.w, t.size * 1.3]);
            if a.y > place.clip.y + place.clip.h || a.y + a.h < place.clip.y || a.x > place.clip.x + place.clip.w {
                return;
            }
            let off = |v: i32, from: i32, long: i32| i64::from((from - v).max(v - from - long).max(0));
            let score = off(y, a.y, a.h) * 1000 + off(x, a.x, a.w);
            if score < best.0 {
                best = (score, n, a.x);
            }
        });
        let Item::Text { text } = scene.items.get(best.1).filter(|_| best.0 < i64::MAX)? else { return None };
        let scale = self.page_scale();
        let Self { tools, b, .. } = self;
        let edges = tools.edges(&mut b.tab_mut()?.brush, text, scale);
        let at = (x - best.2) as f32;
        let near = (0..edges.len()).min_by(|a, b| (edges[*a] - at).abs().total_cmp(&(edges[*b] - at).abs()))?;
        words.place(best.1, near)
    }

    fn mark(&mut self) {
        let mut marks = Vec::new();
        let (chosen, found, here) = if self.dark { (CHOSEN_DARK, FOUND_DARK, FOUND_HERE_DARK) } else { (CHOSEN, FOUND, FOUND_HERE) };
        if self.chosen.is_some() || self.find.as_ref().is_some_and(|f| !f.found.is_empty()) {
            let words = self.words();
            if let Some(f) = &self.find {
                for (n, part) in f.found.iter().enumerate() {
                    words.marks(part, if n == f.at { here } else { found }, &mut marks);
                }
            }
            if let Some((a, b)) = self.chosen {
                words.marks(&(a.min(b)..a.max(b)), chosen, &mut marks);
                marks.sort_by_key(|m| m.item);
            }
        }
        self.marks = marks;
    }
    fn copy(&mut self) -> bool {
        let Some((a, b)) = self.chosen.filter(|c| c.0 != c.1) else { return false };
        let text = self.words().text(a.min(b)..a.max(b));
        libbui::clipboard::connected().is_some_and(|c| c.set(&text))
    }

    // ---- Finding ----

    fn open_find(&mut self, ui: &Ui) {
        if self.find.is_none() {
            let none = Rect::new(0, 0, 0, 0);
            self.find = Some(Find {
                field: TextField::new(none, 200).name("Find").placeholder("Find in this page"),
                up: IconButton::new(none, "Previous", icons::up).shortcut(Shortcut::cmd_shift(b'g')),
                down: IconButton::new(none, "Next", icons::down).shortcut(Shortcut::cmd(b'g')),
                close: IconButton::new(none, "Done", icons::stop),
                rect: none,
                found: Vec::new(),
                at: 0,
            });
            self.lay_out(ui);
        }
        let chosen = self.chosen.filter(|c| c.0 != c.1).map(|(a, b)| self.words().text(a.min(b)..a.max(b))).filter(|t| t.chars().count() < 80 && !t.contains('\n'));
        self.set_focus(Focus::Find);
        if let Some(f) = &mut self.find {
            if let Some(t) = chosen {
                f.field.clear();
                f.field.insert_str(&t);
            }
            f.field.select(0, f.field.len());
        }
        self.look();
    }
    fn close_find(&mut self) {
        if let Some(f) = self.find.take() {
            // What was found last is chosen, so that it can be copied.
            self.chosen = f.found.get(f.at).map(|r| (r.start, r.end));
        }
        self.set_focus(Focus::Page);
        self.mark();
    }
    /// Look for what the line for finding says, from what is seen on.
    fn look(&mut self) {
        if self.find.is_some() {
            let words = self.words();
            let first = self.first_seen();
            if let Some(f) = &mut self.find {
                f.found = words.find(f.field.text());
                f.at = first.map_or(0, |n| f.found.partition_point(|r| words.item(r.start).is_some_and(|i| i < n)));
                if f.at == f.found.len() {
                    f.at = 0;
                }
            }
        }
        self.mark();
    }
    /// The first text that is seen now.
    fn first_seen(&self) -> Option<usize> {
        let t = self.b.tab()?;
        t.scene.items.iter().position(|i| matches!(i, Item::Text { text } if text.y > t.scroll.1))
    }
    fn step(&mut self, by: isize) {
        let Some(f) = &mut self.find else { return };
        if f.found.is_empty() {
            return;
        }
        f.at = (f.at as isize + by).rem_euclid(f.found.len() as isize) as usize;
        self.show_found();
    }
    fn show_found(&mut self) {
        self.mark();
        let words = self.words();
        let Some(at) = self.find.as_ref().and_then(|f| words.item(f.found.get(f.at)?.start)) else { return };
        let Some(scene) = self.scene() else { return };
        let mut y = None;
        // Where it is seen now: what sticks to the window is not where the page has it.
        self.walk(&scene, |n, item, place| {
            if let Item::Text { text } = item {
                if n == at {
                    y = Some(place.y(text.y));
                }
            }
        });
        self.bring(y);
    }

    // ---- Links by the keyboard ----

    /// Go to the next link, or to the one before. From nowhere it is the first one that is seen.
    fn next_link(&mut self, by: isize) {
        let Some(scene) = self.scene() else { return };
        let to = |n: usize| scene.items.get(n).and_then(stop_of).map(|s| s.1);
        let now = self.stop.and_then(to);
        let next = match self.stop {
            None => {
                let (port, mut first) = (self.port(), None);
                self.walk(&scene, |n, item, place| {
                    if let Some((at, _)) = stop_of(item) {
                        let a = place.area(at);
                        let seen = a.y >= port.y && a.y < port.y + port.h && draw::meet(a, place.clip).w > 0;
                        if seen && (first.is_none() || by < 0) {
                            first = Some(n);
                        }
                    }
                });
                first
            }
            Some(at) if by > 0 => (at + 1..scene.items.len()).find(|n| to(*n).is_some_and(|t| Some(t) != now)),
            // The first piece of the one before, which can stand in two lines.
            Some(at) => (0..at).rev().find(|n| to(*n).is_some_and(|t| Some(t) != now)).map(|end| {
                let own = to(end);
                (0..end).rev().filter(|n| to(*n).is_some()).take_while(|n| to(*n) == own).last().unwrap_or(end)
            }),
        };
        (self.stop, self.pressed) = (next, None);
        let Some(next) = next else {
            self.hover = None;
            return self.set_focus(Focus::Address);
        };
        let mut y = None;
        self.walk(&scene, |n, item, place| if let (Some((at, _)), true) = (stop_of(item), n == next) { y = Some(place.y(at[1])) });
        self.bring(y);
        self.hover = self.link(&Hit { link: to(next).and_then(|t| t.ok()).map(|t| t as usize), ..Hit::default() });
    }
    /// Scroll so that this height in the window is well inside of it.
    fn bring(&mut self, y: Option<i32>) {
        let (port, scale) = (self.port(), self.page_scale());
        if let Some(y) = y.filter(|y| *y < port.y + port.h / 10 || *y > port.y + port.h * 9 / 10) {
            let now = self.b.tab().map_or(0.0, |t| t.scroll.1);
            self.goal = Some(now + (y - port.y - port.h / 3) as f32 / scale);
        }
    }
    /// Where the pieces of the link are that the keyboard is at.
    fn stop_areas(&self) -> Vec<Area> {
        let (Some(stop), Some(scene)) = (self.stop, self.scene()) else { return Vec::new() };
        let Some((_, own)) = scene.items.get(stop).and_then(stop_of) else { return Vec::new() };
        let (mut out, mut ended) = (Vec::new(), false);
        self.walk(&scene, |n, item, place| if let Some((at, to)) = stop_of(item) {
            ended |= n > stop && to != own;
            if n >= stop && !ended {
                let a = place.area(at);
                out.push(Area::new(a.x - 3, a.y - 2, a.w + 6, a.h + 4));
            }
        });
        out
    }

    // ---- Going places ----

    fn submit(&mut self) {
        let text = self.address.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        // A very long address does not stand there as a whole.
        let same = self.b.tab().and_then(|t| t.url()).filter(|u| readable(u) == text).cloned();
        if let Some(url) = same {
            self.shown.push('\0');
            self.set_focus(Focus::Page);
            return self.b.go(self.b.shown, url);
        }
        match breener_url::typed(&text) {
            Some(url) => {
                self.shown.push('\0');
                self.set_focus(Focus::Page);
                self.b.go(self.b.shown, url);
            }
            None => self.toast = Some("This is not an address. Breener does not send what you type to a search engine.".into()),
        }
    }
    /// Go where the page leads. It may not lead everywhere.
    fn open(&mut self, url: &str, behind: bool, ui: &mut Ui) {
        let Some(url) = Url::parse(url) else { return };
        if let Err(why) = self.b.follow(url, behind) {
            self.toast = Some(why.split('\n').collect::<Vec<_>>().join(". "));
            ui.timer(TOAST, 6000, 0);
        }
    }
    fn new_tab(&mut self) {
        self.b.open(None, true);
        self.find = None;
        self.shown.push('\0');
        self.focus = Focus::Address;
    }
    fn close_tab(&mut self, at: usize, ui: &mut Ui) {
        self.b.close(at);
        if self.b.tabs.is_empty() {
            ui.quit();
        }
    }
    fn show_tab(&mut self, at: usize) {
        if at < self.b.tabs.len() {
            self.b.shown = at;
            self.find = None;
            self.focus = if self.b.tabs[at].url().is_none() { Focus::Address } else { Focus::Page };
        }
    }
    fn zoom(&mut self, zoom: f32, ui: &mut Ui) {
        self.b.zoom(self.b.shown, zoom);
        self.say(format!("{:.0}%", zoom * 100.0), ui);
    }
    fn say(&mut self, text: String, ui: &mut Ui) {
        self.toast = Some(text);
        ui.timer(TOAST, 1500, 0);
    }
    fn act(&mut self, a: Action, ui: &mut Ui) {
        match a {
            Action::OpenLink(url) => self.open(&url, false, ui),
            Action::OpenBehind(url) => self.open(&url, true, ui),
            Action::Copy(text) => {
                let done = libbui::clipboard::connected().is_some_and(|c| c.set(&text));
                self.say(if done { "Copied" } else { "The clipboard did not take it" }.into(), ui);
            }
            Action::Travel(by) => self.b.travel(self.b.shown, by),
            Action::Reload => self.b.reload(self.b.shown),
            Action::All => self.choose_all(),
            Action::Choose(n) => self.b.act(ToPage::Chose { option: Some(n) }),
        }
    }
    fn choose_all(&mut self) {
        let n = self.words().len();
        self.chosen = Some((0, n));
        self.mark();
    }

    /// Scroll by this much, softly.
    fn glide(&mut self, by: f32) {
        let Some(t) = self.b.tab().filter(|t| !t.scene.still[1]) else { return };
        let most = (t.scene.h - self.b.room(self.b.shown).1).max(0.0);
        self.goal = Some((self.goal.unwrap_or(t.scroll.1) + by).clamp(0.0, most));
    }
    fn scroll(&mut self, dx: f32, dy: f32, phase: Phase) -> bool {
        let hit = self.hit(self.at.0, self.at.1);
        let at = self.b.shown;
        let Some(t) = self.b.tab_mut() else { return false };
        let (dx, dy, still) = (dx / t.zoom, dy / t.zoom, t.scene.still);
        // A part that scrolls by itself takes what it can.
        if let Some((id, most)) = hit.scroller {
            let now = t.scrollers.get(&id).copied().unwrap_or_default();
            let next = ((now.0 - dx).clamp(0.0, most.0.max(0.0)), (now.1 - dy).clamp(0.0, most.1.max(0.0)));
            if (next.1 - now.1).abs() > 0.01 || dy == 0.0 && (next.0 - now.0).abs() > 0.01 {
                self.b.scroll_part(at, id, next);
                return true;
            }
        }
        let (sx, sy) = t.scroll;
        if phase == Phase::Step && dy != 0.0 {
            self.glide(-dy * 2.0);
            return true;
        }
        self.goal = None;
        // Fingers that go down are not meant to go across.
        let across = dx.abs() > dy.abs() && !still[0] && self.b.scroll_across(at, sx - dx);
        let down = dy != 0.0 && !still[1] && self.b.scroll_to(at, sy - dy);
        across || down
    }

    // ---- The scroll bar ----

    /// The thumb of the page's scroll bar in the window.
    fn bar_rect(&self) -> Option<Rect> {
        let t = self.b.tab()?;
        let (room, page) = (self.b.room(self.b.shown).1, self.page());
        if t.scene.h <= room + 0.5 || t.scene.still[1] {
            return None;
        }
        let high = (page.h as f32 * room / t.scene.h).max(36.0).min(page.h as f32 - 4.0);
        // The part comes first, as a page can be so long that nothing may be multiplied with it.
        let y = (page.h as f32 - 4.0 - high) * (t.scroll.1 / (t.scene.h - room)).clamp(0.0, 1.0);
        Some(Rect::new(page.right() - 10, page.y + 2 + y as i32, 8, high as i32))
    }
    fn drag_thumb(&mut self, y: i32, held: f32) {
        let Some(r) = self.bar_rect() else { return };
        let (page, room) = (self.page(), self.b.room(self.b.shown).1);
        let Some(t) = self.b.tab() else { return };
        let part = (y as f32 - held - page.y as f32 - 2.0) / (page.h as f32 - 4.0 - r.h as f32).max(1.0);
        let to = part.clamp(0.0, 1.0) * (t.scene.h - room);
        self.goal = None;
        self.b.scroll_to(self.b.shown, to);
    }

    // ---- Events ----

    fn pointer(&mut self, i: &InputState, ui: &mut Ui) -> bool {
        if let Some((menu, _)) = &mut self.menu {
            let event = menu.update(i);
            let changed = menu.last_update_redraw();
            return self.menu_said(event, ui) || changed;
        }
        let at = (i.mouse_x, i.mouse_y);
        self.at = at;
        let mut changed = false;
        // Buttons first.
        for n in 0..4 {
            let b = [&mut self.back, &mut self.forward, &mut self.reload, &mut self.add].into_iter().nth(n);
            let Some(b) = b else { continue };
            let event = b.update(i);
            changed |= b.last_update_redraw();
            if event == WidgetEvent::Clicked {
                let loading = self.b.tab().is_some_and(|t| t.loading);
                match n {
                    0 => self.b.travel(self.b.shown, -1),
                    1 => self.b.travel(self.b.shown, 1),
                    2 if loading => self.b.stop(self.b.shown),
                    2 => self.b.reload(self.b.shown),
                    _ => self.new_tab(),
                }
                return true;
            }
        }
        self.tooltip.update(i, [&self.back, &self.forward, &self.reload, &self.add].into_iter().map(IconButton::hint).collect::<Vec<Hint<'_>>>());
        changed |= self.tooltip.last_update_redraw();
        // The row of tabs.
        if self.b.tabs.len() > 1 {
            match self.bar.update(i) {
                TabEvent::Selected(n) => {
                    self.show_tab(n);
                    return true;
                }
                TabEvent::Close(n) => {
                    self.close_tab(n, ui);
                    return true;
                }
                TabEvent::Moved { from, to } => {
                    let t = self.b.tabs.remove(from);
                    self.b.tabs.insert(to.min(self.b.tabs.len()), t);
                    let n = self.numbers.remove(from);
                    self.numbers.insert(to.min(self.numbers.len()), n);
                    self.b.shown = self.bar.selected();
                    return true;
                }
                TabEvent::Add => self.new_tab(),
                TabEvent::None => {}
            }
            changed |= self.bar.last_update_redraw();
        }
        // The address line.
        let inside = self.address.rect().contains(at.0, at.1);
        if i.mouse_pressed && inside && self.focus != Focus::Address {
            self.focus = Focus::Address;
            self.address.set_focused(true);
            self.fresh = true;
            changed = true;
        } else if i.mouse_pressed && !inside && self.focus == Focus::Address {
            self.set_focus(Focus::Page);
            changed = true;
        }
        if self.focus == Focus::Address {
            self.address.update(i);
            changed |= self.address.last_update_redraw();
            if i.mouse_released && std::mem::take(&mut self.fresh) && self.address.selection().is_none() {
                self.address.select(self.address.len(), 0);
                changed = true;
            }
        }
        // The line for finding.
        if let Some(f) = &mut self.find {
            let inside = f.rect.contains(at.0, at.1);
            if i.mouse_pressed && inside {
                self.focus = Focus::Find;
                f.field.set_focused(true);
            }
            f.field.update(i);
            let (up, down, close) = (f.up.update(i), f.down.update(i), f.close.update(i));
            changed |= f.field.last_update_redraw() || f.up.last_update_redraw() || f.down.last_update_redraw() || f.close.last_update_redraw() || i.mouse_pressed && inside;
            if up == WidgetEvent::Clicked {
                self.step(-1);
            } else if down == WidgetEvent::Clicked {
                self.step(1);
            } else if close == WidgetEvent::Clicked {
                self.close_find();
                return true;
            }
            if inside && self.press.is_none() {
                return changed | self.hover.take().is_some();
            }
        }
        if self.b.tab().is_some_and(|t| t.gone) {
            let clicked = self.again.update(i) == WidgetEvent::Clicked;
            if clicked {
                self.b.reload(self.b.shown);
            }
            return changed | clicked | self.again.last_update_redraw();
        }
        changed | self.pointer_in_page(i, at, ui)
    }

    fn pointer_in_page(&mut self, i: &InputState, at: (i32, i32), ui: &mut Ui) -> bool {
        let mut changed = false;
        if let Some(held) = self.thumb {
            if i.mouse_down {
                self.drag_thumb(at.1, held);
            } else {
                self.thumb = None;
            }
            return true;
        }
        let page = self.page();
        let inside = page.contains(at.0, at.1);
        if i.mouse_pressed && inside {
            if let Some(r) = self.bar_rect().filter(|_| at.0 >= page.right() - 14) {
                if r.contains(r.x, at.1) {
                    self.thumb = Some((at.1 - r.y) as f32);
                } else {
                    self.glide(self.b.room(self.b.shown).1 * if at.1 < r.y { -0.9 } else { 0.9 });
                }
                return true;
            }
        }
        let hit = self.hit(at.0, at.1);
        let link = self.link(&hit);
        let hears = self.b.tab().map(|t| t.hears()).unwrap_or_default();
        let own = self.b.tab().filter(|_| hears.pointer).map(|t| t.cursor().to_owned()).filter(|c| !matches!(&**c, "" | "auto"));
        if let Some(own) = own.filter(|_| inside && self.press.as_ref().is_none_or(|p| !p.moved)) {
            pointer::want(shape_of(&own));
        } else if inside && self.press.as_ref().is_none_or(|p| !p.moved) {
            pointer::want(if link.is_some() || hit.press.is_some() { Shape::Hand } else if hit.text { Shape::Text } else { Shape::Arrow });
        } else if self.press.is_some() {
            pointer::want(Shape::Text);
        }
        if i.mouse_pressed && inside {
            self.goal = None;
            if self.focus != Focus::Page {
                self.set_focus(Focus::Page);
            }
            let near = (at.0 - self.clicks.2.0).abs() < 4 && (at.1 - self.clicks.2.1).abs() < 4;
            let many = if near && i.time_ms.saturating_sub(self.clicks.1) < 450 { self.clicks.0 % 3 + 1 } else { 1 };
            self.clicks = (many, i.time_ms, at);
            self.tell_pointer(Move::Down, at, 0, 1, ui);
            if hears.pointer && self.b.tab().is_some_and(|t| t.cursor() == "text") {
                // The text of a field is the page's own.
                changed |= self.chosen.take().is_some();
                self.mark();
                self.press = None;
            } else if let Some(n) = self.nearest(at.0, at.1) {
                let words = self.words();
                let held = ui.modifiers();
                let from = match (many, self.chosen) {
                    (1, Some((a, _))) if held.shift => a..a,
                    (1, _) => n..n,
                    (2, _) => words.word(n),
                    _ => words.block(n),
                };
                let before = self.chosen.take();
                let to = if many == 1 { n } else { from.end };
                self.chosen = Some((from.start, to)).filter(|c| c.0 != c.1);
                changed |= self.chosen != before;
                self.press = Some(Press { at, link: link.clone(), what: hit.press, from, moved: false });
                if changed {
                    self.mark();
                }
            } else {
                self.press = Some(Press { at, link: link.clone(), what: hit.press, from: 0..0, moved: false });
            }
        } else if i.mouse_down {
            if let Some(p) = &mut self.press {
                p.moved |= (at.0 - p.at.0).abs() > 3 || (at.1 - p.at.1).abs() > 3;
                if p.moved && p.link.is_none() {
                    changed |= self.stretch(at);
                }
            }
        }
        if !i.mouse_pressed && !i.mouse_released && (inside || self.over || i.mouse_down) {
            self.tell_pointer(if inside || i.mouse_down { Move::Move } else { Move::Leave }, at, 0, i.mouse_down.into(), ui);
        }
        self.over = inside;
        if i.mouse_released && hears.pointer {
            self.tell_pointer(Move::Up, at, 0, 0, ui);
            self.press = None;
        }
        if i.mouse_released {
            if let Some(p) = self.press.take() {
                if let Some(what) = p.what.filter(|w| Some(*w) == hit.press && !p.moved && self.clicks.0 == 1) {
                    self.chosen = None;
                    self.mark();
                    self.b.press(what);
                    return true;
                }
                if let Some(to) = p.link.filter(|l| Some(l) == link.as_ref() && !p.moved && self.clicks.0 == 1) {
                    let held = ui.modifiers();
                    self.chosen = None;
                    self.mark();
                    self.open(&to, held.logo || held.ctrl, ui);
                    return true;
                }
            }
        }
        let link = link.filter(|_| inside);
        if link != self.hover {
            self.hover = link;
            changed = true;
        }
        changed
    }
    /// Tell the page what the pointer does, if it wants to know.
    fn tell_pointer(&mut self, what: Move, at: (i32, i32), button: u8, buttons: u8, ui: &Ui) {
        let Some(t) = self.b.tab().filter(|t| t.hears().pointer) else { return };
        let (page, zoom) = (self.page(), t.zoom);
        let m = ui.modifiers();
        let held = Held { shift: m.shift, ctrl: m.ctrl, alt: m.alt, logo: m.logo };
        let at = ((at.0 - page.x) as f32 / zoom, (at.1 - page.y) as f32 / zoom);
        let many = if matches!(what, Move::Down | Move::Up) { self.clicks.0 as u8 } else { 0 };
        self.b.act(ToPage::Pointer { what, at, button, buttons, many, held });
    }
    /// What the page said that is for the window to do.
    fn hear(&mut self, ui: &mut Ui) {
        while let Some(said) = self.b.said.pop_front() {
            match said {
                Said::Key(taken) => {
                    if let Some(k) = self.keys.pop_front().filter(|_| !taken) {
                        self.page_key(&k.input(), ui);
                    }
                }
                Said::Wheel(taken) => {
                    if let Some((dx, dy, phase)) = self.wheels.pop_front().filter(|_| !taken) {
                        self.scroll(dx, dy, phase);
                    }
                }
                Said::Menu(taken) => {
                    if let Some((x, y)) = self.menu_at.take().filter(|_| !taken) {
                        self.open_menu(x, y);
                    }
                }
                Said::Copy(text) => self.act(Action::Copy(text), ui),
                Said::Choose(at, options) => {
                    let (page, zoom) = (self.page(), self.b.tab().map_or(1.0, |t| t.zoom));
                    // The page can say any place.
                    let inside = |n: f32, most: i32| ((n * zoom) as i32).clamp(0, most.max(0));
                    let place = Rect::new(page.x + inside(at[0], page.w), page.y + inside(at[1], page.h), inside(at[2], page.w), inside(at[3], page.h));
                    let mut items = Vec::new();
                    let mut actions = Vec::new();
                    for (n, (text, (is, can))) in options.into_iter().enumerate().take(2000) {
                        actions.push(Action::Choose(n as u32));
                        let label = text.into_bytes();
                        items.push(if can { MenuItem::checkable(label, actions.len() as _, Shortcut::NONE, is) } else { MenuItem::disabled(label, actions.len() as _, Shortcut::NONE) });
                    }
                    if !items.is_empty() {
                        self.menu = Some((ContextMenu::open_under(items, place, 2, Rect::new(0, 0, self.size.0, self.size.1), Theme::active()), actions));
                    }
                }
            }
        }
    }
    /// Choose the text from where the press began to here.
    fn stretch(&mut self, at: (i32, i32)) -> bool {
        let Some(n) = self.nearest(at.0, at.1) else { return false };
        let (many, words) = (self.clicks.0, self.words());
        let Some(p) = &self.press else { return false };
        let own = match many {
            1 => n..n,
            2 => words.word(n),
            _ => words.block(n),
        };
        let new = if own.start < p.from.start { (p.from.end, own.start) } else { (p.from.start, own.end.max(p.from.end)) };
        let changed = self.chosen != Some(new);
        self.chosen = Some(new);
        if changed {
            self.mark();
        }
        changed
    }

    fn menu_said(&mut self, event: MenuEvent, ui: &mut Ui) -> bool {
        match event {
            MenuEvent::None => false,
            MenuEvent::Closed => {
                if self.menu.take().is_some_and(|m| m.1.iter().any(|a| matches!(a, Action::Choose(_)))) {
                    self.b.act(ToPage::Chose { option: None });
                }
                true
            }
            MenuEvent::Activated(n) => {
                if let Some((_, mut all)) = self.menu.take() {
                    let n = (n as usize).saturating_sub(1);
                    if n < all.len() {
                        let a = all.swap_remove(n);
                        self.act(a, ui);
                    }
                }
                true
            }
        }
    }
    fn open_menu(&mut self, x: i32, y: i32) -> bool {
        self.tooltip.hide();
        let mut items = Vec::new();
        let mut actions = Vec::new();
        let mut add = |label: &str, key: Shortcut, on: bool, a: Action| {
            actions.push(a);
            let item = if on { MenuItem::new } else { MenuItem::disabled };
            items.push(item(label.as_bytes().to_vec(), actions.len() as _, key));
        };
        let Some(t) = self.b.tab() else { return false };
        let (at, count) = (t.at as isize, t.history.len() as isize);
        let named = |n: isize| t.history.get(n as usize).map(|e| if e.title.is_empty() { readable(&e.url) } else { e.title.clone() }).unwrap_or_default();
        let near = |r: Rect| r.contains(x, y);
        let theme = Theme::active();
        let short = |s: String| text::fit(&s, 320, theme.text.body, theme).into_owned();
        if near(self.back.rect) {
            (0..at).rev().take(15).for_each(|n| add(&short(named(n)), Shortcut::NONE, true, Action::Travel(n - at)));
        } else if near(self.forward.rect) {
            (at + 1..count).take(15).for_each(|n| add(&short(named(n)), Shortcut::NONE, true, Action::Travel(n - at)));
        } else if self.page().contains(x, y) {
            let (has_url, can_copy) = (t.url().is_some(), self.chosen.filter(|c| c.0 != c.1));
            if let Some(url) = self.link(&self.hit(x, y)) {
                add("Open Link", Shortcut::NONE, true, Action::OpenLink(url.clone()));
                add("Open Link in New Tab", Shortcut::NONE, true, Action::OpenBehind(url.clone()));
                add("Copy Link", Shortcut::NONE, true, Action::Copy(url));
            } else {
                add("Back", Shortcut::cmd(b'['), at > 0, Action::Travel(-1));
                add("Forward", Shortcut::cmd(b']'), at + 1 < count, Action::Travel(1));
                add("Reload", Shortcut::cmd(b'r'), has_url, Action::Reload);
            }
            let text = can_copy.map(|(a, b)| self.words.as_ref().map(|w| w.text(a.min(b)..a.max(b))).unwrap_or_default());
            add("Copy", standard::COPY, text.is_some(), Action::Copy(text.unwrap_or_default()));
            add("Select All", standard::SELECT_ALL, has_url, Action::All);
        }
        if items.is_empty() {
            return false;
        }
        self.menu = Some((ContextMenu::open(items, (x, y), Rect::new(0, 0, self.size.0, self.size.1), theme), actions));
        true
    }

    /// The keys that mean the same wherever the keyboard is. None says that the key is another one.
    fn chord(&mut self, k: &KeyInput<'_>, ui: &mut Ui) -> Option<bool> {
        let is = |s: Shortcut| s.matches(k);
        let at = self.b.shown;
        if k.key == Key::Tab && k.ctrl {
            let n = self.b.tabs.len();
            self.show_tab((at + if k.shift { n - 1 } else { 1 }) % n.max(1));
            return Some(true);
        }
        if is(Shortcut::cmd(b'l')) {
            self.set_focus(Focus::Address);
            self.address.select(self.address.len(), 0);
        } else if is(Shortcut::cmd(b't')) {
            self.new_tab();
        } else if is(Shortcut::cmd_shift(b't')) {
            if let Some(e) = self.b.closed.pop() {
                self.b.reopen(e);
                self.focus = Focus::Page;
            }
        } else if is(standard::CLOSE) {
            self.close_tab(at, ui);
        } else if is(standard::QUIT) {
            ui.quit();
        } else if is(Shortcut::cmd(b'r')) || k.key == Key::F(5) {
            self.b.reload(at);
        } else if is(Shortcut::cmd(b'[')) {
            self.b.travel(at, -1);
        } else if is(Shortcut::cmd(b']')) {
            self.b.travel(at, 1);
        } else if is(Shortcut::cmd_shift(b'[')) || is(Shortcut::cmd_shift(b']')) {
            let n = self.b.tabs.len().max(1);
            self.show_tab((at + if is(Shortcut::cmd_shift(b'[')) { n - 1 } else { 1 }) % n);
        } else if is(Shortcut::cmd(b'f')) {
            self.open_find(ui);
        } else if is(Shortcut::cmd(b'g')) || is(Shortcut::cmd_shift(b'g')) {
            if self.find.is_none() {
                self.open_find(ui);
            }
            self.step(if k.shift { -1 } else { 1 });
        } else if is(Shortcut::cmd(b'+')) || is(Shortcut::cmd(b'=')) || is(Shortcut::cmd_shift(b'=')) {
            let now = self.b.tab().map_or(1.0, |t| t.zoom);
            self.zoom(ZOOMS.into_iter().find(|z| *z > now + 0.01).unwrap_or(5.0), ui);
        } else if is(standard::ZOOM_OUT) {
            let now = self.b.tab().map_or(1.0, |t| t.zoom);
            self.zoom(ZOOMS.into_iter().rev().find(|z| *z < now - 0.01).unwrap_or(0.3), ui);
        } else if is(standard::ZOOM_RESET) {
            self.zoom(1.0, ui);
        } else if let Some(n) = (b'1'..=b'9').find(|n| is(Shortcut::cmd(*n))) {
            let last = self.b.tabs.len().saturating_sub(1);
            self.show_tab(if n == b'9' { last } else { usize::from(n - b'1') });
        } else {
            return None;
        }
        Some(true)
    }

    fn key(&mut self, k: &KeyInput<'_>, ui: &mut Ui) -> bool {
        if let Some((menu, _)) = &mut self.menu {
            let event = menu.key(k);
            self.menu_said(event, ui);
            return true;
        }
        self.tooltip.hide();
        if k.key != Key::Escape {
            if let Some(done) = self.chord(k, ui) {
                return done;
            }
        }
        match self.focus {
            Focus::Address => {
                match k.key {
                    Key::Escape => {
                        self.shown.push('\0');
                        self.set_focus(Focus::Page);
                    }
                    Key::Tab => self.set_focus(Focus::Page),
                    _ => {
                        let event = self.address.key(k);
                        if event == TextEvent::Submitted {
                            self.submit();
                        } else if event == TextEvent::Changed {
                            self.toast = None;
                        }
                    }
                }
                return true;
            }
            Focus::Find => {
                let Some(f) = &mut self.find else { return false };
                match k.key {
                    Key::Escape => self.close_find(),
                    Key::Enter => self.step(if k.shift { -1 } else { 1 }),
                    Key::Tab => self.set_focus(Focus::Page),
                    _ => {
                        if f.field.key(k) == TextEvent::Changed {
                            self.look();
                            self.show_found();
                        }
                    }
                }
                return true;
            }
            Focus::Page => {}
        }
        let hears = self.b.tab().map(|t| t.hears()).unwrap_or_default();
        if hears.pointer {
            if hears.field && standard::PASTE.matches(k) {
                if let Some(text) = libbui::clipboard::connected().and_then(|c| c.get()) {
                    self.b.act(ToPage::Insert { text });
                }
                return false;
            }
            let own = !hears.field && (standard::COPY.matches(k) || standard::SELECT_ALL.matches(k));
            if !own {
                let (key, code) = named(k);
                let held = || Held { shift: k.shift, ctrl: k.ctrl, alt: k.alt, logo: k.logo };
                self.keys.push_back(Asked::of(k));
                self.b.act(ToPage::Key { down: true, key: key.clone(), code: code.clone(), held: held(), again: false });
                // The desktop does not say when a key comes up.
                self.b.act(ToPage::Key { down: false, key, code, held: held(), again: false });
                return false;
            }
        }
        self.page_key(k, ui)
    }
    /// What a key does to a page that did nothing with it itself.
    fn page_key(&mut self, k: &KeyInput<'_>, ui: &mut Ui) -> bool {
        let room = self.b.room(self.b.shown).1;
        let line = k.logo || k.ctrl;
        match k.key {
            _ if standard::COPY.matches(k) => {
                if self.copy() {
                    self.say("Copied".into(), ui);
                }
            }
            _ if standard::SELECT_ALL.matches(k) => self.choose_all(),
            Key::Left if line || k.alt => self.b.travel(self.b.shown, -1),
            Key::Right if line || k.alt => self.b.travel(self.b.shown, 1),
            Key::Home => self.glide(f32::NEG_INFINITY),
            Key::End => self.glide(f32::INFINITY),
            Key::Up if line => self.glide(f32::NEG_INFINITY),
            Key::Down if line => self.glide(f32::INFINITY),
            Key::Up => self.glide(-60.0),
            Key::Down => self.glide(60.0),
            Key::PageUp => self.glide(-room * 0.9),
            Key::PageDown => self.glide(room * 0.9),
            Key::Space if types_text(k) => self.glide(room * if k.shift { -0.9 } else { 0.9 }),
            Key::Left => return self.b.tab().filter(|t| !t.scene.still[0]).map(|t| t.scroll.0).is_some_and(|x| self.b.scroll_across(self.b.shown, x - 60.0)),
            Key::Right => return self.b.tab().filter(|t| !t.scene.still[0]).map(|t| t.scroll.0).is_some_and(|x| self.b.scroll_across(self.b.shown, x + 60.0)),
            Key::Tab => self.next_link(if k.shift { -1 } else { 1 }),
            Key::Enter if self.stop.is_some() => {
                let what = self.stop.and_then(|n| stop_of(self.scene()?.items.get(n)?)?.1.err());
                self.pressed = what;
                if let Some(what) = what {
                    self.b.press(what);
                    return true;
                }
                let link = self.hover.clone();
                self.stop = None;
                if let Some(link) = link {
                    self.open(&link, line, ui);
                }
            }
            Key::Escape => {
                if self.find.is_some() {
                    self.close_find();
                } else if self.b.tab().is_some_and(|t| t.loading) {
                    self.b.stop(self.b.shown);
                } else {
                    (self.chosen, self.toast, self.stop, self.pressed) = (None, None, None, None);
                    self.mark();
                }
            }
            _ => return false,
        }
        true
    }

    fn frame(&mut self, elapsed: u64) -> bool {
        let mut changed = false;
        if let Some(goal) = self.goal {
            let now = self.b.tab().map_or(0.0, |t| t.scroll.1);
            let goal = goal.clamp(0.0, self.b.tab().map_or(0.0, |t| (t.scene.h - self.b.room(self.b.shown).1).max(0.0)));
            let next = now + (goal - now) * (1.0 - (-(elapsed.min(100) as f32) / 70.0).exp());
            let end = (goal - next).abs() < 0.4;
            changed |= self.b.scroll_to(self.b.shown, if end { goal } else { next });
            if end {
                self.goal = None;
            }
        }
        if self.press.as_ref().is_some_and(|p| p.moved && p.link.is_none()) {
            // The pointer pulls the page along when it chooses text beyond its edge.
            let (at, page) = (self.at, self.page());
            let over = if at.1 < page.y { at.1 - page.y } else { (at.1 - page.bottom()).max(0) };
            if over != 0 {
                let y = self.b.tab().map_or(0.0, |t| t.scroll.1);
                self.b.scroll_to(self.b.shown, y + over as f32 * elapsed.min(100) as f32 / 60.0);
                self.stretch((at.0, at.1.clamp(page.y, page.bottom() - 1)));
                changed = true;
            }
        }
        changed
    }

    fn handle(&mut self, event: &UiEvent<'_>, ui: &mut Ui) -> bool {
        match *event {
            UiEvent::Layout => {
                self.lay_out(ui);
                self.menu = None;
                let bell = breengel::system::types::Fd::from_raw(self.b.bell().as_raw_fd() as u64);
                ui.poll_on(vec![breengel::system::io::PollFd::new(bell, breengel::system::io::poll_events::POLLIN)]);
                true
            }
            UiEvent::Poll => {
                let changed = self.b.listen();
                self.hear(ui);
                changed
            }
            UiEvent::Pointer(i) => self.pointer(&i, ui),
            UiEvent::SecondaryPress { x, y } => {
                if self.menu.is_none() && self.page().contains(x, y) && self.b.tab().is_some_and(|t| t.hears().menu) {
                    self.menu_at = Some((x, y));
                    self.tell_pointer(Move::Down, (x, y), 2, 2, ui);
                    self.tell_pointer(Move::Up, (x, y), 2, 0, ui);
                    return false;
                }
                self.open_menu(x, y)
            }
            UiEvent::OtherButton { button, pressed: false, x, y } if button == breengel::buttons::MIDDLE => {
                if let Some(url) = self.link(&self.hit(x, y)) {
                    self.open(&url, true, ui);
                    return true;
                }
                false
            }
            UiEvent::ScrollBy { dx, dy, phase } if self.menu.is_none() && self.b.tab().is_some_and(|t| t.hears().wheel) && self.page().contains(self.at.0, self.at.1) => {
                let (page, zoom) = (self.page(), self.b.tab().map_or(1.0, |t| t.zoom));
                let m = ui.modifiers();
                self.wheels.push_back((dx, dy, phase));
                let at = ((self.at.0 - page.x) as f32 / zoom, (self.at.1 - page.y) as f32 / zoom);
                self.b.act(ToPage::Wheel { at, by: (-dx / zoom, -dy / zoom), held: Held { shift: m.shift, ctrl: m.ctrl, alt: m.alt, logo: m.logo } });
                false
            }
            UiEvent::Key(k) => self.key(&k, ui),
            UiEvent::WindowFocus(has) => {
                self.focused = has;
                self.b.set_focused(has);
                true
            }
            UiEvent::Marked { text, selected } => {
                match (self.focus, &mut self.find) {
                    (Focus::Address, _) => self.address.set_marked(text, selected),
                    (Focus::Find, Some(f)) => f.field.set_marked(text, selected),
                    _ => return false,
                }
                true
            }
            UiEvent::ScrollBy { dx, dy, phase } => self.menu.is_none() && self.scroll(dx, dy, phase),
            UiEvent::Magnify { change, phase } => {
                if phase == Phase::Changed {
                    let now = self.b.tab().map_or(1.0, |t| t.zoom);
                    self.b.zoom(self.b.shown, now * (1.0 + change));
                    self.say(format!("{:.0}%", self.b.tab().map_or(1.0, |t| t.zoom) * 100.0), ui);
                }
                true
            }
            UiEvent::Frame { elapsed_ms } => self.frame(elapsed_ms),
            UiEvent::Timer { id: TOOLTIP, .. } => self.tooltip.tick(ui.now_ms()),
            UiEvent::Timer { id: TOAST, .. } => self.toast.take().is_some(),
            UiEvent::Timer { id: PROGRESS, .. } => self.b.tab().is_some_and(|t| t.loading),
            UiEvent::Open(path) => {
                if let Some(url) = Url::parse(&format!("file://{}", path.to_string_lossy().replace('%', "%25").replace('#', "%23").replace('?', "%3F"))) {
                    if self.b.tab().is_some_and(|t| t.url().is_none()) {
                        self.b.go(self.b.shown, url);
                    } else {
                        self.b.open(Some(url), true);
                    }
                    self.focus = Focus::Page;
                }
                true
            }
            UiEvent::FullScreen(_) => true,
            _ => false,
        }
    }

    // ---- Drawing ----

    fn draw_bar(&self, fb: &mut Surface, theme: &Theme) {
        drawing::fill_rect(fb, 0, 0, self.size.0, self.top(), theme.panel_bg);
        for b in [&self.back, &self.forward, &self.reload, &self.add] {
            b.draw(fb, theme);
        }
        self.address.draw(fb, theme);
        if self.b.tabs.len() > 1 {
            self.bar.draw(fb, theme);
        }
        let y = self.top() - 1;
        drawing::fill_rect(fb, 0, y, self.size.0, 1, theme.separator);
        if let Some((began, _)) = self.b.tab().filter(|t| t.loading).and_then(|t| Some((t.times.began?, t.number))) {
            // Nobody knows how long it takes: the line comes nearer to the end all the time.
            let part = 1.0 - (-began.elapsed().as_secs_f32() / 2.5 - 0.15).exp();
            drawing::fill_rect(fb, 0, y - 1, (self.size.0 as f32 * part) as i32, 2, theme.accent);
        }
    }
    fn draw_over(&self, fb: &mut Surface, theme: &Theme) {
        let page = self.page();
        if let Some(r) = self.bar_rect() {
            let color = if self.thumb.is_some() { theme.scroll_thumb_active } else { theme.scroll_thumb };
            drawing::rounded_rect(fb, r.x, r.y, r.w, r.h, r.w / 2, color);
        }
        let high = theme.control_height;
        let bubble = |fb: &mut Surface, s: &str, middle: bool| {
            let size = theme.text.small;
            let s = text::fit_middle(s, page.w - 60, size, theme);
            let w = text::text_width_at(s.as_bytes(), size, theme) + 20;
            let r = Rect::new(if middle { page.center_x() - w / 2 } else { 8 }, page.bottom() - high - if middle { 24 } else { 8 }, w, high - 4);
            draw_floating(fb, &r, theme);
            text::draw_in(fb, &s, &r, Align::Center, size, theme.text_primary, theme);
        };
        if let Some(t) = self.b.tab().filter(|t| t.gone) {
            let r = Rect::new(page.center_x() - 200, page.center_y() - 60, 400, 130);
            draw_floating(fb, &r, theme);
            let line = |y: i32| Rect::new(r.x + 20, r.y + y, r.w - 40, 24);
            let why = match t.notice {
                Some(why) => why.to_owned(),
                None => format!("Its process ended. Nothing but {} is affected.", t.url().map(Url::shown_host).unwrap_or_default()),
            };
            text::draw_in(fb, "This page stopped", &line(16), Align::Center, theme.text.heading, theme.text_primary, theme);
            text::draw_in(fb, &text::fit(&why, r.w - 40, theme.text.small, theme), &line(44), Align::Center, theme.text.small, theme.text_secondary, theme);
            self.again.draw(fb, theme);
        }
        if let Some(f) = &self.find {
            draw_floating(fb, &f.rect, theme);
            f.field.draw(fb, theme);
            let count = match f.found.len() {
                0 if f.field.is_empty() => String::new(),
                0 => "None".into(),
                n => format!("{} of {n}", f.at + 1),
            };
            let r = Rect::new(f.field.rect().right() + 4, f.rect.y, f.up.rect.x - f.field.rect().right() - 8, f.rect.h);
            text::draw_in(fb, &count, &r, Align::Center, theme.text.small, theme.text_secondary, theme);
            for b in [&f.up, &f.down, &f.close] {
                b.draw(fb, theme);
            }
        }
        if let Some(t) = &self.toast {
            bubble(fb, t, true);
        }
        if let Some(h) = &self.hover {
            // What does not fit is left out at the end, and never of the host.
            let (size, room) = (theme.text.small, page.w - 60);
            let all = Url::parse(h).map_or_else(String::new, |u| short(&u, room * 3 / 4, theme));
            bubble(fb, &text::fit(&all, room, size, theme), false);
        } else if let Some(to) = self.b.tab().and_then(|t| t.going()) {
            let room = page.w - 160;
            let fits = |t: &str| text::text_width_at(t.as_bytes(), theme.text.small, theme) <= room;
            bubble(fb, &format!("On its way to {}", if to.host.is_empty() { readable(to).chars().take(60).collect() } else { to.named(&fits) }), false);
        }
    }
}

impl App for Window {
    fn event(&mut self, event: &UiEvent<'_>, ui: &mut Ui) -> Handled {
        let changed = self.handle(event, ui);
        if changed {
            self.sync(ui);
        } else {
            self.animate(ui);
        }
        if let Some(wait) = self.tooltip.wake() {
            ui.timer(TOOLTIP, wait, 0);
        }
        if changed { Handled::Redraw } else { Handled::NoChange }
    }

    fn draw(&mut self, fb: &mut Surface, theme: &Theme) {
        if self.tools.check() {
            self.b.again();
        }
        self.b.rest_others();
        let (port, scale) = (self.port(), self.page_scale());
        let stops = self.stop_areas();
        let Self { b, tools, marks, .. } = self;
        if let Some(t) = b.tab_mut() {
            let scene = t.scene.clone();
            draw::draw(fb, tools, &mut t.brush, &scene, port, scale, t.scroll, &t.scrollers, marks);
            let line = (2 * self.scale).max(2);
            fb.push_clip(port);
            for a in stops {
                draw::round(fb, tools, a, [4 * self.scale; 4], Some([line; 4]), 0, [theme.accent.r, theme.accent.g, theme.accent.b, 255]);
            }
            fb.pop_clip();
        }
        self.draw_over(fb, theme);
        self.draw_bar(fb, theme);
        if let Some((menu, _)) = &self.menu {
            menu.draw(fb, theme);
        }
        self.tooltip.draw(fb, theme);
    }

    fn tree(&self) -> Tree {
        let clip = Rect::new(0, 0, self.size.0, self.size.1);
        let node = |key: &str, parent: Option<&str>, role: Role, name: &str, r: Rect| Node {
            key: key.into(), parent: parent.map(Into::into), role, name: name.into(), value: "".into(),
            bounds: r.as_tree_rect(), clip: clip.as_tree_rect(), flags: vec![Flag::Enabled, Flag::Visible],
        };
        let parent = Some("breener");
        let mut children = vec![
            self.back.tree_node("breener/back", parent, clip),
            self.forward.tree_node("breener/forward", parent, clip),
            self.reload.tree_node("breener/reload", parent, clip),
            self.add.tree_node("breener/add", parent, clip),
            self.address.tree_node("breener/address", parent, clip),
            node("breener/page", parent, Role::Canvas, &self.title, self.page()),
        ];
        if let Some(f) = &self.find {
            children.push(f.field.tree_node("breener/find", parent, clip));
        }
        Tree { root: node("breener", None, Role::Window, &self.title, clip), children }
    }

    fn close_keys(&self) -> bool {
        false
    }
    fn fine_scroll(&self) -> bool {
        true
    }
}

pub fn run(options: Options, addresses: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    Ok(app::run("Breener", SIZE, &mut Window::new(options, addresses)?)?)
}
