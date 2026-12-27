//! Our own windows: panel, question, overlay and tray icon.
//!
//! One thread owns every window. Others change the shared `Model` and post a
//! refresh. Window procedures copy what they need out of the model before
//! calling Windows, because many calls re-enter the window procedure.

mod draw;
mod pointer;
mod speech;
mod surface;

use crate::desktop::hwnd;
use crate::physical::{self, WM_CLICKED};
use crate::{dpi, os_error, vk};
use dp_core::connect::ClientApp;
use dp_core::geometry::{Point, Rect};
use dp_core::keys::{Chord, Key};
use dp_core::platform::{Light, Shape, Ui, UserAction};
use dp_core::{Error, Result, product};
use draw::*;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use surface::{Edge, Half, Surface, boxed};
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
const ID_REMOTE: u32 = 13;
/// The bar floats this far below the top edge of the screen.
const BAR_TOP: i32 = 16;
/// The small bar keeps closer to the edge, out of the way of what is there.
const COMPACT_TOP: i32 = 5;
const BAR_HEIGHT: i32 = 56;
/// While nothing goes on, the bar is only this tall.
const COMPACT_HEIGHT: i32 = 30;
/// Room around the bar's picture for its shadow.
const BAR_MARGIN: i32 = 26;
/// A window property that the bar and its field carry. Tests skip them.
pub const PILL_MARK: PCWSTR = w!("DeskPilotPill");
/// The size the user has set, in percent; 0 fits it to the screen.
static SIZE: AtomicI32 = AtomicI32::new(0);
/// The scale at which the question on screen was drawn.
static QUESTION_SCALE: AtomicI32 = AtomicI32::new(100);
/// Redraws the question while its time runs.
const TIMER_COUNT: usize = 3;

/// Never drawn by the overlay itself; Windows makes it transparent.
const CLEAR: COLORREF = rgb(1, 2, 3);
const QUESTION_WIDTH: i32 = 440;
/// Room around the question for its shadow. With it the window is 500 wide.
const QUESTION_MARGIN: i32 = 30;

struct Model {
    light: Light,
    step: String,
    /// Opened by the user, or because the agent was interrupted.
    panel_open: bool,
    highlight: Option<Rect>,
    shapes: Vec<Shape>,
    shapes_expire: Option<Instant>,
    question: Option<String>,
    /// When the question answers itself with no.
    question_until: Option<Instant>,
    answer: Option<bool>,
    windows: Windows,
    actions: Option<Sender<UserAction>>,
    /// Off only when tests look at the windows.
    hide_from_capture: bool,
    /// Set while the user dictates an instruction.
    voice: Option<Voice>,
    /// The bar stays on screen, small, while nothing goes on.
    pill: bool,
    /// The cursor is in the field.
    typing: bool,
    /// Remote access is turned on.
    reachable: bool,
    /// What the user's AI program is doing before it touches the screen.
    busy: Option<String>,
    /// An AI client is connected over the internet.
    remote: bool,
    /// A title and a text to show once as a notification.
    notice: Option<(String, String)>,
}

struct Voice {
    started: Instant,
    /// Listening has begun.
    dictating: bool,
    /// Windows listens for us, and what it hears goes into the field.
    speech: Option<speech::Dictation>,
    /// Windows' own voice typing was opened instead, in its own window.
    popup: bool,
    /// What the field held before the user spoke.
    before: String,
    heard: String,
    changed: Instant,
}

