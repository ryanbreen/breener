//! The signs of formulas that grow with what is in them: brackets, roots, and arrows, with lines that stay as thick
//! as those of the letters.

use crate::paint::{Canvas, Ink, Path, Rule, Stroke};
use crate::Image;
use breener_css::Rgba;
use std::rc::Rc;

/// A sign in so many pixels. THICK is the width of its lines.
pub fn draw(sign: char, (w, h): (u32, u32), thick: f32, color: Rgba) -> Image {
    let mut canvas = Canvas::new(w as usize, h as usize);
    let (fw, fh) = (w as f32, h as f32);
    let t = thick.max(1.0);
    let same = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let from_right = [-1.0, 0.0, 0.0, 1.0, fw, 0.0];
    // Signs that lie on their side are drawn standing, in a box that is turned.
    let lying = [0.0, 1.0, 1.0, 0.0, 0.0, 0.0];
    let lying_down = [0.0, -1.0, 1.0, 0.0, 0.0, fh];
    let upside = [1.0, 0.0, 0.0, -1.0, 0.0, fh];
    let (path, turn) = match sign {
        '(' => (paren(fw, fh, t), same),
        ')' => (paren(fw, fh, t), from_right),
        '[' => (bracket(fw, fh, t, true, true), same),
        ']' => (bracket(fw, fh, t, true, true), from_right),
        '\u{2308}' => (bracket(fw, fh, t, true, false), same),
        '\u{2309}' => (bracket(fw, fh, t, true, false), from_right),
        '\u{230a}' => (bracket(fw, fh, t, false, true), same),
        '\u{230b}' => (bracket(fw, fh, t, false, true), from_right),
        '{' => (brace(fw, fh, t), same),
        '}' => (brace(fw, fh, t), from_right),
        '|' | '\u{2223}' => (bar(fw / 2.0, 0.0, fh, t), same),
        '\u{2016}' | '\u{2225}' => {
            let mut p = bar(fw * 0.3, 0.0, fh, t);
            p.join(&bar(fw * 0.7, 0.0, fh, t));
            (p, same)
        }
        '\u{2329}' | '\u{27e8}' => (line(&[(fw * 0.85, 0.0), (fw * 0.2, fh / 2.0), (fw * 0.85, fh)], t), same),
        '\u{232a}' | '\u{27e9}' => (line(&[(fw * 0.85, 0.0), (fw * 0.2, fh / 2.0), (fw * 0.85, fh)], t), from_right),
        '/' => (line(&[(fw - t, 0.0), (t, fh)], t), same),
        '\\' => (line(&[(t, 0.0), (fw - t, fh)], t), same),
        '\u{221a}' => (root(fw, fh, t), same),
        '^' | '\u{2c6}' | '\u{302}' => (line(&[(t, fh - t), (fw / 2.0, t), (fw - t, fh - t)], t), same),
        '\u{2c7}' | '\u{30c}' => (line(&[(t, fh - t), (fw / 2.0, t), (fw - t, fh - t)], t), upside),
        '~' | '\u{2dc}' | '\u{303}' => {
            let mut p = Path::default();
            p.go((t, fh - t));
            p.cubic((t, fh - t), (fw * 0.3, -fh * 0.6), (fw * 0.7, fh * 1.6), (fw - t, t));
            (stroked(&p, t * 1.3), same)
        }
        '\u{23de}' => (brace(fh, fw, t), lying),
        '\u{23df}' => (brace(fh, fw, t), lying_down),
        '\u{23dc}' => (paren(fh, fw, t), lying),
        '\u{23dd}' => (paren(fh, fw, t), lying_down),
        '\u{23b4}' => (bracket(fh, fw, t, true, true), lying),
        '\u{23b5}' => (bracket(fh, fw, t, true, true), lying_down),
        '\u{2190}'..='\u{21ff}' | '\u{27f5}'..='\u{27ff}' | '\u{20d6}' | '\u{20d7}' => (arrow(sign, fw, fh, t), same),
        _ => (bar(fw / 2.0, 0.0, fh, fw), same),
    };
    canvas.fill(&path.turned(turn), Rule::Winding, &Ink::Flat(color));
    canvas.image()
}

