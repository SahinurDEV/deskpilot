//! Reacts to the user's own mouse and keyboard.

use crate::control::{Control, Mode};
use crate::observe::lock;
use dp_core::platform::Physical;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Two presses of Escape within this time are an emergency stop.
const DOUBLE_ESCAPE: Duration = Duration::from_millis(500);
/// Movement only adds up within this time, so a slow drift does not count.
const MOVE_WINDOW: Duration = Duration::from_millis(300);
/// After answering a question the hand is still on the mouse.
const AFTER_QUESTION: Duration = Duration::from_millis(1200);

pub struct Guard {
    control: Arc<Control>,
    deadband: f64,
    /// The user may keep working while the agent uses its own pointer; their
    /// input then pauses the agent only while it borrows the real mouse or
    /// keyboard.
    alongside: bool,
    /// The user's mouse is held back while the agent borrows the real one,
    /// so it does not take over then.
    hold_mouse: bool,
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Seen {
    escape_down: bool,
    last_escape: Option<Instant>,
    moved: f64,
    moving_since: Option<Instant>,
    question_open: bool,
    ignore_mouse_until: Option<Instant>,
    /// The agent is using the real mouse or keyboard right now.
    borrowing: bool,
    last_input: Option<Instant>,
}

impl Guard {
    /// `deadband` is how many pixels the mouse may move unnoticed.
    pub fn new(control: Arc<Control>, deadband: u32, alongside: bool) -> Self {
        Self {
            control,
            deadband: f64::from(deadband),
            alongside,
            hold_mouse: false,
            seen: Mutex::default(),
        }
    }

    /// See `hold_mouse` in the settings.
    #[must_use]
    pub fn holding_mouse(mut self, on: bool) -> Self {
        self.hold_mouse = on && self.alongside;
        self
    }

    pub fn holds_mouse(&self) -> bool {
        self.hold_mouse
    }

    pub fn alongside(&self) -> bool {
        self.alongside
    }

    /// Marks the time during which the agent uses the real mouse or
    /// keyboard. What the user's hand did before does not count against it.
    pub fn borrow(&self, on: bool) {
        let mut seen = lock(&self.seen);
        seen.borrowing = on;
        seen.moved = 0.0;
        seen.moving_since = None;
    }

    /// How long the user's mouse and keyboard have been still.
    pub fn quiet_for(&self, now: Instant) -> Duration {
        lock(&self.seen)
            .last_input
            .map_or(Duration::MAX, |last| now.saturating_duration_since(last))
    }

    /// While a question is open the user needs the mouse to answer it.
    pub fn question(&self, open: bool) {
        let mut seen = lock(&self.seen);
        seen.question_open = open;
        seen.moved = 0.0;
        seen.ignore_mouse_until = (!open).then(|| Instant::now() + AFTER_QUESTION);
    }

