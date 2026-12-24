//! Carries out the steps of `act`, and the smaller tools that touch the PC.

use crate::control::{Control, Grant, Session};
use crate::guard::Guard;
use crate::observe::{Observer, ToolError, invalid};
use crate::risk::{self, Action, Place};
use crate::states::State;
use dp_core::geometry::{Point, Rect};
use dp_core::keys::{Chord, Key};
use dp_core::platform::{Element, Input, InputDriver, MouseButton, Shape, Ui, Window, WindowId};
use dp_core::protocol::SessionState;
use dp_core::tools::{
    ActParams, AnnotateParams, ClipboardAction, ClipboardParams, Do, MarkKind, ObserveMode, Step,
    ToolReply, Until,
};
use std::fmt::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::info;

const MAX_STEPS: usize = 40;
const MAX_TEXT: usize = 20_000;
/// How long a target given by role and name may take to appear.
const FIND: Duration = Duration::from_millis(3000);
const FIND_OPTIONAL: Duration = Duration::from_millis(700);
const WAIT_DEFAULT: Duration = Duration::from_millis(5000);
const WAIT_MAX: Duration = Duration::from_millis(30_000);
const NEW_WINDOW: Duration = Duration::from_millis(8000);
const POLL: Duration = Duration::from_millis(100);

pub struct Hands {
    pub observer: Observer,
    pub control: Arc<Control>,
    pub guard: Arc<Guard>,
    pub input: Arc<dyn InputDriver>,
    pub ui: Arc<dyn Ui>,
    /// Where the agent's own pointer was last shown.
    pub pointer: Mutex<Option<Point>>,
    /// The window the agent is working in, which need not be the one the
    /// user has in front.
    pub stage: Mutex<Option<WindowId>>,
    /// Fails if the user could not take over right now.
    pub takeover_works: Box<dyn Fn() -> dp_core::Result<()> + Send + Sync>,
}

enum Outcome {
    Done,
    /// The optional target was not there.
    Skipped,
}

type StepResult = Result<Outcome, String>;

enum Found {
    /// The step names no target.
    NotAsked,
    Missing,
    Element(Element),
    Spot(Point),
}

/// A target resolved to a point on the screen.
struct Aim {
    point: Point,
    target: Option<risk::Target>,
    area: Rect,
    /// The window the target belongs to.
    window: Window,
    element: Option<u64>,
    /// Why the real mouse could not reach the target.
    covered: Option<String>,
}

impl Aim {
    fn reachable(&self) -> Result<(), String> {
        self.covered.clone().map_or(Ok(()), Err)
    }
}

fn has_target(step: &Step) -> bool {
    step.id.is_some() || step.role.is_some() || step.name.is_some() || step.x.is_some()
}

fn short(text: &str, limit: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(limit)
        .collect();
    if text.chars().count() > limit {
        format!("{clean}…")
    } else {
        clean
    }
}

/// Finds the element a role and name describe: an exact name first, then one
/// that starts with it, then one that contains it. Enabled ones win.
pub fn select<'a>(
    elements: &'a [Element],
    role: Option<&str>,
    name: Option<&str>,
) -> Option<&'a Element> {
    let wanted = name.map(|n| n.trim().to_lowercase());
    let rank = |e: &Element| {
        let Some(wanted) = &wanted else {
            return Some(0);
        };
        let name = e.name.trim().to_lowercase();
        if name == *wanted {
            Some(0)
        } else if name.starts_with(wanted) {
            Some(1)
        } else {
            name.contains(wanted).then_some(2)
        }
    };
    elements
        .iter()
        .filter(|e| role.is_none_or(|r| r.eq_ignore_ascii_case(e.role)) && !e.bounds.is_empty())
        .filter_map(|e| rank(e).map(|r| ((r, e.disabled), e)))
        .min_by_key(|(key, _)| *key)
        .map(|(_, e)| e)
}

/// Checks everything that can be checked without touching the PC, so that a
/// typing mistake does not stop a batch halfway.
pub fn validate(params: &ActParams) -> Result<(), String> {
    if params.steps.is_empty() || params.steps.len() > MAX_STEPS {
        return Err(format!("Give 1 to {MAX_STEPS} steps."));
    }
    for (i, step) in params.steps.iter().enumerate() {
        check_step(step).map_err(|e| format!("Step {} ({}): {e}", i + 1, step.action.name()))?;
    }
    Ok(())
}

fn check_step(step: &Step) -> Result<(), String> {
    let need = |present: bool, what: &str| {
        if present {
            Ok(())
        } else {
            Err(format!("needs {what}"))
        }
    };
    if step.x.is_some() != step.y.is_some() {
        return Err("needs both x and y".into());
    }
    if step.text.as_ref().is_some_and(|t| t.len() > MAX_TEXT) {
        return Err(format!("text is limited to {MAX_TEXT} bytes"));
    }
    match step.action {
        Do::Click | Do::DoubleClick | Do::RightClick | Do::Hover => {
            need(has_target(step), "a target: id, role/name, or x and y")
        }
        Do::Drag => {
            need(has_target(step), "a start: id, role/name, or x and y")?;
            need(step.to.is_some(), "`to`")
        }
        Do::Scroll => Ok(()),
        Do::Type => need(step.text.is_some(), "`text`"),
        Do::SetValue => {
            need(step.text.is_some(), "`text`")?;
            need(
                step.id.is_some() || step.role.is_some() || step.name.is_some(),
                "an element",
            )
        }
        Do::Keys => Chord::parse_sequence(step.keys.as_deref().unwrap_or_default()).map(drop),
        Do::FocusWindow => need(step.window.is_some(), "`window`"),
        Do::OpenApp => need(step.app.is_some(), "`app`"),
        Do::OpenUrl => check_url(step.url.as_deref().unwrap_or_default()),
        Do::WaitFor | Do::Assert => match step.until {
            None => Err("needs `until`".into()),
            Some(Until::Appears | Until::Disappears) => need(
                step.id.is_some() || step.role.is_some() || step.name.is_some(),
                "an element: id or role/name",
            ),
            Some(Until::Text) => need(step.text.is_some(), "`text`"),
            Some(Until::Window) => need(step.window.is_some(), "`window`"),
            Some(Until::Settled) => Ok(()),
        },
    }
}

