//! A small window with ordinary controls, for tests and `bench`.

use crate::desktop::hwnd;
use crate::os_error;
use dp_core::geometry::{Point, Rect};
use dp_core::platform::WindowId;
use dp_core::{Error, Result};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_WINDOW, CreateRectRgn, DeleteObject, GDI_REGION_TYPE, GetWindowRgn, HBRUSH,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

const COUNT: usize = 100;
const DELETE: usize = 101;

/// The window holds a "Count" and a "Delete" button, a text field, and a
/// password field that contains "hunter2".
pub const PASSWORD: &str = "hunter2";

/// What happened in the window since it opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Events {
    /// Presses of the "Count" button.
    pub counted: u32,
    /// Presses of the "Delete" button.
    pub deleted: u32,
    /// Left button presses and releases on the empty part of the window.
    pub pressed: u32,
    pub released: u32,
}

static COUNTED: AtomicU32 = AtomicU32::new(0);
static DELETED: AtomicU32 = AtomicU32::new(0);
static PRESSED: AtomicU32 = AtomicU32::new(0);
static RELEASED: AtomicU32 = AtomicU32::new(0);
/// The counters are shared, and so is the mouse: one window at a time.
static TURN: Mutex<()> = Mutex::new(());

pub struct TestWindow {
    pub id: WindowId,
    count_button: isize,
    edit: isize,
    _turn: MutexGuard<'static, ()>,
}

impl TestWindow {
    /// Opens the window in front of everything else, with its top left
    /// corner at `at`. Waits for any other test window to close first.
    pub fn open(title: &str, at: Point) -> Result<Self> {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        for counter in [&COUNTED, &DELETED, &PRESSED, &RELEASED] {
            counter.store(0, Ordering::SeqCst);
        }
        let title = HSTRING::from(title);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let created = create(&title, at);
            let ready = created.is_ok();
            let _ = tx.send(created);
            if ready {
                let mut message = MSG::default();
                // SAFETY: a standard message loop; `message` outlives calls.
                unsafe {
                    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        });
        let (id, count_button, edit) = rx
            .recv()
            .unwrap_or(Err(Error::Timeout("the test window")))?;
        Ok(Self {
            id,
            count_button,
            edit,
            _turn: turn,
        })
    }

    pub fn events(&self) -> Events {
        Events {
            counted: COUNTED.load(Ordering::SeqCst),
            deleted: DELETED.load(Ordering::SeqCst),
            pressed: PRESSED.load(Ordering::SeqCst),
            released: RELEASED.load(Ordering::SeqCst),
        }
    }

    /// Text of the edit field.
    pub fn text(&self) -> String {
        let mut buffer = [0u16; 2048];
        // SAFETY: the buffer length is passed along; the control exists while
        // `self` does.
        let len = unsafe { GetWindowTextW(hwnd(self.edit), &mut buffer) };
        String::from_utf16_lossy(&buffer[..len.max(0) as usize])
    }

    /// Moves the "Count" button inside the window.
    pub fn move_count_button(&self, to: Point) {
        // SAFETY: the control exists while `self` does.
        let _ = unsafe {
            SetWindowPos(
                hwnd(self.count_button),
                None,
                to.x,
                to.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER,
            )
        };
    }

