//! Our own windows: panel, question, overlay and tray icon.
//!
//! One thread owns every window. Others change the shared `Model` and post a
//! refresh. Window procedures copy what they need out of the model before
//! calling Windows, because many calls re-enter the window procedure.

mod draw;
mod glass;
mod pointer;

use crate::desktop::hwnd;
use crate::physical::{self, WM_CLICKED};
use crate::{dpi, os_error, vk};
use dp_core::connect::ClientApp;
use dp_core::geometry::{Point, Rect};
use dp_core::keys::{Chord, Key};
use dp_core::platform::{Light, Shape, Ui, UserAction};
use dp_core::{Error, Result, product};
use draw::*;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const WM_REFRESH: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
const WM_POINTER: u32 = WM_APP + 4;
const HOTKEY_PANEL: i32 = 1;
const HOTKEY_VOICE: i32 = 2;
const TIMER_VOICE: usize = 2;
/// Spoken text is sent once nothing new has arrived for this long.
const VOICE_QUIET: Duration = Duration::from_millis(1800);
/// Listening ends by itself if nothing is said.
const VOICE_GIVE_UP: Duration = Duration::from_secs(30);
const TIMER_EXPIRE: usize = 1;

const ID_SEND: u32 = 1;
const ID_PAUSE: u32 = 2;
const ID_RESUME: u32 = 3;
const ID_STOP: u32 = 4;
const ID_START: u32 = 5;
const ID_HIDE: u32 = 6;
const ID_ALLOW: u32 = 7;
const ID_DENY: u32 = 8;
const ID_SETTINGS: u32 = 9;
const ID_QUIT: u32 = 10;
const ID_VOICE: u32 = 11;
const ID_OPEN: u32 = 12;
/// The first of the tray menu's entries for AI apps, in the order of
/// `ClientApp::ALL`.
const ID_CONNECT: u32 = 100;
/// The small sign at the top of the screen while the panel is closed.
const PILL_SIZE: (i32, i32) = (104, 24);
/// The panel and the pill hang from the top edge of the screen like the
/// notch of a phone: this much of the window lies above the edge, which
/// hides its upper corners.
const TUCK: i32 = 10;
/// A window property the panel window carries while it is only the pill.
pub const PILL_MARK: windows::core::PCWSTR = windows::core::w!("DeskPilotPill");

/// Never drawn by the overlay itself; Windows makes it transparent.
const CLEAR: COLORREF = rgb(1, 2, 3);
const PANEL_SIZE: (i32, i32) = (344, 90);
const QUESTION_WIDTH: i32 = 500;

struct Model {
    light: Light,
    step: String,
    /// Opened by the user, or because the agent was interrupted.
    panel_open: bool,
    highlight: Option<Rect>,
    shapes: Vec<Shape>,
    shapes_expire: Option<Instant>,
    question: Option<String>,
    answer: Option<bool>,
    windows: Windows,
    actions: Option<Sender<UserAction>>,
    /// Off only when tests look at the windows.
    hide_from_capture: bool,
    /// Set while the user dictates an instruction.
    voice: Option<Voice>,
    /// The closed panel stays on screen as a small pill.
    pill: bool,
    /// An AI client is connected over the internet.
    remote: bool,
    /// A title and a text to show once as a notification.
    notice: Option<(String, String)>,
}

struct Voice {
    started: Instant,
    /// Windows' voice typing has been opened.
    dictating: bool,
    heard: String,
    changed: Instant,
}

#[derive(Clone, Copy, Default)]
struct Windows {
    panel: isize,
    edit: isize,
    question: isize,
    overlay: isize,
    pointer: isize,
}

static MODEL: Mutex<Model> = Mutex::new(Model {
    light: Light::Idle,
    step: String::new(),
    panel_open: false,
    highlight: None,
    shapes: Vec::new(),
    shapes_expire: None,
    question: None,
    answer: None,
    windows: Windows {
        panel: 0,
        edit: 0,
        question: 0,
        overlay: 0,
        pointer: 0,
    },
    actions: None,
    hide_from_capture: true,
    voice: None,
    pill: true,
    remote: false,
    notice: None,
});
static ANSWERED: Condvar = Condvar::new();
/// The window to tell where the agent's pointer goes; 0 while the pointer
/// does not show. Kept apart from the model so that an animation frame
/// costs one message and no lock.
static POINTER_FOLLOWS: AtomicIsize = AtomicIsize::new(0);

/// Shows the agent's pointer at a place, if it is showing at all.
fn pointer_moved(at: Point) {
    let window = POINTER_FOLLOWS.load(Ordering::Relaxed);
    if window != 0 {
        // SAFETY: a plain notification; a full queue only skips a frame.
        let _ = unsafe {
            PostMessageW(
                Some(hwnd(window)),
                WM_POINTER,
                WPARAM(at.x as usize),
                LPARAM(at.y as isize),
            )
        };
    }
}

