//! What opens over a page: the options of a list, the words that a field offers, a calendar, colors, and what is wrong
//! with a field. All of it is drawn by the page inside the page's own part of the window. It can look like anything,
//! as a page can, and so nobody has to trust it: what the browser itself asks stands outside of the page.

use crate::fields::{plain, ACCENT};
use crate::paint::Painter;
use crate::scene::{Item, Layer, Look, Rect};
use breener_css::Rgba;
use breener_dom::NodeId;
use breener_form::number::{days_in, week_of, Date};
use breener_form::Kind as Control;
use breener_layout::write;

/// A `what` of an item with this bit is a part of what is open, and with all of them it is the page around it.
pub const PART: u32 = 1 << 31;
pub const OUT: u32 = u32::MAX;
/// The number of the list that scrolls.
pub const LIST: u32 = u32::MAX - 1;
const ROW: f32 = 22.0;
const EDGE: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct Row {
    pub text: String,
    /// What is said of it beside it.
    pub note: String,
    /// What it stands for: an option, or a word.
    pub option: Option<NodeId>,
    pub value: String,
    pub free: bool,
    /// The name of a group, which nobody can choose.
    pub head: bool,
    pub deep: bool,
}
#[derive(Clone, Debug)]
pub enum What {
    /// The options of a list, or words for a field. AT is the one that the keyboard or the mouse is at.
    Rows { rows: Vec<Row>, at: Option<usize>, words: bool },
    /// Days, or months. SHOWN is the year with its month that is seen, and CHOSEN what the field says, as a day or as
    /// months since the year 0. Nothing outside of ENDS can be chosen.
    Days { kind: Control, shown: (i64, u32), chosen: Option<i64>, today: i64, ends: (Option<i64>, Option<i64>) },
    Colors { chosen: [u8; 3], typed: String },
    Said { text: String },
}
#[derive(Clone, Debug)]
pub struct Popup {
    pub of: NodeId,
    pub what: What,
}

/// The parts of a calendar behind its days.
pub const BACK: u32 = 100;
pub const ON: u32 = 101;
pub const YEAR_BACK: u32 = 102;
pub const YEAR_ON: u32 = 103;
pub const TODAY: u32 = 104;
pub const CLEAR: u32 = 105;