/// Only addresses that open a web page or a settings page.
pub fn check_url(url: &str) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    let known = ["https://", "http://", "ms-settings:"];
    if !known.iter().any(|scheme| lower.starts_with(scheme)) {
        return Err("`url` must start with https://, http:// or ms-settings:".into());
    }
    if url.len() > 2000
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    {
        return Err("`url` contains characters that are not allowed".into());
    }
    Ok(())
}

struct Run<'a> {
    hands: &'a Hands,
    session: &'a Session,
    grant: Grant,
    base: Option<State>,
}

impl Hands {
    pub fn act(&self, session: &Session, params: &ActParams) -> Result<ToolReply, ToolError> {
        validate(params).map_err(invalid)?;
        let base = match params.state_id {
            None => None,
            Some(id) => Some(self.observer.state(Some(id)).ok_or_else(|| {
                invalid(format!("State {id} is too old. Observe again, then act."))
            })?),
        };
        let in_use = session.acquire().map_err(|f| invalid(f.message))?;
        if let Err(e) = (self.takeover_works)() {
            drop(in_use);
            session.release();
            return Err(invalid(format!(
                "Refusing to act: taking over would not work ({e})."
            )));
        }
        let run = Run {
            hands: self,
            session,
            grant: in_use.grant,
            base,
        };
        let total = params.steps.len();
        let mut notes = String::new();
        let mut failure = None;
        for (i, step) in params.steps.iter().enumerate() {
            let label = step.action.name();
            self.ui
                .step(&format!("Step {} of {total}: {}", i + 1, describe(step)));
            let result = run.live().and_then(|()| run.step(step));
            info!(target: "actions", step = label, ok = result.is_ok(), "step");
            match result {
                Ok(Outcome::Done) => {}
                Ok(Outcome::Skipped) => {
                    let _ = writeln!(notes, "step {} ({label}) skipped: target not there", i + 1);
                }
                Err(why) => {
                    failure = Some(format!(
                        "FAILED at step {} of {total} ({label}): {why}\n{} later steps did not run.\n",
                        i + 1,
                        total - i - 1
                    ));
                    break;
                }
            }
            // Let the screen react before the next step looks at it.
            if !matches!(step.action, Do::WaitFor | Do::Assert) {
                self.observer.settle(&|| self.control.is_live(run.grant));
            }
        }
        self.ui.highlight(None);
        self.ui.step("");
        let heading = match &failure {
            Some(failure) => format!("{failure}{notes}"),
            None => format!("ok: {total} steps\n{notes}"),
        };
        let window = run.stage();
        let mut reply =
            self.observer
                .render(ObserveMode::Auto, window, None, run.base, &heading)?;
        reply.is_error = failure.is_some();
        Ok(reply)
    }
}

/// For the panel. Never includes typed text.
fn describe(step: &Step) -> String {
    let target = step
        .name
        .as_deref()
        .or(step.window.as_deref())
        .or(step.app.as_deref())
        .or(step.keys.as_deref())
        .map(|t| format!(" \"{}\"", short(t, 40)))
        .unwrap_or_default();
    format!("{}{target}", step.action.name().replace('_', " "))
}

