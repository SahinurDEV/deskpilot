//! Low-level hooks that notice the user's own mouse and keyboard.

use crate::{os_error, physical};
use dp_core::geometry::Point;
use dp_core::platform::Physical;
use dp_core::{Error, Result};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE,
    MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, KBDLLHOOKSTRUCT, MSG,
    MSLLHOOKSTRUCT, SetWindowsHookExW, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_XBUTTONDOWN,
};

type Handler = Box<dyn Fn(Physical) + Send + Sync>;

static HANDLER: OnceLock<Handler> = OnceLock::new();
/// Test events seen by each hook.
static MOUSE_PROBES: AtomicU32 = AtomicU32::new(0);
static KEY_PROBES: AtomicU32 = AtomicU32::new(0);
/// A key code that no keyboard has.
const UNUSED_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Marks our test events.
const PROBE: usize = 0x4450_0b5e;
/// "Injected" and "injected by a less trusted process", same for both hooks.
const MOUSE_INJECTED: u32 = 0x01 | 0x02;
const KEY_INJECTED: u32 = 0x10 | 0x02;

/// Installs the hooks for the rest of the process. `handler` runs for every
/// real event inside Windows' input processing, so it must return quickly.
pub fn install(handler: impl Fn(Physical) + Send + Sync + 'static) -> Result<()> {
    if HANDLER.set(Box::new(handler)).is_err() {
        return Err(Error::Os {
            call: "input hooks",
            message: "already installed".into(),
        });
    }
    start()
}

fn start() -> Result<()> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: raises only this thread, which does next to no work.
        // Without it the hook merely reacts later on a busy computer.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        // SAFETY: both procedures have the required signature and are never
        // unloaded. The hooks end with this thread.
        let installed = unsafe {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0)
                .and_then(|_| SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0))
        };
        let ready = installed.is_ok();
        let _ = tx.send(installed.map(drop).map_err(os_error("SetWindowsHookExW")));
        if !ready {
            return;
        }
        let mut message = MSG::default();
        // SAFETY: a standard message loop; `message` outlives each call.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            // SAFETY: as above.
            unsafe { DispatchMessageW(&message) };
        }
    });
    rx.recv()
        .unwrap_or(Err(Error::Timeout("the input hook thread")))
}

/// Checks that both hooks really see input. Windows silently removes hooks
/// that were once too slow, and then the user could no longer take over.
pub fn is_working() -> bool {
    let (mouse, key) = probe();
    mouse && key
}

/// Whether the mouse hook and the keyboard hook each saw a test event.
pub fn probe() -> (bool, bool) {
    let before = (
        MOUSE_PROBES.load(Ordering::SeqCst),
        KEY_PROBES.load(Ordering::SeqCst),
    );
    // Windows drops mouse events that change nothing before any hook sees
    // them, so the test is one pixel there and back.
    let step = |dx: i32| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dwFlags: MOUSEEVENTF_MOVE,
                dwExtraInfo: PROBE,
                ..Default::default()
            },
        },
    };
    let key = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: UNUSED_KEY, // released, never pressed
                dwFlags: KEYEVENTF_KEYUP,
                dwExtraInfo: PROBE,
                ..Default::default()
            },
        },
    };
    let inputs = [step(1), step(-1), key];
    // SAFETY: complete events of the stated size.
    if unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) } != 3 {
        return (false, false);
    }
    let deadline = Instant::now() + Duration::from_millis(300);
    loop {
        let seen = (
            MOUSE_PROBES.load(Ordering::SeqCst) != before.0,
            KEY_PROBES.load(Ordering::SeqCst) != before.1,
        );
        if seen == (true, true) || Instant::now() > deadline {
            return seen;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// `is_working`, installing the hooks again if they are gone.
pub fn ensure_working() -> Result<()> {
    if is_working() {
        return Ok(());
    }
    start()?;
    if is_working() {
        Ok(())
    } else {
        Err(Error::Timeout("the input hook"))
    }
}

fn report(event: Physical) {
    if let Some(handler) = HANDLER.get() {
        handler(event);
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook Windows passes a pointer to this structure.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo == PROBE {
            KEY_PROBES.fetch_add(1, Ordering::SeqCst);
        } else if info.flags.0 & KEY_INJECTED == 0 {
            let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if down {
                physical::key_pressed(info.vkCode);
            }
            let escape = info.vkCode == u32::from(VK_ESCAPE.0);
            report(Physical::Key { escape, down });
        }
    }
    // SAFETY: passes on exactly what Windows supplied.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook Windows passes a pointer to this structure.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.dwExtraInfo == PROBE {
            MOUSE_PROBES.fetch_add(1, Ordering::SeqCst);
        } else if info.flags & MOUSE_INJECTED == 0 {
            if holding() {
                // The agent has the real mouse for a moment. The user's own
                // movement is dropped; our own buttons still work.
                let message = wparam.0 as u32;
                if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                    let at = Point {
                        x: info.pt.x,
                        y: info.pt.y,
                    };
                    physical::mouse_button(at, true, message == WM_LBUTTONDOWN);
                }
                return LRESULT(1);
            }
            real_mouse(wparam.0 as u32, info.pt);
        }
    }
    // SAFETY: passes on exactly what Windows supplied.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Until when the user's mouse is held back, as a tick count; 0 = not.
static HOLD_UNTIL: AtomicU64 = AtomicU64::new(0);
/// A hold ends by itself, so that a stuck step cannot keep the mouse.
const LONGEST_HOLD_MS: u64 = 3000;

/// Holds the user's own mouse still, or lets it go. Injected input, the
/// keyboard and clicks on our own buttons are not affected.
pub fn hold_mouse(on: bool) {
    // SAFETY: no preconditions.
    let now = unsafe { GetTickCount64() };
    HOLD_UNTIL.store(if on { now + LONGEST_HOLD_MS } else { 0 }, Ordering::SeqCst);
}

fn holding() -> bool {
    let until = HOLD_UNTIL.load(Ordering::SeqCst);
    // SAFETY: no preconditions.
    until != 0 && unsafe { GetTickCount64() } < until
}

fn real_mouse(message: u32, to: POINT) {
    let at = Point { x: to.x, y: to.y };
    match message {
        WM_MOUSEMOVE => {
            // The cursor has not moved yet, so this is where it comes from.
            let mut from = POINT::default();
            // SAFETY: `from` lives through the call.
            if unsafe { GetCursorPos(&mut from) }.is_ok() {
                let (dx, dy) = (f64::from(to.x - from.x), f64::from(to.y - from.y));
                let distance = dx.hypot(dy);
                report(Physical::Move { distance });
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let down = message == WM_LBUTTONDOWN;
            if !physical::mouse_button(at, true, down) && down {
                report(Physical::Button);
            }
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            if !physical::mouse_button(at, false, true) {
                report(Physical::Button);
            }
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => report(Physical::Button),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_hooks_see_the_test_events() {
        install(|_| {}).unwrap();
        assert_eq!(probe(), (true, true));
    }
}