fn move_pointer(window: isize, at: Point, show: bool) {
    let tip = pointer::hotspot(current_monitor().1);
    let flags = SWP_NOSIZE | SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SWP_NOREDRAW };
    // SAFETY: the window belongs to this thread; failure leaves it in place.
    let _ = unsafe {
        SetWindowPos(
            hwnd(window),
            Some(HWND_TOPMOST),
            at.x - tip,
            at.y - tip,
            0,
            0,
            flags,
        )
    };
}

fn model() -> MutexGuard<'static, Model> {
    MODEL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Access to the windows. There is one set per process.
pub struct Panel;

impl Panel {
    /// Creates the windows. User actions arrive through `actions`.
    pub fn start(
        shortcut: &str,
        pill: bool,
        hide_from_capture: bool,
        actions: Sender<UserAction>,
    ) -> Result<Self> {
        let bad = |message: String| Error::Os {
            call: "panel shortcut",
            message,
        };
        let shortcut = Chord::parse(shortcut).map_err(bad)?;
        {
            let mut model = model();
            model.actions = Some(actions);
            model.hide_from_capture = hide_from_capture;
            model.pill = pill;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let created = create_windows();
            let ready = created.is_ok();
            let _ = tx.send(created);
            if ready {
                register_shortcut(&shortcut);
                // Shows the pill from the start.
                refresh();
                message_loop();
            }
        });
        rx.recv()
            .unwrap_or(Err(Error::Timeout("the window thread")))?;
        Ok(Self)
    }

    fn change(&self, edit: impl FnOnce(&mut Model)) {
        let mut model = model();
        edit(&mut model);
        let panel = model.windows.panel;
        drop(model);
        // SAFETY: a plain notification; the window lives with the process.
        let _ = unsafe { PostMessageW(Some(hwnd(panel)), WM_REFRESH, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        tray(NIM_DELETE);
    }
}

impl Ui for Panel {
    fn light(&self, light: Light) {
        self.change(|m| {
            if light == Light::Paused && m.light != Light::Paused {
                m.panel_open = true;
            } else if light == Light::Active && m.light == Light::Paused {
                m.panel_open = false;
            }
            if light != Light::Active {
                m.highlight = None;
            }
            m.light = light;
        });
    }

    fn step(&self, text: &str) {
        self.change(|m| m.step = text.to_owned());
    }

    fn remote(&self, on: bool) {
        self.change(|m| m.remote = on);
    }

    fn notice(&self, title: &str, text: &str) {
        self.change(|m| m.notice = Some((title.to_owned(), text.to_owned())));
    }

    fn pointer(&self, at: Point) {
        pointer_moved(at);
    }

    fn highlight(&self, area: Option<Rect>) {
        self.change(|m| m.highlight = area);
    }

    fn annotate(&self, shapes: Vec<Shape>, expire_after: Duration) {
        self.change(|m| {
            m.shapes = shapes;
            m.shapes_expire = Some(Instant::now() + expire_after);
        });
    }

    fn confirm(&self, question: &str, timeout: Duration, cancelled: &dyn Fn() -> bool) -> bool {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        self.change(|m| {
            m.question = Some(question.to_owned());
            m.answer = None;
        });
        let deadline = Instant::now() + timeout;
        let mut model = model();
        while model.answer.is_none() && Instant::now() < deadline && !cancelled() {
            model = ANSWERED
                .wait_timeout(model, Duration::from_millis(50))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let allowed = model.answer == Some(true);
        drop(model);
        self.change(|m| {
            m.question = None;
            m.answer = None;
        });
        allowed && !cancelled()
    }
}

fn send(action: UserAction) {
    if let Some(actions) = &model().actions {
        // The daemon is exiting if nobody listens.
        let _ = actions.send(action);
    }
}

fn instance() -> HINSTANCE {
    // SAFETY: asks for this program itself, which always succeeds.
    unsafe { GetModuleHandleW(None) }.unwrap_or_default().into()
}

fn create_windows() -> Result<()> {
    let class = HSTRING::from(format!("{}Window", product::NAME));
    // SAFETY: the class structure is complete, and its strings and procedure
    // outlive the call. Window creation passes valid classes and parents.
    unsafe {
        let definition = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&definition) == 0 {
            return Err(os_error("RegisterClassExW")(
                windows::core::Error::from_thread(),
            ));
        }
        let create = |ex: WINDOW_EX_STYLE| {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | ex,
                &class,
                &HSTRING::from(product::NAME),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance()),
                None,
            )
            .map_err(os_error("CreateWindowExW"))
        };
        let panel = create(WINDOW_EX_STYLE(0))?;
        let question = create(WS_EX_NOACTIVATE)?;
        glass::apply(panel);
        glass::apply(question);
        let overlay = create(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)?;
        let pointer = create(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)?;
        pointer::apply(pointer.0 as isize, current_monitor().1);
        SetLayeredWindowAttributes(overlay, CLEAR, 0, LWA_COLORKEY)
            .map_err(os_error("SetLayeredWindowAttributes"))?;
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            None,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            0,
            0,
            Some(panel),
            None,
            Some(instance()),
            None,
        )
        .map_err(os_error("CreateWindowExW"))?;
        let hidden = model().hide_from_capture;
        if hidden {
            for window in [panel, question, overlay, pointer] {
                SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE)
                    .map_err(os_error("SetWindowDisplayAffinity"))?;
            }
        }
        model().windows = Windows {
            panel: panel.0 as isize,
            edit: edit.0 as isize,
            question: question.0 as isize,
            overlay: overlay.0 as isize,
            pointer: pointer.0 as isize,
        };
    }
    tray(NIM_ADD);
    Ok(())
}