/// The day in the first field of a month's calendar, whose weeks begin on Sunday, or on Monday if weeks are chosen.
pub fn first_day(kind: Control, (y, m): (i64, u32)) -> i64 {
    let first = Date { year: y, month: m, day: 1 };
    let days = first.days();
    days - i64::from(if kind == Control::Week { first.weekday() } else { (first.weekday() + 1) % 7 })
}
pub const SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const COLUMNS: usize = 12;
/// The colors to choose from: a row of grays, and the hues from light to dark.
pub fn color(at: usize) -> Option<[u8; 3]> {
    let (row, column) = (at / COLUMNS, at % COLUMNS);
    if row == 0 {
        let v = 255 - (column * 255 / (COLUMNS - 1)) as u8;
        return Some([v; 3]);
    }
    let (strong, light) = *[(0.35, 1.0), (0.6, 1.0), (1.0, 1.0), (1.0, 0.8), (1.0, 0.6), (1.0, 0.4)].get(row - 1)?;
    let hue = column as f32 / COLUMNS as f32 * 6.0;
    let part = |shift: f32| {
        let h = (hue + shift).rem_euclid(6.0);
        let own = ((h - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        ((1.0 - strong * (1.0 - own)) * light * 255.0).round() as u8
    };
    Some([part(0.0), part(4.0), part(2.0)])
}

struct Tones {
    back: Rgba,
    line: Rgba,
    text: Rgba,
    faint: Rgba,
}
impl Tones {
    fn of(dark: bool) -> Self {
        let c = |r, g, b| Rgba([r, g, b, 255]);
        if dark {
            Self { back: c(44, 44, 46), line: c(84, 84, 88), text: c(240, 240, 242), faint: c(150, 150, 156) }
        } else {
            Self { back: c(252, 252, 253), line: c(190, 190, 198), text: c(24, 24, 28), faint: c(124, 124, 132) }
        }
    }
}

/// Where a popup of this size stands: under the field if there is room, or over it.
fn place(field: Rect, seen: Rect, (w, h): (f32, f32)) -> Rect {
    let below = seen[1] + seen[3] - field[1] - field[3] - 4.0;
    let above = field[1] - seen[1] - 4.0;
    let (y, h) = if h <= below || below >= above { (field[1] + field[3] + 2.0, h.min(below.max(ROW * 2.0))) } else { let h = h.min(above); (field[1] - 2.0 - h, h) };
    let w = w.min(seen[2] - 8.0);
    [field[0].min(seen[0] + seen[2] - w - 4.0).max(seen[0] + 4.0), y.max(seen[1]), w, h]
}

/// How wide a text is, and the text as far as it fits into the WIDTH.
fn words(p: &mut Painter, text: &str, (x, y, high): (f32, f32, f32), width: f32, align: f32, (size, color, bold): (f32, Rgba, bool), behind: Rgba) -> f32 {
    let style = plain(size, color, bold);
    let mut chars: Vec<char> = text.chars().take(2000).collect();
    let mut w = write(p.fonts, &style, &chars, None);
    if w.rows[0].w > width {
        let dots = size;
        let fits = w.rows[0].edges.iter().take_while(|e| e.0.max(e.1) < width - dots).count();
        chars.truncate(fits);
        chars.push('\u{2026}');
        w = write(p.fonts, &style, &chars, None);
    }
    let own = &w.rows[0];
    let x = x + (width - own.w).max(0.0) * align;
    let base = p.snap(y + (high - w.line) / 2.0 + w.up);
    for (at, wide, t) in &own.texts {
        p.letters(t, x + at, base, *wide, color, 1.0, behind);
    }
    own.w
}
fn measure(p: &Painter, text: &str, size: f32) -> f32 {
    write(p.fonts, &plain(size, Rgba::BLACK, false), &text.chars().take(300).collect::<Vec<_>>(), None).rows[0].w
}

/// How far something with these parts around it is from where the page has it, for somebody who looks at the page through
/// a window of this height: what `walk` of the window does for what it draws.
fn moved(around: &[Layer], scroll: f32, scrolls: &std::collections::HashMap<u32, f32>, high: f32) -> f32 {
    let (mut off, mut view) = (-scroll, (0.0, high));
    for l in around {
        match l {
            Layer::Scroll { id, at, size } => {
                view = (at[1] + off, at[3]);
                off -= scrolls.get(id).copied().unwrap_or(0.0).min(size.1 - at[3]).max(0.0);
            }
            Layer::Fixed => (off, view) = (0.0, (0.0, high)),
            Layer::Sticky { at, top, bottom, limit } => {
                let (y, limit_y) = (at[1] + off, limit[1] + off);
                let mut by = 0.0f32;
                if let Some(b) = bottom {
                    by = (view.0 + view.1 - b - at[3] - y).min(0.0).max((limit_y - y).min(0.0));
                }
                if let Some(t) = top {
                    by = by.max((view.0 + t - y).max(0.0).min((limit_y + limit[3] - y - at[3]).max(0.0)));
                }
                off += by;
            }
            Layer::Clip { .. } => {}
        }
    }
    off
}
/// Draw it where its field is seen. What somebody chooses from stays there, and a message goes along with the page.
pub fn show(p: &mut Painter, popup: &Popup, view: (f32, f32), scroll: (f32, f32), root: &breener_layout::Frag) -> Option<(Rect, f32)> {
    let (mut field, around) = match p.fields.views.get(&popup.of) {
        Some(v) => (v.all, v.around.clone()),
        None => (crate::hands::rect_of(p.tree, root, popup.of)?, Vec::new()),
    };
    let fixed = around.iter().any(|l| matches!(l, Layer::Fixed));
    field[1] += moved(&around, scroll.1, &p.fields.scrolls, view.1);
    if !fixed {
        field[0] -= scroll.0;
    }
    let down = p.fields.scrolls.get(&LIST).copied().unwrap_or(0.0);
    if fixed || !matches!(popup.what, What::Said { .. }) {
        return paint(p, popup, field, [0.0, 0.0, view.0, view.1], true, down);
    }
    (field[0], field[1]) = (field[0] + scroll.0, field[1] + scroll.1);
    paint(p, popup, field, [scroll.0, scroll.1, view.0, view.1], false, down)
}

/// Draw it. FIELD is where its field is seen, SEEN is the part of the page that is seen, and DOWN is how far the list is
/// scrolled. Given back is the room of a list that scrolls, with the height of all that is in it.
fn paint(p: &mut Painter, popup: &Popup, field: Rect, seen: Rect, stays: bool, down: f32) -> Option<(Rect, f32)> {
    let mut room = None;
    let layers = if stays { vec![Layer::Fixed] } else { Vec::new() };
    p.staying += u32::from(stays);
    p.inside(&layers, |p| {
        let look = Tones::of(p.is_all_dark());
        if !matches!(popup.what, What::Said { .. }) {
            p.items.push(Item::Press { at: [-1.0e6, -1.0e6, 2.0e6, 1.0e7], what: OUT, own: true, look: Look::Arrow });
        }
        let sheet = |p: &mut Painter, at: Rect| {
            let radius = [6.0; 4];
            p.items.push(Item::Shadow { at: [at[0], at[1] + 3.0, at[2], at[3]], radius: 6.0, blur: 14.0, color: [0, 0, 0, 70] });
            p.items.push(Item::Round { at, radius, color: look.back.0 });
            p.items.push(Item::Ring { at, radius, width: [1.0; 4], color: look.line.0 });
        };
        match &popup.what {
            What::Rows { rows, at, .. } => {
                // The longest by their letters, since to measure ten thousand takes long.
                let mut long: Vec<&Row> = rows.iter().collect();
                long.sort_by_key(|r| std::cmp::Reverse(r.text.chars().count() + r.note.chars().count()));
                let wide = long.iter().take(8).map(|r| measure(p, &r.text, 13.0) + if r.deep { 12.0 } else { 0.0 } + if r.note.is_empty() { 0.0 } else { measure(p, &r.note, 11.0) + 16.0 }).fold(0.0, f32::max);
                let high = rows.len() as f32 * ROW + 2.0 * EDGE;
                let own = place(field, seen, ((wide + 36.0).max(field[2]), high.min(seen[3] * 0.6).max(ROW + 2.0 * EDGE)));
                let own = p.snapped(own[0], own[1], own[2], own[3]);
                sheet(p, own);
                let inner = [own[0] + 1.0, own[1] + 1.0, own[2] - 2.0, own[3] - 2.0];
                let layer = if high > own[3] + 0.5 { Layer::Scroll { id: LIST, at: inner, size: (inner[2], high - 2.0) } } else { Layer::Clip { at: inner, radius: [5.0; 4] } };
                let down = if high > own[3] + 0.5 { down } else { 0.0 };
                room = Some((inner, high - 2.0));
                p.inside(&[layer], |p| {
                    let first = (((down - inner[3]) / ROW).floor().max(0.0) as usize).min(rows.len());
                    let last = (((down + 2.0 * inner[3]) / ROW).ceil() as usize + 1).min(rows.len());
                    for (n, r) in rows.iter().enumerate().take(last).skip(first) {
                        let y = own[1] + EDGE + n as f32 * ROW;
                        let here = *at == Some(n) && r.free;
                        let line = [own[0] + 4.0, y, own[2] - 8.0, ROW];
                        if here {
                            p.items.push(Item::Round { at: line, radius: [4.0; 4], color: ACCENT.0 });
                        }
                        let color = if here { Rgba::WHITE } else if r.free { look.text } else { look.faint };
                        let left = line[0] + 10.0 + if r.deep { 12.0 } else { 0.0 };
                        let room = line[0] + line[2] - left - 8.0;
                        let behind = if here { ACCENT } else { look.back };
                        let w = words(p, &r.text, (left, y, ROW), room, 0.0, (13.0, color, r.head), behind);
                        if !r.note.is_empty() && w + 16.0 < room {
                            let faint = if here { Rgba::WHITE } else { look.faint };
                            words(p, &r.note, (left + w + 16.0, y, ROW), room - w - 16.0, 1.0, (11.0, faint, false), behind);
                        }
                        p.items.push(Item::Press { at: [own[0], y, own[2], ROW], what: PART | n as u32, own: true, look: Look::Arrow });
                    }
                });
            }
            What::Days { kind, shown, chosen, today, ends } => {
                let months = *kind == Control::Month;
                let (cell, high, rows) = if months { (58.0, 32.0, 3) } else { (32.0, 26.0, 6) };
                let columns = if months { 4 } else { 7 };
                let side = 10.0;
                let wide = cell * columns as f32 + 2.0 * side;
                let top = 34.0 + if months { 0.0 } else { 20.0 };
                let own = place(field, seen, (wide, top + high * rows as f32 + 34.0));
                let own = p.snapped(own[0], own[1], wide, top + high * rows as f32 + 34.0);
                sheet(p, own);
                p.items.push(Item::Press { at: own, what: PART | 99, own: true, look: Look::Arrow });
                let (x0, y0) = (own[0] + side, own[1]);
                let title = if months { shown.0.to_string() } else { format!("{} {}", breener_form::parts::MONTHS[(shown.1 as usize - 1).min(11)], shown.0) };
                words(p, &title, (x0 + 48.0, y0 + 4.0, 28.0), wide - 2.0 * side - 96.0, 0.5, (13.0, look.text, true), look.back);
                let steps: &[(f32, u32, &str)] = if months { &[(0.0, YEAR_BACK, "\u{2039}"), (wide - 2.0 * side - 24.0, YEAR_ON, "\u{203a}")] } else {
                    &[(0.0, YEAR_BACK, "\u{ab}"), (24.0, BACK, "\u{2039}"), (wide - 2.0 * side - 48.0, ON, "\u{203a}"), (wide - 2.0 * side - 24.0, YEAR_ON, "\u{bb}")]
                };
                for (x, what, sign) in steps {
                    let at = [x0 + x, y0 + 6.0, 24.0, 24.0];
                    words(p, sign, (at[0], at[1], at[3]), at[2], 0.5, (16.0, look.text, false), look.back);
                    p.items.push(Item::Press { at, what: PART | what, own: true, look: Look::Arrow });
                }
                let is_free = |d: i64| ends.0.is_none_or(|e| d >= e) && ends.1.is_none_or(|e| d <= e);
                let one = |p: &mut Painter, n: usize, text: &str, here: bool, now: bool, free: bool, faint: bool| {
                    let at = [x0 + (n % columns) as f32 * cell, y0 + top + (n / columns) as f32 * high, cell, high];
                    let inner = [at[0] + 2.0, at[1] + 1.0, at[2] - 4.0, at[3] - 2.0];
                    if here {
                        p.items.push(Item::Round { at: inner, radius: [5.0; 4], color: ACCENT.0 });
                    } else if now {
                        p.items.push(Item::Ring { at: inner, radius: [5.0; 4], width: [1.0; 4], color: ACCENT.0 });
                    }
                    let color = if here { Rgba::WHITE } else if !free { look.line } else if faint { look.faint } else { look.text };
                    words(p, text, (at[0], at[1], at[3]), at[2], 0.5, (12.0, color, false), if here { ACCENT } else { look.back });
                    if free {
                        p.items.push(Item::Press { at, what: PART | n as u32, own: true, look: Look::Arrow });
                    }
                };
                if months {
                    for (n, name) in SHORT.iter().enumerate() {
                        let own = shown.0 * 12 + n as i64;
                        one(p, n, name, *chosen == Some(own), *today == own, is_free(own), false);
                    }
                } else {
                    let names = if *kind == Control::Week { ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] } else { ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] };
                    for (n, name) in names.iter().enumerate() {
                        words(p, name, (x0 + n as f32 * cell, y0 + 32.0, 20.0), cell, 0.5, (11.0, look.faint, false), look.back);
                    }
                    let first = first_day(*kind, *shown);
                    for n in 0..42 {
                        let day = first + n as i64;
                        let d = Date::of_days(day);
                        let here = chosen.is_some_and(|c| if *kind == Control::Week { week_of(c) == week_of(day) } else { c == day });
                        one(p, n, &d.day.to_string(), here, *today == day, is_free(day), d.month != shown.1);
                    }
                }
                let y = y0 + top + high * rows as f32 + 4.0;
                for (x, what, text, align) in [(x0, CLEAR, "Clear", 0.0), (x0 + wide - 2.0 * side - 80.0, TODAY, if months { "This month" } else if *kind == Control::Week { "This week" } else { "Today" }, 1.0)] {
                    words(p, text, (x, y, 24.0), 80.0, align, (12.0, ACCENT, false), look.back);
                    p.items.push(Item::Press { at: [x, y, 80.0, 24.0], what: PART | what, own: true, look: Look::Arrow });
                }
            }
            What::Colors { chosen, typed } => {
                let (cell, side) = (20.0, 10.0);
                let wide = cell * COLUMNS as f32 + 2.0 * side;
                let size = (wide, cell * 7.0 + 2.0 * side + 30.0);
                let own = place(field, seen, size);
                let own = p.snapped(own[0], own[1], size.0, size.1);
                sheet(p, own);
                p.items.push(Item::Press { at: own, what: PART | 9999, own: true, look: Look::Arrow });
                for n in 0.. {
                    let Some(c) = color(n) else { break };
                    let at = [own[0] + side + (n % COLUMNS) as f32 * cell, own[1] + side + (n / COLUMNS) as f32 * cell, cell, cell];
                    let inner = [at[0] + 1.0, at[1] + 1.0, cell - 2.0, cell - 2.0];
                    p.items.push(Item::Round { at: inner, radius: [3.0; 4], color: [c[0], c[1], c[2], 255] });
                    let here = c == *chosen;
                    p.items.push(Item::Ring { at: if here { at } else { inner }, radius: [3.0; 4], width: [if here { 2.0 } else { 1.0 }; 4], color: if here { ACCENT.0 } else { [128, 128, 128, 70] } });
                    p.items.push(Item::Press { at, what: PART | n as u32, own: true, look: Look::Arrow });
                }
                let y = own[1] + side + 7.0 * cell + 8.0;
                p.items.push(Item::Round { at: [own[0] + side, y, 36.0, 22.0], radius: [4.0; 4], color: [chosen[0], chosen[1], chosen[2], 255] });
                p.items.push(Item::Ring { at: [own[0] + side, y, 36.0, 22.0], radius: [4.0; 4], width: [1.0; 4], color: [128, 128, 128, 110] });
                let text = if typed.is_empty() { format!("#{:02x}{:02x}{:02x}", chosen[0], chosen[1], chosen[2]) } else { format!("#{typed}") };
                words(p, &text, (own[0] + side + 46.0, y, 22.0), 80.0, 0.0, (13.0, look.text, false), look.back);
                words(p, "Or type its number", (own[0] + wide - side - 120.0, y, 22.0), 120.0, 1.0, (11.0, look.faint, false), look.back);
            }
            What::Said { text } => {
                let style = plain(13.0, look.text, false);
                let wide = 300.0f32.min(seen[2] - 30.0);
                let w = write(p.fonts, &style, &text.chars().take(400).collect::<Vec<_>>(), Some(wide));
                let high = w.rows.len() as f32 * w.line + 14.0;
                let own = place([field[0], field[1], field[2], field[3] + 5.0], seen, (w.rows.iter().map(|r| r.w).fold(0.0, f32::max) + 46.0, high));
                let own = p.snapped(own[0], own[1], own[2], high);
                sheet(p, own);
                let (x, below) = ((field[0] + 18.0).min(own[0] + own[2] - 14.0), own[1] > field[1]);
                let (tip, foot) = if below { (own[1] - 6.0, own[1] + 1.0) } else { (own[1] + own[3] + 6.0, own[1] + own[3] - 1.0) };
                p.items.push(Item::Shape { points: vec![(x, tip), (x + 7.0, foot), (x - 7.0, foot)], color: look.back.0 });
                // A sign that it is about something wrong.
                let at = [own[0] + 10.0, own[1] + 7.0 + (w.line - 16.0) / 2.0, 16.0, 16.0];
                p.items.push(Item::Round { at, radius: [8.0; 4], color: [232, 148, 24, 255] });
                p.items.push(Item::Rect { at: p.snapped(at[0] + 7.0, at[1] + 3.5, 2.0, 5.5), color: [255; 4] });
                p.items.push(Item::Rect { at: p.snapped(at[0] + 7.0, at[1] + 10.5, 2.0, 2.0), color: [255; 4] });
                for (n, r) in w.rows.iter().enumerate() {
                    let base = p.snap(own[1] + 7.0 + n as f32 * w.line + w.up);
                    for (x, wide, t) in &r.texts {
                        p.letters(t, own[0] + 34.0 + x, base, *wide, look.text, 1.0, look.back);
                    }
                }
            }
        }
    });
    p.staying -= u32::from(stays);
    room
}

/// The month so many months further.
pub fn month_on((y, m): (i64, u32), by: i64) -> (i64, u32) {
    let n = y * 12 + i64::from(m) - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) as u32 + 1)
}
/// The same day in another month, or the last one there.
pub fn day_on(day: i64, months: i64) -> i64 {
    let d = Date::of_days(day);
    let (y, m) = month_on((d.year, d.month), months);
    Date { year: y, month: m, day: d.day.min(days_in(y, m)) }.days()
}
