//! The questions that Breener asks. Each stands over the edge between its own bar and the page, where no page can draw,
//! and everything around it is dark. What was meant for the page a moment before does not answer it.

use breener_net::Question;
use breengel::{InputState, Rect, Surface, Theme};
use libbui::widget::button::Kind;
use libbui::widget::dialog::{draw_backdrop, Dialog, DialogEvent};
use libbui::widget::form::{Form, Row, Section};
use libbui::KeyInput;
use std::time::{Duration, Instant};

/// What an answer is for. TAB is the number of a tab.
pub enum What {
    /// Send a form again, going this far in the history, or loading the page anew.
    Again { tab: u64, by: Option<isize> },
    /// The network waits for it.
    Net { tab: u64, id: u32, login: bool },
    Keep { origin: String, name: String, password: String },
    Fill { tab: u64, origin: String, names: Vec<String> },
    Clear,
    /// Whether that is all.
    More,
}
/// What was answered.
pub enum Said {
    Nothing,
    No,
    Yes,
    /// Not this time and never again here.
    Never,
}
const NO: u32 = 0;
const YES: u32 = 1;
const NEVER: u32 = 2;
/// How long a question is there before it takes an answer.
const AT_FIRST: Duration = Duration::from_millis(400);
/// How far below the top of the window it begins. The bar is higher than this.
const TOP: i32 = 18;

pub struct Ask {
    pub what: What,
    pub dialog: Dialog,
    window: Rect,
    since: Instant,
}
impl Ask {
    fn new(what: What, dialog: Dialog, window: Rect, theme: &Theme) -> Self {
        let mut new = Self { what, dialog: dialog.open(window, theme), window, since: Instant::now() };
        new.lay_out(window);
        new
    }
    pub fn lay_out(&mut self, window: Rect) {
        self.window = window;
        self.dialog.layout(window);
        // It stands in the middle of whatever it is given, so that is as high as it takes.
        let high = (self.dialog.panel().h + 2 * TOP).min(window.h);
        self.dialog.layout(Rect::new(window.x, window.y, window.w, high));
    }
    pub fn again(tab: u64, by: Option<isize>, window: Rect, theme: &Theme) -> Self {
        let d = Dialog::new("Send the form again?", "This page is the answer to a form. To show it, what you wrote goes out once more, and what it did can happen twice, like an order.")
            .button(NO, "Cancel", Kind::Cancel).button(YES, "Send Again", Kind::Default);
        Self::new(What::Again { tab, by }, d, window, theme)
    }
    pub fn net(tab: u64, id: u32, q: &Question, window: Rect, theme: &Theme) -> Self {
        let (d, login) = match q {
            Question::Plain { host } => (Dialog::new("Send it where others can read it?", &format!("The page came over a private connection, and its form goes to {} over one that is not. Anybody on the way can read what you wrote, and change it.", short(host)))
                .button(NO, "Do Not Send", Kind::Default).button(YES, "Send Anyway", Kind::Plain), false),
            Question::Login { origin, realm, plain, again } => {
                let mut text = if *again { "That name and password were not right. ".to_owned() } else { String::new() };
                text += "This server wants to know who you are.";
                if !realm.trim().is_empty() {
                    // It is the server that says so, and not Breener.
                    text += &format!(" It calls this place \u{201c}{}\u{201d}.", short(realm));
                }
                if *plain {
                    text += " The connection is not private: anybody on the way can read the password.";
                }
                let form = Form::new(window).plain();
                let mut form = form;
                form.set_sections(vec![Section::new("").row(Row::field("name", "Name", 300)).row(Row::secret("password", "Password"))]);
                (Dialog::new(&format!("Log in at {}", short(origin)), &text).with_form(form).button(NO, "Cancel", Kind::Cancel).button(YES, "Log In", Kind::Default), true)
            }
        };
        Self::new(What::Net { tab, id, login }, d, window, theme)
    }
    pub fn keep(origin: String, name: String, password: String, window: Rect, theme: &Theme) -> Self {
        let whose = if name.is_empty() { "the password".to_owned() } else { format!("the password of \u{201c}{}\u{201d}", short(&name)) };
        let d = Dialog::new("Keep this password?", &format!("The keychain of this computer can keep {whose} for {}. Breener offers it there and nowhere else.", short(&origin)))
            .button(NEVER, "Never Here", Kind::Plain).button(NO, "Not Now", Kind::Cancel).button(YES, "Keep", Kind::Default);
        Self::new(What::Keep { origin, name, password }, d, window, theme)
    }
    /// Offer what is kept for an origin. The page sees none of it before somebody says yes.
    pub fn fill(tab: u64, origin: String, names: Vec<String>, window: Rect, theme: &Theme) -> Self {
        let mut form = Form::new(window).plain();
        let shown = names.iter().map(|n| if n.is_empty() { "(no name)".to_owned() } else { short(n) });
        form.set_sections(vec![Section::new("").row(Row::choice("name", "Name", shown, 0))]);
        let d = Dialog::new("Fill in your password?", &format!("The keychain of this computer has one for {}.", short(&origin)))
            .with_form(form).button(NO, "Cancel", Kind::Cancel).button(YES, "Fill In", Kind::Default);
        Self::new(What::Fill { tab, origin, names }, d, window, theme)
    }
    pub fn more(chosen: &[std::path::PathBuf], window: Rect, theme: &Theme) -> Self {
        let last = chosen.last().and_then(|p| p.file_name()).map(|n| short(&n.to_string_lossy())).unwrap_or_default();
        let title = if chosen.len() == 1 { "1 file is chosen".to_owned() } else { format!("{} files are chosen", chosen.len()) };
        let d = Dialog::new(&title, &format!("The last one is {last}.")).button(NO, "Choose Another", Kind::Plain).button(YES, "Done", Kind::Default);
        Self::new(What::More, d, window, theme)
    }
    pub fn clear(window: Rect, theme: &Theme) -> Self {
        let mut form = Form::new(window).plain();
        form.set_sections(vec![Section::new("")
            .row(Row::choice("since", "From", SINCE.iter().map(|s| s.0), 0))
            .row(Row::check("history", "Where you were, and the list of downloads", true))
            .row(Row::check("cookies", "Cookies, logins, and what sites store", true))
            .row(Row::check("files", "Files from the network", true))]);
        let d = Dialog::new("Clear browsing data", "Bookmarks, open tabs, and saved files stay. You are logged out where you were logged in.")
            .with_form(form).button(NO, "Cancel", Kind::Cancel).button(YES, "Clear", Kind::Destructive);
        Self::new(What::Clear, d, window, theme)
    }
    /// From when on things are cleared, as seconds before now. None for everything.
    pub fn since(&self) -> Option<i64> {
        let text = self.dialog.form().map(|f| f.bytes("since").to_vec()).unwrap_or_default();
        SINCE.iter().find(|s| s.0.as_bytes() == text).and_then(|s| s.1)
    }
    pub fn is_on(&self, key: &str) -> bool {
        self.dialog.form().is_some_and(|f| f.is_on(key))
    }
    pub fn text(&self, key: &str) -> String {
        self.dialog.form().map(|f| String::from_utf8_lossy(f.bytes(key)).into_owned()).unwrap_or_default()
    }