fn register_shortcut(shortcut: &Chord) {
    let mut modifiers = MOD_NOREPEAT;
    for (key, flag) in [
        (Key::Ctrl, MOD_CONTROL),
        (Key::Alt, MOD_ALT),
        (Key::Shift, MOD_SHIFT),
        (Key::Win, MOD_WIN),
    ] {
        if shortcut.has(key) {
            modifiers |= flag;
        }
    }
    let panel = model().windows.panel;
    if let Some((code, _)) = vk::code(shortcut.key) {
        // SAFETY: the window belongs to this thread. If another program owns
        // the shortcut, the tray icon still opens the panel.
        let _ = unsafe {
            RegisterHotKey(
                Some(hwnd(panel)),
                HOTKEY_PANEL,
                modifiers,
                u32::from(code.0),
            )
        };
    }
    // SAFETY: as above. Without the shortcut the Speak button remains.
    let _ = unsafe {
        RegisterHotKey(
            Some(hwnd(panel)),
            HOTKEY_VOICE,
            MOD_NOREPEAT | MOD_CONTROL | MOD_ALT,
            u32::from(VK_V.0),
        )
    };
}

fn message_loop() {
    let edit = model().windows.edit;
    let mut message = MSG::default();
    // SAFETY: a standard message loop; `message` outlives each call.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        let enter = message.message == WM_KEYDOWN
            && message.wParam.0 == usize::from(VK_RETURN.0)
            && message.hwnd == hwnd(edit);
        if enter {
            if physical::recent_key(u32::from(VK_RETURN.0)) {
                pressed(ID_SEND);
            }
            continue;
        }
        // SAFETY: as above.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Carries out a button that the user really pressed.
fn pressed(id: u32) {
    match id {
        ID_SEND => {
            let text = take_edit_text();
            if !text.is_empty() {
                send(UserAction::Instruct(text));
            }
        }
        ID_PAUSE => send(UserAction::Pause),
        ID_RESUME => send(UserAction::Resume),
        ID_STOP => send(UserAction::Stop),
        ID_START => send(UserAction::Start),
        ID_SETTINGS => send(UserAction::Settings),
        ID_QUIT => send(UserAction::Quit),
        id if id >= ID_CONNECT => {
            if let Some(app) = ClientApp::ALL.get((id - ID_CONNECT) as usize) {
                send(UserAction::Connect(*app));
            }
        }
        ID_HIDE => {
            model().panel_open = false;
            refresh();
        }
        ID_OPEN => {
            model().panel_open = true;
            refresh();
        }
        ID_VOICE => {
            if model().voice.is_some() {
                stop_voice();
            } else {
                start_voice();
            }
        }
        ID_ALLOW | ID_DENY => {
            model().answer = Some(id == ID_ALLOW);
            ANSWERED.notify_all();
        }
        _ => {}
    }
}

fn edit_text() -> String {
    let edit = hwnd(model().windows.edit);
    let mut buffer = [0u16; 4096];
    // SAFETY: the edit control lives on this thread; the buffer length is
    // passed along.
    let len = unsafe { GetWindowTextW(edit, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
        .trim()
        .to_owned()
}

/// Opens or closes Windows' own voice typing, which is Win+H. DeskPilot has
/// no speech recognition of its own.
fn toggle_dictation() {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    };
    let keys = [
        key(VK_LWIN, false),
        key(VK_H, false),
        key(VK_H, true),
        key(VK_LWIN, true),
    ];
    // SAFETY: the slice and the size of one element are passed together.
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}

/// Shows the panel with the cursor in its field and starts listening. Called
/// only for a key or click that the user really made.
fn start_voice() {
    let windows = {
        let mut m = model();
        m.panel_open = true;
        m.voice = Some(Voice {
            started: Instant::now(),
            dictating: false,
            heard: String::new(),
            changed: Instant::now(),
        });
        m.windows
    };
    refresh();
    // SAFETY: the windows belong to this thread. Windows allows the change
    // because the user pressed our shortcut or clicked our panel.
    unsafe {
        let _ = SetForegroundWindow(hwnd(windows.panel));
        let _ = SetFocus(Some(hwnd(windows.edit)));
        SetTimer(Some(hwnd(windows.panel)), TIMER_VOICE, 250, None);
    }
}

fn stop_voice() {
    let (panel, dictating) = {
        let mut m = model();
        (m.windows.panel, m.voice.take().is_some_and(|v| v.dictating))
    };
    // SAFETY: the timer was set on this window by this thread.
    let _ = unsafe { KillTimer(Some(hwnd(panel)), TIMER_VOICE) };
    if dictating {
        toggle_dictation();
    }
    refresh();
}

/// One look at what has been dictated so far.
fn voice_tick() {
    let held = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        // SAFETY: no preconditions.
        .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0);
    let text = edit_text();
    let mut m = model();
    let Some(voice) = m.voice.as_mut() else {
        return;
    };
    if !voice.dictating {
        // Wait until the shortcut's own keys are up, or they would join in.
        if !held {
            voice.dictating = true;
            voice.started = Instant::now();
            drop(m);
            toggle_dictation();
            refresh();
        }
        return;
    }
    if text != voice.heard {
        voice.heard = text;
        voice.changed = Instant::now();
        return;
    }
    let said = !text.is_empty() && voice.changed.elapsed() >= VOICE_QUIET;
    let silent = text.is_empty() && voice.started.elapsed() >= VOICE_GIVE_UP;
    drop(m);
    if said || silent {
        stop_voice();
    }
    if said {
        pressed(ID_SEND);
    }
}

fn take_edit_text() -> String {
    let edit = hwnd(model().windows.edit);
    let mut buffer = [0u16; 4096];
    // SAFETY: the edit control lives on this thread; the buffer length is
    // passed along.
    let len = unsafe { GetWindowTextW(edit, &mut buffer) };
    // SAFETY: as above.
    let _ = unsafe { SetWindowTextW(edit, w!("")) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
        .trim()
        .to_owned()
}

fn cursor() -> Point {
    let mut p = POINT::default();
    // SAFETY: `p` lives through the call; on failure it stays at the origin.
    let _ = unsafe { GetCursorPos(&mut p) };
    Point { x: p.x, y: p.y }
}

/// Bounds and scale (in percent) of the monitor the user is looking at.
fn current_monitor() -> (Rect, i32) {
    let monitors = dpi::monitors().unwrap_or_default();
    let at = cursor();
    monitors
        .iter()
        .find(|m| m.bounds.contains(at))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .map_or((Rect::new(0, 0, 1280, 720), 100), |m| {
            (m.bounds, m.dpi as i32 * 100 / 96)
        })
}

fn place(window: isize, area: Rect, show: bool) {
    let flags = if show {
        SWP_NOACTIVATE | SWP_SHOWWINDOW
    } else {
        SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE
    };
    // SAFETY: the window belongs to this thread. Failure only leaves it where
    // it was.
    unsafe {
        let _ = SetWindowPos(
            hwnd(window),
            Some(HWND_TOPMOST),
            area.left,
            area.top,
            area.width(),
            area.height(),
            flags,
        );
        let _ = InvalidateRect(Some(hwnd(window)), None, false);
    }
}

fn is_visible(window: isize) -> bool {
    // SAFETY: tolerates any handle.
    unsafe { IsWindowVisible(hwnd(window)) }.as_bool()
}

/// Brings every window in line with the model.
fn refresh() {
    let (windows, panel_open, question, overlay_needed, expire, active) = {
        let mut m = model();
        if m.shapes_expire.is_some_and(|at| at <= Instant::now()) {
            m.shapes.clear();
            m.shapes_expire = None;
        }
        let overlay = m.light == Light::Active || m.highlight.is_some() || !m.shapes.is_empty();
        let question = m.question.clone();
        let active = m.light == Light::Active;
        (
            m.windows,
            m.panel_open,
            question,
            overlay,
            m.shapes_expire,
            active,
        )
    };
    if active {
        if POINTER_FOLLOWS.swap(windows.panel, Ordering::Relaxed) == 0 {
            move_pointer(windows.pointer, cursor(), true);
        }
    } else if POINTER_FOLLOWS.swap(0, Ordering::Relaxed) != 0 {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ShowWindow(hwnd(windows.pointer), SW_HIDE) };
    }
    let (monitor, scale) = current_monitor();

    if let Some(at) = expire {
        let wait = at.saturating_duration_since(Instant::now()).as_millis() as u32 + 20;
        // SAFETY: the window belongs to this thread.
        unsafe { SetTimer(Some(hwnd(windows.panel)), TIMER_EXPIRE, wait, None) };
    }

    // Open, the panel; closed, a small pill that says the program is there.
    let size = if panel_open { PANEL_SIZE } else { PILL_SIZE };
    let tuck = TUCK * scale / 100;
    let (w, h) = (size.0 * scale / 100, size.1 * scale / 100 + tuck);
    let left = monitor.left + (monitor.width() - w) / 2;
    let top = monitor.top - tuck;
    let want = Rect::new(left, top, left + w, top + h);
    let mut now = RECT::default();
    // SAFETY: `now` lives through the call; the window belongs to this thread.
    let _ = unsafe { GetWindowRect(hwnd(windows.panel), &mut now) };
    let same_size = now.right - now.left == w && now.bottom - now.top == h;
    let pill = model().pill;
    if !panel_open && !pill {
        physical::set_buttons(windows.panel, &[]);
        place(windows.panel, Rect::default(), false);
    } else if !is_visible(windows.panel) || !same_size {
        place(windows.panel, want, true);
    }
    // Tests tell the always-present pill from windows that mean something.
    // SAFETY: the window is ours; the name is static.
    unsafe {
        if panel_open {
            let _ = RemovePropW(hwnd(windows.panel), PILL_MARK);
        } else {
            let _ = SetPropW(
                hwnd(windows.panel),
                PILL_MARK,
                Some(windows::Win32::Foundation::HANDLE(std::ptr::dangling_mut())),
            );
        }
    }
    if panel_open {
        register_panel_buttons(windows.panel);
    } else if pill {
        physical::set_buttons(windows.panel, &[(ID_OPEN, want)]);
    }
    // SAFETY: the window belongs to this thread.
    let _ = unsafe { InvalidateRect(Some(hwnd(windows.panel)), None, false) };

    if let Some(text) = question {
        if !is_visible(windows.question) {
            let layout = QuestionLayout::new(windows.question, &text, scale);
            let left = monitor.left + (monitor.width() - layout.width) / 2;
            let top = monitor.top + (monitor.height() - layout.height) / 3;
            let area = Rect::new(left, top, left + layout.width, top + layout.height);
            place(windows.question, area, true);
            let shift =
                |r: Rect| Rect::new(r.left + left, r.top + top, r.right + left, r.bottom + top);
            physical::set_buttons(
                windows.question,
                &[
                    (ID_DENY, shift(layout.deny)),
                    (ID_ALLOW, shift(layout.allow)),
                ],
            );
        }
    } else {
        physical::set_buttons(windows.question, &[]);
        place(windows.question, Rect::default(), false);
    }

    let screen = dpi::monitors()
        .unwrap_or_default()
        .iter()
        .fold(Rect::default(), |all, m| all.union(&m.bounds));
    place(windows.overlay, screen, overlay_needed);
    tray(NIM_MODIFY);
}

// ---- panel ----

struct PanelButton {
    id: u32,
    label: &'static str,
    color: COLORREF,
    area: Rect,
}

fn scale_of(window: HWND) -> i32 {
    // SAFETY: tolerates any handle; 0 means unknown.
    match unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(window) } {
        0 => 100,
        dpi => dpi as i32 * 100 / 96,
    }
}

