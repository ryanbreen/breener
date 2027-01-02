//! The window: the address line, the tabs, and the page between them and the pointer.

use crate::ask::{Ask, Form, Said, What};
use crate::browser::{self, Browser, Options, Pressed, Tab, Wish};
use crate::draw::{self, Mark, Place, Tools};
use crate::icons;
use crate::lists::{Do, Lists, Of};
use crate::own::State;
use crate::seen;
use crate::vault::{self, Vault};
use crate::words::Words;
use breener_page::scene::{Edit, Held, Item, Layer, Look, Move, Scene, ToPage};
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
use libbui::widget::file_picker::{FileKind, FilePicker, PickerEvent};
use libbui::widget::icon_button::IconButton;
use libbui::widget::menu_panel::{MenuEvent, MenuItem};
use libbui::widget::tab_bar::{TabBar, TabEvent};
use libbui::widget::text_field::{TextEvent, TextField};
use libbui::widget::tooltip::{Hint, Tooltip};
use libbui::widget::Widget;
use libbui::{drawing, Key, KeyInput, WidgetEvent};
use libgfx::surface::Rect as Area;
use std::collections::HashSet;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;

/// The window's size at first, in logical units.
pub const SIZE: (i32, i32) = (1180, 820);
const BAR: i32 = 42;
const GAP: i32 = 6;
const TOOLTIP: u64 = 1;
const TOAST: u64 = 2;
const PROGRESS: u64 = 3;
const BLINK: u64 = 4;
const KEEP: u64 = 5;
const FOLDERS: u64 = 6;
/// Nobody pastes more than this into a field.
const PASTED: usize = 4 << 20;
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

/// What is under the pointer in the page.
#[derive(Default)]
struct Hit {
    link: Option<usize>,
    /// What the page does something with, whether it wants all of the mouse, and how that looks.
    press: Option<(u32, bool, Look)>,
    text: bool,
    /// The innermost part that scrolls by itself, and how far it can.
    scroller: Option<(u32, (f32, f32))>,
}

enum Action {
    OpenLink(String, bool),
    OpenBehind(String, bool),
    Save(String),
    Edit(Edit),
    Paste,
    Fill,
    Private,
    Mark,
    Show(Of),
    Clear,
    Copy(String),
    Travel(isize),
    Reload,
    All,
}

