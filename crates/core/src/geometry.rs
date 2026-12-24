//! Screen geometry in physical pixels of the virtual desktop. Coordinates are
//! signed: monitors left of or above the primary one have negative origins.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Half-open rectangle: `right` and `bottom` are outside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top).max(0)
    }

    pub fn area(&self) -> i64 {
        i64::from(self.width()) * i64::from(self.height())
    }

    pub fn is_empty(&self) -> bool {
        self.area() == 0
    }

    pub fn center(&self) -> Point {
        Point {
            x: self.left + self.width() / 2,
            y: self.top + self.height() / 2,
        }
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }

    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let r = Rect::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (!r.is_empty()).then_some(r)
    }

    /// Smallest rectangle around both. Empty ones do not count.
    pub fn union(&self, other: &Rect) -> Rect {
        match (self.is_empty(), other.is_empty()) {
            (true, _) => *other,
            (_, true) => *self,
            _ => Rect::new(
                self.left.min(other.left),
                self.top.min(other.top),
                self.right.max(other.right),
                self.bottom.max(other.bottom),
            ),
        }
    }

    /// The parts of `self` not covered by `other`: at most four pieces.
    pub fn subtract(&self, other: &Rect) -> Vec<Rect> {
        let Some(hole) = self.intersect(other) else {
            return if self.is_empty() { vec![] } else { vec![*self] };
        };
        [
            Rect::new(self.left, self.top, self.right, hole.top),
            Rect::new(self.left, hole.bottom, self.right, self.bottom),
            Rect::new(self.left, hole.top, hole.left, hole.bottom),
            Rect::new(hole.right, hole.top, self.right, hole.bottom),
        ]
        .into_iter()
        .filter(|r| !r.is_empty())
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub bounds: Rect,
    /// Effective DPI; 96 is 100 % scaling.
    pub dpi: u32,
    pub primary: bool,
}

/// How a part of the desktop maps to the coordinates given to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub source: Rect,
    pub width: u32,
    pub height: u32,
}

impl View {
    /// Fits `source` into `long_edge` pixels. Never enlarges.
    pub fn fit(source: Rect, long_edge: u32) -> Self {
        let (w, h) = (source.width().max(1) as u32, source.height().max(1) as u32);
        let long = w.max(h);
        if long <= long_edge {
            return Self {
                source,
                width: w,
                height: h,
            };
        }
        let scale = |v: u32| {
            let scaled =
                (u64::from(v) * u64::from(long_edge) + u64::from(long) / 2) / u64::from(long);
            (scaled as u32).max(1)
        };
        Self {
            source,
            width: scale(w),
            height: scale(h),
        }
    }

    /// Centre of an image pixel on the screen; `None` outside the image.
    pub fn to_screen(&self, p: Point) -> Option<Point> {
        let map = |v: i32, size: u32, start: i32, len: i32| {
            let inside = v >= 0 && (v as u32) < size;
            inside.then(|| {
                let doubled = (i64::from(v) * 2 + 1) * i64::from(len);
                start + (doubled / (i64::from(size) * 2)) as i32
            })
        };
        Some(Point {
            x: map(p.x, self.width, self.source.left, self.source.width())?,
            y: map(p.y, self.height, self.source.top, self.source.height())?,
        })
    }

    /// Screen to image. Points outside the view give coordinates outside the
    /// image, possibly negative.
    pub fn to_image(&self, p: Point) -> Point {
        let map = |v: i32, size: u32, start: i32, len: i32| {
            // From the middle of the screen pixel, to undo `to_screen` exactly.
            let doubled = (i64::from(v) - i64::from(start)) * 2 + 1;
            (doubled * i64::from(size)).div_euclid(i64::from(len.max(1)) * 2) as i32
        };
        Point {
            x: map(p.x, self.width, self.source.left, self.source.width()),
            y: map(p.y, self.height, self.source.top, self.source.height()),
        }
    }

    pub fn rect_to_image(&self, r: &Rect) -> Rect {
        let a = self.to_image(Point {
            x: r.left,
            y: r.top,
        });
        let b = self.to_image(Point {
            x: r.right,
            y: r.bottom,
        });
        Rect::new(a.x, a.y, b.x.max(a.x + 1), b.y.max(a.y + 1))
    }

    pub fn rect_to_screen(&self, r: &Rect) -> Option<Rect> {
        let a = self.to_screen(Point {
            x: r.left,
            y: r.top,
        })?;
        let b = self.to_screen(Point {
            x: r.right - 1,
            y: r.bottom - 1,
        })?;
        let r = Rect::new(a.x, a.y, b.x + 1, b.y + 1);
        (!r.is_empty()).then_some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_is_half_open_with_negative_origin() {
        let r = Rect::new(-1920, -200, 0, 880);
        assert_eq!((r.width(), r.height()), (1920, 1080));
        assert!(r.contains(Point { x: -1920, y: -200 }));
        assert!(!r.contains(Point { x: 0, y: 0 }));
    }

    #[test]
    fn inverted_rect_has_no_area() {
        assert!(Rect::new(10, 10, 0, 0).is_empty());
    }

    #[test]
    fn subtract_keeps_exactly_the_uncovered_area() {
        let r = Rect::new(0, 0, 100, 100);
        let hole = Rect::new(20, 30, 50, 200);
        let rest = r.subtract(&hole);
        assert_eq!(rest.iter().map(Rect::area).sum::<i64>(), 10_000 - 30 * 70);
        assert!(rest.iter().all(|p| p.intersect(&hole).is_none()));
        assert!(r.subtract(&r).is_empty());
        assert_eq!(r.subtract(&Rect::new(200, 0, 300, 9)), [r]);
    }

    #[test]
    fn view_round_trips_on_a_scaled_negative_monitor() {
        // A 4K monitor left of and above the primary one.
        let source = Rect::new(-3840, -300, 0, 1860);
        let view = View::fit(source, 1280);
        assert_eq!((view.width, view.height), (1280, 720));
        for (x, y) in [(0, 0), (1279, 719), (640, 1), (333, 333)] {
            let screen = view.to_screen(Point { x, y }).unwrap();
            assert!(source.contains(screen));
            assert_eq!(view.to_image(screen), Point { x, y });
        }
        assert_eq!(view.to_screen(Point { x: 1280, y: 0 }), None);
        assert_eq!(view.to_screen(Point { x: -1, y: 0 }), None);
    }

    #[test]
    fn every_image_pixel_round_trips_at_an_awkward_scale() {
        let view = View::fit(Rect::new(7, 13, 1373, 781), 1000);
        for x in 0..view.width as i32 {
            let p = Point { x, y: 5 };
            assert_eq!(view.to_image(view.to_screen(p).unwrap()), p);
        }
    }

    #[test]
    fn small_sources_are_not_enlarged() {
        let view = View::fit(Rect::new(5, 5, 105, 55), 1280);
        assert_eq!((view.width, view.height), (100, 50));
        assert_eq!(
            view.to_screen(Point { x: 3, y: 4 }),
            Some(Point { x: 8, y: 9 })
        );
    }
}