fn panel_buttons(light: Light, scale: i32) -> Vec<PanelButton> {
    let mut row = vec![(ID_SEND, "Send", TEAL)];
    match light {
        Light::Paused => row.push((ID_RESUME, "Resume", TEAL)),
        Light::Stopped => row.push((ID_START, "Allow", TEAL)),
        Light::Active | Light::Idle => row.push((ID_PAUSE, "Pause", quiet())),
    }
    row.push((ID_STOP, "Stop", RED));
    row.push((ID_VOICE, "Speak", quiet()));
    row.push((ID_HIDE, "Hide", quiet()));
    let s = |v: i32| v * scale / 100;
    row.into_iter()
        .enumerate()
        .map(|(i, (id, label, color))| {
            let left = s(12 + i as i32 * 65);
            PanelButton {
                id,
                label,
                color,
                area: Rect::new(left, s(TUCK + 58), left + s(60), s(TUCK + 80)),
            }
        })
        .collect()
}

fn register_panel_buttons(window: isize) {
    let light = model().light;
    let mut origin = POINT::default();
    // SAFETY: `origin` lives through the call; the window is ours.
    let _ = unsafe { ClientToScreen(hwnd(window), &mut origin) };
    let buttons: Vec<(u32, Rect)> = panel_buttons(light, scale_of(hwnd(window)))
        .iter()
        .map(|b| {
            let a = b.area;
            let (x, y) = (origin.x, origin.y);
            (
                b.id,
                Rect::new(a.left + x, a.top + y, a.right + x, a.bottom + y),
            )
        })
        .collect();
    physical::set_buttons(window, &buttons);
}

