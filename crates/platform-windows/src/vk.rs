//! Key names to Windows virtual key codes.

use dp_core::keys::Key;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Code of a key, and the shift state the keyboard layout needs for it.
pub fn code(key: Key) -> Option<(VIRTUAL_KEY, u8)> {
    let vk = match key {
        Key::Char(c) => {
            let mut units = [0u16; 2];
            let [unit] = c.encode_utf16(&mut units) else {
                return None;
            };
            // SAFETY: a pure lookup in the current keyboard layout.
            let found = unsafe { VkKeyScanW(*unit) };
            if found == -1 {
                return None;
            }
            let [low, high] = found.to_le_bytes();
            return Some((VIRTUAL_KEY(u16::from(low)), high));
        }
        Key::F(n) => VIRTUAL_KEY(VK_F1.0 + u16::from(n) - 1),
        Key::Ctrl => VK_LCONTROL,
        Key::Alt => VK_LMENU,
        Key::Shift => VK_LSHIFT,
        Key::Win => VK_LWIN,
        Key::Enter => VK_RETURN,
        Key::Escape => VK_ESCAPE,
        Key::Tab => VK_TAB,
        Key::Space => VK_SPACE,
        Key::Backspace => VK_BACK,
        Key::Delete => VK_DELETE,
        Key::Insert => VK_INSERT,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::CapsLock => VK_CAPITAL,
        Key::PrintScreen => VK_SNAPSHOT,
        Key::Menu => VK_APPS,
    };
    Some((vk, 0))
}