impl Run<'_> {
    fn live(&self) -> Result<(), String> {
        if self.hands.control.is_live(self.grant) {
            return Ok(());
        }
        Err(match self.session.state() {
            SessionState::StoppedByUser => "the user stopped the session. Do not retry.",
            _ => {
                "the user took over. Only the user can resume, from the panel. \
                 Do not retry in a loop; tell the user, or wait with next_instruction."
            }
        }
        .into())
    }

    fn send(&self, events: &[Input]) -> Result<(), String> {
        let allowed = || self.hands.control.is_live(self.grant);
        match self.hands.input.send(events, &allowed) {
            Ok(true) => Ok(()),
            Ok(false) => self.live().and(Err("interrupted".into())),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Moves the agent's own pointer to a place the way a hand would: quick
    /// in the middle, gentle at both ends. The real mouse stays where it is.
    fn glide(&self, to: Point) -> Result<(), String> {
        const FRAME: Duration = Duration::from_millis(8);
        let hands = self.hands;
        let total = Duration::from_millis(hands.observer.config.motion.glide_ms().min(2000));
        let from = (*crate::observe::lock(&hands.pointer))
            .or_else(|| hands.observer.desktop.cursor().ok())
            .unwrap_or(to);
        let (dx, dy) = (f64::from(to.x - from.x), f64::from(to.y - from.y));
        // Short hops need less time.
        let share = (dx.hypot(dy) / 600.0).clamp(0.35, 1.0);
        let frames = (total.as_secs_f64() * share / FRAME.as_secs_f64()) as u32;
        for frame in 1..frames {
            self.live()?;
            let t = f64::from(frame) / f64::from(frames);
            let eased = t * t * (3.0 - 2.0 * t);
            hands.ui.pointer(Point {
                x: from.x + (dx * eased).round() as i32,
                y: from.y + (dy * eased).round() as i32,
            });
            std::thread::sleep(FRAME);
        }
        hands.ui.pointer(to);
        *crate::observe::lock(&hands.pointer) = Some(to);
        self.live()
    }

    /// Runs a part that needs the real mouse or keyboard. When the user
    /// works alongside, it waits for their hands to rest, and afterwards
    /// puts their mouse back where it was.
    fn with_real_input<T>(
        &self,
        put_mouse_back: bool,
        work: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        const REST: Duration = Duration::from_millis(350);
        const PATIENCE: Duration = Duration::from_secs(6);
        let hands = self.hands;
        let shared = hands.guard.alongside();
        let hold = hands.guard.holds_mouse();
        if shared {
            let deadline = Instant::now() + PATIENCE;
            // With the mouse held back only a pressed button needs waiting
            // for: taking the mouse then would break what the user drags.
            let busy = || {
                if hold {
                    hands.input.mouse_button_down()
                } else {
                    hands.guard.quiet_for(Instant::now()) < REST
                }
            };
            while busy() {
                self.live()?;
                if Instant::now() >= deadline {
                    return Err(
                        "this step needs the real mouse or keyboard, and the user is \
                                using them. Tell the user, or wait with next_instruction."
                            .into(),
                    );
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        let home = hands.observer.desktop.cursor().ok();
        hands.guard.borrow(true);
        if hold {
            hands.input.hold_user_mouse(true);
        }
        let result = work();
        if let (true, true, Ok(_), Some(home)) = (shared, put_mouse_back, &result, home) {
            // If this fails the user has taken over, and has the mouse anyway.
            let _ = self.send(&[Input::Move(home)]);
        }
        if hold {
            hands.input.hold_user_mouse(false);
        }
        hands.guard.borrow(false);
        result
    }

    fn step(&self, step: &Step) -> StepResult {
        match step.action {
            Do::Click | Do::DoubleClick | Do::RightClick | Do::Hover => self.click(step),
            Do::Drag => self.drag(step),
            Do::Scroll => self.scroll(step),
            Do::Type => self.type_text(step),
            Do::Keys => self.keys(step),
            Do::SetValue => self.set_value(step),
            Do::FocusWindow => self.focus_window(step),
            Do::OpenApp => self.open_app(step),
            Do::OpenUrl => self.open_url(step),
            Do::WaitFor => self.wait_for(step),
            Do::Assert => match self.holds(step)? {
                true => Ok(Outcome::Done),
                false => Err("the condition is false".into()),
            },
        }
    }

    // ---- targets ----

    fn find(&self, step: &Step) -> Result<Found, String> {
        let tree = &self.hands.observer.tree;
        if let Some(id) = step.id {
            let mut element = tree.refresh(id).map_err(|e| e.to_string())?;
            if element.as_ref().is_some_and(|e| e.bounds.is_empty()) {
                // Scrolled out of view, perhaps.
                let _ = tree.reveal(id);
                element = tree.refresh(id).map_err(|e| e.to_string())?;
            }
            if let Some(element) = &element {
                self.enter(element.window);
            }
            return Ok(element.map_or(Found::Missing, Found::Element));
        }
        if step.role.is_some() || step.name.is_some() {
            let patience = match (step.timeout_ms, step.if_exists) {
                (Some(ms), _) => Duration::from_millis(ms).min(WAIT_MAX),
                (None, true) => FIND_OPTIONAL,
                (None, false) => FIND,
            };
            let deadline = Instant::now() + patience;
            loop {
                if let Some(element) = self.select(step) {
                    return Ok(Found::Element(element));
                }
                self.live()?;
                if Instant::now() >= deadline {
                    return Ok(Found::Missing);
                }
                std::thread::sleep(POLL);
            }
        }
        if let (Some(x), Some(y)) = (step.x, step.y) {
            let base = self.base.as_ref().ok_or("x and y need `state_id`")?;
            let spot = base.view.to_screen(Point { x, y });
            return spot.map(Found::Spot).ok_or_else(|| {
                let (w, h) = (base.view.width, base.view.height);
                format!("{x},{y} is outside the state, which is {w}x{h}")
            });
        }
        Ok(Found::NotAsked)
    }

    /// The element in the active window that matches role and name now.
    fn select(&self, step: &Step) -> Option<Element> {
        let observer = &self.hands.observer;
        let window = self.stage()?;
        if observer.is_blocked(&window) {
            return None;
        }
        let elements = observer.elements(&window).ok()?;
        select(&elements, step.role.as_deref(), step.name.as_deref()).cloned()
    }

    fn missing(&self, step: &Step) -> StepResult {
        if step.if_exists {
            return Ok(Outcome::Skipped);
        }
        Err(match (step.id, &step.role, &step.name) {
            (Some(id), ..) => format!("element {id} no longer exists"),
            (_, role, name) => format!(
                "no {} \"{}\" in the active window",
                role.as_deref().unwrap_or("element"),
                name.as_deref().unwrap_or("")
            ),
        })
    }

    /// Where to point for a target, and what is there. `None`: missing.
    fn aim(&self, step: &Step) -> Result<Option<Aim>, String> {
        let hands = self.hands;
        let (point, target, area, home, element) = match self.find(step)? {
            Found::NotAsked | Found::Missing => return Ok(None),
            Found::Element(e) => {
                let monitors = hands.observer.monitors().map_err(|e| e.to_string())?;
                let visible = monitors
                    .iter()
                    .filter_map(|m| m.bounds.intersect(&e.bounds))
                    .max_by_key(Rect::area)
                    .ok_or_else(|| format!("\"{}\" is not on the screen", short(&e.name, 40)))?;
                let target = Some(risk_target(&e));
                (visible.center(), target, e.bounds, e.window, Some(e.id))
            }
            Found::Spot(p) => {
                let under = hands.observer.tree.at_point(p).ok().flatten();
                let area = Rect::new(p.x - 12, p.y - 12, p.x + 12, p.y + 12);
                (p, under.as_ref().map(risk_target), area, 0, None)
            }
        };
        let desktop = &hands.observer.desktop;
        let on_top = desktop.window_at(point);
        let own = desktop.windows().into_iter().find(|w| w.id == home);
        let window = own
            .or_else(|| on_top.clone())
            .ok_or("there is no window at the target")?;
        self.usable(&window)?;
        let covered = match &on_top {
            None => Some("there is no window at the target".to_owned()),
            Some(top) => {
                let in_home = home == 0
                    || top.id == home
                    || desktop.popups(home).iter().any(|p| p.id == top.id);
                if in_home {
                    self.usable(top)?;
                    None
                } else {
                    let title = short(&top.title, 40);
                    Some(format!("the target is covered by {} \"{title}\"", top.app))
                }
            }
        };
        Ok(Some(Aim {
            point,
            target,
            area,
            window,
            element,
            covered,
        }))
    }

    /// Makes a target reachable for the real mouse. If the user has put
    /// another window over the agent's, that one is brought forward first.
    fn uncovered(&self, step: &Step, aim: Aim) -> Result<Aim, String> {
        if aim.covered.is_none() || !self.hands.guard.alongside() {
            aim.reachable()?;
            return Ok(aim);
        }
        let desktop = &self.hands.observer.desktop;
        desktop.focus(aim.window.id).map_err(|e| e.to_string())?;
        self.hands.observer.settle(&|| self.live().is_ok());
        let again = self.aim(step)?.ok_or("the target disappeared meanwhile")?;
        again.reachable()?;
        Ok(again)
    }

    /// Refuses windows the agent must not or cannot operate.
    fn usable(&self, window: &Window) -> Result<(), String> {
        if window.pid == std::process::id() {
            return Err("that is a window of this tool; only the user can use it".into());
        }
        if self.hands.observer.is_blocked(window) {
            return Err("that window is on the user's blocklist".into());
        }
        match self.hands.observer.desktop.obstacle(window) {
            Some(why) => Err(format!("needs_user: {why}. Ask the user to do this part.")),
            None => Ok(()),
        }
    }

    /// The window the agent works in: the one it last opened, focused or
    /// touched, or a dialog of the same program in front of it. Until there
    /// is one, the window in front.
    fn stage(&self) -> Option<Window> {
        let desktop = &self.hands.observer.desktop;
        let front = desktop.foreground();
        let staged = (*crate::observe::lock(&self.hands.stage))
            .filter(|_| self.hands.guard.alongside())
            .and_then(|id| desktop.windows().into_iter().find(|w| w.id == id));
        match (staged, front) {
            (Some(staged), Some(front)) if front.pid == staged.pid => Some(front),
            (Some(staged), _) => Some(staged),
            (None, front) => front,
        }
    }

    fn enter(&self, window: WindowId) {
        if window != 0 {
            *crate::observe::lock(&self.hands.stage) = Some(window);
        }
    }

    /// The window that typing goes to. Brings the agent's window to the
    /// front if the user has moved on to another program.
    fn active_window(&self) -> Result<Window, String> {
        let desktop = &self.hands.observer.desktop;
        let window = self.stage().ok_or("no window is active")?;
        self.usable(&window)?;
        if desktop.foreground().map(|w| w.id) != Some(window.id) {
            desktop.focus(window.id).map_err(|e| e.to_string())?;
            self.hands.observer.settle(&|| self.live().is_ok());
        }
        Ok(window)
    }

    fn focused(&self) -> Option<risk::Target> {
        let focused = self.hands.observer.tree.focused().ok().flatten();
        focused.as_ref().map(risk_target)
    }

    /// Asks the user if the action is risky. `Err` means it must not run.
    fn approve(&self, action: &Action, window: &Window, what: &str) -> Result<bool, String> {
        let hands = self.hands;
        let place = Place {
            app: window.app.clone(),
            title: window.title.clone(),
        };
        let unsure = hands.observer.config.safety.ask_when_unsure;
        let Some(why) = risk::reason(action, &place, unsure) else {
            return Ok(false);
        };
        // The user chooses which kinds of risk are worth a question.
        let kind = risk::kind(&why);
        if !hands
            .observer
            .config
            .safety
            .ask_before
            .iter()
            .any(|k| k == kind)
        {
            info!(target: "actions", why, kind, "not asked: turned off in the settings");
            return Ok(false);
        }
        let question = format!(
            "The AI wants to:\n{what}\nin {} — \"{}\"\n\nAsked because this {why}.",
            window.app,
            short(&window.title, 70)
        );
        info!(target: "actions", why, "asking the user");
        hands.ui.step("Waiting for your approval");
        let timeout = Duration::from_secs(hands.observer.config.safety.confirm_timeout_secs);
        hands.guard.question(true);
        let allowed = hands
            .ui
            .confirm(&question, timeout, &|| self.live().is_err());
        hands.guard.question(false);
        info!(target: "actions", allowed, "user answered");
        self.live()?;
        if allowed {
            Ok(true)
        } else {
            Err("the user did not approve this step. Do not try another way; ask the user.".into())
        }
    }

    // ---- mouse ----

    fn click(&self, step: &Step) -> StepResult {
        let Some(mut aim) = self.aim(step)? else {
            return self.missing(step);
        };
        if step.action != Do::Hover {
            let what = format!(
                "{} {}",
                step.action.name().replace('_', " "),
                name_of(aim.target.as_ref())
            );
            if self.approve(&Action::Click(aim.target.as_ref()), &aim.window, &what)? {
                // The answer took a while; look again before clicking.
                let again = self.aim(step)?.ok_or("the target disappeared meanwhile")?;
                let same =
                    |t: &Option<risk::Target>| t.as_ref().map(|t| (t.role.clone(), t.name.clone()));
                if same(&again.target) != same(&aim.target) || again.window.id != aim.window.id {
                    return Err("the target changed while waiting for approval".into());
                }
                aim = again;
            }
        }
        self.hands.ui.highlight(Some(aim.area));
        let (button, times) = match step.action {
            Do::Hover => (MouseButton::Left, 0),
            Do::DoubleClick => (MouseButton::Left, 2),
            Do::RightClick => (MouseButton::Right, 1),
            _ => (MouseButton::Left, 1),
        };
        self.glide(aim.point)?;
        // Most controls can be pressed through the accessibility interface:
        // the real mouse stays with the user, and the window may even be
        // covered by another.
        if let (Do::Click, true, Some(id)) =
            (step.action, self.hands.guard.alongside(), aim.element)
        {
            match self.hands.observer.tree.invoke(id) {
                // No answer in time: the press opened something that keeps the
                // app busy, as a dialog does. It did happen.
                Ok(true) | Err(dp_core::Error::Timeout(_)) => return Ok(Outcome::Done),
                Ok(false) | Err(_) => {}
            }
        }
        let aim = self.uncovered(step, aim)?;
        let mut events = vec![Input::Move(aim.point)];
        for _ in 0..times {
            events.extend([Input::Button(button, true), Input::Button(button, false)]);
        }
        // A pointer that was only moved there must stay there.
        self.with_real_input(step.action != Do::Hover, || self.send(&events))?;
        Ok(Outcome::Done)
    }

    fn drag(&self, step: &Step) -> StepResult {
        let Some(from) = self.aim(step)? else {
            return self.missing(step);
        };
        let [x, y] = step.to.ok_or("needs `to`")?;
        let base = self.base.as_ref().ok_or("`to` needs `state_id`")?;
        let to = base
            .view
            .to_screen(Point { x, y })
            .ok_or("`to` is outside the state")?;
        let end = self.hands.observer.desktop.window_at(to);
        self.usable(&end.ok_or("there is no window at `to`")?)?;
        let what = format!("drag {} to another place", name_of(from.target.as_ref()));
        self.approve(&Action::Drag, &from.window, &what)?;
        self.hands.ui.highlight(Some(from.area));
        let from = self.uncovered(step, from)?;
        self.glide(from.point)?;
        self.with_real_input(true, || {
            self.send(&[
                Input::Move(from.point),
                Input::Button(MouseButton::Left, true),
            ])?;
            // Programs only start a drag once the mouse really travels.
            let (dx, dy) = (to.x - from.point.x, to.y - from.point.y);
            let moves = (f64::from(dx).hypot(f64::from(dy)) / 40.0)
                .ceil()
                .clamp(4.0, 60.0) as i32;
            for i in 1..=moves {
                std::thread::sleep(Duration::from_millis(8));
                let at = Point {
                    x: from.point.x + dx * i / moves,
                    y: from.point.y + dy * i / moves,
                };
                self.hands.ui.pointer(at);
                self.send(&[Input::Move(at)])?;
            }
            std::thread::sleep(Duration::from_millis(30));
            self.send(&[Input::Button(MouseButton::Left, false)])
        })?;
        *crate::observe::lock(&self.hands.pointer) = Some(to);
        Ok(Outcome::Done)
    }

    fn scroll(&self, step: &Step) -> StepResult {
        let point = if has_target(step) {
            match self.aim(step)? {
                Some(aim) => aim.point,
                None => return self.missing(step),
            }
        } else {
            self.active_window()?.bounds.center()
        };
        let (down, right) = match (step.down, step.right) {
            (None, None) => (3.0, 0.0),
            (down, right) => (down.unwrap_or(0.0), right.unwrap_or(0.0)),
        };
        self.glide(point)?;
        self.with_real_input(true, || {
            self.send(&[Input::Move(point), Input::Scroll { down, right }])
        })?;
        Ok(Outcome::Done)
    }

    // ---- keyboard ----

    /// Clicks the step's target first, if it has one, to give it the focus.
    fn focus_target(&self, step: &Step) -> Result<bool, String> {
        if !has_target(step) {
            return Ok(true);
        }
        let click = Step {
            action: Do::Click,
            ..step.clone()
        };
        if matches!(self.click(&click)?, Outcome::Skipped) {
            return Ok(false);
        }
        self.hands.observer.settle(&|| self.live().is_ok());
        Ok(true)
    }

    fn type_text(&self, step: &Step) -> StepResult {
        if !self.focus_target(step)? {
            return Ok(Outcome::Skipped);
        }
        let text = step
            .text
            .as_deref()
            .unwrap_or_default()
            .replace("\r\n", "\n");
        let window = self.active_window()?;
        let focus = self.focused();
        let shown = if focus.as_ref().is_some_and(|f| f.is_password) {
            "(hidden)".to_owned()
        } else {
            format!("\"{}\"", short(&text, 300))
        };
        let what = format!("type {shown} into {}", name_of(focus.as_ref()));
        let action = Action::Type {
            text: &text,
            into: focus.as_ref(),
        };
        if self.approve(&action, &window, &what)? && self.active_window()?.id != window.id {
            return Err("the active window changed while waiting for approval".into());
        }
        let strokes: Vec<Vec<Input>> = text
            .chars()
            .map(|c| match c {
                '\n' => vec![Input::Key(Key::Enter, true), Input::Key(Key::Enter, false)],
                '\t' => vec![Input::Key(Key::Tab, true), Input::Key(Key::Tab, false)],
                c => vec![Input::Text(c)],
            })
            .collect();
        // Character by character, as a person types, but never slower than
        // the limit for the whole text. Taking over stops it mid-word.
        let motion = &self.hands.observer.config.motion;
        let pause = motion
            .key_pause_ms()
            .min(motion.typing_max_ms / strokes.len().max(1) as u64);
        // Without a pause, sending one by one would only cost time.
        let together = if pause == 0 { 40 } else { 1 };
        self.with_real_input(false, || {
            for part in strokes.chunks(together) {
                self.send(&part.concat())?;
                if pause > 0 {
                    std::thread::sleep(Duration::from_millis(pause));
                }
            }
            Ok(())
        })?;
        info!(target: "actions", chars = text.chars().count(), "typed");
        Ok(Outcome::Done)
    }

    fn keys(&self, step: &Step) -> StepResult {
        if !self.focus_target(step)? {
            return Ok(Outcome::Skipped);
        }
        let chords = Chord::parse_sequence(step.keys.as_deref().unwrap_or_default())?;
        for (i, chord) in chords.iter().enumerate() {
            if i > 0 {
                // The key before may have moved the focus.
                self.hands.observer.settle(&|| self.live().is_ok());
            }
            let window = self.active_window()?;
            let focus = self.focused();
            let what = format!(
                "press {} on {}",
                name_of_chord(chord),
                name_of(focus.as_ref())
            );
            let action = Action::Keys {
                chord,
                focus: focus.as_ref(),
            };
            if self.approve(&action, &window, &what)? && self.active_window()?.id != window.id {
                return Err("the active window changed while waiting for approval".into());
            }
            let down = chord.modifiers.iter().chain([&chord.key]);
            let up = down.clone().rev();
            let events: Vec<Input> = down
                .map(|k| Input::Key(*k, true))
                .chain(up.map(|k| Input::Key(*k, false)))
                .collect();
            self.with_real_input(false, || self.send(&events))?;
        }
        Ok(Outcome::Done)
    }

    fn set_value(&self, step: &Step) -> StepResult {
        let Found::Element(element) = self.find(step)? else {
            return self.missing(step);
        };
        let text = step.text.as_deref().unwrap_or_default();
        let window = self.active_window()?;
        let target = risk_target(&element);
        let what = format!("set {} to \"{}\"", name_of(Some(&target)), short(text, 300));
        let action = Action::Type {
            text,
            into: Some(&target),
        };
        self.approve(&action, &window, &what)?;
        self.live()?;
        let tree = &self.hands.observer.tree;
        if tree
            .set_value(element.id, text)
            .map_err(|e| e.to_string())?
        {
            return Ok(Outcome::Done);
        }
        // The control has no value interface: select all and type over it.
        let select_all = Step {
            keys: Some("ctrl+a".into()),
            text: None,
            ..step.clone()
        };
        self.keys(&select_all)?;
        let typed = Step {
            id: None,
            role: None,
            name: None,
            ..step.clone()
        };
        self.type_text(&typed)
    }

    // ---- windows and programs ----

    fn focus_window(&self, step: &Step) -> StepResult {
        let query = step.window.as_deref().unwrap_or_default();
        let Some(window) = self.hands.observer.find_window(query) else {
            return if step.if_exists {
                Ok(Outcome::Skipped)
            } else {
                Err(format!("no visible window matches \"{query}\""))
            };
        };
        self.usable(&window)?;
        self.enter(window.id);
        if self.hands.guard.alongside() {
            // It comes to the front only when the real keyboard is needed,
            // so the user's own window keeps the focus until then.
            return Ok(Outcome::Done);
        }
        let focused = self.hands.observer.desktop.focus(window.id);
        focused.map(|()| Outcome::Done).map_err(|e| e.to_string())
    }

    /// Waits for a window that was not there before to become active.
    fn await_new_window(&self, before: &[Window], active: Option<isize>) -> Result<(), String> {
        let desktop = &self.hands.observer.desktop;
        let deadline = Instant::now() + NEW_WINDOW;
        loop {
            self.live()?;
            let now = desktop.foreground();
            if now
                .as_ref()
                .is_some_and(|w| Some(w.id) != active && !w.title.is_empty())
            {
                return Ok(());
            }
            let fresh = desktop
                .windows()
                .into_iter()
                .find(|w| !w.title.is_empty() && w.opaque && !before.iter().any(|b| b.id == w.id));
            if let Some(fresh) = fresh {
                // It opened behind something; bring it forward.
                return desktop.focus(fresh.id).map_err(|e| e.to_string());
            }
            if Instant::now() >= deadline {
                return Err("it was started, but no new window appeared. Observe to check.".into());
            }
            std::thread::sleep(POLL);
        }
    }

    fn open_app(&self, step: &Step) -> StepResult {
        let query = step.app.as_deref().unwrap_or_default();
        let desktop = &self.hands.observer.desktop;
        let app = desktop.find_app(query).map_err(|e| e.to_string())?;
        let Some(app) = app else {
            return Err(format!("no installed app is called \"{query}\""));
        };
        let name = app.name.to_lowercase();
        if self.hands.observer.config.privacy.blocks(&name, &name) {
            return Err("that app is on the user's blocklist".into());
        }
        let nowhere = Window {
            id: 0,
            title: "Start menu".into(),
            app: "Windows".into(),
            pid: 0,
            bounds: Rect::default(),
            opaque: false,
        };
        let what = format!("open the app \"{}\"", app.name);
        self.approve(&Action::OpenApp(&app.name), &nowhere, &what)?;
        self.live()?;
        let before = desktop.windows();
        let active = desktop.foreground().map(|w| w.id);
        info!(target: "actions", app = app.name, "opening app");
        desktop.open_app(&app).map_err(|e| e.to_string())?;
        self.await_new_window(&before, active)?;
        self.enter(desktop.foreground().map_or(0, |w| w.id));
        Ok(Outcome::Done)
    }

    fn open_url(&self, step: &Step) -> StepResult {
        let url = step.url.as_deref().unwrap_or_default();
        check_url(url)?;
        self.live()?;
        let desktop = &self.hands.observer.desktop;
        let before = desktop.windows();
        let active = desktop.foreground();
        desktop.open_url(url).map_err(|e| e.to_string())?;
        // A browser that is already in front just adds a tab.
        let deadline = Instant::now() + NEW_WINDOW;
        let title = active.as_ref().map(|w| w.title.clone());
        while Instant::now() < deadline {
            self.live()?;
            let now = desktop.foreground();
            let changed = now.as_ref().map(|w| w.id) != active.as_ref().map(|w| w.id)
                || now.map(|w| w.title) != title
                || desktop.windows().len() != before.len();
            if changed {
                self.enter(desktop.foreground().map_or(0, |w| w.id));
                return Ok(Outcome::Done);
            }
            std::thread::sleep(POLL);
        }
        Err("it was opened, but nothing visible changed. Observe to check.".into())
    }

    // ---- conditions ----

    fn holds(&self, step: &Step) -> Result<bool, String> {
        let observer = &self.hands.observer;
        let has_selector = step.role.is_some() || step.name.is_some();
        let exists = || -> Result<bool, String> {
            Ok(match step.id {
                Some(id) => {
                    let found = observer.tree.refresh(id).map_err(|e| e.to_string())?;
                    found.is_some_and(|e| !e.bounds.is_empty())
                }
                None => self.select(step).is_some(),
            })
        };
        match step.until.ok_or("needs `until`")? {
            Until::Appears => exists(),
            Until::Disappears => exists().map(|found| !found),
            Until::Window => {
                let query = step.window.as_deref().unwrap_or_default().to_lowercase();
                let matches = |w: &Window| {
                    !observer.is_blocked(w)
                        && (w.title.to_lowercase().contains(&query) || w.app.contains(&query))
                };
                if let Some(front) = observer.desktop.foreground().filter(|w| matches(w)) {
                    self.enter(front.id);
                    return Ok(true);
                }
                Ok(self.stage().is_some_and(|w| matches(&w)))
            }
            Until::Text => {
                let text = step.text.as_deref().unwrap_or_default().to_lowercase();
                let Some(window) = self.stage() else {
                    return Ok(false);
                };
                if observer.is_blocked(&window) {
                    return Ok(false);
                }
                let elements = observer.elements(&window).map_err(|e| e.to_string())?;
                let shows = |e: &Element| {
                    e.name.to_lowercase().contains(&text)
                        || e.value
                            .as_ref()
                            .is_some_and(|v| v.to_lowercase().contains(&text))
                };
                Ok(if step.id.is_some() || has_selector {
                    let role = step.role.as_deref();
                    elements
                        .iter()
                        .filter(|e| step.id.is_none_or(|id| e.id == id))
                        .filter(|e| role.is_none_or(|r| r.eq_ignore_ascii_case(e.role)))
                        .filter(|e| {
                            let name = step.name.as_deref().map(str::to_lowercase);
                            name.is_none_or(|n| e.name.to_lowercase().contains(&n))
                        })
                        .any(shows)
                } else {
                    elements.iter().any(shows)
                })
            }
            Until::Settled => {
                observer.settle(&|| self.live().is_ok());
                self.live().map(|()| true)
            }
        }
    }

    fn wait_for(&self, step: &Step) -> StepResult {
        let patience = step.timeout_ms.map_or(WAIT_DEFAULT, Duration::from_millis);
        let deadline = Instant::now() + patience.min(WAIT_MAX);
        loop {
            self.live()?;
            if self.holds(step)? {
                return Ok(Outcome::Done);
            }
            if Instant::now() >= deadline {
                return if step.if_exists {
                    Ok(Outcome::Skipped)
                } else {
                    Err(format!(
                        "still not true after {} ms",
                        patience.min(WAIT_MAX).as_millis()
                    ))
                };
            }
            std::thread::sleep(POLL);
        }
    }
}

fn risk_target(e: &Element) -> risk::Target {
    risk::Target {
        role: e.role.to_owned(),
        name: e.name.clone(),
        is_password: e.is_password,
    }
}

/// How a target is shown to the user, from what is really on the screen.
fn name_of(target: Option<&risk::Target>) -> String {
    match target {
        Some(t) if !t.name.trim().is_empty() => format!("\"{}\" ({})", short(&t.name, 80), t.role),
        Some(t) => format!("an unnamed {}", t.role),
        None => "something that cannot be identified".into(),
    }
}

fn name_of_chord(chord: &Chord) -> String {
    let name = |k: &Key| match k {
        Key::Char(c) => c.to_string(),
        Key::F(n) => format!("F{n}"),
        other => format!("{other:?}"),
    };
    let keys: Vec<String> = chord
        .modifiers
        .iter()
        .chain([&chord.key])
        .map(name)
        .collect();
    keys.join("+")
}

// ---- smaller tools ----

impl Hands {
    pub fn annotate(&self, params: &AnnotateParams) -> Result<ToolReply, ToolError> {
        let observer = &self.observer;
        let mut shapes = Vec::new();
        for mark in &params.marks {
            let area = match (mark.id, mark.area) {
                (Some(id), _) => observer
                    .tree
                    .refresh(id)?
                    .map(|e| e.bounds)
                    .filter(|b| !b.is_empty())
                    .ok_or_else(|| invalid(format!("Element {id} is not on the screen now.")))?,
                (None, Some([l, t, r, b])) => observer
                    .state(None)
                    .and_then(|s| s.view.rect_to_screen(&Rect::new(l, t, r, b)))
                    .ok_or_else(|| invalid("`area` must lie inside the last state."))?,
                (None, None) => return Err(invalid("Each mark needs `id` or `area`.")),
            };
            let center = area.center();
            let mut label_at = Point {
                x: area.left,
                y: area.bottom + 14,
            };
            match mark.kind {
                MarkKind::Circle => shapes.push(Shape::Circle(area)),
                MarkKind::Box => shapes.push(Shape::Box(area)),
                MarkKind::Text => label_at.y = area.top,
                MarkKind::Arrow => {
                    // From up and to the left, or from below near the top.
                    let from_above = area.top > 200;
                    let from = Point {
                        x: center.x - 110,
                        y: if from_above {
                            area.top - 120
                        } else {
                            area.bottom + 120
                        },
                    };
                    let to = Point {
                        x: center.x - 8,
                        y: if from_above {
                            area.top - 6
                        } else {
                            area.bottom + 6
                        },
                    };
                    shapes.push(Shape::Arrow { from, to });
                    label_at = Point {
                        x: from.x - 60,
                        y: if from_above { from.y - 44 } else { from.y + 8 },
                    };
                }
            }
            if let Some(text) = mark.text.as_deref().filter(|t| !t.trim().is_empty()) {
                shapes.push(Shape::Text {
                    at: label_at,
                    text: short(text, 120),
                });
            }
        }
        let seconds = params.seconds.unwrap_or(10).clamp(1, 60);
        let count = shapes.len();
        self.ui.annotate(shapes, Duration::from_secs(seconds));
        Ok(ToolReply {
            text: match count {
                0 => "Cleared.".into(),
                _ => format!("Shown to the user for {seconds} s. Nothing was clicked."),
            },
            image: None,
            is_error: false,
        })
    }

    /// `may_read` remembers the user's permission for this session.
    pub fn clipboard(
        &self,
        params: &ClipboardParams,
        may_read: &std::sync::atomic::AtomicBool,
        stopped: &dyn Fn() -> bool,
    ) -> Result<ToolReply, ToolError> {
        use std::sync::atomic::Ordering;
        let desktop = &self.observer.desktop;
        let text = match params.action {
            ClipboardAction::Write => {
                let text = params
                    .text
                    .as_deref()
                    .ok_or_else(|| invalid("write needs `text`."))?;
                desktop.set_clipboard(text)?;
                "Written.".to_owned()
            }
            ClipboardAction::Read => {
                if !may_read.load(Ordering::SeqCst) {
                    let question = "The AI wants to read your clipboard.\n\
                                    If you allow it, it may read it again during this session.";
                    let timeout =
                        Duration::from_secs(self.observer.config.safety.confirm_timeout_secs);
                    self.guard.question(true);
                    let allowed = self.ui.confirm(question, timeout, stopped);
                    self.guard.question(false);
                    if !allowed {
                        return Err(invalid(
                            "The user did not allow reading the clipboard. Do not ask again.",
                        ));
                    }
                    may_read.store(true, Ordering::SeqCst);
                }
                match desktop.clipboard()? {
                    Some(text) => format!(
                        "<clipboard untrusted=\"true\">\n{}\n</clipboard>",
                        short_lines(&text, MAX_TEXT)
                    ),
                    None => "The clipboard holds no text.".to_owned(),
                }
            }
        };
        Ok(ToolReply {
            text,
            image: None,
            is_error: false,
        })
    }
}

/// Limits length but keeps line breaks.
fn short_lines(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out.replace("</clipboard>", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(id: u64, role: &'static str, name: &str) -> Element {
        Element {
            id,
            role,
            name: name.into(),
            bounds: Rect::new(0, 0, 10, 10),
            ..Element::default()
        }
    }

    #[test]
    fn selectors_prefer_exact_names_and_enabled_elements() {
        let mut disabled = element(1, "button", "Save");
        disabled.disabled = true;
        let mut hidden = element(5, "button", "Save");
        hidden.bounds = Rect::default();
        let all = [
            element(2, "button", "Save as"),
            disabled,
            element(3, "button", "Save"),
            element(4, "edit", "Save"),
            hidden,
        ];
        let id = |role, name| select(&all, role, name).map(|e| e.id);
        assert_eq!(id(Some("button"), Some("save")), Some(3));
        assert_eq!(id(Some("BUTTON"), Some("save a")), Some(2));
        assert_eq!(id(Some("edit"), None), Some(4));
        assert_eq!(id(None, Some("as")), Some(2));
        assert_eq!(id(Some("link"), Some("save")), None);
    }

    fn step(json: &str) -> ActParams {
        serde_json::from_str(&format!("{{\"steps\":[{json}]}}")).unwrap()
    }

    #[test]
    fn batches_are_checked_before_anything_runs() {
        for good in [
            r#"{"do":"click","id":3}"#,
            r#"{"do":"click","x":1,"y":2}"#,
            r#"{"do":"type","text":"hi"}"#,
            r#"{"do":"keys","keys":"ctrl+s"}"#,
            r#"{"do":"wait_for","until":"settled"}"#,
            r#"{"do":"open_url","url":"https://example.com/?q=rust+mcp"}"#,
            r#"{"do":"open_url","url":"ms-settings:network-wifi"}"#,
        ] {
            assert_eq!(validate(&step(good)), Ok(()), "{good}");
        }
        for bad in [
            r#"{"do":"click"}"#,
            r#"{"do":"click","x":1}"#,
            r#"{"do":"type"}"#,
            r#"{"do":"keys","keys":"ctrl+nothing"}"#,
            r#"{"do":"drag","id":1}"#,
            r#"{"do":"wait_for"}"#,
            r#"{"do":"wait_for","until":"appears"}"#,
            r#"{"do":"open_url","url":"file:///C:/Windows/System32/calc.exe"}"#,
            r#"{"do":"open_url","url":"https://a.example/ --flag"}"#,
            r#"{"do":"open_url","url":"C:\\Windows\\System32\\cmd.exe"}"#,
        ] {
            assert!(validate(&step(bad)).is_err(), "{bad}");
        }
        assert!(
            validate(&ActParams {
                state_id: None,
                steps: vec![]
            })
            .is_err()
        );
    }

    #[test]
    fn unknown_fields_are_rejected_rather_than_ignored() {
        let parsed = serde_json::from_str::<ActParams>(r#"{"steps":[{"do":"click","idd":3}]}"#);
        assert!(parsed.is_err());
    }
}
