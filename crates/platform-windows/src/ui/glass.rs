//! Frosted glass for the panel and the question: the desktop shows through,
//! blurred and darkened, and the corners are round.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::core::BOOL;

/// Dark tint over the blurred desktop, as alpha, blue, green, red.
const TINT: u32 = 0xB8_2A_1C_16;
/// The thin light edge that glass has.
const EDGE: COLORREF = COLORREF(0x0078_6E66);
const ACCENT_POLICY: u32 = 19;
const ACRYLIC_BLUR_BEHIND: u32 = 4;
const USE_TINT: u32 = 2;

#[repr(C)]
struct Accent {
    state: u32,
    flags: u32,
    tint: u32,
    animation: u32,
}

#[repr(C)]
struct Attribute {
    which: u32,
    data: *const c_void,
    size: usize,
}

// Not in the import library, so it is looked up in the DLL itself.
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetWindowCompositionAttribute(window: HWND, attribute: *const Attribute) -> BOOL;
}

static ON: AtomicBool = AtomicBool::new(false);

/// Whether the windows are glass. Then black means "see through", and every
/// other colour is laid over the blurred desktop as light.
pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Turns a window into glass. Where Windows cannot do it, the window simply
/// keeps its solid background.
pub fn apply(window: HWND) {
    let accent = Accent {
        state: ACRYLIC_BLUR_BEHIND,
        flags: USE_TINT,
        tint: TINT,
        animation: 0,
    };
    let attribute = Attribute {
        which: ACCENT_POLICY,
        data: (&raw const accent).cast(),
        size: size_of::<Accent>(),
    };
    // SAFETY: both structures live through the calls and have the layout
    // Windows expects; the attribute values are passed with their own sizes.
    unsafe {
        let round = DWMWCP_ROUND;
        let edge = EDGE;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        );
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR,
            (&raw const edge).cast(),
            size_of::<COLORREF>() as u32,
        );
        if SetWindowCompositionAttribute(window, &raw const attribute).as_bool() {
            ON.store(true, Ordering::Relaxed);
        }
    }
}
