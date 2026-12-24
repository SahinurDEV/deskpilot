//! Connects the user's input, the control state and the injector, so that
//! taking over releases held input at once. Shared with `bench`.

use dp_core::config::SafetyConfig;
use dp_core::platform::{InputDriver, Light, Physical, Ui};
use dp_engine::control::{Control, Mode};
use dp_engine::guard::Guard;
use dp_platform_windows::hooks;
use dp_platform_windows::input::Injector;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Instant;

pub struct Safety {
    pub control: Arc<Control>,
    pub guard: Arc<Guard>,
    pub input: Arc<Injector>,
    events: Sender<(Physical, Instant)>,
}

impl Safety {
    pub fn new(ui: Arc<dyn Ui>, config: &SafetyConfig) -> Self {
        let input = Arc::new(Injector::default());
        let releaser = Arc::clone(&input);
        let control = Control::new(move |overview, release| {
            if release {
                releaser.release_all();
            }
            ui.light(match (overview.mode, overview.stopped) {
                (Mode::Paused, _) => Light::Paused,
                (Mode::Active, _) => Light::Active,
                (Mode::Idle, true) => Light::Stopped,
                (Mode::Idle, false) => Light::Idle,
            });
        });
        let guard = Arc::new(
            Guard::new(
                Arc::clone(&control),
                config.mouse_deadband,
                config.work_alongside,
            )
            .holding_mouse(config.hold_mouse),
        );
        // The hook itself only passes events on. It must return at once, or
        // Windows removes it; and it must never wait for a lock.
        let (events, received) = mpsc::channel::<(Physical, Instant)>();
        let watcher = Arc::clone(&guard);
        std::thread::spawn(move || {
            for (event, at) in received {
                watcher.physical(event, at);
            }
        });
        Self {
            control,
            guard,
            input,
            events,
        }
    }

    /// What the input hook calls for every real event.
    pub fn on_physical(&self) -> impl Fn(Physical) + Send + Sync + 'static {
        let events = self.events.clone();
        move |event| {
            // The receiver lives as long as the process.
            let _ = events.send((event, Instant::now()));
        }
    }

    pub fn install_hooks(&self) -> dp_core::Result<()> {
        hooks::install(self.on_physical())
    }
}
