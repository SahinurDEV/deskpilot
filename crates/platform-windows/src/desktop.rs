//! Windows, menus and the mouse position.

use crate::os_error;
use dp_core::Result;
use dp_core::geometry::{Point, Rect};
use dp_core::platform::{Desktop, Window, WindowId};
use std::ffi::c_void;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};
use windows::core::{BOOL, PWSTR};

pub struct WindowsDesktop;

pub(crate) fn hwnd(id: WindowId) -> HWND {
    HWND(id as *mut c_void)
}

pub(crate) fn pid_of(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: tolerates stale handles; `pid` lives through the call.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

fn title_of(window: HWND) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: tolerates stale handles; the buffer length is passed along.
    let len = unsafe { GetWindowTextW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}

/// Lower-case executable name without extension; empty if not accessible.
pub(crate) fn app_of(pid: u32) -> String {
    // SAFETY: a plain query; the handle is closed below.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return String::new();
    };
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: `len` is the buffer's length, and both live through the call.
    let found = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
    };
    // SAFETY: closes the handle opened above exactly once.
    let _ = unsafe { CloseHandle(process) };
    if found.is_err() {
        return String::new();
    }
    let path = String::from_utf16_lossy(&buffer[..len as usize]);
    Path::new(&path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn bounds_of(window: HWND) -> Rect {
    let mut r = RECT::default();
    // SAFETY: `r` has the type and size this attribute requires.
    let framed = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            size_of::<RECT>() as u32,
        )
    };
    if framed.is_err() {
        // SAFETY: tolerates stale handles, leaving `r` empty.
        let _ = unsafe { GetWindowRect(window, &mut r) };
    }
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// Shown on the current desktop with some area.
fn is_shown(window: HWND) -> bool {
    // SAFETY: both calls tolerate stale handles.
    if !unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() } {
        return false;
    }
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` has the type and size this attribute requires.
    let known = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    };
    known.is_err() || cloaked == 0
}

pub(crate) fn describe(window: HWND) -> Window {
    let pid = pid_of(window);
    // SAFETY: tolerates stale handles.
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    Window {
        id: window.0 as WindowId,
        title: title_of(window),
        app: app_of(pid),
        pid,
        bounds: bounds_of(window),
        opaque: style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) == 0,
    }
}

/// Shown top-level windows of other processes, front to back.
fn shown_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` points to the vector below, which waits for us.
        unsafe { (*(data.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: `collect` runs only during this call, and `all` outlives it.
    // Failure leaves the windows found so far.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut all) as isize)) };
    all.retain(|w| is_shown(*w) && pid_of(*w) != std::process::id());
    all
}

impl Desktop for WindowsDesktop {
    fn foreground(&self) -> Option<Window> {
        // SAFETY: no preconditions; may return null.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() || pid_of(window) == std::process::id() {
            // While our panel is active, the user means the window below it.
            return self.windows().into_iter().find(|w| !w.title.is_empty());
        }
        Some(describe(window))
    }

    fn windows(&self) -> Vec<Window> {
        shown_windows()
            .into_iter()
            .map(describe)
            .filter(|w| !w.bounds.is_empty())
            .collect()
    }

    fn popups(&self, of: WindowId) -> Vec<Window> {
        let main = hwnd(of);
        let pid = pid_of(main);
        shown_windows()
            .into_iter()
            .take_while(|w| *w != main)
            .filter(|w| {
                // SAFETY: tolerates stale handles.
                let owner = unsafe { GetWindow(*w, GW_OWNER) }.unwrap_or_default();
                owner == main || (pid_of(*w) == pid && title_of(*w).is_empty())
            })
            .map(describe)
            .filter(|w| !w.bounds.is_empty())
            .collect()
    }

    fn cursor(&self) -> Result<Point> {
        let mut p = POINT::default();
        // SAFETY: `p` lives through the call.
        unsafe { GetCursorPos(&mut p) }.map_err(os_error("GetCursorPos"))?;
        Ok(Point { x: p.x, y: p.y })
    }
}