#[derive(Clone, Copy, Default)]
struct Windows {
    panel: isize,
    /// Lies on the bar and holds the edit control.
    field: isize,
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
    question_until: None,
    answer: None,
    windows: Windows {
        panel: 0,
        field: 0,
        edit: 0,
        question: 0,
        overlay: 0,
        pointer: 0,
    },
    actions: None,
    hide_from_capture: true,
    voice: None,
    pill: true,
    typing: false,
    reachable: false,
    busy: None,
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
        size: u32,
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
            SIZE.store(size.min(150) as i32, Ordering::Relaxed);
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
            if light != Light::Active {
                m.highlight = None;
            }
            m.light = light;
        });
    }

    fn busy(&self, what: Option<&str>) {
        self.change(|m| m.busy = what.map(str::to_owned));
    }

    fn step(&self, text: &str) {
        self.change(|m| m.step = text.to_owned());
    }

    fn reachable(&self, on: bool) {
        self.change(|m| m.reachable = on);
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
        let deadline = Instant::now() + timeout;
        self.change(|m| {
            m.question = Some(question.to_owned());
            m.question_until = Some(deadline);
            m.answer = None;
        });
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
            m.question_until = None;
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
        // The bar and the question are pictures with their own outline.
        let panel = create(WS_EX_LAYERED)?;
        let question = create(WS_EX_LAYERED | WS_EX_NOACTIVATE)?;
        let field = create(WINDOW_EX_STYLE(0))?;
        for window in [panel, field] {
            let mark = windows::Win32::Foundation::HANDLE(std::ptr::dangling_mut());
            let _ = SetPropW(window, PILL_MARK, Some(mark));
        }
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
            Some(field),
            None,
            Some(instance()),
            None,
        )
        .map_err(os_error("CreateWindowExW"))?;
        // Shown while the field is empty. Windows ignores it where the
        // program runs without the current look of its controls.
        const EM_SETCUEBANNER: u32 = 0x1501;
        let hint = HSTRING::from(format!("Tell {} what to do", product::NAME));
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(hint.as_ptr() as isize)),
        );
        let hidden = model().hide_from_capture;
        if hidden {
            for window in [panel, field, question, overlay, pointer] {
                SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE)
                    .map_err(os_error("SetWindowDisplayAffinity"))?;
            }
        }
        model().windows = Windows {
            panel: panel.0 as isize,
            field: field.0 as isize,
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
        let leave = message.message == WM_KEYDOWN
            && message.wParam.0 == usize::from(VK_ESCAPE.0)
            && message.hwnd == hwnd(edit);
        if leave {
            if physical::recent_key(u32::from(VK_ESCAPE.0)) {
                pressed(ID_HIDE);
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
                {
                    // The bar goes on to show what the AI does with it.
                    let mut m = model();
                    m.panel_open = false;
                    m.typing = false;
                }
                refresh();
                send(UserAction::Instruct(text));
            }
        }
        ID_PAUSE => send(UserAction::Pause),
        ID_RESUME => send(UserAction::Resume),
        ID_STOP => send(UserAction::Stop),
        ID_START => send(UserAction::Start),
        ID_SETTINGS => send(UserAction::Settings),
        ID_REMOTE => send(UserAction::Remote),
        ID_QUIT => send(UserAction::Quit),
        id if id >= ID_CONNECT => {
            if let Some(app) = ClientApp::ALL.get((id - ID_CONNECT) as usize) {
                send(UserAction::Connect(*app));
            }
        }
        ID_HIDE => {
            {
                let mut m = model();
                m.panel_open = false;
                m.typing = false;
            }
            refresh();
        }
        ID_OPEN => open_field(),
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

/// Opens or closes Windows' own voice typing, which is Win+H. It shows a
/// window of its own, so it is used only where Windows cannot listen for us.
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
    // Read before the model is taken: reading takes it too.
    let before = edit_text();
    let windows = {
        let mut m = model();
        m.panel_open = true;
        m.typing = true;
        m.voice = Some(Voice {
            started: Instant::now(),
            dictating: false,
            speech: None,
            popup: false,
            before,
            heard: String::new(),
            changed: Instant::now(),
        });
        m.windows
    };
    refresh();
    // SAFETY: the windows belong to this thread. Windows allows the change
    // because the user pressed our shortcut or clicked our panel.
    unsafe {
        let _ = SetForegroundWindow(hwnd(windows.field));
        let _ = SetFocus(Some(hwnd(windows.edit)));
        SetTimer(Some(hwnd(windows.panel)), TIMER_VOICE, 250, None);
    }
}