fn describe(light: Light) -> (&'static str, COLORREF) {
    match light {
        Light::Idle => ("Ready. No AI is in control.", MUTED),
        Light::Active => ("The AI is working. Esc twice or Stop ends it.", TEAL),
        Light::Paused => ("Paused. You are in control.", AMBER),
        Light::Stopped => ("Stopped. The AI cannot continue.", RED),
    }
}

const fn style(size: i32, color: COLORREF) -> TextStyle {
    TextStyle {
        size,
        color,
        bold: false,
        wrap: false,
        center: false,
    }
}

fn draw_button(canvas: &Canvas, area: &Rect, label: &str, color: COLORREF, size: i32) {
    // A pill, as on a phone.
    canvas.round(area, color, area.bottom - area.top);
    let text = TextStyle {
        bold: true,
        center: true,
        ..style(size, TEXT)
    };
    canvas.text(label, area, text, false);
}

/// The closed panel: a light and one word.
fn paint_pill(canvas: &Canvas, area: &Rect, light: Light, listening: bool, scale: i32) {
    let s = |v: i32| v * scale / 100;
    let (_, color) = describe(light);
    let remote = model().remote;
    let color = if remote && light == Light::Idle {
        AMBER
    } else {
        color
    };
    let word = match light {
        _ if listening => "Listening",
        Light::Idle if remote => "Remote on",
        Light::Idle => "Ready",
        Light::Active => "Working",
        Light::Paused => "Paused",
        Light::Stopped => "Stopped",
    };
    canvas.fill(area, ground());
    let middle = (s(TUCK) + area.bottom) / 2 - s(1);
    let dot = Rect::new(s(13), middle - s(4), s(21), middle + s(4));
    canvas.round(&dot, color, s(8));
    let text = TextStyle {
        bold: true,
        ..style(s(12), TEXT)
    };
    let line = Rect::new(s(28), middle - s(10), area.right - s(8), middle + s(10));
    canvas.text(word, &line, text, false);
}