    fn said(&self, e: DialogEvent) -> Said {
        match e {
            _ if self.since.elapsed() < AT_FIRST => Said::Nothing,
            DialogEvent::Chose(YES) => Said::Yes,
            DialogEvent::Chose(NEVER) => Said::Never,
            DialogEvent::Chose(_) => Said::No,
            DialogEvent::None => Said::Nothing,
        }
    }
    pub fn key(&mut self, k: &KeyInput<'_>) -> Said {
        if self.since.elapsed() < AT_FIRST {
            return Said::Nothing;
        }
        let e = self.dialog.key(k);
        self.said(e)
    }
    pub fn pointer(&mut self, i: &InputState) -> Said {
        let e = self.dialog.update(i);
        self.said(e)
    }
    pub fn draw(&self, fb: &mut Surface, theme: &Theme) {
        let high = (self.dialog.panel().h + 2 * TOP).min(self.window.h);
        draw_backdrop(fb, Rect::new(self.window.x, self.window.y + high, self.window.w, self.window.h - high), theme);
        self.dialog.draw(fb, theme);
    }
}
const SINCE: [(&str, Option<i64>); 4] = [("The last hour", Some(3600)), ("The last day", Some(86_400)), ("The last seven days", Some(604_800)), ("The beginning", None)];

/// Words of somebody else's, so that they stay one short line.
fn short(text: &str) -> String {
    let plain: String = text.chars().map(|c| if c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect();
    let mut out: String = plain.chars().take(80).collect();
    if plain.chars().count() > 80 {
        out.push('\u{2026}');
    }
    out
}
