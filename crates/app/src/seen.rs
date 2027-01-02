//! Whether a person sees a field of a page, by what the window itself draws. A page can lay a field where nobody looks: out
//! of the window, as small as a dot, or behind something else. A password goes into none of those.

use crate::draw::{self, Place};
use breener_page::scene::{Item, Scene};
use libgfx::surface::Rect as Area;
use std::collections::HashMap;

/// How large a field is at least, and how high at most, in pixels of CSS on the screen.
const LEAST: (f32, f32) = (40.0, 12.0);
const MOST: f32 = 200.0;
/// How much of its color something has that hides what is behind it.
const HIDES: u8 = 100;

fn meet(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Area { x, y, w: (a.x + a.w).min(b.x + b.w) - x, h: (a.y + a.h).min(b.y + b.h) - y }
}
fn inside(a: &Area, (x, y): (i32, i32)) -> bool {
    x >= a.x && y >= a.y && x < a.x + a.w && y < a.y + a.h
}
/// Where the letters of a field end in the list, which come right behind its place.
fn own(items: &[Item], at: usize) -> usize {
    let Some(first) = items.iter().skip(at).take(16).position(|i| matches!(i, Item::Begin { .. })) else { return at };
    let mut open = 0;
    for (n, item) in items.iter().enumerate().skip(at + first) {
        match item {
            Item::Begin { .. } => open += 1,
            Item::End if open == 1 => return n,
            Item::End => open -= 1,
            _ => {}
        }
    }
    items.len()
}

/// The place of the field WHAT on the screen, if somebody can see it there and it looks like a field.
pub fn field(scene: &Scene, port: Area, scale: f32, scroll: (f32, f32), scrollers: &HashMap<u32, (f32, f32)>, what: u32) -> Option<Area> {
    let mut found: Option<(usize, Area)> = None;
    let each = |go: &mut dyn FnMut(usize, &Item, &Place)| draw::walk(scene, port, scale, scroll, scrollers, |n, i, p| go(n, i, p));
    each(&mut |n, item, place| {
        if let (Item::Press { at, what: w, .. }, None) = (item, &found) {
            if *w == what {
                found = Some((n, meet(place.area(at), place.clip)));
            }
        }
    });
    // What counts is the part of it that is seen.
    let (at, area) = found?;
    let (w, h) = (area.w as f32 / scale, area.h as f32 / scale);
    if !(w >= LEAST.0 && h >= LEAST.1 && h <= MOST) {
        return None;
    }
    let end = own(&scene.items, at);
    // Along its middle, nothing lies over it that hides it, or that takes what is done there.
    let points = [1, 2, 3].map(|n| (area.x + area.w * n / 4, area.y + area.h / 2));
    let mut covered = false;
    each(&mut |n, item, place| {
        if n <= end {
            return;
        }
        let over = match item {
            Item::Press { at, what: w, .. } if *w != what => place.area(at),
            Item::Link { at, .. } => place.area(at),
            Item::Rect { at, color } | Item::Round { at, color, .. } if color[3] >= HIDES => place.area(at),
            Item::Picture { area, .. } => place.area(area),
            Item::Shape { points, color } if color[3] >= HIDES => {
                let ends = |get: fn(&(f32, f32)) -> f32| points.iter().map(get).fold((f32::MAX, f32::MIN), |e, v| (e.0.min(v), e.1.max(v)));
                let (x, y) = (ends(|p| p.0), ends(|p| p.1));
                if x.0 > x.1 {
                    return;
                }
                place.area(&[x.0, y.0, x.1 - x.0, y.1 - y.0])
            }
            _ => return,
        };
        let over = meet(over, place.clip);
        covered |= points.iter().any(|p| inside(&over, *p));
    });
    (!covered).then_some(area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use breener_page::scene::{Layer, Look};

    #[test]
    fn a_field_that_nobody_sees() {
        let port = Area { x: 0, y: 100, w: 1600, h: 1200 };
        let press = |at: [f32; 4], what: u32| Item::Press { at, what, own: true, look: Look::Text };
        let rect = |at: [f32; 4], alpha: u8| Item::Rect { at, color: [255, 255, 255, alpha] };
        let clip = |at: [f32; 4]| Item::Begin { layer: Layer::Clip { at, radius: [0.0; 4] } };
        let good = [100.0, 50.0, 200.0, 24.0];
        // The field as the page lists it, with a mark over the letters that are chosen in it.
        let field = |at: [f32; 4]| vec![rect(at, 255), press(at, 7), clip(at), rect(at, 255), Item::End];
        let see = |items: Vec<Item>, scroll: f32| {
            let scene = Scene { w: 800.0, h: 4000.0, canvas: [255; 4], items, links: Vec::new(), apart: Vec::new(), done: true, boxes: 0, nodes: 0 };
            super::field(&scene, port, 2.0, (0.0, scroll), &HashMap::new(), 7)
        };
        let with = |more: Vec<Item>| [field(good), more].concat();
        assert_eq!(see(field(good), 0.0), Some(Area { x: 200, y: 200, w: 400, h: 48 }));
        // Something beside it, and something that one sees through.
        assert!(see(with(vec![rect([320.0, 50.0, 99.0, 24.0], 255), rect(good, 40)]), 0.0).is_some());
        // Half out of the window there is enough of it left, and then none.
        assert!(see(field([-100.0, 50.0, 200.0, 24.0]), 0.0).is_some());
        for (why, items, scroll) in [
            ("it is not there", vec![press(good, 8)], 0.0),
            ("it is far to the left", field([-9000.0, 50.0, 200.0, 24.0]), 0.0),
            ("it is scrolled away", field(good), 300.0),
            ("it is below the window", field([100.0, 700.0, 200.0, 24.0]), 0.0),
            ("it is a dot", field([100.0, 50.0, 1.0, 1.0]), 0.0),
            ("it is a line", field([100.0, 50.0, 200.0, 3.0]), 0.0),
            ("it is a wall", field([0.0, 0.0, 800.0, 500.0]), 0.0),
            ("it is cut off", [vec![clip([0.0, 0.0, 0.0, 0.0])], field(good), vec![Item::End]].concat(), 0.0),
            ("something hides it", with(vec![rect([90.0, 40.0, 300.0, 50.0], 255)]), 0.0),
            ("something hides a part of it", with(vec![rect([90.0, 40.0, 100.0, 50.0], 255)]), 0.0),
            ("a picture hides it", with(vec![Item::Picture { id: 1, area: good, first: good, step: (1.0, 1.0) }]), 0.0),
            ("a shape hides it", with(vec![Item::Shape { points: vec![(0.0, 0.0), (900.0, 0.0), (900.0, 900.0)], color: [0, 0, 0, 255] }]), 0.0),
            ("another field is over it", with(vec![press(good, 9)]), 0.0),
            ("a link is over it", with(vec![Item::Link { at: good, to: 0 }]), 0.0),
        ] {
            assert_eq!(see(items, scroll), None, "{why}");
        }
    }
}