fn paint_panel(window: HWND, canvas: &Canvas, area: &Rect) {
    let (light, step, open, listening, remote) = {
        let m = model();
        let listening = m.voice.as_ref().is_some_and(|v| v.dictating);
        (m.light, m.step.clone(), m.panel_open, listening, m.remote)
    };
    let scale = scale_of(window);
    if !open {
        paint_pill(canvas, area, light, listening, scale);
        return;
    }
    let s = |v: i32| v * scale / 100;
    let (status, color) = describe(light);
    canvas.fill(area, ground());
    let top = s(TUCK);
    canvas.round(
        &Rect::new(s(14), top + s(9), s(22), top + s(17)),
        color,
        s(8),
    );
    let right = area.right - s(12);
    let step = if listening {
        "Listening. Speak; it is sent when you pause."
    } else if remote && light == Light::Idle {
        "Remote access is on: an AI app can reach this PC over the internet."
    } else if step.is_empty() {
        ""
    } else {
        &step
    };
    // One line: what the AI does, or else the state.
    let (words, look) = if step.is_empty() {
        (status, style(s(12), TEXT))
    } else {
        (step, style(s(12), MUTED))
    };
    let line = Rect::new(s(28), top + s(3), right, top + s(23));
    canvas.text(words, &line, look, false);
    canvas.round(
        &Rect::new(s(12), top + s(27), right, top + s(52)),
        pane(),
        s(25),
    );
    for b in panel_buttons(light, scale) {
        draw_button(canvas, &b.area, b.label, b.color, s(12));
    }
}

// ---- question ----

struct QuestionLayout {
    width: i32,
    height: i32,
    text: Rect,
    deny: Rect,
    allow: Rect,
}

impl QuestionLayout {
    fn new(window: isize, text: &str, scale: i32) -> Self {
        let s = |v: i32| v * scale / 100;
        let width = s(QUESTION_WIDTH);
        // SAFETY: pairs with ReleaseDC below.
        let dc = unsafe { GetDC(Some(hwnd(window))) };
        let room = Rect::new(s(20), s(48), width - s(20), s(49));
        let used = Canvas { dc }.text(text, &room, question_style(scale), true);
        // SAFETY: releases the context obtained above.
        unsafe { ReleaseDC(Some(hwnd(window)), dc) };
        let text = Rect::new(room.left, room.top, room.right, used.bottom);
        let top = text.bottom + s(18);
        let button = |left: i32| Rect::new(left, top, left + s(140), top + s(36));
        Self {
            width,
            height: top + s(36) + s(18),
            text,
            deny: button(width - s(20) - s(140) - s(12) - s(140)),
            allow: button(width - s(20) - s(140)),
        }
    }
}

fn question_style(scale: i32) -> TextStyle {
    TextStyle {
        wrap: true,
        ..style(15 * scale / 100, TEXT)
    }
}

fn paint_question(window: HWND, canvas: &Canvas, area: &Rect) {
    let Some(text) = model().question.clone() else {
        return;
    };
    let scale = scale_of(window);
    let s = |v: i32| v * scale / 100;
    let layout = QuestionLayout::new(window.0 as isize, &text, scale);
    canvas.fill(area, ground());
    canvas.round(&Rect::new(s(20), s(22), s(30), s(32)), AMBER, s(10));
    let title = TextStyle {
        bold: true,
        ..style(s(16), AMBER)
    };
    let heading = format!("{} needs your approval", product::NAME);
    let line = Rect::new(s(38), s(14), area.right - s(20), s(40));
    canvas.text(&heading, &line, title, false);
    canvas.text(&text, &layout.text, question_style(scale), false);
    draw_button(canvas, &layout.deny, "Deny", quiet(), s(14));
    // A step is allowed once. Pairing lasts, and must not look as if it did not.
    let allow = if text.starts_with(dp_core::platform::LASTING_QUESTION) {
        "Allow"
    } else {
        "Allow once"
    };
    draw_button(canvas, &layout.allow, allow, TEAL, s(14));
}

