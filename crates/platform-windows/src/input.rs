//! Injects mouse and keyboard input and remembers what it holds down.

use crate::{dpi, os_error, vk};
use dp_core::geometry::{Point, Rect};
use dp_core::platform::{Input, InputDriver, MouseButton};
use dp_core::{Error, Result};
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NULL,
};

/// What must be released again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Key(VIRTUAL_KEY),
    Button(MouseButton),
}

#[derive(Default)]
pub struct Injector {
    held: Mutex<Vec<Held>>,
}

impl Injector {
    fn lock(&self) -> MutexGuard<'_, Vec<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn keyboard(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn key(vk: VIRTUAL_KEY, down: bool) -> INPUT {
    // SAFETY: a pure lookup in the current keyboard layout.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) } as u16;
    let extended = matches!(
        vk,
        VK_LWIN
            | VK_APPS
            | VK_DELETE
            | VK_INSERT
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_LEFT
            | VK_RIGHT
            | VK_UP
            | VK_DOWN
            | VK_SNAPSHOT
    );
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    keyboard(vk, scan, flags)
}

fn button(which: MouseButton, down: bool) -> INPUT {
    let flags = match (which, down) {
        (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
        (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
    };
    mouse(flags, 0, 0, 0)
}

/// Absolute coordinates run from 0 to 65535 over the whole desktop. Aims at
/// the middle of the pixel, so rounding cannot move it to a neighbour.
fn absolute(at: Point, desktop: &Rect) -> (i32, i32) {
    let map = |v: i32, start: i32, len: i32| {
        let doubled = (i64::from(v) - i64::from(start)) * 2 + 1;
        (doubled * 65536 / (i64::from(len.max(1)) * 2)) as i32
    };
    (
        map(at.x, desktop.left, desktop.width()),
        map(at.y, desktop.top, desktop.height()),
    )
}

fn move_to(at: Point) -> Result<INPUT> {
    let desktop = dpi::monitors()?
        .iter()
        .fold(Rect::default(), |all, m| all.union(&m.bounds));
    let (dx, dy) = absolute(at, &desktop);
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    Ok(mouse(flags, dx, dy, 0))
}

fn inject(inputs: &[INPUT]) -> Result<()> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: complete events with the size of one of them.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(os_error("SendInput")(windows::core::Error::from_thread()))
    }
}

/// The key, with or without Shift, that types `c` in the program in front,
/// if its keyboard has one. Characters that need more than that, or that an
/// input method would turn into something else, are sent as packets.
fn key_for(c: char) -> Option<(VIRTUAL_KEY, bool)> {
    let unit = u16::try_from(u32::from(c)).ok().filter(|u| *u >= 0x20)?;
    // SAFETY: plain queries. A null window gives thread 0, which stands for
    // this thread; buffers are passed with their lengths.
    unsafe {
        let window = GetForegroundWindow();
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(window, None));
        // An input method that is switched on turns keys into other text.
        let ime = ImmGetDefaultIMEWnd(window);
        if !ime.is_invalid() {
            const WM_IME_CONTROL: u32 = 0x0283;
            const IMC_GETOPENSTATUS: usize = 5;
            let mut open = 0usize;
            let asked = SendMessageTimeoutW(
                ime,
                WM_IME_CONTROL,
                WPARAM(IMC_GETOPENSTATUS),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                60,
                Some(&mut open),
            );
            if asked.0 != 0 && open != 0 {
                return None;
            }
        }
        let found = VkKeyScanExW(unit, layout);
        if found == -1 {
            return None;
        }
        let code = VIRTUAL_KEY(found as u16 & 0xFF);
        let caps = GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0;
        // Asked of Windows itself, so that Caps Lock, dead keys and odd
        // layouts need no rules here.
        let gives = |shift: bool| {
            let mut state = [0u8; 256];
            if shift {
                state[usize::from(VK_SHIFT.0)] = 0x80;
            }
            state[usize::from(VK_CAPITAL.0)] = u8::from(caps);
            let scan = MapVirtualKeyExW(u32::from(code.0), MAPVK_VK_TO_VSC, Some(layout));
            let mut out = [0u16; 4];
            // Flag 4: do not change the state of the keyboard.
            let n = ToUnicodeEx(u32::from(code.0), scan, &state, &mut out, 4, Some(layout));
            n == 1 && out[0] == unit
        };
        [false, true]
            .into_iter()
            .find(|shift| gives(*shift))
            .map(|shift| (code, shift))
    }
}

