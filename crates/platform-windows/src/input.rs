//! Injects mouse and keyboard input and remembers what it holds down.

use crate::{dpi, os_error, vk};
use dp_core::geometry::{Point, Rect};
use dp_core::platform::{Input, InputDriver, MouseButton};
use dp_core::{Error, Result};
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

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
        let mut inputs = Vec::with_capacity(events.len() * 2);
        let mut changes = Vec::new();
        for event in events {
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
                }
                Input::Text(c) => {
                    let mut units = [0u16; 2];
                    let units = c.encode_utf16(&mut units);
                    for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
                        inputs.extend(
                            units
                                .iter()
                                .map(|u| keyboard(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE | up)),
                        );
                    }
                }
            }
        }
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
        inject(&inputs).map(|()| true)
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
