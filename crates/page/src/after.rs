//! What happens to a part of the list after it was made: a box that is turned or made larger, and one whose colors
//! go through a filter.

use crate::paint::{Change, Gallery};
use crate::scene::{Item, Layer, Rect};
use breener_css::style::{Filter, Transform};
use breener_css::Style;
use breener_picture::svg::{both, Matrix, SAME};
use breener_text::{Fonts, COLOR};

/// What is left to do for a box at X and Y, in which every move was already counted. None if that is nothing.
pub fn matrix(s: &Style, (x, y): (f32, f32), (w, h): (f32, f32)) -> Option<Matrix> {
    let only_moves = s.rotate == 0.0 && s.scale == (1.0, 1.0)
        && s.transform.iter().all(|t| matches!(t, Transform::Move(..) | Transform::Turn(0.0) | Transform::Scale(1.0, 1.0) | Transform::Matrix([1.0, 0.0, 0.0, 1.0, _, _])));
    if only_moves {
        return None;
    }
    let mut moved = (0.0, 0.0);
    let turn = |d: f32| { let (sin, cos) = d.to_radians().sin_cos(); [cos, sin, -sin, cos, 0.0, 0.0] };
    let first = s.translate.as_ref().map_or((0.0, 0.0), |(a, b)| (a.or_zero(w), b.or_zero(h)));
    let mut all = both(both([1.0, 0.0, 0.0, 1.0, first.0, first.1], turn(s.rotate)), [s.scale.0, 0.0, 0.0, s.scale.1, 0.0, 0.0]);
    moved = (moved.0 + first.0, moved.1 + first.1);
    for t in s.transform.iter() {
        let own = match t {
            Transform::Move(a, b) => [1.0, 0.0, 0.0, 1.0, a.or_zero(w), b.or_zero(h)],
            Transform::Scale(a, b) => [*a, 0.0, 0.0, *b, 0.0, 0.0],
            Transform::Turn(d) => turn(*d),
            Transform::Matrix(m) => *m,
        };
        moved = (moved.0 + own[4], moved.1 + own[5]);
        all = both(all, own);
    }
    // Around a point that stays where it is, which is known from the corner before the moves.
    let (ox, oy) = (x - moved.0 + s.transform_origin.0.or_zero(w), y - moved.1 + s.transform_origin.1.or_zero(h));
    let all = both(both([1.0, 0.0, 0.0, 1.0, ox, oy], all), [1.0, 0.0, 0.0, 1.0, -ox - moved.0, -oy - moved.1]);
    (all.iter().all(|n| n.is_finite() && n.abs() < 1e6) && all != SAME).then_some(all)
}

pub fn go(m: &Matrix, (x, y): (f32, f32)) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}
/// The box around a rectangle that was turned.
pub fn around(m: &Matrix, r: &Rect) -> Rect {
    let all = corners(r).map(|p| go(m, p));
    let low = all.iter().fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let high = all.iter().fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    [low.0, low.1, high.0 - low.0, high.1 - low.1]
}
fn corners([x, y, w, h]: &Rect) -> [(f32, f32); 4] {
    [(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h)]
}
/// The points of a rectangle with round corners, and of the first one once more.
fn outline(r: &Rect, radius: &[f32; 4]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for (n, (x, y)) in corners(r).into_iter().enumerate() {
        let k = radius[n].max(0.0);
        if k == 0.0 {
            out.push((x, y));
            continue;
        }
        let c = (if n == 0 || n == 3 { x + k } else { x - k }, if n < 2 { y + k } else { y - k });
        for step in 0..=8 {
            let (sin, cos) = (std::f32::consts::FRAC_PI_2 * (n as f32 + 2.0 + step as f32 / 8.0)).sin_cos();
            out.push((c.0 + k * cos, c.1 + k * sin));
        }
    }
    out.push(out[0]);
    out
}

