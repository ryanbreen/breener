//! The lists of Breener's own: where somebody was, their bookmarks, and what they saved.

use crate::own::{Download, Own, State};
use breengel::{InputState, Rect, Surface, Theme};
use libbui::text::{self, Align};
use libbui::widget::button::{Button, Kind};
use libbui::widget::dialog::{draw_backdrop, draw_panel};
use libbui::widget::list::{List, ListEvent, ListItem};
use libbui::widget::text_field::{TextEvent, TextField};
use libbui::{Key, KeyInput, WidgetEvent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    History,
    Bookmarks,
    Downloads,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Nothing,
    Close,
    /// Go to this row's address, or show this file.
    Open(usize),
    Remove(usize),
    /// Stop this download, or go on with it.
    Turn(usize),
    Clear,
}
/// How many rows a list has at most. Whoever looks for more writes a word of it.
const MOST: usize = 300;
const TOP: i32 = 18;

pub struct Lists {
    pub of: Of,
    field: TextField,
    list: List,
    /// The address of each row.
    pub rows: Vec<String>,
    buttons: Vec<(Do, Button)>,
    panel: Rect,
    window: Rect,
}
impl Lists {
    pub fn new(of: Of, own: &Own, window: Rect, theme: &Theme) -> Self {
        let none = Rect::new(0, 0, 0, 0);
        let button = |what: Do, label: &str, kind: Kind| (what, Button::new(none, label).kind(kind));
        let buttons = match of {
            Of::History => vec![button(Do::Clear, "Clear Browsing Data", Kind::Plain), button(Do::Open(0), "Open", Kind::Plain), button(Do::Close, "Done", Kind::Default)],
            Of::Bookmarks => vec![button(Do::Remove(0), "Remove", Kind::Plain), button(Do::Open(0), "Open", Kind::Plain), button(Do::Close, "Done", Kind::Default)],
            Of::Downloads => vec![button(Do::Remove(0), "Remove", Kind::Plain), button(Do::Turn(0), "Stop", Kind::Plain), button(Do::Open(0), if cfg!(target_os = "macos") { "Show in Finder" } else { "Copy Path" }, Kind::Plain), button(Do::Close, "Done", Kind::Default)],
        };
        let empty = match of {
            Of::History => "There is nothing here",
            Of::Bookmarks => "No page has a bookmark yet",
            Of::Downloads => "Nothing was saved since Breener was started",
        };
        let mut new = Self {
            of, field: TextField::new(none, 200).name("Find").placeholder("Find by a word of the title or the address"), list: List::new(none, 44, Vec::new()).empty_message(empty),
            rows: Vec::new(), buttons, panel: none, window,
        };
        new.field.set_focused(new.has_field());
        new.list.set_focused(!new.has_field());
        new.lay_out(window, theme);
        new.fill(own);
        new
    }
    fn has_field(&self) -> bool {
        self.of != Of::Downloads
    }
    fn title(&self) -> &'static str {
        match self.of {
            Of::History => "History",
            Of::Bookmarks => "Bookmarks",
            Of::Downloads => "Downloads",
        }
    }
    pub fn lay_out(&mut self, window: Rect, theme: &Theme) {
        self.window = window;
        let (w, h) = (680.min(window.w - 24), 560.min(window.h - 2 * TOP));
        self.panel = Rect::new(window.center_x() - w / 2, window.y + TOP, w, h);
        let (pad, high) = (theme.dialog.pad, theme.dialog.button_height);
        let mut y = self.panel.y + pad + 30;
        let x = self.panel.x + pad;
        let wide = w - 2 * pad;
        if self.has_field() {
            self.field.set_theme(theme);
            self.field.set_rect(Rect::new(x, y, wide, theme.control_height));
            y += theme.control_height + 10;
        }
        self.list.set_theme(theme);
        self.list.set_rect(Rect::new(x, y, wide, (self.panel.bottom() - pad - high - 14 - y).max(44)));
        let mut right = self.panel.right() - pad;
        for (_, b) in self.buttons.iter_mut().rev() {
            let w = b.preferred_width(theme);
            b.set_rect(Rect::new(right - w, self.panel.bottom() - pad - high, w, high));
            right -= w + 8;
        }
    }
    /// Take the rows from what is there now, and keep the one that is chosen.
    pub fn fill(&mut self, own: &Own) {
        let words = self.field.text().to_owned();
        let item = |n: usize, title: &str, url: &str, more: String| {
            let name = if title.trim().is_empty() { url } else { title };
            ListItem::new(&n.to_string(), &name.replace('\n', " ")).detail(&more)
        };
        let all: Vec<(ListItem, String)> = match self.of {
            Of::History => own.history.latest(&words, MOST).iter().enumerate().map(|(n, p)| (item(n, &p.title, &p.url, format!("{}, {}", ago(p.last), p.url)), p.url.clone())).collect(),
            Of::Bookmarks => {
                let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
                let has = |m: &&breener_store::past::Mark| words.iter().all(|w| m.title.to_lowercase().contains(w) || m.url.to_lowercase().contains(w));
                own.marks.0.iter().rev().filter(has).take(MOST).enumerate().map(|(n, m)| (item(n, &m.title, &m.url, m.url.clone()), m.url.clone())).collect()
            }
            Of::Downloads => own.downloads.iter().enumerate().map(|(n, d)| (item(n, d.name(), &d.url, format!("{}, from {}", d.says(), d.url)), d.path.clone())).collect(),
        };
        let was = self.list.selected();
        let (items, rows): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        self.rows = rows;
        self.list.set_items(items);
        self.list.select(was.or(Some(0)).filter(|n| *n < self.rows.len()));
        self.agree(own);
    }
    /// The buttons do what fits the row that is chosen.
    fn agree(&mut self, own: &Own) {
        let at = self.list.selected();
        for (what, b) in &mut self.buttons {
            let d = at.and_then(|n| own.downloads.get(n)).filter(|_| self.of == Of::Downloads);
            let on = match what {
                Do::Close | Do::Clear => true,
                Do::Turn(_) => {
                    b.set_label(if d.is_some_and(|d| d.state == State::Going) { "Stop" } else if d.is_some_and(|d| d.can_go_on()) { "Resume" } else { "Save Again" });
                    d.is_some_and(|d| d.state != State::Done)
                }
                Do::Open(_) if self.of == Of::Downloads => d.is_some_and(Download::can_open),
                _ => at.is_some(),
            };
            b.set_enabled(on);
        }
    }
    fn at(&self, what: Do) -> Do {
        let n = self.list.selected();
        match (what, n) {
            (Do::Open(_), Some(n)) => Do::Open(n),
            (Do::Remove(_), Some(n)) => Do::Remove(n),
            (Do::Turn(_), Some(n)) => Do::Turn(n),
            (Do::Close | Do::Clear, _) => what,
            _ => Do::Nothing,
        }
    }
    pub fn pointer(&mut self, i: &InputState, own: &Own) -> Do {
        for n in 0..self.buttons.len() {
            if self.buttons[n].1.update(i) == WidgetEvent::Clicked {
                return self.at(self.buttons[n].0);
            }
        }
        if i.mouse_pressed {
            let inside = self.has_field() && self.field.rect.contains(i.mouse_x, i.mouse_y);
            self.field.set_focused(inside);
            self.list.set_focused(!inside);
        }
        if self.has_field() {
            self.field.update(i);
        }
        let e = self.list.update(i);
        self.agree(own);
        match e {
            ListEvent::Activated(n) => self.activate(n, own),
            _ => Do::Nothing,
        }
    }
    fn activate(&self, n: usize, own: &Own) -> Do {
        let can = self.of != Of::Downloads || own.downloads.get(n).is_some_and(Download::can_open);
        if can { Do::Open(n) } else { Do::Nothing }
    }
    pub fn key(&mut self, k: &KeyInput<'_>, own: &Own) -> Do {
        let writes = self.field.is_focused();
        match k.key {
            Key::Escape => return Do::Close,
            Key::Tab if self.has_field() => {
                self.field.set_focused(!writes);
                self.list.set_focused(writes);
            }
            Key::Enter => return self.list.selected().map_or(Do::Close, |n| self.activate(n, own)),
            Key::Delete | Key::Backspace if !writes && self.of != Of::History => return self.at(Do::Remove(0)),
            Key::Up | Key::Down | Key::PageUp | Key::PageDown if writes => {
                self.list.set_focused(true);
                self.list.key(k);
                self.list.set_focused(false);
            }
            _ if writes => {
                if self.field.key(k) == TextEvent::Changed {
                    self.list.select(None);
                    self.fill(own);
                }
            }
            _ => {
                if let ListEvent::Activated(n) = self.list.key(k) {
                    return self.activate(n, own);
                }
            }
        }
        self.agree(own);
        Do::Nothing
    }
    pub fn wheel(&mut self, dy: i32) {
        self.list.scroll(dy);
    }
    pub fn set_marked(&mut self, text: &str, selected: (usize, usize)) {
        if self.field.is_focused() {
            self.field.set_marked(text, selected);
        }
    }
    pub fn caret(&self) -> Option<Rect> {
        self.field.is_focused().then(|| self.field.caret())
    }
    pub fn draw(&self, fb: &mut Surface, theme: &Theme) {
        draw_backdrop(fb, self.window, theme);
        draw_panel(fb, self.panel, theme);
        let pad = theme.dialog.pad;
        text::draw_in(fb, self.title(), &Rect::new(self.panel.x + pad, self.panel.y + pad - 4, self.panel.w - 2 * pad, 24), Align::Left, theme.text.heading, theme.text_primary, theme);
        if self.has_field() {
            self.field.draw(fb, theme);
        }
        self.list.draw(fb, theme);
        for (_, b) in &self.buttons {
            b.draw(fb, theme);
        }
    }
}

/// How long ago something was, in words.
fn ago(at: i64) -> String {
    let s = (breener_store::now() - at).max(0);
    let many = |n: i64, what: &str| if n == 1 { format!("1 {what} ago") } else { format!("{n} {what}s ago") };
    match s {
        0..=59 => "Just now".into(),
        60..=3599 => many(s / 60, "minute"),
        3600..=86_399 => many(s / 3600, "hour"),
        _ => many(s / 86_400, "day"),
    }
}