fn stop_voice() {
    let (panel, popup) = {
        let mut m = model();
        (m.windows.panel, m.voice.take().is_some_and(|v| v.popup))
    };
    // SAFETY: the timer was set on this window by this thread.
    let _ = unsafe { KillTimer(Some(hwnd(panel)), TIMER_VOICE) };
    if popup {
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
            voice.speech = Some(speech::Dictation::start());
            drop(m);
            refresh();
        }
        return;
    }
    if let Some(speech) = &voice.speech {
        match speech.status() {
            speech::Status::Starting => {
                voice.started = Instant::now();
                return;
            }
            speech::Status::Failed if !text.is_empty() && text != voice.before => {
                // It ended by itself after something was said: send that.
                voice.changed = Instant::now() - VOICE_QUIET;
            }
            status @ (speech::Status::Failed | speech::Status::NotAllowed) => {
                voice.speech = None;
                voice.popup = true;
                voice.started = Instant::now();
                // Said once: with the setting on, no extra window opens.
                static TOLD: AtomicBool = AtomicBool::new(false);
                let tell =
                    status == speech::Status::NotAllowed && !TOLD.swap(true, Ordering::Relaxed);
                if tell {
                    m.notice = Some((
                        "Voice inside the bar is turned off in Windows".into(),
                        "Turn on Settings > Privacy & security > Speech > Online speech \
                         recognition, and what you say appears in the bar without the \
                         extra window."
                            .into(),
                    ));
                }
                let panel = m.windows.panel;
                drop(m);
                toggle_dictation();
                if tell {
                    // SAFETY: a plain notification to our own window.
                    let _ = unsafe {
                        PostMessageW(Some(hwnd(panel)), WM_REFRESH, WPARAM(0), LPARAM(0))
                    };
                }
                return;
            }
            speech::Status::Listening => {
                let said = speech.text();
                let whole = match (voice.before.as_str(), said.as_str()) {
                    (before, "") => before.to_owned(),
                    ("", said) => said.to_owned(),
                    (before, said) => format!("{before} {said}"),
                };
                if whole != text {
                    let edit = m.windows.edit;
                    drop(m);
                    let wide = HSTRING::from(whole.as_str());
                    const EM_SETSEL: u32 = 0x00B1;
                    let end = whole.encode_utf16().count();
                    // SAFETY: the edit control lives on this thread, and
                    // `wide` lives through the call.
                    unsafe {
                        let _ = SetWindowTextW(hwnd(edit), &wide);
                        SendMessageW(
                            hwnd(edit),
                            EM_SETSEL,
                            Some(WPARAM(end)),
                            Some(LPARAM(end as isize)),
                        );
                    }
                    refresh();
                    return;
                }
            }
        }
    }
    let nothing = text.is_empty() || (voice.speech.is_some() && text == voice.before);
    if text != voice.heard {
        voice.heard = text;
        voice.changed = Instant::now();
        return;
    }
    let said = !nothing && voice.changed.elapsed() >= VOICE_QUIET;
    let silent = nothing && voice.started.elapsed() >= VOICE_GIVE_UP;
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
            let dots = m.dpi as i32 * 100 / 96;
            let size = match SIZE.load(Ordering::Relaxed) {
                0 => fitting(m.bounds.height() * 100 / dots.max(1)),
                size => size.max(50),
            };
            (m.bounds, dots * size / 100)
        })
}

