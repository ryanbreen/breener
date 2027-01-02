//! Places and sizes in pixels of the screen. A page can name any number, so all sums of them are made here, where they
//! stop at an end and never turn into another number.

use libgfx::surface::Rect as Area;
use std::ops::{Add, Neg, Sub};

/// A number of pixels. Two of them can always be added in 32 bits, as BreenGL does with an edge and a width.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub struct Px(i32);
const END: i32 = 1_000_000_000;

impl Px {
    pub fn get(self) -> i32 {
        self.0
    }
    /// So many, of something that has a scale. What is no number is nothing.
    pub fn of(v: f32) -> Self {
        // A float is cut to what fits, and NaN is 0.
        (v.round() as i32).into()
    }
}
impl From<i32> for Px {
    fn from(v: i32) -> Self {
        Self(v.clamp(-END, END))
    }
}
impl Add for Px {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        self.0.saturating_add(other.0).into()
    }
}
impl Sub for Px {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        self.0.saturating_sub(other.0).into()
    }
}
impl Neg for Px {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

/// The area between two corners.
pub fn between(x0: Px, y0: Px, x1: Px, y1: Px) -> Area {
    Area::new(x0.0, y0.0, (x1 - x0).0, (y1 - y0).0)
}
/// An area with so much more on each side.
pub fn around(a: Area, x: Px, y: Px) -> Area {
    let (left, top) = (Px::from(a.x), Px::from(a.y));
    between(left - x, top - y, left + Px::from(a.w) + x, top + Px::from(a.h) + y)
}
pub fn meet(a: Area, b: Area) -> Area {
    let far = |at: i32, size: i32| Px::from(at) + Px::from(size);
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (right, low) = (far(a.x, a.w).min(far(b.x, b.w)), far(a.y, a.h).min(far(b.y, b.h)));
    Area::new(x, y, (right - x.into()).0.max(0), (low - y.into()).0.max(0))
}
pub fn is_empty(a: Area) -> bool {
    a.w <= 0 || a.h <= 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_sum_goes_over_the_end() {
        let all = [f32::MAX, f32::MIN, f32::NAN, f32::INFINITY, 0.0, -0.5, 1.5, 3e9, -3e9, 1e9].map(Px::of);
        for a in all {
            for b in all {
                for v in [a + b, a - b, -a - b, a + b + a + b] {
                    assert!(v.get().abs() <= END);
                }
                let r = between(a, b, b, a);
                // What BreenGL does with it.
                assert!(r.x.checked_add(r.w).is_some() && r.y.checked_add(r.h).is_some());
                let m = meet(around(r, a, b), around(r, b, a));
                assert!(m.w >= 0 && m.x.checked_add(m.w).is_some());
            }
        }
        assert_eq!((Px::of(1.5).get(), Px::of(-0.4).get(), Px::of(f32::NAN).get()), (2, 0, 0));
    }
}
