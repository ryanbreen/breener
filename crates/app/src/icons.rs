//! The signs on the buttons, as strokes in a square of 16 by 16.

use libbui::Rect;
use libgfx::color::Color;
use libgfx::surface::Surface;

type Point = [f32; 2];

/// A stroke as shapes: a bar for each part, and a disc at each point, all wound alike so that they join.
fn stroke(points: &[Point], width: f32, scale: f32, out: &mut Vec<Vec<Point>>) {
    let half = width / 2.0;
    for p in points.windows(2) {
        let (a, b) = (p[0], p[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy).max(1e-6);
        let n = [-dy / long * half, dx / long * half];
        out.push([[a[0] + n[0], a[1] + n[1]], [b[0] + n[0], b[1] + n[1]], [b[0] - n[0], b[1] - n[1]], [a[0] - n[0], a[1] - n[1]]].map(|p| p.map(|v| v * scale)).to_vec());
    }
    for p in points {
        out.push((0..12).map(|i| {
            let a = -std::f32::consts::TAU * i as f32 / 12.0;
            [(p[0] + half * a.cos()) * scale, (p[1] + half * a.sin()) * scale]
        }).collect());
    }
}

fn draw(fb: &mut Surface, at: Rect, color: Color, number: u64, lines: &[&[Point]]) {
    let s = fb.ui_scale() as i32;
    let side = at.w.min(at.h) * s;
    if side <= 0 {
        return;
    }
    let key = 0xb4ee_0000_0000_0000 | number << 32 | side as u64;
    libgfx::smooth::outline(fb, key, at.x * s, at.y * s, side, side, || {
        let mut out = Vec::new();
        for l in lines {
            stroke(l, 1.6, side as f32 / 16.0, &mut out);
        }
        out
    }, color);
}

pub fn back(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 1, &[&[[10.0, 3.0], [5.0, 8.0], [10.0, 13.0]]]);
}
pub fn forward(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 2, &[&[[6.0, 3.0], [11.0, 8.0], [6.0, 13.0]]]);
}
pub fn stop(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 3, &[&[[4.0, 4.0], [12.0, 12.0]], &[[12.0, 4.0], [4.0, 12.0]]]);
}
pub fn add(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 4, &[&[[8.0, 2.5], [8.0, 13.5]], &[[2.5, 8.0], [13.5, 8.0]]]);
}
pub fn up(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 5, &[&[[3.5, 10.0], [8.0, 5.5], [12.5, 10.0]]]);
}
pub fn down(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 6, &[&[[3.5, 6.0], [8.0, 10.5], [12.5, 6.0]]]);
}
pub fn reload(fb: &mut Surface, at: Rect, color: Color) {
    let arc: Vec<Point> = (0..=20).map(|i| {
        let a = (-50.0 - 290.0 * i as f32 / 20.0).to_radians();
        [8.0 + 5.2 * a.cos(), 8.4 + 5.2 * a.sin()]
    }).collect();
    let tip = arc[0];
    draw(fb, at, color, 7, &[&arc, &[[tip[0] + 0.4, tip[1] - 3.6], tip, [tip[0] - 3.7, tip[1] + 0.1]]]);
}
pub fn menu(fb: &mut Surface, at: Rect, color: Color) {
    draw(fb, at, color, 8, &[&[[3.0, 4.5], [13.0, 4.5]], &[[3.0, 8.0], [13.0, 8.0]], &[[3.0, 11.5], [13.0, 11.5]]]);
}