// ---- overlay ----

fn paint_overlay(canvas: &Canvas, area: &Rect) {
    let (light, highlight, shapes) = {
        let m = model();
        (m.light, m.highlight, m.shapes.clone())
    };
    canvas.fill(area, CLEAR);
    let monitors = dpi::monitors().unwrap_or_default();
    let origin = monitors
        .iter()
        .fold(Rect::default(), |all, m| all.union(&m.bounds));
    let point = |p: Point| Point {
        x: p.x - origin.left,
        y: p.y - origin.top,
    };
    let local = |r: &Rect| {
        let a = point(Point {
            x: r.left,
            y: r.top,
        });
        Rect::new(a.x, a.y, a.x + r.width(), a.y + r.height())
    };
    if light == Light::Active {
        for m in &monitors {
            let width = 4 * m.dpi as i32 / 96;
            let mut frame = local(&m.bounds);
            for _ in 0..width {
                canvas.outline(&frame, TEAL, 1, false);
                frame = Rect::new(
                    frame.left + 1,
                    frame.top + 1,
                    frame.right - 1,
                    frame.bottom - 1,
                );
            }
        }
    }
    let grown = |r: &Rect, by: i32| {
        let r = local(r);
        Rect::new(r.left - by, r.top - by, r.right + by, r.bottom + by)
    };
    if let Some(r) = highlight {
        canvas.outline(&grown(&r, 4), AMBER, 3, false);
    }
    for shape in &shapes {
        match shape {
            Shape::Box(r) => canvas.outline(&grown(r, 5), RED, 4, false),
            Shape::Circle(r) => {
                // Large enough for the ellipse to go around the corners.
                let (x, y) = (r.width() / 5 + 8, r.height() / 5 + 8);
                let l = local(r);
                let around = Rect::new(l.left - x, l.top - y, l.right + x, l.bottom + y);
                canvas.outline(&around, RED, 4, true);
            }
            Shape::Arrow { from, to } => canvas.arrow(point(*from), point(*to), RED, 5),
            Shape::Text { at, text } => {
                let at = point(*at);
                let label = TextStyle {
                    bold: true,
                    wrap: true,
                    ..style(18, TEXT)
                };
                let room = Rect::new(at.x + 10, at.y + 6, at.x + 420, at.y + 7);
                let used = canvas.text(text, &room, label, true);
                let back = Rect::new(at.x, at.y, used.right + 10, used.bottom + 6);
                canvas.round(&back, BACKGROUND, 10);
                canvas.text(text, &used, label, false);
            }
        }
    }
}

// ---- tray ----

fn tray(action: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE) {
    let (panel, light) = {
        let m = model();
        (m.windows.panel, m.light)
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd(panel),
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        // SAFETY: resource 1 is our icon; test programs have none and use a
        // standard one. Shared icons are never freed.
        hIcon: unsafe {
            LoadIconW(Some(instance()), PCWSTR(std::ptr::without_provenance(1)))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        }
        .unwrap_or_default(),
        ..Default::default()
    };
    let tip = format!("{}: {}", product::NAME, describe(light).0);
    for (slot, unit) in data.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
        *slot = unit;
    }
    // SAFETY: `data` is complete. Without a taskbar there is no icon, which
    // the TaskbarCreated message repairs later.
    let _ = unsafe { Shell_NotifyIconW(action, &data) };
}

