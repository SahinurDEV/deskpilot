//! Windows, menus and the mouse position.

use crate::{clipboard, hooks, os_error, security, shell};
use dp_core::geometry::{Point, Rect};
use dp_core::platform::{App, Desktop, Window, WindowId};
use dp_core::{Error, Result};
use std::ffi::c_void;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow, WS_EX_LAYERED, WS_EX_TRANSPARENT, WindowFromPoint,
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

fn class_of(window: HWND) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: tolerates stale handles; the buffer length is passed along.
    let len = unsafe { GetClassNameW(window, &mut buffer) };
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
    let mut title = title_of(window);
    if title.is_empty() && class_of(window) == "Shell_TrayWnd" {
        title = "Taskbar".into();
    }
    Window {
        id: window.0 as WindowId,
        title,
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

    fn window_at(&self, at: Point) -> Option<Window> {
        // SAFETY: both calls accept any point and any window.
        let window = unsafe { GetAncestor(WindowFromPoint(POINT { x: at.x, y: at.y }), GA_ROOT) };
        (!window.is_invalid()).then(|| describe(window))
    }

    fn focus(&self, window: WindowId) -> Result<()> {
        let window = hwnd(window);
        // SAFETY: tolerates stale handles.
        if unsafe { IsIconic(window) }.as_bool() {
            // SAFETY: as above.
            let _ = unsafe { ShowWindow(window, SW_RESTORE) };
        }
        for attempt in 0..3 {
            // Windows lets only the process with the latest input change the
            // active window; the hook check sends a harmless event.
            hooks::is_working();
            // SAFETY: tolerates stale handles.
            unsafe {
                let _ = SetForegroundWindow(window);
                if GetForegroundWindow() == window {
                    return Ok(());
                }
            }
            std::thread::sleep(Duration::from_millis(30 << attempt));
        }
        Err(Error::NeedsUser(
            "Windows did not let the window come to the front".into(),
        ))
    }

    fn obstacle(&self, window: &Window) -> Option<String> {
        // SAFETY: a query; the handle is closed at once.
        let unlocked = unsafe {
            OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
                .and_then(|d| CloseDesktop(d))
        };
        if unlocked.is_err() {
            return Some("the screen is locked or shows a system prompt".into());
        }
        security::is_more_trusted(window.pid).then(|| {
            format!(
                "\"{}\" runs as administrator and ignores other programs",
                window.app
            )
        })
    }

    fn find_app(&self, name: &str) -> Result<Option<App>> {
        shell::find_app(name)
    }

    fn open_app(&self, app: &App) -> Result<()> {
        hooks::is_working(); // so that the new window may come to the front
        shell::open(&app.launch)
    }

    fn open_url(&self, url: &str) -> Result<()> {
        hooks::is_working();
        shell::open(url)
    }

    fn clipboard(&self) -> Result<Option<String>> {
        clipboard::read()
    }

    fn set_clipboard(&self, text: &str) -> Result<()> {
        clipboard::write(text)
    }
}
