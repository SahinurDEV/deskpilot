//! Turns the screen into what the model reads.

use crate::picture::{self, PictureError};
use crate::states::{self, State, States};
use dp_core::config::Config;
use dp_core::geometry::{Monitor, Point, Rect, View};
use dp_core::platform::{Desktop, Element, Eyes, Frame, UiTree, Window};
use dp_core::tools::{ObserveMode, ObserveParams, ToolReply};
use std::fmt::Write;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A problem the model should read and react to.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error(transparent)]
    Platform(#[from] dp_core::Error),
    #[error(transparent)]
    Picture(#[from] PictureError),
    #[error("{0}")]
    Invalid(String),
}

pub fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::Invalid(message.into())
}

pub struct Observer {
    pub(crate) desktop: Arc<dyn Desktop>,
    pub(crate) tree: Arc<dyn UiTree>,
    pub(crate) config: Config,
    vision: Mutex<Vision>,
}

struct Vision {
    eyes: Box<dyn Eyes>,
    frame: Frame,
    states: States,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Everything we guard stays usable after a panic elsewhere.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Observer {
    pub fn new(
        eyes: Box<dyn Eyes>,
        desktop: Arc<dyn Desktop>,
        tree: Arc<dyn UiTree>,
        config: Config,
    ) -> Self {
        Self {
            desktop,
            tree,
            config,
            vision: Mutex::new(Vision {
                eyes,
                frame: Frame::default(),
                states: States::default(),
            }),
        }
    }

    /// Waits for screen changes and records them for later differences.
    pub fn wait_changes(&self, area: Rect, timeout: Duration) -> dp_core::Result<Vec<Rect>> {
        let mut vision = lock(&self.vision);
        let changes = vision.eyes.changes(area, timeout)?;
        vision.states.note_changes(&changes);
        Ok(changes)
    }

    pub fn monitors(&self) -> dp_core::Result<Vec<Monitor>> {
        lock(&self.vision).eyes.monitors()
    }

    /// Waits until the screen has been calm for a moment, but not for long:
    /// some screens never are. Blinking carets and the like do not count.
    pub fn settle(&self, keep_going: &dyn Fn() -> bool) {
        const CALM: Duration = Duration::from_millis(80);
        const LIMIT: Duration = Duration::from_millis(1500);
        const TINY: i64 = 900;
        let area = self
            .desktop
            .foreground()
            .map(|w| w.bounds)
            .unwrap_or_default();
        let start = Instant::now();
        let mut calm_since = start;
        while keep_going() && start.elapsed() < LIMIT {
            let left = CALM.saturating_sub(calm_since.elapsed());
            if left.is_zero() {
                return;
            }
            match self.wait_changes(area, left) {
                Ok(changes) if changes.iter().any(|r| r.area() > TINY) => {
                    calm_since = Instant::now();
                }
                Ok(_) => {}
                Err(_) => return, // the caller's next look reports it
            }
        }
    }

    pub fn state(&self, id: Option<u64>) -> Option<State> {
        let vision = lock(&self.vision);
        match id {
            Some(id) => vision.states.get(id).cloned(),
            None => vision.states.latest().cloned(),
        }
    }

    pub fn is_blocked(&self, window: &Window) -> bool {
        self.config.privacy.blocks(&window.app, &window.title)
    }

    /// Finds a window by part of its title or its app name.
    pub fn find_window(&self, query: &str) -> Option<Window> {
        let query = query.trim().to_lowercase();
        let windows = self.desktop.windows();
        let titled = |w: &&Window| !w.title.is_empty() && !self.is_blocked(w);
        let by_app = windows.iter().filter(titled).find(|w| w.app == query);
        by_app
            .or_else(|| {
                let matches =
                    |w: &&Window| w.title.to_lowercase().contains(&query) || w.app.contains(&query);
                windows.iter().filter(titled).find(matches)
            })
            .cloned()
    }

    /// Elements of a window and of the menus it has open.
    pub fn elements(&self, window: &Window) -> dp_core::Result<Vec<Element>> {
        let mut all = Vec::new();
        for popup in self.desktop.popups(window.id) {
            // A menu may close while we look at it.
            all.extend(self.tree.elements(popup.id).unwrap_or_default());
        }
        all.extend(self.tree.elements(window.id)?);
        let mut seen = std::collections::HashSet::new();
        all.retain(|e| seen.insert(e.id));
        Ok(all)
    }

    pub fn observe(&self, params: &ObserveParams) -> Result<ToolReply, ToolError> {
        let window = match &params.window {
            Some(query) => Some(self.find_window(query).ok_or_else(|| {
                invalid(format!(
                    "No visible window matches \"{query}\".\n{}",
                    self.window_list()
                ))
            })?),
            None => self.desktop.foreground(),
        };
        let since = match params.since {
            None => None,
            Some(id) => Some(self.state(Some(id)).ok_or_else(|| {
                invalid(format!("State {id} is too old. Observe without `since`."))
            })?),
        };
        self.render(params.mode, window, params.region, since, "")
    }

    /// Takes a new state and describes it, after `heading`.
    pub fn render(
        &self,
        mode: ObserveMode,
        window: Option<Window>,
        region: Option<[i32; 4]>,
        since: Option<State>,
        heading: &str,
    ) -> Result<ToolReply, ToolError> {
        let blocked = window.as_ref().is_some_and(|w| self.is_blocked(w));
        let mut problem = None;
        let elements = match &window {
            Some(w) if !blocked && mode != ObserveMode::Image => {
                self.elements(w).unwrap_or_else(|e| {
                    problem = Some(e.to_string());
                    Vec::new()
                })
            }
            _ => Vec::new(),
        };
        let (elements, dropped) = states::useful(elements, self.config.screen.max_elements);

        let mut vision = lock(&self.vision);
        let vision = &mut *vision;
        let monitors = vision.eyes.monitors()?;
        let source = match region {
            Some(region) => self.region(&vision.states, region)?,
            None => {
                let anchor = window.as_ref().map(|w| w.bounds).unwrap_or_default();
                let on = |m: &Rect| m.intersect(&anchor).map_or(0, |r| r.area());
                monitors
                    .iter()
                    .max_by_key(|m| (on(&m.bounds), m.primary))
                    .map(|m| m.bounds)
                    .ok_or_else(|| invalid("No monitor is connected."))?
            }
        };
        let view = View::fit(source, self.config.screen.image_long_edge);
        let changes = vision
            .eyes
            .changes(source, Duration::ZERO)
            .unwrap_or_default();
        vision.states.note_changes(&changes);

        // A difference only makes sense for the same window and scale.
        let since = since
            .and_then(|s| vision.states.get(s.id).cloned())
            .filter(|s| s.view == view && s.window == window.as_ref().map(|w| w.id));

        let want_image = match mode {
            ObserveMode::Image | ObserveMode::Both => true,
            ObserveMode::Elements => false,
            ObserveMode::Auto => {
                states::is_poor(&elements) && since.as_ref().is_none_or(|s| !s.changed.is_empty())
            }
        };
        let id = vision.states.next_id();
        let mut text = heading.to_owned();
        let _ = writeln!(text, "state {id} {}x{}", view.width, view.height);
        let mut image = None;
        if want_image {
            // For a difference, only the part that changed.
            let part = since
                .as_ref()
                .and_then(|s| s.changed.intersect(&source))
                .filter(|part| part.area() * 2 < source.area());
            let area = part.unwrap_or(source);
            vision.eyes.image(area, &mut vision.frame)?;
            picture::black_out(&mut vision.frame, &self.hidden_areas());
            let clipped = vision.frame.bounds;
            let picture_view = if part.is_some() {
                let r = view.rect_to_image(&clipped);
                let _ = writeln!(
                    text,
                    "image: only the changed part, {},{},{},{}",
                    r.left, r.top, r.right, r.bottom
                );
                View {
                    source: clipped,
                    width: r.width() as u32,
                    height: r.height() as u32,
                }
            } else {
                View {
                    source: clipped,
                    ..view
                }
            };
            let quality = self.config.screen.image_quality;
            let jpeg = picture::encode(&vision.frame, &picture_view, quality)?;
            image = Some(picture::to_base64(&jpeg));
        }

        let cursor = self.desktop.cursor().map(|p| view.to_image(p));
        let cursor = cursor.unwrap_or(Point { x: -1, y: -1 });
        let _ = writeln!(text, "cursor {},{}", cursor.x, cursor.y);
        if since.is_none() && monitors.len() > 1 {
            let list: Vec<String> = monitors
                .iter()
                .map(|m| {
                    let b = view.rect_to_image(&m.bounds);
                    format!("{},{},{},{}", b.left, b.top, b.right, b.bottom)
                })
                .collect();
            let _ = writeln!(text, "monitors {}", list.join(" "));
        }
        text.push_str("<screen untrusted=\"true\">\n");
        if since.is_none() {
            text.push_str(&self.window_list());
        }
        match &window {
            None => text.push_str("No window is active.\n"),
            Some(_) if blocked => {
                text.push_str("The active window is on the user's blocklist and is hidden.\n");
            }
            Some(w) => {
                let _ = writeln!(text, "active: {}", describe(w));
                if mode != ObserveMode::Image {
                    match &since {
                        Some(old) => states::write_diff(&mut text, old, &elements, &view),
                        None => {
                            text.push_str("id|role|name|value|state|left,top,right,bottom\n");
                            states::write_list(&mut text, &elements, &view);
                        }
                    }
                }
            }
        }
        text.push_str("</screen>\n");
        if dropped > 0 {
            let _ = writeln!(text, "{dropped} more elements not listed");
        }
        if let Some(problem) = problem {
            let _ = writeln!(text, "element list unavailable: {problem}");
        }
        vision.states.remember(State {
            id,
            view,
            window: window.as_ref().map(|w| w.id),
            title: window.map(|w| w.title).unwrap_or_default(),
            elements,
            changed: Rect::default(),
        });
        Ok(ToolReply {
            text,
            image,
            is_error: false,
        })
    }

    fn region(&self, states: &States, [l, t, r, b]: [i32; 4]) -> Result<Rect, ToolError> {
        let last = states
            .latest()
            .ok_or_else(|| invalid("`region` needs an earlier state. Observe without it first."))?;
        last.view
            .rect_to_screen(&Rect::new(l, t, r, b))
            .ok_or_else(|| {
                let (w, h) = (last.view.width, last.view.height);
                invalid(format!("`region` must lie inside the last state, {w}x{h}."))
            })
    }

    /// Visible parts of blocked windows.
    fn hidden_areas(&self) -> Vec<Rect> {
        visible_blocked(&self.desktop.windows(), |w| self.is_blocked(w))
    }

    pub fn window_list(&self) -> String {
        let shown: Vec<String> = self
            .desktop
            .windows()
            .iter()
            .filter(|w| !w.title.is_empty() && !self.is_blocked(w))
            .take(12)
            .map(describe)
            .collect();
        format!("windows: {}\n", shown.join("; "))
    }
}

fn describe(w: &Window) -> String {
    let title: String = w
        .title
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    format!("{} \"{}\"", w.app, title.replace('"', "'"))
}

/// `windows` are ordered front to back.
fn visible_blocked(windows: &[Window], blocked: impl Fn(&Window) -> bool) -> Vec<Rect> {
    let mut areas = Vec::new();
    for (i, w) in windows.iter().enumerate().filter(|(_, w)| blocked(w)) {
        let mut visible = vec![w.bounds];
        // Only solid windows in front may hide it, and blocked ones in front
        // are painted over themselves.
        for front in windows[..i].iter().filter(|f| f.opaque) {
            visible = visible
                .iter()
                .flat_map(|r| r.subtract(&front.bounds))
                .collect();
        }
        areas.extend(visible);
    }
    areas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(app: &str, bounds: Rect, opaque: bool) -> Window {
        Window {
            id: 1,
            title: "t".into(),
            app: app.into(),
            pid: 1,
            bounds,
            opaque,
        }
    }

    #[test]
    fn only_the_visible_part_of_a_blocked_window_is_hidden() {
        let secret = window("vault", Rect::new(0, 0, 100, 100), true);
        let front = window("notepad", Rect::new(50, 0, 200, 200), true);
        let glass = window("overlay", Rect::new(0, 0, 200, 200), false);
        let hidden = visible_blocked(&[glass, front, secret], |w| w.app == "vault");
        assert_eq!(hidden, [Rect::new(0, 0, 50, 100)]);
    }
}