/// A message from the tray icon, which Windows shows as a notification.
fn balloon(title: &str, text: &str) {
    let panel = model().windows.panel;
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd(panel),
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    let fill = |slots: &mut [u16], text: &str| {
        let room = slots.len() - 1;
        for (slot, unit) in slots.iter_mut().take(room).zip(text.encode_utf16()) {
            *slot = unit;
        }
    };
    fill(&mut data.szInfoTitle, title);
    fill(&mut data.szInfo, text);
    // SAFETY: `data` is complete and names our own icon.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn tray_menu(window: HWND) {
    let light = model().light;
    // SAFETY: the menu is created, shown and destroyed here, on the thread
    // that owns the window.
    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let usable = |on: bool| if on { MF_ENABLED } else { MF_GRAYED };
        let waiting = matches!(light, Light::Paused | Light::Stopped);
        for (id, label, state) in [
            (ID_START, w!("Start"), usable(waiting)),
            (ID_PAUSE, w!("Pause"), usable(light != Light::Paused)),
            (ID_STOP, w!("Stop"), usable(light != Light::Stopped)),
        ] {
            let _ = AppendMenuW(menu, MF_STRING | state, id as usize, label);
        }
        // The AI apps found on this computer; a tick marks a connected one.
        if let Ok(apps) = CreatePopupMenu() {
            let mut any = false;
            for (i, app) in ClientApp::ALL.into_iter().enumerate() {
                if !app.installed() {
                    continue;
                }
                any = true;
                let tick = if app.connected() {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                let label = HSTRING::from(app.label());
                let id = (ID_CONNECT as usize) + i;
                let _ = AppendMenuW(apps, MF_STRING | tick, id, &label);
            }
            if !any {
                let _ = AppendMenuW(apps, MF_STRING | MF_GRAYED, 0, w!("No AI app found"));
            }
            // The submenu is destroyed with its parent.
            let _ = AppendMenuW(menu, MF_POPUP, apps.0 as usize, w!("Connect an AI app"));
        }
        for (id, label) in [(ID_SETTINGS, w!("Settings")), (ID_QUIT, w!("Quit"))] {
            let _ = AppendMenuW(menu, MF_STRING, id as usize, label);
        }
        let at = cursor();
        // Without this the menu would not close when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            at.x,
            at.y,
            None,
            window,
            None,
        );
        let _ = DestroyMenu(menu);
        chosen.0 as u32
    };
    // Menus do not say who clicked, so ask the hook.
    if chosen != 0 && physical::recent_input(Duration::from_millis(1000)) {
        pressed(chosen);
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let taskbar_created = *TASKBAR_CREATED
        // SAFETY: registers a well-known name; no other preconditions.
        .get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    let windows = model().windows;
    match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let mut client = windows::Win32::Foundation::RECT::default();
            // SAFETY: standard painting; EndPaint pairs with BeginPaint, and
            // the drawing in between uses only this device context.
            unsafe {
                let dc = BeginPaint(window, &mut paint);
                let _ = GetClientRect(window, &mut client);
                let area = Rect::new(0, 0, client.right, client.bottom);
                let canvas = Canvas { dc };
                match window.0 as isize {
                    w if w == windows.panel => paint_panel(window, &canvas, &area),
                    w if w == windows.question => paint_question(window, &canvas, &area),
                    w if w == windows.overlay => paint_overlay(&canvas, &area),
                    _ => {}
                }
                let _ = EndPaint(window, &paint);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1), // painting covers everything
        WM_SIZE if window.0 as isize == windows.panel => {
            let s = |v: i32| v * scale_of(window) / 100;
            let field = Rect::new(s(24), s(TUCK + 31), s(PANEL_SIZE.0 - 24), s(TUCK + 48));
            // SAFETY: the edit control is a child on this thread, and it
            // takes ownership of the font for the rest of the process.
            unsafe {
                static FONT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
                let font = *FONT.get_or_init(|| {
                    CreateFontW(
                        -s(12),
                        0,
                        0,
                        0,
                        400,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        CLEARTYPE_QUALITY,
                        0,
                        w!("Segoe UI"),
                    )
                    .0 as isize
                });
                let edit = hwnd(windows.edit);
                SendMessageW(edit, WM_SETFONT, Some(WPARAM(font as usize)), None);
                let _ = SetWindowPos(
                    edit,
                    None,
                    field.left,
                    field.top,
                    field.width(),
                    field.height(),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            static BRUSH: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: Windows passes the control's device context; the brush
            // lives as long as the process.
            let brush = unsafe {
                SetTextColor(dc, TEXT);
                SetBkColor(dc, pane());
                *BRUSH.get_or_init(|| CreateSolidBrush(pane()).0 as isize)
            };
            LRESULT(brush)
        }
        WM_CLICKED => {
            for id in physical::take_clicks(window.0 as isize) {
                pressed(id);
            }
            LRESULT(0)
        }
        WM_POINTER => {
            if POINTER_FOLLOWS.load(Ordering::Relaxed) != 0 {
                let at = Point {
                    x: wparam.0 as i32,
                    y: lparam.0 as i32,
                };
                move_pointer(windows.pointer, at, false);
            }
            LRESULT(0)
        }
        WM_REFRESH => {
            refresh();
            let notice = model().notice.take();
            if let Some((title, text)) = notice {
                balloon(&title, &text);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_EXPIRE => {
            // SAFETY: the timer was set on this window by this thread.
            let _ = unsafe { KillTimer(Some(window), TIMER_EXPIRE) };
            refresh();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_VOICE => {
            voice_tick();
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_VOICE => {
            // Only a key the user really pressed may start listening.
            if physical::recent_key(u32::from(VK_V.0)) {
                pressed(ID_VOICE);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let open = {
                let mut m = model();
                m.panel_open = !m.panel_open;
                m.panel_open
            };
            refresh();
            if open {
                // SAFETY: both windows belong to this thread. Windows allows
                // the change because the user pressed our shortcut.
                unsafe {
                    let _ = SetForegroundWindow(window);
                    let _ = SetFocus(Some(hwnd(windows.edit)));
                }
            }
            LRESULT(0)
        }
        WM_TRAY => {
            match lparam.0 as u32 & 0xffff {
                WM_LBUTTONUP => {
                    model().panel_open = true;
                    refresh();
                }
                WM_RBUTTONUP => tray_menu(window),
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE if window.0 as isize == windows.question => LRESULT(3), // MA_NOACTIVATE
        m if m == taskbar_created => {
            tray(NIM_ADD);
            LRESULT(0)
        }
        // SAFETY: passes on exactly what Windows supplied.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
