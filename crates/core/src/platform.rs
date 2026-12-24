//! What an operating system must provide.

use crate::Result;
use crate::geometry::{Monitor, Point, Rect};
use std::time::Duration;

/// A captured image, 8-bit BGRA without row padding.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    /// Area of the virtual desktop the frame covers.
    pub bounds: Rect,
    pub pixels: Vec<u8>,
}

pub trait Eyes: Send {
    fn monitors(&self) -> Result<Vec<Monitor>>;
    /// Areas that changed on the monitor around `area` since the last call.
    /// Waits up to `timeout` for a change; empty means there was none.
    fn changes(&mut self, area: Rect, timeout: Duration) -> Result<Vec<Rect>>;
    /// Copies the newest picture of `area`, clipped to one monitor.
    fn image(&mut self, area: Rect, into: &mut Frame) -> Result<()>;
}

pub type WindowId = isize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: WindowId,
    pub title: String,
    /// Lower-case executable name without extension, for example `notepad`.
    pub app: String,
    pub pid: u32,
    /// Visible frame, without the invisible resize border.
    pub bounds: Rect,
    /// Completely hides what is behind it.
    pub opaque: bool,
}

pub trait Desktop: Send + Sync {
    /// The active window, unless it is one of ours.
    fn foreground(&self) -> Option<Window>;
    /// Visible top-level windows of other programs, frontmost first.
    fn windows(&self) -> Vec<Window>;
    /// Menus and other popups that belong to a window, frontmost first.
    fn popups(&self, of: WindowId) -> Vec<Window>;
    fn cursor(&self) -> Result<Point>;
}

/// One element of the accessibility tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Element {
    /// Stays the same while the element exists.
    pub id: u64,
    pub role: &'static str,
    pub name: String,
    /// Never set for password fields.
    pub value: Option<String>,
    pub is_password: bool,
    pub disabled: bool,
    pub focused: bool,
    pub checked: Option<bool>,
    pub selected: bool,
    pub expanded: Option<bool>,
    pub bounds: Rect,
    pub pid: u32,
}

/// Every call gives up after a fixed time, so a frozen app cannot block us.
pub trait UiTree: Send + Sync {
    /// On-screen elements of a window, in tree order.
    fn elements(&self, window: WindowId) -> Result<Vec<Element>>;
}