/// The size, in percent, that suits a screen of this height: the full size
/// only where there is room for it.
fn fitting(height: i32) -> i32 {
    (height * 100 / 1350).clamp(70, 100)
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
    let (windows, question, overlay_needed, expire, active) = {
        let mut m = model();
        if m.shapes_expire.is_some_and(|at| at <= Instant::now()) {
            m.shapes.clear();
            m.shapes_expire = None;
        }
        let overlay = m.light == Light::Active || m.highlight.is_some() || !m.shapes.is_empty();
        let question = m.question.clone().zip(m.question_until);
        let active = m.light == Light::Active;
        (m.windows, question, overlay, m.shapes_expire, active)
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

    let bar = Bar::new(scale);
    let mut below = monitor.top + bar.as_ref().map_or(BAR_TOP, Bar::top) * scale / 100;
    match &bar {
        Some(bar) => {
            show_bar(&windows, bar, &monitor);
            below += bar.size.1;
        }
        None => {
            physical::set_buttons(windows.panel, &[]);
            place(windows.panel, Rect::default(), false);
            place(windows.field, Rect::default(), false);
        }
    }

    if let Some((text, until)) = question {
        // Where it first appeared it stays, also when the mouse goes to
        // another screen.
        let (at, scale) = if is_visible(windows.question) {
            let mut now = RECT::default();
            // SAFETY: `now` lives through the call; the window is ours.
            let _ = unsafe { GetWindowRect(hwnd(windows.question), &mut now) };
            let scale = QUESTION_SCALE.load(Ordering::Relaxed);
            let margin = QUESTION_MARGIN * scale / 100;
            (
                Point {
                    x: now.left + margin,
                    y: now.top + margin,
                },
                scale,
            )
        } else {
            let width = QUESTION_WIDTH * scale / 100;
            (
                Point {
                    x: monitor.left + (monitor.width() - width) / 2,
                    y: below + 14 * scale / 100,
                },
                scale,
            )
        };
        QUESTION_SCALE.store(scale, Ordering::Relaxed);
        show_question(&windows, &text, until, at, scale);
        // SAFETY: the window belongs to this thread.
        unsafe { SetTimer(Some(hwnd(windows.panel)), TIMER_COUNT, 500, None) };
    } else {
        // SAFETY: stops a timer of this window, set or not.
        let _ = unsafe { KillTimer(Some(hwnd(windows.panel)), TIMER_COUNT) };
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

fn describe(light: Light) -> (&'static str, COLORREF) {
    match light {
        Light::Idle => ("Ready. No AI is in control.", IDLE),
        Light::Active => ("The AI is working. Esc twice or Stop ends it.", SKY),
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

fn shifted(r: &Rect, x: i32, y: i32) -> Rect {
    Rect::new(r.left + x, r.top + y, r.right + x, r.bottom + y)
}

// ---- bar ----

/// What the bar is at the moment.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    /// Nothing is going on: a dot and a word.
    Compact,
    /// The AI works, or was paused or stopped: what it does, and the buttons
    /// for that.
    Status,
    /// The user writes or speaks to the AI.
    Compose,
}

#[derive(Clone, Copy)]
enum Part {
    /// Nothing to see; a click opens the field.
    Area,
    Speak,
    Stop,
    Hide,
    Chip(&'static str),
}

/// The bar laid out, in pixels from its own corner.
struct Bar {
    view: View,
    light: Light,
    listening: bool,
    remote: bool,
    words: String,
    size: (i32, i32),
    text: Rect,
    /// Where the bars of the voice level start, and how tall each is.
    wave: Option<(i32, &'static [i32])>,
    parts: Vec<(u32, Part, Rect)>,
    /// The field is on screen and covers the text.
    field: bool,
    scale: i32,
}

impl Bar {
    /// `None` when nothing is to be shown.
    fn new(scale: i32) -> Option<Self> {
        let (light, step, open, speaking, listening, remote, pill, typing, edit, busy) = {
            let m = model();
            let listening = m.voice.as_ref().is_some_and(|v| v.dictating);
            (
                m.light,
                m.step.clone(),
                m.panel_open,
                m.voice.is_some(),
                listening,
                m.remote,
                m.pill,
                m.typing,
                m.windows.edit,
                m.busy.clone(),
            )
        };
        // Before and between its steps the AI program is at work too.
        let (light, step) = match busy {
            Some(what) if matches!(light, Light::Idle | Light::Stopped) => (Light::Active, what),
            _ => (light, step),
        };
        let view = match light {
            _ if open => View::Compose,
            Light::Idle if pill => View::Compact,
            Light::Idle => return None,
            _ => View::Status,
        };
        let s = |v: i32| v * scale / 100;
        let stoppable = matches!(light, Light::Active | Light::Paused);
        let mut bar = Self {
            view,
            light,
            listening,
            remote,
            words: String::new(),
            size: (s(400), s(BAR_HEIGHT)),
            text: Rect::default(),
            wave: None,
            parts: Vec::new(),
            field: false,
            scale,
        };
        // Buttons are set from the right edge towards the text.
        if view == View::Status && light == Light::Paused {
            bar.size.0 = s(440);
        }
        let mut right = bar.size.0 - s(9);
        let button = |bar: &mut Self, right: &mut i32, id, part, width: i32, height: i32| {
            let top = (bar.size.1 - s(height)) / 2;
            let area = Rect::new(*right - s(width), top, *right, top + s(height));
            bar.parts.push((id, part, area));
            *right -= s(width) + s(8);
        };
        match view {
            View::Compact => {
                bar.words = if remote { "Remote on" } else { "Ready" }.into();
                bar.size = (s(if remote { 122 } else { 96 }), s(COMPACT_HEIGHT));
                bar.text = Rect::new(s(31), 0, bar.size.0 - s(8), bar.size.1);
                let whole = Rect::new(0, 0, bar.size.0, bar.size.1);
                bar.parts.push((ID_OPEN, Part::Area, whole));
            }
            View::Status => {
                if stoppable {
                    button(&mut bar, &mut right, ID_STOP, Part::Stop, 38, 38);
                }
                match light {
                    Light::Paused => {
                        button(
                            &mut bar,
                            &mut right,
                            ID_RESUME,
                            Part::Chip("Resume"),
                            92,
                            38,
                        );
                    }
                    Light::Stopped => {
                        let chip = Part::Chip("Allow again");
                        button(&mut bar, &mut right, ID_START, chip, 124, 38);
                    }
                    _ => {
                        right -= s(4) + s(27);
                        bar.wave = Some((right, &[6, 13, 18, 11, 6]));
                        right -= s(4);
                    }
                }
                bar.words = match light {
                    Light::Paused => "Paused. You are in control.".into(),
                    Light::Stopped => "Stopped".into(),
                    _ if step.is_empty() => "Working".into(),
                    _ => step,
                };
                let left = if light == Light::Active { s(22) } else { s(40) };
                bar.text = Rect::new(left, 0, right - s(4), bar.size.1);
                bar.parts.push((ID_OPEN, Part::Area, bar.text));
            }
            View::Compose => {
                if stoppable {
                    button(&mut bar, &mut right, ID_STOP, Part::Stop, 38, 38);
                }
                button(&mut bar, &mut right, ID_VOICE, Part::Speak, 38, 38);
                button(&mut bar, &mut right, ID_HIDE, Part::Hide, 28, 28);
                if listening {
                    right -= s(39);
                    bar.wave = Some((right, &[8, 16, 22, 14, 20, 10, 6]));
                    right -= s(8);
                }
                bar.words = if speaking {
                    "Listening…".into()
                } else {
                    format!("Tell {} what to do", product::NAME)
                };
                bar.text = Rect::new(s(22), s(16), right - s(4), s(40));
                // SAFETY: the edit control lives on this thread.
                let written = unsafe { GetWindowTextLengthW(hwnd(edit)) } > 0;
                bar.field = typing || written;
                if !bar.field {
                    let area = Rect::new(bar.text.left, 0, bar.text.right, bar.size.1);
                    bar.parts.push((ID_OPEN, Part::Area, area));
                }
            }
        }
        Some(bar)
    }
}

impl Bar {
    /// How far below the top edge of the screen it floats, at 100 %.
    fn top(&self) -> i32 {
        if self.view == View::Compact {
            COMPACT_TOP
        } else {
            BAR_TOP
        }
    }
}

/// Draws the bar and puts it, its buttons and its field in place.
fn show_bar(windows: &Windows, bar: &Bar, monitor: &Rect) {
    let k = f64::from(bar.scale) / 100.0;
    let s = |v: i32| v * bar.scale / 100;
    let margin = s(BAR_MARGIN);
    let (w, h) = bar.size;
    let Some(mut surface) = Surface::new(w + 2 * margin, h + 2 * margin) else {
        return;
    };
    let inner = |r: &Rect| shifted(r, margin, margin);
    let shape = inner(&Rect::new(0, 0, w, h));
    let dark = bar.view == View::Status;
    if dark {
        surface.fill_down(&shape, rgb(52, 55, 63), rgb(14, 15, 19));
    } else {
        // Flat where the field lies, so the field cannot be told from it.
        let sheen = Rect::new(shape.left, shape.top, shape.right, shape.top + s(13));
        surface.fill_down(&sheen, rgb(248, 252, 255), FIELD);
    }
    let ink = if dark { TEXT } else { INK };
    let middle = f64::from(shape.top + shape.bottom) / 2.0;
    for (_, part, area) in &bar.parts {
        let a = boxed(&inner(area));
        let (x, y) = (f64::midpoint(a.0, a.2), f64::midpoint(a.1, a.3));
        match part {
            Part::Area => {}
            Part::Chip(_) => surface.round(a, 99.0 * k, TEXT, 1.0),
            Part::Stop => {
                surface.round(a, 99.0 * k, ink, 1.0);
                let half = 6.0 * k;
                let square = (x - half, y - half, x + half, y + half);
                surface.round(square, 3.0 * k, if dark { INK } else { TEXT }, 1.0);
            }
            Part::Hide => {
                surface.round(a, 99.0 * k, TEXT, 0.6);
                let tip = (x, y - 2.5 * k);
                surface.line((x - 4.5 * k, y + 2.0 * k), tip, 1.7 * k, INK, 1.0);
                surface.line(tip, (x + 4.5 * k, y + 2.0 * k), 1.7 * k, INK, 1.0);
            }
            Part::Speak => {
                let (disc, glyph) = if bar.listening {
                    (SKY, TEXT)
                } else {
                    (TEXT, INK)
                };
                surface.round(a, 99.0 * k, disc, if bar.listening { 1.0 } else { 0.6 });
                // A microphone in outline: head, cradle and stem.
                let w = 1.6 * k;
                let (top, low) = (y - 5.2 * k, y - 0.6 * k);
                surface.ring((x, top), 3.1 * k, w, glyph, Half::Upper);
                surface.ring((x, low), 3.1 * k, w, glyph, Half::Lower);
                surface.line((x - 3.1 * k, top), (x - 3.1 * k, low), w, glyph, 1.0);
                surface.line((x + 3.1 * k, top), (x + 3.1 * k, low), w, glyph, 1.0);
                surface.ring((x, y - 0.2 * k), 6.3 * k, w, glyph, Half::Lower);
                surface.line((x, y + 6.3 * k), (x, y + 8.8 * k), w, glyph, 1.0);
            }
        }
    }
    if let Some((left, heights)) = bar.wave {
        for (i, tall) in heights.iter().enumerate() {
            let x = f64::from(margin + left) + (i as f64 * 6.0 + 1.5) * k;
            let half = (f64::from(*tall) / 2.0 - 1.5) * k;
            let opacity = if dark { 0.75 } else { 1.0 };
            surface.line(
                (x, middle - half),
                (x, middle + half),
                3.0 * k,
                ink,
                opacity,
            );
        }
    }
    let dot = match (bar.view, bar.light) {
        (View::Compact, _) if bar.remote => Some((18, AMBER)),
        (View::Compact, light) => Some((18, describe(light).1)),
        (View::Status, light @ (Light::Paused | Light::Stopped)) => Some((24, describe(light).1)),
        _ => None,
    };
    if let Some((x, color)) = dot {
        let at = (f64::from(margin + s(x)), middle);
        surface.line(at, at, 17.0 * k, color, 0.22);
        surface.line(at, at, 9.0 * k, color, 1.0);
    }
    let canvas = surface.canvas();
    let look = match bar.view {
        View::Compact => TextStyle {
            bold: true,
            ..style(s(12), INK)
        },
        View::Status => TextStyle {
            bold: true,
            ..style(s(16), TEXT)
        },
        View::Compose => style(s(16), rgb(104, 118, 136)),
    };
    if !bar.field {
        canvas.text(&bar.words, &inner(&bar.text), look, false);
    }
    for (_, part, area) in &bar.parts {
        if let Part::Chip(label) = part {
            let text = TextStyle {
                bold: true,
                center: true,
                ..style(s(14), INK)
            };
            canvas.text(label, &inner(area), text, false);
        }
    }
    let left = monitor.left + (monitor.width() - w) / 2;
    let top = monitor.top + s(bar.top());
    let edge = Edge {
        radius: f64::from(h) / 2.0,
        rim: if dark { 0.2 } else { 0.95 },
        shadow: if dark { rgb(0, 0, 0) } else { rgb(11, 74, 143) },
        shadow_opacity: if dark { 0.38 } else { 0.26 },
        reach: 18.0 * k,
        drop: 6.0 * k,
    };
    let corner = Point {
        x: left - margin,
        y: top - margin,
    };
    surface.show(windows.panel, corner, boxed(&shape), &edge);
    let buttons: Vec<(u32, Rect)> = bar
        .parts
        .iter()
        .map(|(id, _, area)| (*id, shifted(area, left, top)))
        .collect();
    physical::set_buttons(windows.panel, &buttons);
    // After the bar, so that it lies on top of it.
    place(windows.field, shifted(&bar.text, left, top), bar.field);
}

/// Shows the field for writing to the AI, with the cursor in it. Called only
/// for a key or click that the user really made.
fn open_field() {
    let windows = {
        let mut m = model();
        m.panel_open = true;
        m.typing = true;
        m.windows
    };
    refresh();
    // SAFETY: the windows belong to this thread. Windows allows the change
    // because the user pressed our shortcut or clicked our bar.
    unsafe {
        let _ = SetForegroundWindow(hwnd(windows.field));
        let _ = SetFocus(Some(hwnd(windows.edit)));
    }
}

// ---- question ----

/// The question laid out, in pixels from the corner of its card.
struct QuestionLayout {
    width: i32,
    height: i32,
    pane: Rect,
    text: Rect,
    deny: Rect,
    allow: Rect,
    note: Rect,
}

impl QuestionLayout {
    fn new(window: isize, text: &str, scale: i32) -> Self {
        let s = |v: i32| v * scale / 100;
        let width = s(QUESTION_WIDTH);
        // SAFETY: pairs with ReleaseDC below.
        let dc = unsafe { GetDC(Some(hwnd(window))) };
        let room = Rect::new(s(38), s(96), width - s(38), s(97));
        let used = Canvas { dc }.text(text, &room, question_style(scale), true);
        // SAFETY: releases the context obtained above.
        unsafe { ReleaseDC(Some(hwnd(window)), dc) };
        let text = Rect::new(room.left, room.top, room.right, used.bottom);
        let pane = Rect::new(s(22), s(82), width - s(22), text.bottom + s(14));
        let top = pane.bottom + s(16);
        let half = (pane.width() - s(10)) / 2;
        let bottom = top + s(46);
        Self {
            width,
            height: bottom + s(50),
            pane,
            text,
            deny: Rect::new(pane.left, top, pane.left + half, bottom),
            allow: Rect::new(pane.right - half, top, pane.right, bottom),
            note: Rect::new(pane.left, bottom + s(14), pane.right, bottom + s(32)),
        }
    }
}

fn question_style(scale: i32) -> TextStyle {
    TextStyle {
        wrap: true,
        ..style(14 * scale / 100, rgb(222, 226, 234))
    }
}

/// Draws the question as a card with its corner at `at`, and makes its two
/// buttons known.
fn show_question(windows: &Windows, text: &str, until: Instant, at: Point, scale: i32) {
    let k = f64::from(scale) / 100.0;
    let s = |v: i32| v * scale / 100;
    let margin = s(QUESTION_MARGIN);
    let layout = QuestionLayout::new(windows.question, text, scale);
    let size = (layout.width + 2 * margin, layout.height + 2 * margin);
    let Some(mut surface) = Surface::new(size.0, size.1) else {
        return;
    };
    let inner = |r: &Rect| shifted(r, margin, margin);
    let shape = inner(&Rect::new(0, 0, layout.width, layout.height));
    surface.fill_down(&shape, rgb(50, 53, 61), rgb(14, 15, 19));
    let badge = (f64::from(margin + s(44)), f64::from(margin + s(44)));
    let (x, y) = badge;
    let by = |dx: f64, dy: f64| (x + dx * k, y + dy * k);
    let w = 1.8 * k;
    if text.starts_with(dp_core::platform::LASTING_QUESTION) {
        // Two links of a chain: something is being connected.
        let glyph = rgb(143, 208, 255);
        surface.line(badge, badge, 44.0 * k, SKY, 0.22);
        for (from, to) in [
            (by(-6.0, 6.0), by(-1.5, 1.5)),
            (by(1.5, -1.5), by(6.0, -6.0)),
        ] {
            surface.line(from, to, 8.0 * k, glyph, 1.0);
            surface.line(from, to, 4.4 * k, rgb(40, 62, 92), 1.0);
        }
        surface.line(by(-2.6, 2.6), by(2.6, -2.6), w, glyph, 1.0);
    } else if text.contains("deletes or discards") {
        // A bin.
        surface.line(badge, badge, 44.0 * k, RED, 0.22);
        surface.line(by(-7.0, -5.0), by(7.0, -5.0), w, RED, 1.0);
        surface.line(by(-2.4, -8.0), by(2.4, -8.0), w, RED, 1.0);
        surface.line(by(-5.2, -5.0), by(-4.2, 8.0), w, RED, 1.0);
        surface.line(by(5.2, -5.0), by(4.2, 8.0), w, RED, 1.0);
        surface.line(by(-4.2, 8.0), by(4.2, 8.0), w, RED, 1.0);
        surface.line(by(-1.8, -1.2), by(-1.8, 4.4), w, RED, 1.0);
        surface.line(by(1.8, -1.2), by(1.8, 4.4), w, RED, 1.0);
    } else {
        surface.line(badge, badge, 44.0 * k, AMBER, 0.2);
        surface.line(by(0.0, -8.5), by(0.0, 2.0), 3.2 * k, AMBER, 1.0);
        surface.line(by(0.0, 8.5), by(0.0, 8.5), 3.6 * k, AMBER, 1.0);
    }
    let clock = Rect::new(layout.width - s(60), s(25), layout.width - s(22), s(63));
    let ring = boxed(&inner(&clock));
    let ring_middle = (f64::midpoint(ring.0, ring.2), f64::midpoint(ring.1, ring.3));
    surface.ring(ring_middle, 17.5 * k, 2.5 * k, AMBER, Half::Whole);
    surface.round(boxed(&inner(&layout.pane)), 18.0 * k, TEXT, 0.07);
    surface.round(boxed(&inner(&layout.deny)), 99.0 * k, TEXT, 0.12);
    surface.round(boxed(&inner(&layout.allow)), 99.0 * k, TEXT, 1.0);

    let canvas = surface.canvas();
    let bold = |size: i32, color| TextStyle {
        bold: true,
        ..style(s(size), color)
    };
    let centered = |look: TextStyle| TextStyle {
        center: true,
        ..look
    };
    let heading = format!("{} needs your approval", product::NAME);
    let line = Rect::new(s(80), s(22), clock.left - s(10), s(46));
    canvas.text(&heading, &inner(&line), bold(17, TEXT), false);
    let under = Rect::new(s(80), s(46), clock.left - s(10), s(66));
    let wait = "Nothing happens until you answer.";
    canvas.text(wait, &inner(&under), style(s(13), MUTED), false);
    let left = until.saturating_duration_since(Instant::now());
    let seconds = left.as_millis().div_ceil(1000).to_string();
    canvas.text(&seconds, &inner(&clock), centered(bold(13, TEXT)), false);
    canvas.text(text, &inner(&layout.text), question_style(scale), false);
    canvas.text(
        "Deny",
        &inner(&layout.deny),
        centered(bold(14, TEXT)),
        false,
    );
    // A step is allowed once. Pairing lasts, and must not look as if it did not.
    let allow = if text.starts_with(dp_core::platform::LASTING_QUESTION) {
        "Allow"
    } else {
        "Allow once"
    };
    canvas.text(allow, &inner(&layout.allow), centered(bold(14, INK)), false);
    let note = "No answer means Deny. The AI cannot press these.";
    canvas.text(
        note,
        &inner(&layout.note),
        centered(style(s(12), MUTED)),
        false,
    );

    let edge = Edge {
        radius: 30.0 * k,
        rim: 0.18,
        shadow: rgb(0, 0, 0),
        shadow_opacity: 0.42,
        reach: 20.0 * k,
        drop: 8.0 * k,
    };
    let corner = Point {
        x: at.x - margin,
        y: at.y - margin,
    };
    surface.show(windows.question, corner, boxed(&shape), &edge);
    physical::set_buttons(
        windows.question,
        &[
            (ID_DENY, shifted(&layout.deny, at.x, at.y)),
            (ID_ALLOW, shifted(&layout.allow, at.x, at.y)),
        ],
    );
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
                canvas.outline(&frame, SKY, 1, false);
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
            Shape::Box(r) => canvas.outline(&grown(r, 5), SKY, 4, false),
            Shape::Circle(r) => {
                // Large enough for the ellipse to go around the corners.
                let (x, y) = (r.width() / 5 + 8, r.height() / 5 + 8);
                let l = local(r);
                let around = Rect::new(l.left - x, l.top - y, l.right + x, l.bottom + y);
                canvas.outline(&around, SKY, 4, true);
            }
            Shape::Arrow { from, to } => canvas.arrow(point(*from), point(*to), SKY, 5),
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
                canvas.round(&back, SKY, (back.bottom - back.top).min(28));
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
    let (light, reachable) = {
        let m = model();
        (m.light, m.reachable)
    };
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
        let tick = if reachable { MF_CHECKED } else { MF_UNCHECKED };
        let label = w!("Use from Claude chat (remote access)");
        let _ = AppendMenuW(menu, MF_STRING | tick, ID_REMOTE as usize, label);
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
                    w if w == windows.field => canvas.fill(&area, FIELD),
                    w if w == windows.overlay => paint_overlay(&canvas, &area),
                    _ => {}
                }
                let _ = EndPaint(window, &paint);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1), // painting covers everything
        WM_SIZE if window.0 as isize == windows.field => {
            let scale = current_monitor().1;
            let mut client = RECT::default();
            // SAFETY: the edit control is a child on this thread, and it
            // takes ownership of the font for the rest of the process.
            unsafe {
                static FONT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
                let font = *FONT.get_or_init(|| {
                    CreateFontW(
                        -16 * scale / 100,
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
                let _ = GetClientRect(window, &mut client);
                let _ = SetWindowPos(
                    edit,
                    None,
                    0,
                    0,
                    client.right,
                    client.bottom,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        // The cursor left the field: an empty one gives way to the hint.
        WM_COMMAND
            if window.0 as isize == windows.field && (wparam.0 >> 16) as u32 == EN_KILLFOCUS =>
        {
            model().typing = false;
            // SAFETY: a plain notification to our own window.
            let _ = unsafe {
                PostMessageW(Some(hwnd(windows.panel)), WM_REFRESH, WPARAM(0), LPARAM(0))
            };
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            static BRUSH: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: Windows passes the control's device context; the brush
            // lives as long as the process.
            let brush = unsafe {
                SetTextColor(dc, INK);
                SetBkColor(dc, FIELD);
                *BRUSH.get_or_init(|| CreateSolidBrush(FIELD).0 as isize)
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
        WM_TIMER if wparam.0 == TIMER_COUNT => {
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
            if model().panel_open {
                pressed(ID_HIDE);
            } else {
                open_field();
            }
            LRESULT(0)
        }
        WM_TRAY => {
            match lparam.0 as u32 & 0xffff {
                WM_LBUTTONUP => open_field(),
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