    /// Handles one event that came from real hardware. Must stay quick: it
    /// runs inside the system's input processing.
    pub fn physical(&self, event: Physical, now: Instant) {
        let mut seen = lock(&self.seen);
        seen.last_input = Some(now);
        let counts = !self.alongside || seen.borrowing;
        let mouse_held = self.hold_mouse && seen.borrowing;
        let mouse_ignored =
            seen.question_open || seen.ignore_mouse_until.is_some_and(|until| now < until);
        let takeover = match event {
            Physical::Key { escape, down } => {
                if escape {
                    // Holding the key repeats "down" without an "up".
                    let pressed = down && !seen.escape_down;
                    seen.escape_down = down;
                    if pressed {
                        let double = seen
                            .last_escape
                            .is_some_and(|last| now.duration_since(last) <= DOUBLE_ESCAPE);
                        seen.last_escape = if double { None } else { Some(now) };
                        if double && self.control.is_engaged() {
                            drop(seen);
                            self.control.stop_all();
                            return;
                        }
                    }
                }
                down && !seen.question_open
            }
            Physical::Button => !mouse_ignored && !mouse_held,
            Physical::Move { distance } => {
                let recent = seen
                    .moving_since
                    .is_some_and(|since| now.duration_since(since) <= MOVE_WINDOW);
                if !recent {
                    seen.moving_since = Some(now);
                    seen.moved = 0.0;
                }
                seen.moved += distance;
                !mouse_ignored && !mouse_held && seen.moved > self.deadband
            }
        };
        drop(seen);
        if takeover && counts && self.control.is_engaged() {
            let by = match event {
                Physical::Key { .. } => "key",
                Physical::Button => "mouse button or wheel",
                Physical::Move { .. } => "mouse movement",
            };
            if self.control.overview().mode == Mode::Active {
                tracing::info!(target: "actions", by, "the user took over");
            }
            self.control.pause();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::Mode;
    use dp_core::protocol::SessionState;

    const ESC: Physical = Physical::Key {
        escape: true,
        down: true,
    };
    const ESC_UP: Physical = Physical::Key {
        escape: true,
        down: false,
    };

    fn setup() -> (Arc<Control>, Guard) {
        let control = Control::new(|_, _| {});
        let guard = Guard::new(Arc::clone(&control), 10, false);
        (control, guard)
    }

    fn after(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    #[test]
    fn ordinary_use_without_an_agent_changes_nothing() {
        let (control, guard) = setup();
        let _session = control.connect();
        for event in [ESC, ESC_UP, ESC, Physical::Button] {
            guard.physical(event, after(0));
        }
        let o = control.overview();
        assert_eq!((o.mode, o.stopped), (Mode::Idle, false));
    }

    #[test]
    fn only_movement_beyond_the_deadband_takes_over() {
        let (control, guard) = setup();
        let session = control.connect();
        session.acquire().unwrap();
        let step = |d| Physical::Move { distance: d };
        guard.physical(step(6.0), after(0));
        guard.physical(step(6.0), after(1000)); // much later: starts over
        assert_eq!(control.overview().mode, Mode::Active);
        guard.physical(step(6.0), after(1100));
        assert_eq!(control.overview().mode, Mode::Paused);
    }

    #[test]
    fn any_key_or_button_takes_over_at_once() {
        for event in [
            Physical::Button,
            Physical::Key {
                escape: false,
                down: true,
            },
        ] {
            let (control, guard) = setup();
            let session = control.connect();
            session.acquire().unwrap();
            guard.physical(event, after(0));
            assert_eq!(session.state(), SessionState::PausedByUser);
        }
    }

    #[test]
    fn double_escape_stops_but_holding_it_does_not() {
        let (control, guard) = setup();
        let session = control.connect();
        session.acquire().unwrap();
        for ms in [0, 30, 60, 90] {
            guard.physical(ESC, after(ms)); // auto-repeat
        }
        assert_eq!(session.state(), SessionState::PausedByUser);
        guard.physical(ESC_UP, after(100));
        guard.physical(ESC, after(200));
        assert_eq!(session.state(), SessionState::StoppedByUser);
    }

    #[test]
    fn answering_a_question_is_not_a_takeover_but_escape_still_stops() {
        let (control, guard) = setup();
        let session = control.connect();
        session.acquire().unwrap();
        guard.question(true);
        guard.physical(Physical::Move { distance: 500.0 }, after(0));
        guard.physical(Physical::Button, after(0));
        guard.question(false);
        guard.physical(Physical::Move { distance: 500.0 }, after(100));
        assert_eq!(control.overview().mode, Mode::Active);
        guard.physical(Physical::Move { distance: 500.0 }, after(3000));
        assert_eq!(control.overview().mode, Mode::Paused);
        control.resume();
        guard.question(true);
        for (event, ms) in [(ESC, 4000), (ESC_UP, 4050), (ESC, 4100)] {
            guard.physical(event, after(ms));
        }
        assert_eq!(session.state(), SessionState::StoppedByUser);
    }

    #[test]
    fn a_held_mouse_does_not_take_over_but_keys_do() {
        let control = Control::new(|_, _| {});
        let guard = Guard::new(Arc::clone(&control), 10, true).holding_mouse(true);
        let session = control.connect();
        let _in_use = session.acquire().unwrap();
        guard.borrow(true);
        guard.physical(Physical::Move { distance: 500.0 }, after(0));
        guard.physical(Physical::Button, after(10));
        assert_eq!(control.overview().mode, Mode::Active);
        let key = Physical::Key {
            escape: false,
            down: true,
        };
        guard.physical(key, after(20));
        assert_eq!(control.overview().mode, Mode::Paused);
        // Without working alongside there is nothing to hold.
        assert!(
            !Guard::new(control, 10, false)
                .holding_mouse(true)
                .holds_mouse()
        );
    }

    #[test]
    fn alongside_the_user_only_borrowed_input_is_taken_back() {
        let control = Control::new(|_, _| {});
        let guard = Guard::new(Arc::clone(&control), 10, true);
        let session = control.connect();
        let _in_use = session.acquire().unwrap();
        let start = Instant::now();
        let key = Physical::Key {
            escape: false,
            down: true,
        };
        // The user works on, and the agent with its own pointer too.
        guard.physical(key, start);
        guard.physical(Physical::Move { distance: 500.0 }, start);
        guard.physical(Physical::Button, start);
        assert_eq!(control.overview().mode, Mode::Active);
        assert_eq!(
            guard.quiet_for(start + Duration::from_millis(40)),
            Duration::from_millis(40)
        );

        // While the agent has the real mouse, the same input takes it back.
        guard.borrow(true);
        guard.physical(
            Physical::Move { distance: 5.0 },
            start + Duration::from_secs(1),
        );
        assert_eq!(
            control.overview().mode,
            Mode::Active,
            "earlier movement counted"
        );
        guard.physical(
            Physical::Move { distance: 8.0 },
            start + Duration::from_secs(1),
        );
        assert_eq!(control.overview().mode, Mode::Paused);
        guard.borrow(false);

        // Double Esc stops it at any time.
        control.resume();
        let escape = |down, ms| {
            let at = start + Duration::from_secs(2) + Duration::from_millis(ms);
            guard.physical(Physical::Key { escape: true, down }, at);
        };
        escape(true, 0);
        escape(false, 50);
        assert_eq!(control.overview().mode, Mode::Active);
        escape(true, 100);
        assert!(control.overview().stopped);
    }
}
