//! A page with a script, as its process runs it, with no window and no fonts.

use breener_page::{run, Options};
use breener_page::scene::{FromPage, Item, ToPage, View};
use std::sync::mpsc::channel;
use std::time::Duration;

/// What a page says until it is silent for a while, if this is its text.
fn said(text: &'static str) -> Vec<FromPage> {
    let (to, from_us) = channel();
    let (out, hear) = channel();
    std::thread::Builder::new().stack_size(64 << 20).spawn(move || run(from_us, Box::new(move |m| drop(out.send(m))), Options::default())).unwrap();
    to.send(ToPage::Open { url: "file:///page.html".into(), view: View { w: 800.0, h: 600.0, scale: 1.0, dark: false } }).unwrap();
    to.send(ToPage::Seen { shown: true, focus: true }).unwrap();
    let mut all = vec![];
    while let Ok(m) = hear.recv_timeout(Duration::from_secs(2)) {
        match &m {
            FromPage::Fetch { id, url, .. } => {
                let (id, url) = (*id, url.clone());
                to.send(ToPage::Head { id, url, status: 200, kind: "text/html; charset=utf-8".into(), headers: vec![] }).unwrap();
                to.send(ToPage::Body { id, part: breener_wire::Bytes(text.as_bytes().to_vec()) }).unwrap();
                to.send(ToPage::End { id, error: None }).unwrap();
            }
            FromPage::Font { number, .. } => to.send(ToPage::Font { number: *number, bytes: None }).unwrap(),
            _ => {}
        }
        all.push(m);
    }
    all
}
fn words(all: &[FromPage]) -> Vec<&str> {
    all.iter().filter_map(|m| if let FromPage::Say { text } = m { Some(&**text) } else { None }).collect()
}

#[test]
fn what_a_script_measured_is_drawn_too() {
    let all = said("<!DOCTYPE html><p id=p style='height: 30px'>before</p><script>setTimeout(() => { p.style.background = 'red'; console.log(p.offsetHeight >= 0) }, 300)</script>");
    assert_eq!(words(&all), ["log: true"]);
    let red = |i: &Item| matches!(i, Item::Rect { color: [255, 0, 0, 255], .. });
    assert!(all.iter().any(|m| matches!(m, FromPage::Scene { scene } | FromPage::Change { scene, .. } if scene.items.iter().any(red))), "nothing was drawn after that");
}

#[test]
fn a_placed_box_in_a_line_from_the_right_makes_no_page_wider() {
    let all = said("<!DOCTYPE html><html dir=rtl><p>one <span style='position: absolute; width: 20px; height: 9px'></span> two<script>const d = document.documentElement; setTimeout(() => console.log(d.scrollWidth - d.clientWidth), 100)</script>");
    assert_eq!(words(&all), ["log: 0"]);
}

#[test]
fn a_page_with_a_base_of_its_own_is_read() {
    let all = said("<!DOCTYPE html><base href='/a/'><p>one<script>document.querySelector('base').href = '/b/'; console.log(document.baseURI)</script>");
    assert_eq!(words(&all), ["log: file:///b/"]);
}
