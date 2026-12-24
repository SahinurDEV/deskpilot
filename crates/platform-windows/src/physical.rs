//! Buttons in our own windows that only real hardware can press.
//!
//! The windows never react to ordinary click messages. The input hook, which
//! can tell real clicks from injected ones, decides here whether a button was
//! pressed and queues the click for the window to collect.

use crate::desktop::{hwnd, pid_of};
use dp_core::geometry::{Point, Rect};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, PostMessageW, WM_APP, WindowFromPoint,
};

/// Tells a window to collect its clicks. Carries no information itself, so
/// sending it from elsewhere has no effect.
pub const WM_CLICKED: u32 = WM_APP + 1;
/// A window that just appeared may do so under a click meant for another.
const SETTLE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
struct Button {
    window: isize,
    id: u32,
    /// On the screen.
    area: Rect,
    since: Instant,
}

struct Registry {
    buttons: Vec<Button>,
    pressed: Option<(isize, u32)>,
    clicks: Vec<(isize, u32)>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    buttons: Vec::new(),
    pressed: None,
    clicks: Vec::new(),
});
static LAST_INPUT: AtomicU64 = AtomicU64::new(0);
static LAST_KEY: AtomicU32 = AtomicU32::new(0);

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Replaces the buttons of a window. Unmoved ones keep their age.
pub fn set_buttons(window: isize, buttons: &[(u32, Rect)]) {
    let mut registry = registry();
    let old: Vec<Button> = registry.buttons.clone();
    registry.buttons.retain(|b| b.window != window);
    for (id, area) in buttons {
        let same = |b: &&Button| b.window == window && b.id == *id && b.area == *area;
        let since = old.iter().find(same).map_or_else(Instant::now, |b| b.since);
        registry.buttons.push(Button {
            window,
            id: *id,
            area: *area,
            since,
        });
    }
}

pub fn take_clicks(window: isize) -> Vec<u32> {
    let mut registry = registry();
    let (mine, others) = registry.clicks.iter().partition(|(w, _)| *w == window);
    registry.clicks = others;
    let mine: Vec<(isize, u32)> = mine;
    mine.into_iter().map(|(_, id)| id).collect()
}

/// The user pressed a key or button within the last moments.
pub fn recent_input(within: Duration) -> bool {
    // SAFETY: no preconditions.
    let now = unsafe { GetTickCount64() };
    now.saturating_sub(LAST_INPUT.load(Ordering::Relaxed)) <= within.as_millis() as u64
}

/// The last key the user pressed was this one, just now.
pub fn recent_key(vk: u32) -> bool {
    LAST_KEY.load(Ordering::Relaxed) == vk && recent_input(Duration::from_millis(500))
}

fn note_input() {
    // SAFETY: no preconditions.
    LAST_INPUT.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

/// From the hook: a real key went down.
pub fn key_pressed(vk: u32) {
    LAST_KEY.store(vk, Ordering::Relaxed);
    note_input();
}

/// From the hook: a real mouse button changed. Returns whether it happened
/// inside one of our windows.
pub fn mouse_button(at: Point, left: bool, down: bool) -> bool {
    note_input();
    // SAFETY: both calls accept any point and any window.
    let window = unsafe { GetAncestor(WindowFromPoint(POINT { x: at.x, y: at.y }), GA_ROOT) };
    let ours = pid_of(window) == std::process::id();
    let mut registry = registry();
    let hit = registry
        .buttons
        .iter()
        .find(|b| ours && b.window == window.0 as isize && b.area.contains(at))
        .filter(|b| b.since.elapsed() >= SETTLE)
        .map(|b| (b.window, b.id));
    if left && down {
        registry.pressed = hit;
    } else if left {
        let pressed = registry.pressed.take();
        if let Some(click) = pressed.filter(|p| Some(*p) == hit) {
            registry.clicks.push(click);
            // SAFETY: a plain notification; a stale window is an error that
            // leaves nothing to do.
            let _ = unsafe { PostMessageW(Some(hwnd(click.0)), WM_CLICKED, WPARAM(0), LPARAM(0)) };
        }
    }
    ours
}