/// Turn all items, whose pictures ART has.
pub fn turn(items: &mut [Item], m: &Matrix, art: &mut dyn Gallery, fonts: &Fonts, scale: f32) {
    let plain = m[1] == 0.0 && m[2] == 0.0 && m[0] > 0.0 && m[3] > 0.0;
    let less = m[0].abs().max(m[1].abs()).min(m[3].abs().max(m[2].abs()));
    let all = |points: Vec<(f32, f32)>| points.into_iter().map(|p| go(m, p)).collect();
    let snap = |v: f32| (v * scale).round() / scale;
    for item in items {
        let next = match item {
            Item::Rect { at, color } if !plain => Item::Shape { points: all(corners(at).to_vec()), color: *color },
            Item::Round { at, radius, color } if !plain => Item::Shape { points: all(outline(at, radius)), color: *color },
            Item::Ring { at, radius, width: w, color } if !plain => {
                let inner = [at[0] + w[3], at[1] + w[0], at[2] - w[1] - w[3], at[3] - w[0] - w[2]];
                let mut points = outline(at, radius);
                if inner[2] > 0.0 && inner[3] > 0.0 {
                    // The inside goes the other way around, so that it stays empty.
                    points.extend(outline(&inner, &[0, 1, 2, 3].map(|n: usize| (radius[n] - w[n].max(w[(n + 3) % 4])).max(0.0))).into_iter().rev());
                }
                Item::Shape { points: all(points), color: *color }
            }
            Item::Rect { at, .. } | Item::Link { at, .. } | Item::Press { at, .. } => { *at = around(m, at); continue }
            Item::Round { at, radius, .. } => { (*at, *radius) = (around(m, at), radius.map(|r| r * less)); continue }
            Item::Ring { at, radius, width: w, .. } => {
                (*at, *radius, *w) = (around(m, at), radius.map(|r| r * less), [w[0] * m[3], w[1] * m[0], w[2] * m[3], w[3] * m[0]]);
                continue;
            }
            Item::Shape { points, .. } => { points.iter_mut().for_each(|p| *p = go(m, *p)); continue }
            Item::Shadow { at, radius, blur, .. } => { (*at, *radius, *blur) = (around(m, at), *radius * less, *blur * less); continue }
            Item::Begin { layer: Layer::Clip { at, radius } } => {
                let same = radius.iter().all(|r| *r == radius[0]);
                (*at, *radius) = (around(m, at), if plain || same { radius.map(|r| r * less) } else { [0.0; 4] });
                continue;
            }
            Item::Begin { layer: Layer::Scroll { at, size, .. } } => { (*at, *size) = (around(m, at), (size.0 * less, size.1 * less)); continue }
            Item::Begin { .. } | Item::End => continue,
            Item::Text { text: t } if plain || t.font == COLOR => {
                (t.x, t.y) = go(m, (t.x, t.y));
                (t.w, t.size, t.spacing) = (t.w * m[0], t.size * m[3], t.spacing * m[0]);
                t.pinned.iter_mut().for_each(|p| p.1 = (p.1.0 * m[0], p.1.1 * m[3]));
                continue;
            }
            Item::Text { text: t } => {
                let Some(font) = fonts.font(t.font) else { continue };
                let rise = font.metrics(t.size);
                let at = [t.x, t.y - rise.ascender, t.w + t.size / 4.0, rise.ascender - rise.descender];
                let to = around(m, &at);
                let first = (snap(to[0]), snap(to[1]));
                let size = [to[2], to[3]].map(|n| ((n * scale).ceil() as u32).saturating_add(1)).into();
                let (wide, high): (u32, u32) = size;
                if wide > 4000 || high > 4000 {
                    continue;
                }
                let own = both([scale, 0.0, 0.0, scale, -first.0 * scale, -first.1 * scale], both(*m, [1.0, 0.0, 0.0, 1.0, t.x, t.y]));
                let change = Change::Words { shown: t.shown.clone(), font: t.font, slant: t.slant, bold: t.bold, size: t.size, spacing: t.spacing, color: t.color, m: own };
                let at = [first.0, first.1, size.0 as f32 / scale, size.1 as f32 / scale];
                match art.changed(0, change, size, Some(first.1)) {
                    Some(id) => Item::Picture { id, area: at, first: at, step: (at[2], at[3]) },
                    None => continue,
                }
            }
            Item::Picture { id, area, first, step } => {
                let to = around(m, area);
                let to = [snap(to[0]), snap(to[1]), snap(to[2]).max(1.0 / scale), snap(to[3]).max(1.0 / scale)];
                let pixels = |r: &Rect| ((r[2] * scale).round() as u32, (r[3] * scale).round() as u32);
                if plain {
                    let (area_to, first_to) = (around(m, area), around(m, first));
                    let first_to = [snap(first_to[0]), snap(first_to[1]), snap(first_to[2]).max(1.0 / scale), snap(first_to[3]).max(1.0 / scale)];
                    if let Some(n) = art.changed(*id, Change::Size, pixels(&first_to), Some(first_to[1])) {
                        (*id, *area, *first, *step) = (n, area_to, first_to, (step.0 * m[0], step.1 * m[3]));
                    }
                } else if u64::from(pixels(&to).0) * u64::from(pixels(&to).1) < 1 << 25 {
                    // From a pixel of the new picture to one of the old.
                    let own = both([scale, 0.0, 0.0, scale, -to[0] * scale, -to[1] * scale], both(*m, [1.0 / scale, 0.0, 0.0, 1.0 / scale, first[0], first[1]]));
                    let cut = [area[0] - first[0], area[1] - first[1], area[2], area[3]].map(|n| n * scale);
                    if let Some(n) = art.changed(*id, Change::Turned(own, cut, pixels(&[0.0, 0.0, step.0, step.1])), pixels(&to), Some(to[1])) {
                        (*id, *area, *first, *step) = (n, to, to, (to[2], to[3]));
                    }
                }
                continue;
            }
        };
        *item = next;
    }
}

/// Put all colors through a filter.
pub fn filter(items: &mut [Item], filters: &std::rc::Rc<[Filter]>, art: &mut dyn Gallery, scale: f32) {
    if !filters.iter().any(|f| matches!(f, Filter::Colors(_))) {
        return;
    }
    for item in items {
        match item {
            Item::Rect { color, .. } | Item::Round { color, .. } | Item::Ring { color, .. } | Item::Shape { color, .. } | Item::Shadow { color, .. } => *color = Filter::of(filters, *color),
            Item::Text { text } => text.color = Filter::of(filters, text.color),
            Item::Picture { id, first, .. } => {
                let size = ((first[2] * scale).round() as u32, (first[3] * scale).round() as u32);
                if let Some(n) = art.changed(*id, Change::Filtered(filters.clone()), size, Some(first[1])) {
                    *id = n;
                }
            }
            _ => {}
        }
    }
}
