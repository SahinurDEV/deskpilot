//! A picture that is a whole window: it has its own outline, smooth edges
//! and a soft shadow, which a plain window cannot have.

use super::draw::Canvas;
use crate::desktop::hwnd;
use dp_core::geometry::{Point, Rect};
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, HDC,
    HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA,
    UpdateLayeredWindow,
};

/// Left, top, right and bottom, in pixels and fractions of them.
pub type Box = (f64, f64, f64, f64);

pub fn boxed(r: &Rect) -> Box {
    (
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
    )
}

/// The outline of the finished picture.
pub struct Edge {
    /// Of the corners.
    pub radius: f64,
    /// How strong the thin white line just inside the outline is.
    pub rim: f64,
    pub shadow: COLORREF,
    pub shadow_opacity: f64,
    /// How far the shadow reaches, and how far it falls downwards.
    pub reach: f64,
    pub drop: f64,
}

#[derive(Clone, Copy)]
pub enum Half {
    Whole,
    Upper,
    Lower,
}

pub struct Surface {
    dc: HDC,
    bitmap: HGDIOBJ,
    old: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

/// Distance from a box with round corners: negative inside it.
fn distance((l, t, r, b): Box, radius: f64, x: f64, y: f64) -> f64 {
    let radius = radius.min((r - l) / 2.0).min((b - t) / 2.0);
    let (qx, qy) = (
        (x - f64::midpoint(l, r)).abs() - ((r - l) / 2.0 - radius),
        (y - f64::midpoint(t, b)).abs() - ((b - t) / 2.0 - radius),
    );
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// A colour as the three low bytes of a pixel: blue, green, red.
fn bytes(color: COLORREF) -> [f64; 3] {
    [color.0 >> 16 & 255, color.0 >> 8 & 255, color.0 & 255].map(f64::from)
}

fn mix(pixel: &mut u32, color: COLORREF, weight: f64) {
    if weight <= 0.0 {
        return;
    }
    let mut out = 0;
    for (i, over) in bytes(color).into_iter().enumerate() {
        let under = f64::from(*pixel >> (8 * i) & 255);
        out |= ((under + (over - under) * weight.min(1.0)).round() as u32) << (8 * i);
    }
    *pixel = out;
}

impl Surface {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` and `bits` live through the calls. What is created
        // here is deleted when the surface is dropped.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let created = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            match created {
                Ok(bitmap) if !bits.is_null() => Some(Self {
                    dc,
                    bitmap: bitmap.into(),
                    old: SelectObject(dc, bitmap.into()),
                    bits: bits.cast(),
                    width,
                    height,
                }),
                Ok(bitmap) => {
                    let _ = DeleteObject(bitmap.into());
                    let _ = DeleteDC(dc);
                    None
                }
                Err(_) => {
                    let _ = DeleteDC(dc);
                    None
                }
            }
        }
    }

    /// For text, which Windows draws best.
    pub fn canvas(&self) -> Canvas {
        Canvas { dc: self.dc }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the bitmap holds exactly width × height pixels of 32 bits
        // and lives as long as `self`. Pending drawing is finished first, so
        // nothing else writes to them meanwhile.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
        }
    }

    /// Lays a colour over the pixels in `bounds`, each by as much as `cover`
    /// says for its middle.
    fn paint(&mut self, bounds: Box, color: COLORREF, cover: impl Fn(f64, f64) -> f64) {
        let width = self.width;
        let rows = (bounds.1.floor() as i32).max(0)..(bounds.3.ceil() as i32).min(self.height);
        let columns = (bounds.0.floor() as i32).max(0)..(bounds.2.ceil() as i32).min(width);
        let pixels = self.pixels();
        for y in rows {
            for x in columns.clone() {
                let weight = cover(f64::from(x) + 0.5, f64::from(y) + 0.5);
                mix(&mut pixels[(y * width + x) as usize], color, weight);
            }
        }
    }

    /// Fills everything; between the top and the bottom of `area` the colour
    /// runs from one to the other.
    pub fn fill_down(&mut self, area: &Rect, top: COLORREF, bottom: COLORREF) {
        let (from, to) = (bytes(top), bytes(bottom));
        let (first, rows) = (f64::from(area.top), f64::from(area.height().max(1)));
        let whole = (0.0, 0.0, f64::from(self.width), f64::from(self.height));
        let width = self.width;
        let pixels = self.pixels();
        for y in 0..(whole.3 as i32) {
            let along = ((f64::from(y) - first) / rows).clamp(0.0, 1.0);
            let mut pixel = 0;
            for i in 0..3 {
                pixel |= ((from[i] + (to[i] - from[i]) * along).round() as u32) << (8 * i);
            }
            pixels[(y * width) as usize..((y + 1) * width) as usize].fill(pixel);
        }
    }

    /// A filled box with round corners.
    pub fn round(&mut self, area: Box, radius: f64, color: COLORREF, opacity: f64) {
        self.paint(area, color, |x, y| {
            (0.5 - distance(area, radius, x, y)).clamp(0.0, 1.0) * opacity
        });
    }

    /// A line with round ends. With both ends at one place it is a disc.
    pub fn line(
        &mut self,
        a: (f64, f64),
        b: (f64, f64),
        width: f64,
        color: COLORREF,
        opacity: f64,
    ) {
        let half = width / 2.0;
        let bounds = (
            a.0.min(b.0) - half - 1.0,
            a.1.min(b.1) - half - 1.0,
            a.0.max(b.0) + half + 1.0,
            a.1.max(b.1) + half + 1.0,
        );
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        self.paint(bounds, color, |x, y| {
            let along = if length > 0.0 {
                (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let away = (x - a.0 - dx * along).hypot(y - a.1 - dy * along);
            (0.5 - (away - half)).clamp(0.0, 1.0) * opacity
        });
    }

    /// A circle line, or only one half of it.
    pub fn ring(
        &mut self,
        middle: (f64, f64),
        radius: f64,
        width: f64,
        color: COLORREF,
        part: Half,
    ) {
        let reach = radius + width;
        let bounds = (
            middle.0 - reach,
            middle.1 - reach,
            middle.0 + reach,
            middle.1 + reach,
        );
        self.paint(bounds, color, |x, y| {
            let left_out = match part {
                Half::Whole => false,
                Half::Upper => y > middle.1,
                Half::Lower => y < middle.1,
            };
            if left_out {
                return 0.0;
            }
            let away = ((x - middle.0).hypot(y - middle.1) - radius).abs();
            (0.5 - (away - width / 2.0)).clamp(0.0, 1.0)
        });
    }

    /// Cuts the picture to `shape`, adds rim and shadow, and makes it the
    /// whole appearance of a window whose corner is put at `at`.
    pub fn show(mut self, window: isize, at: Point, shape: Box, edge: &Edge) {
        let (width, height) = (self.width, self.height);
        let shadow = bytes(edge.shadow);
        let pixels = self.pixels();
        for y in 0..height {
            for x in 0..width {
                let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let pixel = &mut pixels[(y * width + x) as usize];
                let d = distance(shape, edge.radius, px, py);
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let rim = (1.0 - (d + 1.0).abs()).clamp(0.0, 1.0) * edge.rim;
                    mix(pixel, COLORREF(0x00FF_FFFF), rim);
                }
                let below = distance(shape, edge.radius, px, py - edge.drop);
                let fade = 1.0 - (below / edge.reach).clamp(0.0, 1.0);
                let shade = edge.shadow_opacity * fade * fade * (1.0 - cover);
                // Windows wants each colour already multiplied by opacity.
                let mut out = (((cover + shade) * 255.0).round() as u32).min(255) << 24;
                for (i, dark) in shadow.into_iter().enumerate() {
                    let own = f64::from(*pixel >> (8 * i) & 255);
                    out |= ((own * cover + dark * shade).round() as u32).min(255) << (8 * i);
                }
                *pixel = out;
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let place = POINT { x: at.x, y: at.y };
        // SAFETY: the window belongs to this thread and takes its own copy of
        // the picture; everything passed lives through the calls.
        unsafe {
            let _ = UpdateLayeredWindow(
                hwnd(window),
                None,
                Some(&place),
                Some(&size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = SetWindowPos(
                hwnd(window),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: restores what was selected before, then deletes what `new`
        // created and nothing else uses.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_box_is_negative_inside_and_grows_outside() {
        let shape = (10.0, 10.0, 110.0, 50.0);
        assert!(distance(shape, 20.0, 60.0, 30.0) < -15.0);
        assert!(
            (distance(shape, 20.0, 60.0, 10.0)).abs() < 1e-9,
            "on the top edge"
        );
        assert!((distance(shape, 20.0, 120.0, 30.0) - 10.0).abs() < 1e-9);
        // The very corner of the box lies outside its round corner.
        assert!(distance(shape, 20.0, 10.5, 10.5) > 5.0);
    }

    #[test]
    fn mixing_moves_a_pixel_towards_the_colour() {
        let mut pixel = 0;
        mix(&mut pixel, COLORREF(0x0010_20FF), 1.0); // red 255, green 32, blue 16
        assert_eq!(pixel, 0x00FF_2010);
        mix(&mut pixel, COLORREF(0), 0.5);
        assert_eq!(pixel, 0x0080_1008);
        mix(&mut pixel, COLORREF(0x00FF_FFFF), 0.0);
        assert_eq!(pixel, 0x0080_1008);
    }
}
