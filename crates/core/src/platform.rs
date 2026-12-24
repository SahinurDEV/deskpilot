//! What an operating system must provide. Implementations arrive with the phase
//! that needs them; nothing here pretends to work before then.

use crate::Result;
use crate::geometry::{Monitor, Point, Rect};
use std::time::Duration;

/// A captured frame, 8-bit BGRA.
#[derive(Debug, Clone)]
pub struct Frame {
    /// Area of the virtual desktop the frame covers.
    pub bounds: Rect,
    /// Bytes per row, which may include padding.
    pub stride: usize,
    pub pixels: Vec<u8>,
    /// Areas changed since the previous frame.
    pub dirty: Vec<Rect>,
}

pub trait ScreenCapture: Send {
    fn monitors(&self) -> Result<Vec<Monitor>>;
    /// Newest frame, or `None` if nothing changed since the last call.
    fn latest_frame(&mut self) -> Result<Option<Frame>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

pub trait InputDriver: Send + Sync {
    fn move_to(&self, to: Point) -> Result<()>;
    fn button(&self, button: MouseButton, down: bool) -> Result<()>;
    /// Vertical and horizontal wheel movement in notches.
    fn scroll(&self, vertical: f32, horizontal: f32) -> Result<()>;
    /// Presses or releases a key by platform key code.
    fn key(&self, code: u16, down: bool) -> Result<()>;
    fn text(&self, text: &str) -> Result<()>;
    /// Releases every key and button this driver holds. Must be safe to call
    /// at any time, from any thread, more than once.
    fn release_all(&self) -> Result<()>;
}

/// One element of the accessibility tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub role: String,
    pub name: String,
    /// Never set for password fields.
    pub value: Option<String>,
    pub is_password: bool,
    pub enabled: bool,
    pub focused: bool,
    pub bounds: Rect,
}

pub trait UiTree: Send {
    /// Elements of the foreground window, giving up after `timeout`.
    fn foreground_elements(&mut self, timeout: Duration) -> Result<Vec<Element>>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Box(Rect),
    Circle { center: Point, radius: i32 },
    Arrow { from: Point, to: Point },
    Text { at: Point, text: String },
}

pub trait Overlay: Send {
    fn show(&mut self, shapes: &[Shape], expire_after: Duration) -> Result<()>;
    fn clear(&mut self) -> Result<()>;
}