/// How long to leave the program in front alone after something was sent.
///
/// Some programs, Notepad on Windows 11 among them, look at a key only some
/// time after it arrived, and then ask Windows what the keyboard is like at
/// that moment. A capital typed fast came out small, because Shift was up
/// again by then, and characters sent as packets all became the last one:
/// "works" turned into "sssss".
#[derive(Clone, Copy)]
enum Wait {
    No,
    /// Until the program has taken the key.
    Taken,
    /// Longer: Shift is about to change, or a packet was sent, and what was
    /// sent before must have been dealt with for certain.
    Settled,
}

impl Wait {
    fn out(self) {
        let pause = match self {
            Self::No => return,
            Self::Taken => 3,
            Self::Settled => 45,
        };
        std::thread::sleep(std::time::Duration::from_millis(pause));
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` lives through the call; 0 means the thread in front.
        let window = match unsafe { GetGUIThreadInfo(0, &mut info) } {
            Ok(()) if !info.hwndFocus.is_invalid() => info.hwndFocus,
            // SAFETY: no preconditions.
            _ => unsafe { GetForegroundWindow() },
        };
        if window.is_invalid() {
            return;
        }
        // Answered between two messages of the program's own, so it shows
        // that the program is not stuck on an earlier one.
        // SAFETY: an empty message to a window; a program that hangs costs
        // the short time given here and no more.
        unsafe {
            SendMessageTimeoutW(
                window,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                120,
                None,
            );
        }
    }
}

/// Whether Windows considers a key held down right now.
pub fn key_is_down(key: dp_core::keys::Key) -> bool {
    vk::code(key).is_some_and(|(code, _)| {
        // SAFETY: a pure query of the keyboard state.
        (unsafe { GetAsyncKeyState(i32::from(code.0)) }) < 0
    })
}

impl InputDriver for Injector {
    fn hold_user_mouse(&self, on: bool) {
        crate::hooks::hold_mouse(on);
    }

    fn mouse_button_down(&self) -> bool {
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
            .iter()
            // SAFETY: no preconditions.
            .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
    }

    fn send(&self, events: &[Input], allowed: &dyn Fn() -> bool) -> Result<bool> {
        // What is sent, in order, with the waits that keep fast typing
        // right: see `Wait`.
        let mut plan: Vec<(Vec<INPUT>, Wait)> = Vec::new();
        let mut inputs = Vec::with_capacity(events.len() * 2);
        let mut changes = Vec::new();
        // Shift is down for the characters being typed.
        let mut shifted = false;
        for event in events {
            if shifted && !matches!(event, Input::Text(_)) {
                plan.push((std::mem::take(&mut inputs), Wait::Settled));
                inputs.push(key(VK_LSHIFT, false));
                shifted = false;
            }
            match *event {
                Input::Move(at) => inputs.push(move_to(at)?),
                Input::Button(which, down) => {
                    changes.push((Held::Button(which), down));
                    inputs.push(button(which, down));
                }
                Input::Scroll { down, right } => {
                    let notch = |n: f32| (n.clamp(-100.0, 100.0) * 120.0) as i32;
                    if down != 0.0 {
                        inputs.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, -notch(down)));
                    }
                    if right != 0.0 {
                        inputs.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, notch(right)));
                    }
                }
                Input::Key(which, down) => {
                    let (code, layout_shift) = vk::code(which).ok_or_else(|| Error::Os {
                        call: "keyboard layout",
                        message: format!("there is no key for {which:?}"),
                    })?;
                    // Characters like "+" may need Shift on this layout.
                    let mut codes = vec![code];
                    if layout_shift & 1 != 0 {
                        codes.insert(0, VK_RSHIFT);
                    }
                    if !down {
                        codes.reverse();
                    }
                    for code in codes {
                        changes.push((Held::Key(code), down));
                        inputs.push(key(code, down));
                    }
                    if !down {
                        // What follows a key, such as a character after
                        // Enter, must find the key already dealt with.
                        plan.push((std::mem::take(&mut inputs), Wait::Taken));
                    }
                }
                Input::Text(c) => {
                    // A character that a key of this keyboard gives is typed
                    // with that key; any other is sent as a packet.
                    if let Some((code, shift)) = key_for(c) {
                        if shift != shifted {
                            plan.push((std::mem::take(&mut inputs), Wait::Settled));
                            inputs.push(key(VK_LSHIFT, shift));
                            shifted = shift;
                        }
                        inputs.push(key(code, true));
                        inputs.push(key(code, false));
                        plan.push((std::mem::take(&mut inputs), Wait::Taken));
                        continue;
                    }
                    if shifted {
                        plan.push((std::mem::take(&mut inputs), Wait::Settled));
                        inputs.push(key(VK_LSHIFT, false));
                        shifted = false;
                    }
                    let mut units = [0u16; 2];
                    let units = c.encode_utf16(&mut units);
                    for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
                        inputs.extend(
                            units
                                .iter()
                                .map(|u| keyboard(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE | up)),
                        );
                    }
                    plan.push((std::mem::take(&mut inputs), Wait::Settled));
                }
            }
        }
        if shifted {
            plan.push((std::mem::take(&mut inputs), Wait::Settled));
            inputs.push(key(VK_LSHIFT, false));
        }
        plan.push((inputs, Wait::No));
        // `release_all` takes the same lock after permission has ended, so
        // nothing can be pressed behind its back.
        let mut held = self.lock();
        if !allowed() {
            return Ok(false);
        }
        for (what, down) in changes {
            held.retain(|h| *h != what);
            if down {
                held.push(what);
            }
        }
        for (inputs, wait) in &plan {
            if let Err(error) = inject(inputs) {
                // Shift may be down for a character; never leave it so.
                let _ = inject(&[key(VK_LSHIFT, false)]);
                return Err(error);
            }
            // Also after nothing: the wait is then for what went before.
            wait.out();
        }
        Ok(true)
    }

    fn release_all(&self) {
        let mut held = self.lock();
        let inputs: Vec<INPUT> = held
            .drain(..)
            .rev()
            .map(|h| match h {
                Held::Key(code) => key(code, false),
                Held::Button(which) => button(which, false),
            })
            .collect();
        // Fails only while Windows blocks all input; then nothing reaches
        // other programs anyway.
        let _ = inject(&inputs);
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How Windows turns absolute coordinates back into pixels.
    fn landed(v: i32, start: i32, len: i32) -> i32 {
        start + ((i64::from(v) * i64::from(len)) / 65536) as i32
    }

    #[test]
    fn only_plain_characters_are_typed_with_keys() {
        assert_eq!(key_for('\n'), None, "Enter is a key of its own");
        assert_eq!(key_for('\u{1F600}'), None, "no keyboard has a key for it");
        // Whatever the layout: a key that is found must give the character.
        for c in "aZ5 .".chars() {
            if let Some((code, _)) = key_for(c) {
                assert_ne!(code, VIRTUAL_KEY(0));
            }
        }
    }

    #[test]
    fn held_keys_are_released_on_demand_and_on_drop() {
        use dp_core::keys::Key;
        let key = Key::F(13); // no keyboard has it, no program reacts to it
        let injector = Injector::default();
        assert!(injector.send(&[Input::Key(key, true)], &|| true).unwrap());
        assert!(key_is_down(key));
        injector.release_all();
        assert!(!key_is_down(key));

        assert!(!injector.send(&[Input::Key(key, true)], &|| false).unwrap());
        assert!(!key_is_down(key), "sent although not allowed");

        assert!(injector.send(&[Input::Key(key, true)], &|| true).unwrap());
        drop(injector);
        assert!(!key_is_down(key));
    }

    #[test]
    fn absolute_coordinates_land_on_the_exact_pixel() {
        for desktop in [
            Rect::new(0, 0, 1920, 1080),
            Rect::new(-2560, -400, 3840, 2160),
            Rect::new(-1366, 0, 1920, 1080),
        ] {
            for x in desktop.left..desktop.right {
                let y = desktop.top + (x - desktop.left) % desktop.height();
                let (dx, dy) = absolute(Point { x, y }, &desktop);
                assert_eq!(landed(dx, desktop.left, desktop.width()), x);
                assert_eq!(landed(dy, desktop.top, desktop.height()), y);
            }
        }
    }
}