    /// A point of the window's content, on the screen.
    pub fn on_screen(&self, inside: Point) -> Point {
        let mut p = POINT {
            x: inside.x,
            y: inside.y,
        };
        // SAFETY: `p` lives through the call; the window exists.
        let _ = unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(hwnd(self.id), &mut p) };
        Point { x: p.x, y: p.y }
    }

    /// Middle of the "Count" button, on the screen.
    pub fn count_button(&self) -> Point {
        let mut r = windows::Win32::Foundation::RECT::default();
        // SAFETY: `r` lives through the call; the control exists.
        let _ = unsafe { GetWindowRect(hwnd(self.count_button), &mut r) };
        Rect::new(r.left, r.top, r.right, r.bottom).center()
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: asks the window's own thread to close it.
        let _ = unsafe { PostMessageW(Some(hwnd(self.id)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// Visible windows of our own kind that belong to a process: its panel,
/// question and overlay. The small pill that the closed panel shrinks to is
/// not counted; it is the only one with a shape of its own.
pub fn tool_windows(pid: u32) -> Vec<(WindowId, Rect)> {
    let class = HSTRING::from(format!("{}Window", dp_core::product::NAME));
    let mut found = Vec::new();
    let mut after = None;
    // SAFETY: walks the top-level windows; every call tolerates windows that
    // disappear meanwhile, and `r` lives through its call.
    unsafe {
        while let Ok(window) = FindWindowExW(None, after, &class, None) {
            after = Some(window);
            let mut r = windows::Win32::Foundation::RECT::default();
            if crate::desktop::pid_of(window) == pid
                && IsWindowVisible(window).as_bool()
                && GetWindowRect(window, &mut r).is_ok()
                && !has_shape(window)
            {
                let area = Rect::new(r.left, r.top, r.right, r.bottom);
                found.push((window.0 as WindowId, area));
            }
        }
    }
    found
}

fn has_shape(window: HWND) -> bool {
    // SAFETY: the region is created and deleted here; the call only copies
    // the window's shape into it.
    unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        let kind = GetWindowRgn(window, region);
        let _ = DeleteObject(region.into());
        kind != GDI_REGION_TYPE(0)
    }
}

/// Posts a message to a window, as any program can.
pub fn post(window: WindowId, message: u32, lparam: isize) {
    // SAFETY: tolerates stale handles.
    let _ = unsafe { PostMessageW(Some(hwnd(window)), message, WPARAM(0), LPARAM(lparam)) };
}

fn create(title: &HSTRING, at: Point) -> Result<(WindowId, isize, isize)> {
    // SAFETY: the class structure is complete and its strings are static.
    // Children are created on valid parents with system classes.
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
            lpszClassName: w!("DeskPilotTestWindow"),
            ..Default::default()
        };
        RegisterClassExW(&class); // fails harmlessly the second time
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("DeskPilotTestWindow"),
            title,
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            at.x,
            at.y,
            900,
            300,
            None,
            None,
            None,
            None,
        )
        .map_err(os_error("CreateWindowExW"))?;
        let child = |class, text, style: u32, x, w, id: usize| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                text,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                x,
                if id < COUNT { 70 } else { 20 },
                w,
                30,
                Some(window),
                Some(HMENU(id as *mut _)), // 0 and 1 are the edit fields
                None,
                None,
            )
            .map_err(os_error("CreateWindowExW"))
        };
        let count = child(w!("BUTTON"), w!("Count"), 0, 20, 120, COUNT)?;
        child(w!("BUTTON"), w!("Delete"), 0, 160, 120, DELETE)?;
        let edit = child(
            w!("EDIT"),
            w!(""),
            (WS_BORDER.0) | ES_AUTOHSCROLL as u32,
            20,
            400,
            0,
        )?;
        let secret = child(
            w!("EDIT"),
            w!("hunter2"),
            WS_BORDER.0 | ES_PASSWORD as u32,
            20,
            400,
            1,
        )?;
        let _ = SetWindowPos(secret, None, 20, 120, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        let _ = SetForegroundWindow(window);
        Ok((window.0 as WindowId, count.0 as isize, edit.0 as isize))
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let count = |counter: &AtomicU32| {
        counter.fetch_add(1, Ordering::SeqCst);
    };
    match message {
        WM_COMMAND if wparam.0 >> 16 == BN_CLICKED as usize => match wparam.0 & 0xffff {
            COUNT => count(&COUNTED),
            DELETE => count(&DELETED),
            _ => {}
        },
        WM_LBUTTONDOWN => {
            count(&PRESSED);
            // SAFETY: the window belongs to this thread. Capturing makes the
            // release arrive here wherever the mouse is by then.
            unsafe { SetCapture(window) };
        }
        WM_LBUTTONUP => {
            count(&RELEASED);
            // SAFETY: as above; fails only if nothing was captured.
            let _ = unsafe { ReleaseCapture() };
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
        }
        _ => {}
    }
    // SAFETY: passes on exactly what Windows supplied.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
