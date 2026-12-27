//! What an operating system must provide.

use crate::Result;
use crate::geometry::{Monitor, Point, Rect};
use crate::keys::Key;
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
    /// The top-level window at a point, including our own.
    fn window_at(&self, at: Point) -> Option<Window>;
    /// Brings a window to the front.
    fn focus(&self, window: WindowId) -> Result<()>;
    /// Why input would not reach this window, for example because it runs as
    /// administrator. `None` if it would.
    fn obstacle(&self, window: &Window) -> Option<String>;
    /// Full name of an installed app that matches, if any.
    fn find_app(&self, name: &str) -> Result<Option<App>>;
    fn open_app(&self, app: &App) -> Result<()>;
    /// `url` must have been checked before.
    fn open_url(&self, url: &str) -> Result<()>;
    fn clipboard(&self) -> Result<Option<String>>;
    fn set_clipboard(&self, text: &str) -> Result<()>;
}

/// An app from the Start menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// How the system starts it.
    pub launch: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Move(Point),
    Button(MouseButton, bool),
    /// Notches down and to the right.
    Scroll {
        down: f32,
        right: f32,
    },
    Key(Key, bool),
    /// A character independent of the keyboard layout.
    Text(char),
}

pub trait InputDriver: Send + Sync {
    /// Sends the events together if `allowed` still holds. Returns whether
    /// they were sent. No other input or release can come between.
    fn send(&self, events: &[Input], allowed: &dyn Fn() -> bool) -> Result<bool>;
    /// Releases every key and button this driver holds. Safe to call at any
    /// time, from any thread, more than once.
    fn release_all(&self);
    /// Keeps the user's own mouse still for a moment, so that it cannot
    /// disturb a step that uses the real mouse, or lets it go again. The
    /// keyboard is never held: Escape must always get through.
    fn hold_user_mouse(&self, _on: bool) {}
    /// Whether a mouse button is pressed right now.
    fn mouse_button_down(&self) -> bool {
        false
    }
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
    /// Top-level window it was found in; 0 if unknown.
    pub window: WindowId,
}

/// Every call gives up after a fixed time, so a frozen app cannot block us.
pub trait UiTree: Send + Sync {
    /// On-screen elements of a window, in tree order.
    fn elements(&self, window: WindowId) -> Result<Vec<Element>>;
    /// The element as it is now; `None` if it no longer exists.
    fn refresh(&self, id: u64) -> Result<Option<Element>>;
    fn at_point(&self, at: Point) -> Result<Option<Element>>;
    fn focused(&self) -> Result<Option<Element>>;
    /// Presses, toggles or selects without the mouse. `false`: not supported.
    fn invoke(&self, id: u64) -> Result<bool>;
    /// Replaces the text. `false`: not supported.
    fn set_value(&self, id: u64, text: &str) -> Result<bool>;
    /// Scrolls it into view if its container supports that.
    fn reveal(&self, id: u64) -> Result<()>;
}

/// Something the user's own hardware did. Injected input never gets here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Physical {
    Key {
        escape: bool,
        down: bool,
    },
    /// A mouse button or the wheel, outside our own windows.
    Button,
    /// Mouse movement in pixels.
    Move {
        distance: f64,
    },
}

/// What the user asked for in our own windows, with real hardware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserAction {
    /// Let stopped agents continue.
    Start,
    Pause,
    Resume,
    Stop,
    Settings,
    /// Turn remote access on, or off if it is on.
    Remote,
    Quit,
    /// Text for the agent, which may also continue.
    Instruct(String),
    /// Add this program to an AI app's MCP servers.
    Connect(crate::connect::ClientApp),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    /// No agent is connected, or none is active.
    Idle,
    Active,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Box(Rect),
    Circle(Rect),
    Arrow { from: Point, to: Point },
    Text { at: Point, text: String },
}

/// Our own windows.
/// A question that starts with this allows something that lasts, not one
/// step.
pub const LASTING_QUESTION: &str = "Remote access";

pub trait Ui: Send + Sync {
    fn light(&self, light: Light);
    /// What the agent is doing, for the panel.
    fn step(&self, text: &str);
    /// Where the agent's own pointer is shown.
    fn pointer(&self, at: Point);
    /// Marks the agent's target.
    fn highlight(&self, area: Option<Rect>);
    fn annotate(&self, shapes: Vec<Shape>, expire_after: Duration);
    /// Asks the user. Only their hardware can answer; silence means no.
    fn confirm(&self, question: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> bool;
    /// Some AI client is connected over the internet.
    fn remote(&self, _on: bool) {}
    /// Remote access is turned on, whether or not anyone is connected.
    fn reachable(&self, _on: bool) {}
    /// The user's own AI program is getting ready for what they wrote;
    /// `None` when it is done.
    fn busy(&self, _what: Option<&str>) {}
    /// A short message for the user that needs no answer.
    fn notice(&self, _title: &str, _text: &str) {}
}
