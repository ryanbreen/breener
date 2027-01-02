//! The window without a screen: a script moves the pointer and types, and writes pictures of what the window shows.
//! This is how the window is tried out where nobody looks.

use crate::browser::Options;
use crate::window::{Window, SIZE};
use breengel::app::{App, Ui, UiEvent};
use breengel::{InputState, Phase, Theme};
use libbui::{Key, KeyInput};
use libgfx::surface::{Format, Surface};
use libimg::png::Image;
use std::time::{Duration, Instant};

type Failed = Box<dyn std::error::Error>;

fn named(name: &str) -> Option<Key> {
    Some(match name {
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        _ => return None,
    })
}

/// A window without a screen, and hands for it.
pub struct Play {
    pub window: Window,
    ui: Ui,
    surface: Surface,
    size: (u32, u32),
    time: u64,
    held: bool,
}
impl Play {
    /// With so many pixels of the screen in one of the window, or as many as this screen has.
    pub fn new(options: Options, addresses: &[String], scale: Option<u32>) -> Result<Self, Failed> {
        let make = |w: u32, h: u32| Surface::new(w as usize, h as usize, Format::BGRX).map_err(|e| format!("{e:?}"));
        // The screen says how many pixels of it make one of the window.
        let scale = match scale {
            Some(s) => s,
            None => make(1, 1)?.ui_scale(),
        };
        let size = (SIZE.0 as u32 * scale, SIZE.1 as u32 * scale);
        let surface = make(size.0, size.1)?;
        let mut play = Self { window: Window::new(options, addresses)?, ui: Ui::new(size, scale, 0), surface, size, time: 1000, held: false };
        play.send(&UiEvent::Layout);
        Ok(play)
    }
    /// The news of the pages, and the next frame of whatever moves.
    pub fn poll(&mut self) {
        self.time += 8;
        self.send(&UiEvent::Poll);
        self.send(&UiEvent::Frame { elapsed_ms: 8 });
    }
    /// Draw the window, and wait until the device is done with it.
    pub fn draw(&mut self) -> Result<(), Failed> {
        let Self { window, surface, .. } = self;
        surface.batch(|fb| window.draw(fb, Theme::active()));
        surface.wait().map_err(|e| format!("a frame: {e}"))?;
        Ok(())
    }
    /// How long the device takes for a frame with nothing in it, which is how busy others keep it.
    pub fn nothing(&mut self) -> Duration {
        let start = Instant::now();
        self.surface.batch(|fb| fb.clear(libgfx::color::Color::rgb(0, 0, 0)));
        let _ = self.surface.wait();
        start.elapsed()
    }
    fn send(&mut self, e: &UiEvent<'_>) {
        self.window.event(e, &mut self.ui);
    }
    fn pointer(&mut self, x: i32, y: i32, down: bool) {
        self.time += 20;
        let i = InputState::from_raw(x, y, down.into(), self.held.into(), self.time);
        self.held = down;
        self.send(&UiEvent::Pointer(i));
    }
    /// Frames for this long, with the news of the pages between them. They are drawn, as what a frame asks for and does not
    /// get yet is there in a later one.
    fn run(&mut self, most: u64, mut until: impl FnMut(&Window) -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(most) && !until(&self.window) {
            std::thread::sleep(Duration::from_millis(8));
            self.poll();
            if let Err(e) = self.draw() {
                eprintln!("breener: {e}");
            }
        }
    }
    fn write(&mut self, path: &str) -> Result<(), Failed> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let Self { window, surface, .. } = self;
        surface.batch(|fb| window.draw(fb, Theme::active()));
        let mut pixels = vec![0; w * h * 4];
        surface.read(&mut pixels, w * 4).map_err(|e| format!("reading the picture back: {e}"))?;
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        let image = Image { width: self.size.0, height: self.size.1, pixels };
        std::fs::write(path, libimg_encode::encode(&image).map_err(|e| format!("{e:?}"))?)?;
        Ok(())
    }
    pub fn line(&mut self, line: &str) -> Result<(), Failed> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let numbers: Vec<i32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
        match (word, &numbers[..]) {
            ("wait", _) => {
                self.run(300, |_| false);
                self.run(30_000, |w| w.b.tab().is_none_or(|t| !t.loading));
                self.run(100, |_| false);
            }
            ("rest", [n]) => self.run(*n as u64, |_| false),
            ("move", [x, y]) => self.pointer(*x, *y, false),
            ("click", [x, y]) => {
                self.time += 1000;
                self.pointer(*x, *y, false);
                self.pointer(*x, *y, true);
                self.pointer(*x, *y, false);
            }
            ("double", [x, y]) => {
                self.time += 1000;
                for down in [false, true, false, true, false] {
                    self.pointer(*x, *y, down);
                }
            }
            ("menu", [x, y]) => self.send(&UiEvent::SecondaryPress { x: *x, y: *y }),
            ("drag", [x0, y0, x1, y1]) => {
                self.time += 1000;
                self.pointer(*x0, *y0, false);
                self.pointer(*x0, *y0, true);
                for n in 1..=8 {
                    self.pointer(x0 + (x1 - x0) * n / 8, y0 + (y1 - y0) * n / 8, true);
                }
                self.pointer(*x1, *y1, false);
            }
            ("scroll", [dx, dy]) => self.send(&UiEvent::ScrollBy { dx: *dx as f32, dy: *dy as f32, phase: Phase::Changed }),
            ("type", _) => {
                for c in rest.chars() {
                    let mut room = [0; 4];
                    let text = c.encode_utf8(&mut room);
                    let mut k = KeyInput::text(text);
                    k.key = if c == ' ' { Key::Space } else { Key::Char };
                    self.send(&UiEvent::Key(k));
                }
            }
            ("key", _) => {
                let mut parts: Vec<&str> = rest.split('+').collect();
                let last = parts.pop().unwrap_or("");
                let mut k = named(last).map_or_else(|| KeyInput::text(last), KeyInput::new);
                k = k.with_modifiers(parts.contains(&"shift"), parts.contains(&"ctrl"), parts.contains(&"alt"), parts.contains(&"cmd"));
                self.send(&UiEvent::Key(k));
            }
            ("shot", _) => self.write(rest)?,
            ("" | "#", _) => {}
            _ => return Err(format!("the script says {line:?}").into()),
        }
        Ok(())
    }
}

pub fn run(path: &str, options: Options, addresses: &[String]) -> Result<(), Failed> {
    let script = std::fs::read_to_string(path)?;
    let mut play = Play::new(options, addresses, None)?;
    for line in script.lines() {
        play.line(line.trim())?;
    }
    Ok(())
}