fn stroked(p: &Path, width: f32) -> Path {
    p.stroked(&Stroke { width, cap: 0, join: 0, miter: 8.0, dashes: Rc::from([]), start: 0.0 }, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
}
fn line(points: &[(f32, f32)], width: f32) -> Path {
    let mut p = Path::default();
    for (n, at) in points.iter().enumerate() {
        if n == 0 { p.go(*at) } else { p.to(*at) }
    }
    stroked(&p, width)
}
fn bar(x: f32, y: f32, h: f32, t: f32) -> Path {
    let mut p = Path::default();
    p.rect((x - t / 2.0, y, t, h), [(0.0, 0.0); 4]);
    p
}
fn bracket(w: f32, h: f32, t: f32, top: bool, bottom: bool) -> Path {
    let x = (w * 0.3).round();
    let mut p = bar(x + t * 0.6, 0.0, h, t * 1.2);
    for (is, y) in [(top, 0.0), (bottom, h - t)] {
        if is {
            p.rect((x, y, w * 0.95 - x, t), [(0.0, 0.0); 4]);
        }
    }
    p
}
/// Thicker in the middle than at its ends.
fn paren(w: f32, h: f32, t: f32) -> Path {
    let (x, end, y) = (w * 0.12, w * 0.92, h / 2.0);
    let (thin, thick) = (t * 0.5, t * 2.0);
    let mut p = Path::default();
    p.go((end, 0.0));
    p.cubic((end, 0.0), (w * 0.38, h * 0.13), (x, h * 0.3), (x, y));
    p.cubic((x, y), (x, h * 0.7), (w * 0.38, h * 0.87), (end, h));
    p.to((end + thin, h - thin));
    p.cubic((end + thin, h - thin), (w * 0.38 + thick, h * 0.85), (x + thick, h * 0.7), (x + thick, y));
    p.cubic((x + thick, y), (x + thick, h * 0.3), (w * 0.38 + thick, h * 0.15), (end + thin, thin));
    p.close();
    p
}
fn brace(w: f32, h: f32, t: f32) -> Path {
    let (x, r) = (w * 0.52, (h * 0.25).min(w * 0.9));
    let y = h / 2.0;
    let mut p = Path::default();
    let half = t * 0.7;
    p.go((w * 0.95, half));
    p.cubic((w * 0.95, half), (x + w * 0.1, half), (x, r * 0.4), (x, r));
    p.to((x, y - r));
    p.cubic((x, y - r), (x, y - r * 0.4), (w * 0.35, y), (w * 0.08, y));
    p.cubic((w * 0.08, y), (w * 0.35, y), (x, y + r * 0.4), (x, y + r));
    p.to((x, h - r));
    p.cubic((x, h - r), (x, h - r * 0.4), (x + w * 0.1, h - half), (w * 0.95, h - half));
    stroked(&p, t * 1.4)
}
fn root(w: f32, h: f32, t: f32) -> Path {
    let bend = (h - 0.85 * w).max(h * 0.35);
    let (low, turn) = ((w * 0.46, h), (w * 0.2, bend + w * 0.04));
    let mut p = Path::default();
    // The light hook, the heavy way down, and the light way up to the line.
    for at in [(0.02 * w, bend + 0.16 * w), (turn.0 + 0.06 * w, bend), (low.0 + 0.02 * w, h - 0.28 * w), (w - t, 0.0), (w, 0.0), (w, t), (low.0 + 0.05 * w, h), (low.0 - 0.04 * w, h), (turn.0, turn.1 + 0.06 * w), (0.05 * w, bend + 0.2 * w)].iter().enumerate() {
        if at.0 == 0 { p.go(*at.1) } else { p.to(*at.1) }
    }
    p.close();
    p
}
fn arrow(sign: char, w: f32, h: f32, t: f32) -> Path {
    let double = matches!(sign, '\u{21d0}' | '\u{21d2}' | '\u{21d4}' | '\u{27f8}'..='\u{27fa}');
    let (left, right) = match sign {
        '\u{2190}' | '\u{21d0}' | '\u{27f5}' | '\u{27f8}' | '\u{20d6}' | '\u{21bc}' => (true, false),
        '\u{2194}' | '\u{21d4}' | '\u{27f7}' | '\u{27fa}' => (true, true),
        _ => (false, true),
    };
    let (y, head) = (h / 2.0, (h * 0.55).min(w * 0.45));
    let mut p = Path::default();
    let inset = if double { head * 0.35 } else { t };
    let (from, to) = (if left { inset } else { 0.0 }, if right { w - inset } else { w });
    for dy in if double { vec![-h * 0.14, h * 0.14] } else { vec![0.0] } {
        p.join(&line(&[(from, y + dy), (to, y + dy)], t));
    }
    let mut point = |x: f32, back: f32| {
        let mut one = Path::default();
        one.go((x, y));
        one.quad((x, y), (x + back * 0.5, y - h * 0.1), (x + back, y - h * 0.45));
        p.join(&stroked(&one, t));
        let mut two = Path::default();
        two.go((x, y));
        two.quad((x, y), (x + back * 0.5, y + h * 0.1), (x + back, y + h * 0.45));
        p.join(&stroked(&two, t));
    };
    if left {
        point(t * 0.5, head);
    }
    if right {
        point(w - t * 0.5, -head);
    }
    if matches!(sign, '\u{21a6}' | '\u{27fc}') {
        p.join(&bar(t / 2.0, h * 0.2, h * 0.6, t));
    }
    p
}
