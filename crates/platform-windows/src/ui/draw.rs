//! A few drawing helpers on top of GDI.

use dp_core::geometry::{Point, Rect};
use windows::Win32::Foundation::{COLORREF, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

pub const BACKGROUND: COLORREF = rgb(27, 31, 46);
pub const TEXT: COLORREF = rgb(255, 255, 255);
pub const MUTED: COLORREF = rgb(190, 196, 210);
pub const TEAL: COLORREF = rgb(22, 176, 158);
pub const AMBER: COLORREF = rgb(255, 170, 40);
pub const RED: COLORREF = rgb(235, 72, 62);

/// What the whole window is filled with. On glass, black lets the blurred
/// desktop through.
pub fn ground() -> COLORREF {
    if super::glass::is_on() {
        rgb(0, 0, 0)
    } else {
        BACKGROUND
    }
}

/// A field or a quiet button: on glass a faint lighter pane.
pub fn pane() -> COLORREF {
    if super::glass::is_on() {
        rgb(46, 48, 56)
    } else {
        rgb(43, 49, 70)
    }
}

/// A button that should not draw the eye.
pub fn quiet() -> COLORREF {
    if super::glass::is_on() {
        rgb(70, 72, 82)
    } else {
        rgb(76, 84, 110)
    }
}

pub fn to_win(r: &Rect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// Draws while a window paints itself.
pub struct Canvas {
    pub dc: HDC,
}

/// Selects a GDI object and, when dropped, restores the old and deletes it.
struct Selected {
    dc: HDC,
    object: HGDIOBJ,
    old: HGDIOBJ,
}

impl Selected {
    fn new(dc: HDC, object: HGDIOBJ) -> Self {
        // SAFETY: the canvas owns a valid device context for its lifetime.
        let old = unsafe { SelectObject(dc, object) };
        Self { dc, object, old }
    }
}

impl Drop for Selected {
    fn drop(&mut self) {
        // SAFETY: restores what was selected before, then deletes an object
        // that is no longer in use.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.object);
        }
    }
}

// SAFETY (this whole block): `dc` is valid while the canvas exists, objects
// are selected through `Selected`, and pointers refer to live locals.
impl Canvas {
    pub fn fill(&self, area: &Rect, color: COLORREF) {
        // SAFETY: see above; the brush is deleted after use.
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(self.dc, &to_win(area), brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// A filled box with round corners and smooth edges. `radius` is the
    /// width of the corner circle, so the height of the box makes a pill.
    ///
    /// GDI's own round boxes have stepped edges. Here each pixel is mixed
    /// with what is already there, by how much of it the shape covers.
    pub fn round(&self, area: &Rect, color: COLORREF, radius: i32) {
        let (w, h) = (area.width(), area.height());
        if w <= 0 || h <= 0 {
            return;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: see above; `info` and `bits` live through the call.
        let created =
            unsafe { CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) };
        let Ok(bitmap) = created else {
            return;
        };
        // SAFETY: see above; the memory context is deleted below.
        let memory = unsafe { CreateCompatibleDC(Some(self.dc)) };
        {
            let _bitmap = Selected::new(memory, bitmap.into());
            // SAFETY: both contexts are valid and the areas lie inside them.
            let _ = unsafe {
                BitBlt(
                    memory,
                    0,
                    0,
                    w,
                    h,
                    Some(self.dc),
                    area.left,
                    area.top,
                    SRCCOPY,
                )
            };
            // SAFETY: the section holds exactly `w * h` pixels of 32 bits,
            // and nothing else touches them between the two copies.
            let pixels =
                unsafe { std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize) };
            let r = f64::from(radius.min(w).min(h)) / 2.0;
            let (red, green, blue) = (color.0 & 255, color.0 >> 8 & 255, color.0 >> 16 & 255);
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let x = f64::from(i as i32 % w) + 0.5;
                let y = f64::from(i as i32 / w) + 0.5;
                // Distance into the nearest corner circle, if in a corner.
                let dx = (r - x).max(x - (f64::from(w) - r)).max(0.0);
                let dy = (r - y).max(y - (f64::from(h) - r)).max(0.0);
                let cover = (0.5 - (dx.hypot(dy) - r)).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let mix = |under: u32, over: u32| {
                    (f64::from(under) + (f64::from(over) - f64::from(under)) * cover).round() as u32
                };
                // Stored as blue, green, red; the top byte is kept.
                let (b, g, rd) = (*pixel & 255, *pixel >> 8 & 255, *pixel >> 16 & 255);
                *pixel =
                    *pixel & 0xFF00_0000 | mix(rd, red) << 16 | mix(g, green) << 8 | mix(b, blue);
            }
            // SAFETY: as for the first copy.
            let _ = unsafe {
                BitBlt(
                    self.dc,
                    area.left,
                    area.top,
                    w,
                    h,
                    Some(memory),
                    0,
                    0,
                    SRCCOPY,
                )
            };
        }
        // SAFETY: the bitmap was deselected and deleted just above.
        let _ = unsafe { DeleteDC(memory) };
    }

    /// An outline of a box or, if `ellipse`, the ellipse inside it.
    pub fn outline(&self, area: &Rect, color: COLORREF, width: i32, ellipse: bool) {
        // SAFETY: see above.
        let _pen = Selected::new(self.dc, unsafe { CreatePen(PS_SOLID, width, color) }.into());
        let Rect {
            left,
            top,
            right,
            bottom,
        } = *area;
        // SAFETY: see above; a stock brush needs no deletion.
        let _ = unsafe {
            SelectObject(self.dc, GetStockObject(NULL_BRUSH));
            if ellipse {
                Ellipse(self.dc, left, top, right, bottom)
            } else {
                Rectangle(self.dc, left, top, right, bottom)
            }
        };
    }

    pub fn arrow(&self, from: Point, to: Point, color: COLORREF, width: i32) {
        let (dx, dy) = (f64::from(to.x - from.x), f64::from(to.y - from.y));
        let length = dx.hypot(dy).max(1.0);
        let (ux, uy) = (dx / length, dy / length);
        let head = f64::from(width) * 4.0;
        let at = |along: f64, aside: f64| POINT {
            x: to.x - (ux * along - uy * aside) as i32,
            y: to.y - (uy * along + ux * aside) as i32,
        };
        let base = at(head * 0.8, 0.0);
        // SAFETY: see above.
        let _pen = Selected::new(self.dc, unsafe { CreatePen(PS_SOLID, width, color) }.into());
        // SAFETY: see above.
        unsafe {
            let _ = MoveToEx(self.dc, from.x, from.y, None);
            let _ = LineTo(self.dc, base.x, base.y);
        }
        // SAFETY: see above.
        let _thin = Selected::new(self.dc, unsafe { CreatePen(PS_SOLID, 1, color) }.into());
        // SAFETY: see above.
        let _brush = Selected::new(self.dc, unsafe { CreateSolidBrush(color) }.into());
        let tip = POINT { x: to.x, y: to.y };
        // SAFETY: see above.
        let _ = unsafe { Polygon(self.dc, &[tip, at(head, head * 0.5), at(head, -head * 0.5)]) };
    }

    /// Draws text and returns its height. With `measure` nothing is drawn.
    pub fn text(&self, text: &str, area: &Rect, style: TextStyle, measure: bool) -> Rect {
        // SAFETY: see above.
        let font = unsafe {
            CreateFontW(
                -style.size,
                0,
                0,
                0,
                if style.bold { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            )
        };
        let _font = Selected::new(self.dc, font.into());
        let mut flags = DT_NOPREFIX;
        flags |= if style.wrap {
            DT_WORDBREAK | DT_EDITCONTROL
        } else {
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS
        };
        if style.center {
            flags |= DT_CENTER;
        }
        if measure {
            flags |= DT_CALCRECT;
        }
        // The ellipsis flag may write a few characters past the text.
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut r = to_win(area);
        if !wide.is_empty() {
            // SAFETY: see above; the slice carries its own length.
            unsafe {
                SetBkMode(self.dc, TRANSPARENT);
                SetTextColor(self.dc, style.color);
                DrawTextW(self.dc, &mut wide, &mut r, flags);
            }
        }
        Rect::new(r.left, r.top, r.right, r.bottom)
    }
}

#[derive(Clone, Copy)]
pub struct TextStyle {
    pub size: i32,
    pub color: COLORREF,
    pub bold: bool,
    pub wrap: bool,
    pub center: bool,
}