/// What stands over the whole window and has the keyboard.
enum Talk {
    Ask(Ask),
    List(Lists),
    Files(Box<Files>),
}
/// Somebody chooses files for the field WHAT of a page.
struct Files {
    picker: FilePicker,
    reader: breengel::folders::Reader,
    /// When it was opened: letters that follow each other quickly are one name.
    since: std::time::Instant,
    load: u64,
    what: u32,
    many: bool,
    kinds: Vec<FileKind>,
    chosen: Vec<PathBuf>,
    /// Whether there are more, for a field that takes several.
    more: Option<Ask>,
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
    more: IconButton,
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
    tooltip: Tooltip,
    hover: Option<String>,
    press: Option<Press>,
    clicks: (u32, u64, (i32, i32)),
    /// Where the pointer is.
    at: (i32, i32),
    chosen: Option<(usize, usize)>,
    words: Option<Rc<Words>>,
    /// What the page has the mouse for until the button comes up, and where the page heard of it last.
    grab: Option<u32>,
    over: (Option<u32>, (i32, i32)),
    /// Whether the caret of the page is seen in this half of a second, and whether its clock runs.
    blink: (bool, bool),
    talk: Option<Talk>,
    vault: Option<Box<dyn Vault>>,
    /// A login that went out, to ask about when the next page is there.
    keep: Option<(String, String, String)>,
    /// The page that a password is to be offered to, as soon as its field is seen.
    offers: Option<u64>,
    never: HashSet<String>,
    /// Where files were chosen the last time.
    folder: Vec<u8>,
    /// Whether the page knows that it has the keyboard.
    told: bool,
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
    let (own, whole) = (url.squeezed(&fits), url.authority());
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
            b.open(breener_url::typed(a), true, false);
        }
        if !b.tabs.is_empty() {
            b.show(0);
        } else if !b.open_again() {
            b.open(None, true, false);
        }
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
            more: IconButton::new(none, "More", icons::menu),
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
            tooltip: Tooltip::new(none),
            hover: None,
            press: None,
            clicks: (0, 0, (0, 0)),
            at: (-1, -1),
            chosen: None,
            grab: None,
            over: (None, (-1, -1)),
            blink: (true, false),
            talk: None,
            vault: vault::of_system(),
            keep: None,
            offers: None,
            never: HashSet::new(),
            folder: Vec::new(),
            told: false,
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

    /// Keep passwords there, and not with the system.
    pub fn keep_passwords(&mut self, vault: Box<dyn Vault>) {
        self.vault = Some(vault);
    }
    /// What a script wants to know: the address, the title, what the message says, or what of a field is on the page.
    pub fn says(&self, what: &str) -> String {
        let t = self.b.tab();
        match what {
            "address" => t.and_then(|t| t.url()).map(Url::to_string).unwrap_or_default(),
            "title" => t.map(|t| t.title.clone()).unwrap_or_default(),
            "toast" => self.toast.clone().unwrap_or_default(),
            "clipboard" => libbui::clipboard::connected().and_then(|c| c.get()).unwrap_or_default(),
            "question" => match &self.talk {
                Some(Talk::Ask(a)) => a.dialog.title().to_owned(),
                Some(Talk::List(_)) => "a list".into(),
                Some(Talk::Files(_)) => "files".into(),
                None => String::new(),
            },
            _ => self.scene().map(|s| { let w = Words::of(&s); w.text(0..w.len()) }).unwrap_or_default(),
        }
    }

    /// The middle of a text on the page, for scripts.
    pub fn spot(&self, text: &str) -> Option<(i32, i32)> {
        let scene = self.scene()?;
        let words = Words::of(&scene);
        let mut marks = Vec::new();
        words.marks(words.find(text).first()?, [0; 4], &mut marks);
        let (m, mut spot) = (marks.first()?, None);
        self.walk(&scene, |n, item, place| {
            if let (Item::Text { text: t }, true) = (item, n == m.item) {
                let many = t.shown.chars().count().max(1) as f32;
                let middle = t.x + t.w * (m.from + m.to) as f32 / 2.0 / many;
                spot = Some((place.x(middle) / self.scale, place.y(t.y - t.size * 0.35) / self.scale));
            }
        });
        spot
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
        self.more.set_rect(Rect::new(self.size.0 - 8 - high, y, high, high));
        self.add.set_rect(Rect::new(self.size.0 - 10 - 2 * high, y, high, high));
        let sign = if self.is_private() { PRIVATE } else { 0 };
        let (left, right) = (8 + 3 * (high + 2) + GAP + sign, self.size.0 - 10 - 2 * high - GAP);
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
        let whole = self.whole();
        match &mut self.talk {
            Some(Talk::Ask(a)) => a.lay_out(whole),
            Some(Talk::List(l)) => l.lay_out(whole, theme),
            Some(Talk::Files(f)) => {
                f.picker.set_window(whole, theme);
                f.more.iter_mut().for_each(|a| a.lay_out(whole));
            }
            None => {}
        }
    }
    fn whole(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }
    fn is_private(&self) -> bool {
        self.b.tab().is_some_and(|t| t.private)
    }

    /// Make everything around the page agree with the tab that is seen.
    fn sync(&mut self, ui: &mut Ui) {
        let theme = Theme::active();
        let numbers: Vec<u64> = self.b.tabs.iter().map(|t| t.number).collect();
        // About how many letters a tab has room for: an address loses its start there, and not the end of its host.
        let room = (self.size.0 / (7 * self.b.tabs.len().max(1) as i32) - 6).clamp(10, 30) as usize;
        let labels: Vec<String> = self.b.tabs.iter().map(|t| match (&t.title, t.url()) {
            (title, _) if !title.is_empty() => title.clone(),
            (_, Some(url)) => url.squeezed(&|t| t.len() <= room),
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
        let Some(t) = self.b.tab() else { return };
        if self.seen.0 != t.number {
            self.goal = None;
            (self.chosen, self.press, self.hover) = (None, None, None);
            (self.grab, self.over.0) = (None, None);
            self.shown.push('\0');
            self.lay_out(ui);
        }
        let Some(t) = self.b.tab() else { return };
        if self.seen != (t.number, t.turn) {
            self.seen = (t.number, t.turn);
            self.words = None;
            self.chosen = None;
            // Another page can be under the pointer now.
            self.hover = self.hover.take().and_then(|_| self.link(&self.hit(self.at.0, self.at.1)));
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
        self.ask_next();
        let has = self.has_page();
        if has != self.told {
            self.told = has;
            self.b.seen(has);
        }
        let none = Rect::new(0, 0, 0, 0);
        let caret = match (&self.talk, &self.find, self.focus) {
            (Some(Talk::List(l)), ..) => l.caret().unwrap_or(none),
            (Some(_), ..) => none,
            (_, Some(f), Focus::Find) => f.field.caret(),
            (_, _, Focus::Address) => self.address.caret(),
            _ => self.page_caret().unwrap_or(none),
        };
        ui.set_caret(caret.x, caret.y, caret.w, caret.h);
        if has && self.b.tab().is_some_and(|t| t.hears().writes) {
            if !std::mem::replace(&mut self.blink.1, true) {
                ui.timer(BLINK, 500, 0);
            }
        } else {
            self.blink.0 = true;
        }
        if self.b.is_moved() {
            ui.timer(KEEP, 1000, 0);
        }
        self.animate(ui);
    }
    /// Whether the page has the keyboard.
    fn has_page(&self) -> bool {
        self.focused && self.focus == Focus::Page && self.talk.is_none()
    }
    /// Where the next letter comes in the page.
    fn page_caret(&self) -> Option<Rect> {
        let (scene, mut out) = (self.scene()?, None);
        self.walk(&scene, |_, item, place| if let Item::Caret { at, .. } = item {
            let a = place.area(at);
            out = Some(Rect::new(a.x / self.scale, a.y / self.scale, 1, a.h / self.scale));
        });
        out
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
                Item::Press { at, what, own, look } if inside(place.area(at)) => (hit.link, hit.press) = (None, Some((*what, *own, look.clone()))),
                Item::Text { text: t } => hit.text |= inside(place.area(&[t.x, t.y - t.size, t.w, t.size * 1.3])),
                Item::Begin { layer: Layer::Scroll { id, at, size } } => hit.scroller = Some((*id, (size.0 - at[2], size.1 - at[3]))),
                _ => {}
            }
        });
        hit
    }
    /// Where a place of the window is for the page, as it lists the thing WHAT, or on the page itself.
    fn local(&self, what: u32, x: i32, y: i32) -> (f32, f32) {
        let (x, y) = (x * self.scale, y * self.scale);
        let (port, scale) = (self.port(), self.page_scale());
        let scroll = self.b.tab().map_or((0.0, 0.0), |t| t.scroll);
        let mut out = ((x - port.x) as f32 / scale + scroll.0, (y - port.y) as f32 / scale + scroll.1);
        if let Some(scene) = self.scene().filter(|_| what != 0) {
            self.walk(&scene, |_, item, place| if matches!(item, Item::Press { what: w, .. } if *w == what) { out = place.back(x, y) });
        }
        out
    }
    /// Tell the page what the mouse does: over WHAT, at a place as it lists the thing FROM.
    fn touch(&mut self, on: Move, what: u32, from: u32, at: (i32, i32), many: u8, ui: &Ui) {
        let m = ui.modifiers();
        let held = Held { shift: m.shift, ctrl: m.ctrl, alt: m.alt, logo: m.logo };
        let at = self.local(from, at.0, at.1);
        self.blink.0 = true;
        self.b.touch(ToPage::Touch { what, on, at, many, held });
    }
    /// Whether the page lets nobody learn who followed this link.
    fn is_quiet(&self, hit: &Hit) -> u8 {
        let n = hit.link.map(|n| n as u32);
        self.b.tab().and_then(|t| t.scene.apart.iter().find(|a| Some(a.0) == n)).map_or(0, |a| a.1)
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

    /// Scroll so that this height in the window is well inside of it.
    fn bring(&mut self, y: Option<i32>) {
        let (port, scale) = (self.port(), self.page_scale());
        if let Some(y) = y.filter(|y| *y < port.y + port.h / 10 || *y > port.y + port.h * 9 / 10) {
            let now = self.b.tab().map_or(0.0, |t| t.scroll.1);
            self.goal = Some(now + (y - port.y - port.h / 3) as f32 / scale);
        }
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
    fn open(&mut self, url: &str, behind: bool, quiet: bool, ui: &mut Ui) {
        let Some(url) = Url::parse(url) else { return };
        if let Err(why) = self.b.follow(url, behind, quiet, true) {
            self.tell(why, ui);
        }
    }
    /// Say something that takes a while to read.
    fn tell(&mut self, why: &str, ui: &mut Ui) {
        self.toast = Some(why.split('\n').collect::<Vec<_>>().join(". "));
        ui.timer(TOAST, 6000, 0);
    }
    fn new_tab(&mut self, private: bool) {
        self.b.open(None, true, private);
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
            self.b.show(at);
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
            Action::OpenLink(url, quiet) => self.open(&url, false, quiet, ui),
            Action::OpenBehind(url, quiet) => self.open(&url, true, quiet, ui),
            Action::Save(url) => {
                if let Some(Err(why)) = Url::parse(&url).map(|u| self.b.save(&u)) {
                    self.tell(why, ui);
                }
            }
            Action::Edit(what) => self.b.touch(ToPage::Do { what }),
            Action::Paste => self.paste(),
            Action::Fill => self.offer(true),
            Action::Private => self.new_tab(true),
            Action::Mark => self.bookmark(ui),
            Action::Show(of) => self.show_list(of),
            Action::Clear => self.talk = Some(Talk::Ask(Ask::clear(self.whole(), Theme::active()))),
            Action::Copy(text) => {
                let done = libbui::clipboard::connected().is_some_and(|c| c.set(&text));
                self.say(if done { "Copied" } else { "The clipboard did not take it" }.into(), ui);
            }
            Action::Travel(by) => self.b.travel(self.b.shown, by, false),
            Action::Reload => self.b.reload(self.b.shown, false),
            Action::All => self.choose_all(),
        }
    }
    fn choose_all(&mut self) {
        let n = self.words().len();
        self.chosen = Some((0, n));
        self.mark();
    }

    /// Scroll by this much, softly.
    fn glide(&mut self, by: f32) {
        let Some(t) = self.b.tab() else { return };
        let most = (t.scene.h - self.b.room(self.b.shown).1).max(0.0);
        self.goal = Some((self.goal.unwrap_or(t.scroll.1) + by).clamp(0.0, most));
    }
    fn scroll(&mut self, dx: f32, dy: f32, phase: Phase) -> bool {
        let hit = self.hit(self.at.0, self.at.1);
        // What is open over the page holds it where it is.
        if hit.press.as_ref().is_some_and(|p| p.0 == u32::MAX) {
            return false;
        }
        let at = self.b.shown;
        let Some(t) = self.b.tab_mut() else { return false };
        let (dx, dy) = (dx / t.zoom, dy / t.zoom);
        // A part that scrolls by itself takes what it can.
        if let Some((id, most)) = hit.scroller {
            let now = t.scrollers.get(&id).copied().unwrap_or_default();
            // The list can have become shorter.
            let now = (now.0.min(most.0.max(0.0)), now.1.min(most.1.max(0.0)));
            let next = ((now.0 - dx).clamp(0.0, most.0.max(0.0)), (now.1 - dy).clamp(0.0, most.1.max(0.0)));
            if (next.1 - now.1).abs() > 0.01 || dy == 0.0 && (next.0 - now.0).abs() > 0.01 {
                self.b.scrolled(id, next);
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
        let across = dx.abs() > dy.abs() && self.b.scroll_across(at, sx - dx);
        let down = dy != 0.0 && self.b.scroll_to(at, sy - dy);
        across || down
    }

    // ---- The scroll bar ----

    /// The thumb of the page's scroll bar in the window.
    fn bar_rect(&self) -> Option<Rect> {
        let t = self.b.tab()?;
        let (room, page) = (self.b.room(self.b.shown).1, self.page());
        if t.scene.h <= room + 0.5 {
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
        if self.talk.is_some() {
            self.at = (i.mouse_x, i.mouse_y);
            pointer::want(Shape::Arrow);
            return self.talk_pointer(i, ui);
        }
        if let Some((menu, _)) = &mut self.menu {
            let event = menu.update(i);
            let changed = menu.last_update_redraw();
            return self.menu_said(event, ui) || changed;
        }
        let at = (i.mouse_x, i.mouse_y);
        self.at = at;
        let mut changed = false;
        // Buttons first.
        for n in 0..5 {
            let b = [&mut self.back, &mut self.forward, &mut self.reload, &mut self.add, &mut self.more].into_iter().nth(n);
            let Some(b) = b else { continue };
            let event = b.update(i);
            changed |= b.last_update_redraw();
            if event == WidgetEvent::Clicked {
                let loading = self.b.tab().is_some_and(|t| t.loading);
                match n {
                    0 => self.b.travel(self.b.shown, -1, false),
                    1 => self.b.travel(self.b.shown, 1, false),
                    2 if loading => self.b.stop(self.b.shown),
                    2 => self.b.reload(self.b.shown, false),
                    3 => self.new_tab(false),
                    _ => self.open_more(),
                }
                return true;
            }
        }
        self.tooltip.update(i, [&self.back, &self.forward, &self.reload, &self.add, &self.more].into_iter().map(IconButton::hint).collect::<Vec<Hint<'_>>>());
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
                TabEvent::Add => self.new_tab(false),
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
                self.b.reload(self.b.shown, false);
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
        if self.grab.is_some() {
            return self.pointer_held(i, at, &hit, ui);
        }
        let hears = self.b.tab().map(|t| t.hears()).unwrap_or_default();
        let on = hit.press.as_ref().map(|p| p.0);
        if hears.pointer && !i.mouse_down && on != self.over.0 {
            self.over.0 = on;
            self.touch(if on.is_some() { Move::Move } else { Move::Leave }, on.unwrap_or(0), on.unwrap_or(0), at, 1, ui);
        }
        if inside && self.press.as_ref().is_none_or(|p| !p.moved) {
            pointer::want(match &hit.press {
                _ if link.is_some() => Shape::Hand,
                Some((_, _, Look::Hand)) => Shape::Hand,
                Some((_, _, Look::Text)) => Shape::Text,
                Some(_) if !hit.text => Shape::Arrow,
                Some((_, true, _)) => Shape::Arrow,
                _ if hit.text => Shape::Text,
                _ => Shape::Arrow,
            });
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
            if let Some((what, true, _)) = hit.press {
                // The page has the mouse now, and nothing else of it is chosen.
                self.grab = Some(what);
                self.over = (Some(what), at);
                if self.chosen.take().is_some() {
                    self.mark();
                }
                self.touch(Move::Down, what, what, at, many as u8, ui);
                return true;
            }
            if hears.field && hit.press.is_none() {
                self.touch(Move::Down, 0, 0, at, 1, ui);
                self.touch(Move::Up, 0, 0, at, 1, ui);
            }
            if let Some(n) = self.nearest(at.0, at.1) {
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
                self.press = Some(Press { at, link: link.clone(), what: on, from, moved: false });
                if changed {
                    self.mark();
                }
            } else {
                self.press = Some(Press { at, link: link.clone(), what: on, from: 0..0, moved: false });
            }
        } else if i.mouse_down {
            if let Some(p) = &mut self.press {
                p.moved |= (at.0 - p.at.0).abs() > 3 || (at.1 - p.at.1).abs() > 3;
                if p.moved && p.link.is_none() {
                    changed |= self.stretch(at);
                }
            }
        }
        if i.mouse_released {
            if let Some(p) = self.press.take() {
                if let Some(what) = p.what.filter(|w| Some(*w) == on && !p.moved) {
                    self.chosen = None;
                    self.mark();
                    self.touch(Move::Down, what, what, at, 1, ui);
                    self.touch(Move::Up, what, what, at, 1, ui);
                    return true;
                }
                if let Some(to) = p.link.filter(|l| Some(l) == link.as_ref() && !p.moved && self.clicks.0 == 1) {
                    let held = ui.modifiers();
                    self.chosen = None;
                    self.mark();
                    let how = self.is_quiet(&hit);
                    let behind = held.logo || held.ctrl;
                    self.open(&to, behind || how & 1 != 0, how & 2 != 0, ui);
                    if how & 1 != 0 && !behind {
                        self.show_tab(self.b.shown + 1);
                    }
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
    /// The mouse while the page has it.
    fn pointer_held(&mut self, i: &InputState, at: (i32, i32), hit: &Hit, ui: &mut Ui) -> bool {
        let Some(own) = self.grab else { return false };
        let on = hit.press.as_ref().map_or(0, |p| p.0);
        if i.mouse_down {
            if at != self.over.1 {
                self.over = (Some(on), at);
                self.touch(Move::Move, on, own, at, self.clicks.0 as u8, ui);
            }
            return false;
        }
        self.grab = None;
        // One that the system took away means nothing.
        self.touch(Move::Up, if i.mouse_released { on } else { 0 }, own, at, self.clicks.0 as u8, ui);
        true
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
                self.menu = None;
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
    fn open_menu(&mut self, x: i32, y: i32, ui: &mut Ui) -> bool {
        if self.talk.is_some() {
            return false;
        }
        self.tooltip.hide();
        let field = self.hit(x, y).press.filter(|p| p.1 && p.2 == Look::Text && p.0 >> 31 == 0).map(|p| p.0);
        if self.page().contains(x, y) {
            self.set_focus(Focus::Page);
        }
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
        } else if let Some(what) = field {
            if t.hears().what != what {
                self.touch(Move::Down, what, what, (x, y), 1, ui);
                self.touch(Move::Up, what, what, (x, y), 1, ui);
            }
            add("Undo", standard::UNDO, true, Action::Edit(Edit::Undo));
            add("Redo", standard::REDO, true, Action::Edit(Edit::Redo));
            add("Cut", standard::CUT, true, Action::Edit(Edit::Cut));
            add("Copy", standard::COPY, true, Action::Edit(Edit::Copy));
            add("Paste", standard::PASTE, true, Action::Paste);
            add("Select All", standard::SELECT_ALL, true, Action::Edit(Edit::All));
            if self.vault.is_some() {
                add("Fill In Password", Shortcut::NONE, true, Action::Fill);
            }
        } else if self.page().contains(x, y) {
            let (has_url, can_copy) = (t.url().is_some(), self.chosen.filter(|c| c.0 != c.1));
            let hit = self.hit(x, y);
            let quiet = self.is_quiet(&hit) & 2 != 0;
            if let Some(url) = self.link(&hit) {
                add("Open Link", Shortcut::NONE, true, Action::OpenLink(url.clone(), quiet));
                add("Open Link in New Tab", Shortcut::NONE, true, Action::OpenBehind(url.clone(), quiet));
                add("Save What It Leads To", Shortcut::NONE, true, Action::Save(url.clone()));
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

    /// The menu with what has no button of its own.
    fn open_more(&mut self) {
        self.tooltip.hide();
        let url = self.b.tab().and_then(Tab::kept_url);
        let marked = url.as_ref().is_some_and(|u| self.b.own.marks.has(u));
        let all = [
            ("New Private Tab", Shortcut::cmd_shift(b'n'), true, Action::Private),
            (if marked { "Remove This Bookmark" } else { "Bookmark This Page" }, Shortcut::cmd(b'd'), url.is_some(), Action::Mark),
            ("Bookmarks", Shortcut::cmd_shift(b'b'), true, Action::Show(Of::Bookmarks)),
            ("History", Shortcut::cmd(b'y'), true, Action::Show(Of::History)),
            ("Downloads", Shortcut::cmd_shift(b'j'), true, Action::Show(Of::Downloads)),
            ("Clear Browsing Data", Shortcut::NONE, true, Action::Clear),
        ];
        let (mut items, mut actions) = (Vec::new(), Vec::new());
        for (label, key, on, a) in all {
            actions.push(a);
            items.push(if on { MenuItem::new } else { MenuItem::disabled }(label.as_bytes().to_vec(), actions.len() as _, key));
        }
        let r = self.more.rect;
        self.menu = Some((ContextMenu::open(items, (r.right(), r.bottom() + 2), self.whole(), Theme::active()), actions));
    }

    // ---- What the page wants, and what is asked ----

    /// Do what the pages asked for, if their tab is the one that is seen.
    fn grant(&mut self, ui: &mut Ui) -> bool {
        let mut any = false;
        if let Some(failed) = self.b.cleared.take() {
            any = true;
            let text = if failed.is_empty() { "Cleared".to_owned() } else { format!("Not all of it could be cleared. {}", failed.join(". ")) };
            self.say(text, ui);
        }
        while let Some((tab, w)) = self.b.wishes.pop_front() {
            if self.b.tab().is_none_or(|t| t.number != tab) {
                continue;
            }
            any = true;
            match w {
                Wish::Copy(text) => {
                    let done = libbui::clipboard::connected().is_some_and(|c| c.set(&text));
                    if !done {
                        self.say("The clipboard did not take it".into(), ui);
                    }
                }
                Wish::Leave(_) => self.set_focus(Focus::Address),
                Wish::Key(k) => {
                    let (h, text) = (&k.held, k.text.as_str());
                    let mut again = if k.key == Key::Char { KeyInput::text(text) } else { KeyInput::new(k.key) }.with_modifiers(h.shift, h.ctrl, h.alt, h.logo);
                    again.text = text;
                    self.page_key(&again, ui);
                }
                Wish::Say(text) => self.tell(&text, ui),
                Wish::Keep { origin, name, password } => self.keep = Some((origin, name, password)),
                Wish::Asks => self.offers = self.b.tab().map(|t| t.load_number()),
                Wish::Again(by) if self.talk.is_none() => {
                    let load = self.b.tab().map_or(0, |t| t.load_number());
                    self.talk = Some(Talk::Ask(Ask::again(load, by, self.whole(), Theme::active())));
                }
                Wish::Pick { load, what, many, accept } if self.talk.is_none() => {
                    let ends = browser::endings(&accept);
                    let kinds = if ends.is_empty() { Vec::new() } else { vec![FileKind::new("Files of this kind", &ends.iter().map(String::as_str).collect::<Vec<_>>())] };
                    self.talk = Some(Talk::Files(Box::new(Files { picker: self.picker(&kinds), reader: breengel::folders::Reader::new(), since: std::time::Instant::now(), load, what, many, kinds, chosen: Vec::new(), more: None })));
                    self.look_at_folders(ui);
                }
                Wish::Again(_) | Wish::Pick { .. } => {}
            }
        }
        any
    }
    fn picker(&self, kinds: &[FileKind]) -> FilePicker {
        let home = breengel::folders::home();
        FilePicker::open(self.whole(), breengel::folders::places(&home), &home, &self.folder, kinds.to_vec(), Theme::active())
    }
    /// Open the question that waits, or close one that nobody waits for any more.
    fn ask_next(&mut self) {
        let (whole, theme) = (self.whole(), Theme::active());
        let Some(t) = self.b.tab() else { return };
        let (tab, loading) = (t.number, t.loading);
        let now = t.question.as_ref().map(|q| q.0);
        if let Some(Talk::Ask(Ask { what: What::Net { tab: of, id, .. }, .. })) = &self.talk {
            if (*of, Some(*id)) != (tab, now) {
                self.talk = None;
            }
        }
        if self.talk.is_some() {
            return;
        }
        if let Some((id, q)) = &t.question {
            self.menu = None;
            self.talk = Some(Talk::Ask(Ask::net(tab, *id, q, whole, theme)));
        } else if let Some((origin, name, password)) = self.keep.take_if(|_| !loading) {
            let known = self.vault.as_ref().is_none_or(|v| v.get(&origin, &name).as_deref() == Some(&password));
            // A site that asks for it once more did not take it.
            let again = t.asks_at(&origin);
            if !again && !known && !self.never.contains(&origin) {
                self.talk = Some(Talk::Ask(Ask::keep(origin, name, password, whole, theme)));
            }
        } else if let Some(load) = self.offers {
            // The page first scrolls to a field that the keyboard came to.
            if self.b.tab().map(|t| t.load_number()) != Some(load) {
                self.offers = None;
            } else if self.form().is_ok() {
                self.offers = None;
                self.offer(false);
            }
        }
    }
    /// The form that a password can go into: one that a person sees, and that sends to where its page is from.
    fn form(&self) -> Result<Form, String> {
        let t = self.b.tab().ok_or_else(String::new)?;
        let asks = t.asks().ok_or("Click in the field for the password first")?;
        let origin = t.origin().ok_or("This page comes from no server")?;
        let to = Url::parse(&asks.to).ok_or("This field belongs to no form, so nothing was filled in")?;
        if breener_net::origin(&to) != origin {
            return Err(format!("Nothing was filled in, as this form goes to another site: {}", breener_url::shown_origin(&breener_net::origin(&to))));
        }
        let at = seen::field(&t.scene, self.port(), self.page_scale(), t.scroll, &t.scrollers, asks.what).filter(|_| asks.seen);
        let at = at.ok_or("Nothing was filled in, as the field for the password cannot be seen")?;
        Ok(Form { load: t.load_number(), origin, what: asks.what, to: asks.to.clone(), at })
    }
    /// Offer a password that is kept for the page. ASKED says that somebody wants to hear of it if there is none.
    fn offer(&mut self, asked: bool) {
        let Some((tab, origin)) = self.b.tab().and_then(|t| Some((t.number, t.origin()?))) else { return };
        let names = self.vault.as_ref().map(|v| v.names(&origin)).unwrap_or_default();
        if names.is_empty() {
            self.toast = Some("No password is kept for this site".into()).filter(|_| asked).or(self.toast.take());
        } else if self.talk.is_none() {
            match self.form() {
                Ok(form) => self.talk = Some(Talk::Ask(Ask::fill(tab, form, names, self.whole(), Theme::active()))),
                Err(why) if asked => self.toast = Some(why),
                Err(_) => {}
            }
        }
    }
    fn show_list(&mut self, of: Of) {
        self.talk = Some(Talk::List(Lists::new(of, &self.b.own, self.whole(), Theme::active())));
    }
    fn bookmark(&mut self, ui: &mut Ui) {
        let Some((url, title)) = self.b.tab().and_then(|t| Some((t.kept_url()?, t.title.clone()))) else { return };
        let text = match self.b.own.mark(&url, &title) {
            Ok(true) => "Bookmarked".to_owned(),
            Ok(false) => "The bookmark is gone".to_owned(),
            Err(e) => format!("The bookmark is not written down: {e}"),
        };
        self.say(text, ui);
    }

    fn talk_pointer(&mut self, i: &InputState, ui: &mut Ui) -> bool {
        match &mut self.talk {
            Some(Talk::Ask(a)) => {
                let said = a.pointer(i);
                self.answer(said, ui);
            }
            Some(Talk::List(l)) => {
                let what = l.pointer(i, &self.b.own);
                self.list_said(what, ui);
            }
            Some(Talk::Files(f)) if f.more.is_some() => {
                let said = f.more.as_mut().map_or(Said::Nothing, |a| a.pointer(i));
                self.more_said(said, ui);
            }
            Some(Talk::Files(f)) => {
                let m = ui.modifiers();
                let e = f.picker.pointer(i, libbui::widget::file_browser::Held { shift: m.shift, primary: m.logo || m.ctrl });
                self.picked(e, ui);
            }
            None => {}
        }
        true
    }
    fn talk_key(&mut self, k: &KeyInput<'_>, ui: &mut Ui) {
        if standard::QUIT.matches(k) {
            return ui.quit();
        }
        match &mut self.talk {
            Some(Talk::Ask(a)) => {
                let said = a.key(k);
                self.answer(said, ui);
            }
            Some(Talk::List(l)) => {
                let what = l.key(k, &self.b.own);
                self.list_said(what, ui);
            }
            Some(Talk::Files(f)) if f.more.is_some() => {
                let said = f.more.as_mut().map_or(Said::Nothing, |a| a.key(k));
                self.more_said(said, ui);
            }
            Some(Talk::Files(f)) => {
                f.picker.set_time(f.since.elapsed().as_millis() as u64);
                let e = f.picker.key(k);
                self.picked(e, ui);
            }
            None => {}
        }
    }
    fn answer(&mut self, said: Said, ui: &mut Ui) {
        let (yes, never) = match said {
            Said::Nothing => return,
            Said::No => (false, false),
            Said::Yes => (true, false),
            Said::Never => (false, true),
        };
        let Some(Talk::Ask(a)) = self.talk.take() else { return };
        match &a.what {
            What::Again { load, by } => {
                if let Some(at) = self.b.tabs.iter().position(|t| t.load_number() == *load).filter(|_| yes) {
                    match by {
                        Some(by) => self.b.travel(at, *by, true),
                        None => self.b.reload(at, true),
                    }
                }
            }
            What::Net { tab, id, login, stays } => {
                let with = if *login { (a.text("name"), a.text("password")) } else { Default::default() };
                self.b.answer(*tab, *id, yes.then_some(with));
                // A form that nobody wants to send stays as it is filled in.
                if let Some(at) = self.b.tabs.iter().position(|t| t.number == *tab).filter(|_| !yes && *stays) {
                    self.b.stop(at);
                }
            }
            What::Keep { origin, name, password } => {
                if never {
                    self.never.insert(origin.clone());
                }
                if let Some(Err(why)) = self.vault.as_mut().filter(|_| yes).map(|v| v.put(origin, name, password)) {
                    self.tell(&why, ui);
                }
            }
            What::Fill { tab, form, names } if yes => {
                let n = a.dialog.form().map(|f| f.bytes("name").to_vec()).unwrap_or_default();
                let name = names.iter().find(|m| m.as_bytes() == n).or(names.first());
                // The page can be another one by now, and the field somewhere else.
                if self.b.tab().is_none_or(|t| t.number != *tab) || self.form().as_ref() != Ok(form) {
                    return self.tell("Nothing was filled in, as the page changed in the meantime", ui);
                }
                match name.and_then(|name| Some((name, self.vault.as_ref()?.get(&form.origin, name)?))) {
                    Some((name, password)) => self.b.fill(form.what, &form.to, name, password),
                    None => self.tell("The keychain did not give the password", ui),
                }
            }
            What::Clear if yes => {
                let since = a.since().map_or(0, |s| breener_store::now() - s);
                let on = |k: &str, bits: u8| if a.is_on(k) { bits } else { 0 };
                let kinds = on("cookies", breener_net::COOKIES) | on("files", breener_net::FILES) | on("history", breener_net::SERVERS);
                // It says so when it is done, also in the files.
                self.b.clear(kinds, a.is_on("history"), since);
            }
            What::Clear | What::Fill { .. } | What::More => {}
        }
    }
    fn list_said(&mut self, what: Do, ui: &mut Ui) {
        let Some(Talk::List(l)) = &mut self.talk else { return };
        let (of, row) = (l.of, |n: usize| l.rows.get(n).cloned().unwrap_or_default());
        match what {
            Do::Nothing => return,
            Do::Close => self.talk = None,
            Do::Clear => self.act(Action::Clear, ui),
            Do::Open(n) if of == Of::Downloads => {
                let path = row(n);
                self.talk = None;
                if !show_file(&path) {
                    self.act(Action::Copy(path), ui);
                }
            }
            Do::Open(n) => {
                let url = row(n);
                self.talk = None;
                if let Some(url) = Url::parse(&url) {
                    self.set_focus(Focus::Page);
                    self.b.go(self.b.shown, url);
                }
            }
            Do::Remove(n) if of == Of::Downloads => self.b.drop_download(n),
            Do::Remove(n) => {
                let url = row(n);
                let _ = self.b.own.mark(&url, "");
            }
            Do::Turn(n) => match self.b.own.downloads.get(n).map(|d| d.state == State::Going) {
                Some(true) => self.b.stop_download(n),
                _ => self.b.go_on(n),
            },
        }
        if let Some(Talk::List(l)) = &mut self.talk {
            l.fill(&self.b.own);
        }
    }
    fn look_at_folders(&mut self, ui: &mut Ui) -> bool {
        let Some(Talk::Files(f)) = &mut self.talk else { return false };
        let e = f.picker.exchange(&mut f.reader);
        if f.picker.loading() {
            ui.timer(FOLDERS, 20, 0);
        }
        self.picked(e, ui);
        true
    }
    fn picked(&mut self, e: PickerEvent, ui: &mut Ui) {
        let (whole, private) = (self.whole(), self.is_private());
        let Some(Talk::Files(f)) = &mut self.talk else { return };
        if f.picker.loading() {
            ui.timer(FOLDERS, 20, 0);
        }
        match e {
            PickerEvent::Cancel => {}
            PickerEvent::Open(path) => {
                // Where somebody looked from a private tab is not for other tabs to show.
                if !private {
                    self.folder = f.picker.folder().to_vec();
                }
                f.chosen.push(PathBuf::from(std::ffi::OsString::from_vec(path)));
                if f.many && f.chosen.len() < 1000 {
                    f.more = Some(Ask::more(&f.chosen, whole, Theme::active()));
                    return;
                }
            }
            _ => return,
        }
        self.choose_files();
    }
    fn more_said(&mut self, said: Said, ui: &mut Ui) {
        let Some(Talk::Files(f)) = &mut self.talk else { return };
        match said {
            Said::Nothing => {}
            Said::Yes => self.choose_files(),
            Said::No | Said::Never => {
                let kinds = f.kinds.clone();
                let new = self.picker(&kinds);
                if let Some(Talk::Files(f)) = &mut self.talk {
                    (f.picker, f.more) = (new, None);
                }
                self.look_at_folders(ui);
            }
        }
    }
    fn choose_files(&mut self) {
        if let Some(Talk::Files(f)) = self.talk.take() {
            if !f.chosen.is_empty() {
                let all = f.chosen.into_iter().map(|p| { let kind = browser::type_of(&p.to_string_lossy()).to_owned(); (p, kind) }).collect();
                self.b.give(f.load, f.what, all);
            }
        }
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
            self.new_tab(false);
        } else if is(Shortcut::cmd_shift(b'n')) {
            self.new_tab(true);
        } else if is(Shortcut::cmd(b'd')) {
            self.bookmark(ui);
        } else if is(Shortcut::cmd_shift(b'b')) {
            self.show_list(Of::Bookmarks);
        } else if is(Shortcut::cmd(b'y')) {
            self.show_list(Of::History);
        } else if is(Shortcut::cmd_shift(b'j')) {
            self.show_list(Of::Downloads);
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
            self.b.reload(at, false);
        } else if is(Shortcut::cmd(b'[')) {
            self.b.travel(at, -1, false);
        } else if is(Shortcut::cmd(b']')) {
            self.b.travel(at, 1, false);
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
        if self.talk.is_some() {
            self.talk_key(k, ui);
            return true;
        }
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
                    Key::Tab => {
                        self.set_focus(Focus::Page);
                        self.b.touch(ToPage::Enter { back: k.shift });
                    }
                    _ => {
                        // What was completed is chosen, and goes as soon as the next letter comes.
                        let before = self.address.len() - self.address.selection().map_or(0, |(a, b)| b - a);
                        let event = self.address.key(k);
                        if event == TextEvent::Submitted {
                            self.submit();
                        } else if event == TextEvent::Changed {
                            self.toast = None;
                            if self.address.len() > before {
                                self.complete();
                            }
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
        let has = self.chosen.is_some_and(|c| c.0 != c.1);
        if hears.field {
            self.blink.0 = true;
            let edit = [(standard::COPY, Edit::Copy), (standard::CUT, Edit::Cut), (standard::SELECT_ALL, Edit::All), (standard::UNDO, Edit::Undo), (standard::REDO, Edit::Redo)];
            let own = edit.into_iter().find(|e| e.0.matches(k)).map(|e| e.1);
            match own {
                Some(Edit::Copy) if has => {}
                Some(Edit::All) if !hears.writes => {}
                Some(what) => {
                    self.b.touch(ToPage::Do { what });
                    return true;
                }
                None if standard::PASTE.matches(k) => {
                    self.paste();
                    return true;
                }
                None => {
                    let Some(name) = key_name(k) else { return false };
                    let held = Held { shift: k.shift, ctrl: k.ctrl, alt: k.alt, logo: k.logo };
                    self.b.press(Pressed { key: k.key, text: k.text.to_owned(), held }, name);
                    return true;
                }
            }
        }
        self.page_key(k, ui)
    }
    fn paste(&mut self) {
        let Some(mut text) = libbui::clipboard::connected().and_then(|c| c.get()) else { return };
        if text.len() > PASTED {
            text.truncate((0..=PASTED).rev().find(|n| text.is_char_boundary(*n)).unwrap_or(0));
        }
        self.b.touch(ToPage::Insert { text });
    }
    /// Write the rest of an address that somebody began to type, chosen, so that the next letter takes its place.
    fn complete(&mut self) {
        let text = self.address.text().to_owned();
        if self.address.selection().is_some() || self.address.cursor() != self.address.len() {
            return;
        }
        let Some(place) = self.b.own.history.meant(&text) else { return };
        let whole = if text.contains("//") { &*place.url } else { breener_store::past::bare(&place.url).unwrap_or("") };
        let Some(rest) = whole.strip_prefix(&text).filter(|r| !r.is_empty() && r.len() < LONGEST).map(|r| r.strip_suffix('/').unwrap_or(r)) else { return };
        let (rest, from) = (rest.to_owned(), self.address.len());
        self.address.insert_str(&rest);
        self.address.select(self.address.len(), from);
    }
    /// A key that the page has no use for.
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
            Key::Left if line || k.alt => self.b.travel(self.b.shown, -1, false),
            Key::Right if line || k.alt => self.b.travel(self.b.shown, 1, false),
            Key::Home => self.glide(f32::NEG_INFINITY),
            Key::End => self.glide(f32::INFINITY),
            Key::Up if line => self.glide(f32::NEG_INFINITY),
            Key::Down if line => self.glide(f32::INFINITY),
            Key::Up => self.glide(-60.0),
            Key::Down => self.glide(60.0),
            Key::PageUp => self.glide(-room * 0.9),
            Key::PageDown => self.glide(room * 0.9),
            Key::Space if types_text(k) => self.glide(room * if k.shift { -0.9 } else { 0.9 }),
            Key::Left => return self.b.tab().map(|t| t.scroll.0).is_some_and(|x| self.b.scroll_across(self.b.shown, x - 60.0)),
            Key::Right => return self.b.tab().map(|t| t.scroll.0).is_some_and(|x| self.b.scroll_across(self.b.shown, x + 60.0)),
            Key::Tab => self.b.touch(ToPage::Enter { back: k.shift }),
            Key::Escape => {
                if self.find.is_some() {
                    self.close_find();
                } else if self.b.tab().is_some_and(|t| t.loading) {
                    self.b.stop(self.b.shown);
                } else {
                    (self.chosen, self.toast) = (None, None);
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
                if let Some(Talk::List(l)) = self.talk.as_mut().filter(|_| changed) {
                    l.fill(&self.b.own);
                }
                changed
            }
            UiEvent::Pointer(i) => self.pointer(&i, ui),
            UiEvent::SecondaryPress { x, y } => self.open_menu(x, y, ui),
            UiEvent::OtherButton { button, pressed: false, x, y } if button == breengel::buttons::MIDDLE && self.talk.is_none() => {
                let hit = self.hit(x, y);
                if let Some(url) = self.link(&hit) {
                    self.open(&url, true, self.is_quiet(&hit) & 2 != 0, ui);
                    return true;
                }
                false
            }
            UiEvent::Key(k) => self.key(&k, ui),
            UiEvent::WindowFocus(has) => {
                self.focused = has;
                true
            }
            UiEvent::Marked { text, selected } => {
                match &mut self.talk {
                    Some(Talk::Ask(a)) => {
                        if let Some(f) = a.dialog.focused_field_mut() {
                            f.set_marked(text, selected);
                        }
                        return true;
                    }
                    Some(Talk::List(l)) => {
                        l.set_marked(text, selected);
                        return true;
                    }
                    Some(Talk::Files(_)) => return false,
                    None => {}
                }
                match (self.focus, &mut self.find) {
                    (Focus::Page, _) if self.b.tab().is_some_and(|t| t.hears().writes) => {
                        self.blink.0 = true;
                        let at = text.get(..selected.1).map_or(0, |t| t.chars().count()) as u32;
                        self.b.touch(ToPage::Marked { text: text.to_owned(), at });
                    }
                    (Focus::Address, _) => self.address.set_marked(text, selected),
                    (Focus::Find, Some(f)) => f.field.set_marked(text, selected),
                    _ => return false,
                }
                true
            }
            UiEvent::ScrollBy { dy, .. } if self.talk.is_some() => {
                // Some of what fingers do is less than a row.
                let steps = if dy.abs() >= 1.0 { dy.signum() as i32 } else { 0 };
                match &mut self.talk {
                    Some(Talk::List(l)) => l.wheel(steps),
                    Some(Talk::Files(f)) => {
                        let e = f.picker.wheel(steps);
                        self.picked(e, ui);
                    }
                    _ => {}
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
            UiEvent::Timer { id: BLINK, .. } => {
                self.blink = (!self.blink.0, false);
                true
            }
            UiEvent::Timer { id: KEEP, .. } => {
                self.b.keep_tabs();
                false
            }
            UiEvent::Timer { id: FOLDERS, .. } => self.look_at_folders(ui),
            UiEvent::Open(path) => {
                if let Some(url) = Url::parse(&format!("file://{}", path.to_string_lossy().replace('%', "%25").replace('#', "%23").replace('?', "%3F"))) {
                    if self.b.tab().is_some_and(|t| t.url().is_none()) {
                        self.b.go(self.b.shown, url);
                    } else {
                        self.b.open(Some(url), true, false);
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
        for b in [&self.back, &self.forward, &self.reload, &self.add, &self.more] {
            b.draw(fb, theme);
        }
        if self.is_private() {
            let r = self.reload.rect;
            let r = Rect::new(r.right() + GAP, r.y + 3, PRIVATE - 4, r.h - 6);
            drawing::rounded_rect(fb, r.x, r.y, r.w, r.h, r.h / 2, theme.text_secondary);
            text::draw_in(fb, "Private", &r, Align::Center, theme.text.small, theme.panel_bg, theme);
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
        } else if let Some(d) = self.b.own.downloads.iter().find(|d| d.state == State::Going) {
            bubble(fb, &format!("Saving {}: {}", d.name(), d.says()), true);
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
        let changed = self.handle(event, ui) | self.grant(ui);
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
        let caret = self.blink.0 && self.has_page();
        let Self { b, tools, marks, .. } = self;
        if let Some(t) = b.tab_mut() {
            let scene = t.scene.clone();
            draw::draw(fb, tools, &mut t.brush, &scene, port, scale, t.scroll, &t.scrollers, marks, caret);
        }
        self.draw_over(fb, theme);
        self.draw_bar(fb, theme);
        if let Some((menu, _)) = &self.menu {
            menu.draw(fb, theme);
        }
        self.tooltip.draw(fb, theme);
        match &self.talk {
            Some(Talk::Ask(a)) => a.draw(fb, theme),
            Some(Talk::List(l)) => l.draw(fb, theme),
            Some(Talk::Files(f)) => {
                f.picker.draw(fb, theme);
                f.more.iter().for_each(|a| a.draw(fb, theme));
            }
            None => {}
        }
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
            self.more.tree_node("breener/more", parent, clip),
            self.address.tree_node("breener/address", parent, clip),
            node("breener/page", parent, Role::Canvas, &self.title, self.page()),
        ];
        if let Some(f) = &self.find {
            children.push(f.field.tree_node("breener/find", parent, clip));
        }
        if let Some(Talk::Ask(a)) = &self.talk {
            children.extend(a.dialog.tree_nodes("breener/question", parent, clip));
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

/// How much room the word has that says that nothing of a tab is kept.
const PRIVATE: i32 = 70;

/// A key as pages know it, or None for one that means nothing to them.
fn key_name(k: &KeyInput<'_>) -> Option<String> {
    Some(match k.key {
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Home => "Home",
        Key::End => "End",
        Key::Enter => "Enter",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        Key::Space => " ",
        Key::Backspace => "Backspace",
        Key::Insert => "Insert",
        Key::Delete => "Delete",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Char if !k.text.is_empty() => k.text,
        Key::F(n) => return Some(format!("F{n}")),
        _ => return None,
    }.to_owned())
}
/// Show a file where the system shows files. False if it has nothing for that.
fn show_file(path: &str) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let child = std::process::Command::new("/usr/bin/open").arg("-R").arg(path).stdin(std::process::Stdio::null()).spawn();
    child.map(|mut c| drop(std::thread::spawn(move || c.wait()))).is_ok()
}

pub fn run(options: Options, addresses: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    Ok(app::run("Breener", SIZE, &mut Window::new(options, addresses)?)?)
}
