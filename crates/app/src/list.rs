//! The list of a page, and how high its parts stand, so that a frame looks only at what is near to what it shows. A list
//! can have hundreds of thousands of things, of which a window shows some hundred.

use breener_page::scene::{Item, Layer, Scene};

/// How many things stand together.
const PART: usize = 32;
/// Beyond this, places in pixels of the screen stop at their end, and say nothing about what is seen.
const FAR: f32 = 1e6;

/// A part of the list that can be left out as a whole: from where to where it goes, and how high it is in its layer.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub from: u32,
    pub to: u32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Debug)]
pub struct List {
    scene: Scene,
    /// In the order of their beginnings. One that is a layer comes before what is in it.
    pub parts: Vec<Part>,
}
impl std::ops::Deref for List {
    type Target = Scene;
    fn deref(&self) -> &Scene {
        &self.scene
    }
}

/// From where to where something can be seen, and a bit more. None if it is never seen, or changes nothing.
fn room(item: &Item) -> Option<(f32, f32)> {
    let of = |at: &[f32; 4], more: f32| (at[1] - more, at[1] + at[3] + more);
    Some(match item {
        Item::Text { text } => (text.y - 2.0 * text.size, text.y + text.size),
        Item::Rect { at, .. } | Item::Round { at, .. } | Item::Ring { at, .. } | Item::Link { at, .. } | Item::Press { at, .. } => of(at, 0.0),
        Item::Picture { area, .. } => of(area, 0.0),
        Item::Shadow { at, blur, .. } => of(at, blur.abs() + 2.0),
        Item::Shape { points, .. } => points.iter().fold((f32::MAX, f32::MIN), |r, p| if p.1.is_finite() { (r.0.min(p.1), r.1.max(p.1)) } else { (f32::MIN, f32::MAX) }),
        Item::Begin { .. } | Item::End => return None,
    })
}

impl List {
    pub fn of(scene: Scene) -> Self {
        let mut parts: Vec<Part> = Vec::with_capacity(scene.items.len() / PART + 1);
        // The layers that are open: where their part is, and whether something in them leaves them.
        let mut open: Vec<(usize, bool)> = Vec::new();
        let mut now: Option<Part> = None;
        // What has no end that one can count with is always looked at.
        let close = |parts: &mut Vec<Part>, now: &mut Option<Part>| {
            if let Some(p) = now.take() {
                parts.push(p);
            }
        };
        for (n, item) in scene.items.iter().enumerate() {
            let n32 = n as u32;
            match item {
                Item::Begin { layer } => {
                    close(&mut parts, &mut now);
                    let (top, bottom) = match layer {
                        Layer::Clip { at, .. } | Layer::Scroll { at, .. } => (at[1], at[1] + at[3]),
                        Layer::Fixed | Layer::Sticky { .. } => (f32::MIN, f32::MAX),
                    };
                    open.push((parts.len(), matches!(layer, Layer::Fixed)));
                    parts.push(Part { from: n32, to: n32, top, bottom });
                }
                Item::End => {
                    close(&mut parts, &mut now);
                    let Some((at, leaves)) = open.pop() else { continue };
                    if leaves {
                        (parts[at].top, parts[at].bottom) = (f32::MIN, f32::MAX);
                        if let Some(outer) = open.last_mut() {
                            outer.1 = true;
                        }
                    }
                    parts[at].to = n32 + 1;
                }
                _ => {
                    let (top, bottom) = room(item).filter(|r| r.0.abs() < FAR && r.1.abs() < FAR).unwrap_or((f32::MIN, f32::MAX));
                    match &mut now {
                        Some(p) if n - (p.from as usize) < PART => (p.to, p.top, p.bottom) = (n32 + 1, p.top.min(top), p.bottom.max(bottom)),
                        _ => {
                            close(&mut parts, &mut now);
                            now = Some(Part { from: n32, to: n32 + 1, top, bottom });
                        }
                    }
                }
            }
        }
        close(&mut parts, &mut now);
        // A layer without an end holds whatever follows.
        for (at, _) in open {
            (parts[at].top, parts[at].bottom) = (f32::MIN, f32::MAX);
        }
        Self { scene, parts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{meet, walk, walk_all};
    use crate::px::is_empty;
    use libgfx::surface::Rect as Area;
    use std::collections::HashMap;

    /// What a walk over the whole list sees is what one sees that leaves parts out.
    #[test]
    fn nothing_that_is_seen_is_left_out() {
        let mut state = 7u32;
        let mut next = |below: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) % below
        };
        for round in 0..300 {
            let (mut items, mut open) = (Vec::new(), 0);
            for _ in 0..400 {
                let y = match next(200) {
                    0 => f32::NAN,
                    1 => f32::INFINITY,
                    2 => -3e9,
                    _ => next(9000) as f32 - 500.0,
                };
                let at = [next(900) as f32, y, next(300) as f32, next(400) as f32];
                let limit = [0.0, y - 200.0, 900.0, 1200.0];
                items.push(match next(12) {
                    0 => Item::Begin { layer: Layer::Clip { at, radius: [0.0; 4] } },
                    1 => Item::Begin { layer: Layer::Scroll { id: next(3), at, size: (900.0, 2000.0) } },
                    2 if next(4) == 0 => Item::Begin { layer: Layer::Fixed },
                    3 => Item::Begin { layer: Layer::Sticky { at, top: Some(10.0), bottom: None, limit } },
                    4..=7 if open > 0 => Item::End,
                    8 => Item::Shape { points: vec![(0.0, y), (40.0, y + 50.0), (80.0, y)], color: [0; 4] },
                    _ => Item::Rect { at, color: [0; 4] },
                });
                match items.last() {
                    Some(Item::Begin { .. }) => open += 1,
                    Some(Item::End) => open -= 1,
                    _ => {}
                }
            }
            if round % 2 == 0 {
                items.extend((0..open).map(|_| Item::End));
            }
            let list = List::of(Scene { w: 900.0, h: 9000.0, canvas: [0; 4], items, links: Vec::new(), done: true, boxes: 0, nodes: 0 });
            let port = Area::new(0, 40, 900, 700);
            let scrollers: HashMap<u32, (f32, f32)> = [(1, (0.0, 300.0))].into();
            for scale in [0.5, 1.0, 2.0] {
                let scroll = (0.0, next(9000) as f32);
                let seen = |all: bool| {
                    let mut out = Vec::new();
                    let mut each = |n: usize, item: &Item, place: &crate::draw::Place| {
                        let at = match item {
                            Item::Rect { at, .. } => *at,
                            Item::Shape { points, .. } => [0.0, points[0].1, 80.0, 50.0],
                            _ => return,
                        };
                        if !is_empty(meet(place.area(&at), place.clip)) {
                            out.push((n, place.area(&at), place.clip));
                        }
                    };
                    if all { walk_all(&list, port, scale, scroll, &scrollers, &mut each) } else { walk(&list, port, scale, scroll, &scrollers, &mut each) }
                    out
                };
                assert_eq!(seen(true), seen(false), "round {round}");
            }
        }
    }
}
