//! Screen geometry in physical pixels of the virtual desktop. Coordinates are
//! signed: monitors left of or above the primary one have negative origins.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Half-open rectangle: `right` and `bottom` are outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top).max(0)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub bounds: Rect,
    /// Effective DPI; 96 is 100 % scaling.
    pub dpi: u32,
    pub primary: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_is_half_open_with_negative_origin() {
        let r = Rect {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        assert_eq!((r.width(), r.height()), (1920, 1080));
        assert!(r.contains(Point { x: -1920, y: -200 }));
        assert!(!r.contains(Point { x: 0, y: 0 }));
    }

    #[test]
    fn inverted_rect_has_no_area() {
        let r = Rect {
            left: 10,
            top: 10,
            right: 0,
            bottom: 0,
        };
        assert_eq!((r.width(), r.height()), (0, 0));
    }
}
