//! The agent's own mouse pointer: a picture that travels with the real one
//! while the agent is in control, so that everyone sees who is moving it.

use super::draw::{AMBER, TEAL, rgb};
use crate::desktop::hwnd;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

/// Outline of the pointer at 100 % scale, with its tip at the origin.
const SHAPE: [(f64, f64); 7] = [
    (0.0, 0.0),
    (0.0, 33.0),
    (8.5, 25.5),
    (14.5, 39.0),
    (21.5, 36.0),
    (15.5, 23.0),
    (27.0, 22.5),
];
/// Room around the shape for its shadow, at 100 % scale.
const MARGIN: f64 = 9.0;
const SIZE_AT_100: f64 = 62.0;
const BADGE: (f64, f64) = (30.0, 40.0);
const BADGE_RADIUS: f64 = 6.5;
const LIGHT: COLORREF = rgb(94, 226, 204);
const WHITE: COLORREF = rgb(255, 255, 255);
const SHADOW: COLORREF = rgb(8, 16, 28);

/// Distance from the picture's corner to the pointer's tip, in pixels.
pub fn hotspot(scale: i32) -> i32 {
    (MARGIN * f64::from(scale) / 100.0).round() as i32
}

fn distance_to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy);
    let along = along.clamp(0.0, 1.0);
    (p.0 - a.0 - dx * along).hypot(p.1 - a.1 - dy * along)
}

/// Colour and opacity at a point given at 100 % scale.
fn sample(p: (f64, f64)) -> (COLORREF, f64) {
    let edges = || (0..SHAPE.len()).map(|i| (SHAPE[i], SHAPE[(i + 1) % SHAPE.len()]));
    let inside = edges()
        .filter(|(a, b)| (a.1 > p.1) != (b.1 > p.1))
        .filter(|(a, b)| p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0))
        .count()
        % 2
        == 1;
    let edge = edges()
        .map(|(a, b)| distance_to_segment(p, a, b))
        .fold(f64::MAX, f64::min);
    // A small amber light at the tail sets it apart from every system pointer.
    let light = (p.0 - BADGE.0).hypot(p.1 - BADGE.1);
    if light < BADGE_RADIUS {
        let color = if light < BADGE_RADIUS - 1.6 {
            AMBER
        } else {
            WHITE
        };
        return (color, 1.0);
    }
    match (inside, edge) {
        (true, d) if d < 1.7 => (WHITE, 1.0),
        // Lighter towards the tip.
        (true, _) if p.1 < 14.0 => (LIGHT, 1.0),
        (true, _) => (TEAL, 1.0),
        (false, d) if d < 6.0 => (SHADOW, 0.34 * (1.0 - d / 6.0).powi(2)),
        (false, _) => (SHADOW, 0.0),
    }
}

/// The picture as BGRA with colours already multiplied by opacity, which is
/// what Windows wants. Returns its side length too.
pub fn render(scale: i32) -> (Vec<u8>, i32) {
    const SUB: i32 = 4;
    let factor = f64::from(scale) / 100.0;
    let side = (SIZE_AT_100 * factor).ceil() as i32;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0.0f64; 4];
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let at = |v: i32, s: i32| {
                        (f64::from(v) + (f64::from(s) + 0.5) / f64::from(SUB)) / factor - MARGIN
                    };
                    let (color, alpha) = sample((at(x, sx), at(y, sy)));
                    let c = color.0;
                    let channels = [c >> 16 & 255, c >> 8 & 255, c & 255]; // blue, green, red
                    for (total, channel) in sum.iter_mut().zip(channels) {
                        *total += f64::from(channel) * alpha;
                    }
                    sum[3] += 255.0 * alpha;
                }
            }
            pixels.extend(sum.map(|total| (total / f64::from(SUB * SUB)).round() as u8));
        }
    }
    (pixels, side)
}

/// Gives a layered window the picture as its whole appearance.
pub fn apply(window: isize, scale: i32) {
    let (pixels, side) = render(scale);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: the bitmap is created with room for side × side pixels of four
    // bytes, which is exactly what is copied into it. Everything created
    // here is deleted here; the window keeps its own copy of the picture.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return;
        };
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
            let old = SelectObject(dc, bitmap.into());
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let size = SIZE { cx: side, cy: side };
            // Without the picture the real pointer is simply all there is.
            let _ = UpdateLayeredWindow(
                hwnd(window),
                None,
                None,
                Some(&size),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old);
        }
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_a_solid_shape_on_a_clear_ground() {
        for scale in [100, 150, 200] {
            let (pixels, side) = render(scale);
            assert_eq!(pixels.len(), (side * side * 4) as usize);
            let alpha = |x: i32, y: i32| pixels[((y * side + x) * 4 + 3) as usize];
            let tip = hotspot(scale);
            assert_eq!(alpha(0, 0), 0, "corner");
            assert_eq!(alpha(side - 1, side - 1), 0, "far corner");
            let body = (tip + 5 * scale / 100, tip + 16 * scale / 100);
            assert_eq!(alpha(body.0, body.1), 255, "body");
            // Colours never exceed opacity, or Windows would draw garbage.
            for pixel in pixels.chunks(4) {
                assert!(pixel[..3].iter().all(|c| *c <= pixel[3]));
            }
        }
    }
}
