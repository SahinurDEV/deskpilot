//! Hands what the user wrote in the bar to the AI program on this PC, when
//! no AI is listening already.
//!
//! DeskPilot has no AI of its own and calls no AI service. It starts the
//! user's own Claude Code, which runs on their plan and uses DeskPilot as
//! its tool, exactly as if they had typed the same words there.

use dp_core::platform::Ui;
use std::collections::VecDeque;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::{info, warn};

/// The program may use these and nothing else without asking.
const TOOLS: &str = "mcp__deskpilot__observe,mcp__deskpilot__act,mcp__deskpilot__annotate,\
                     mcp__deskpilot__clipboard,mcp__deskpilot__session";
/// Fixed text: it goes through a command line.
const BRIEF: &str = "The user wrote this in the DeskPilot bar on their Windows PC. Do it on their \
                     screen with the deskpilot tools. When done, answer in one or two short \
                     sentences in the language of the user, without formatting.";
/// No console window for the program.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Default)]
struct State {
    busy: bool,
    waiting: VecDeque<String>,
    /// There is an earlier conversation to go on with.
    ran: bool,
    /// The running program, to end it when the user presses Stop.
    child: Option<u32>,
}

pub struct Runner {
    state: Mutex<State>,
    ui: Arc<dyn Ui>,
    /// Where the program runs, so that it finds its own earlier talk again.
    dir: PathBuf,
    enabled: bool,
    /// How often the user has stopped the AI, for example with Esc twice.
    stops: Box<dyn Fn() -> u64 + Send + Sync>,
}

impl Runner {
    pub fn new(
        ui: Arc<dyn Ui>,
        dir: PathBuf,
        enabled: bool,
        stops: Box<dyn Fn() -> u64 + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::default()),
            ui,
            dir,
            enabled,
            stops,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Whether it is working on something the user wrote.
    pub fn is_busy(&self) -> bool {
        self.lock().busy
    }

    /// Gives the text to the AI program: now, or after what it is doing.
    pub fn give(self: &Arc<Self>, text: String) {
        {
            let mut state = self.lock();
            if state.busy {
                state.waiting.push_back(text);
                return;
            }
            state.busy = true;
        }
        let runner = Arc::clone(self);
        std::thread::spawn(move || {
            let mut text = text;
            loop {
                runner.run(&text);
                let mut state = runner.lock();
                state.child = None;
                match state.waiting.pop_front() {
                    Some(next) => text = next,
                    None => {
                        state.busy = false;
                        break;
                    }
                }
            }
            runner.ui.busy(None);
        });
    }

    /// Ends the running program and forgets what waits. For the Stop button.
    pub fn stop(&self) {
        let child = {
            let mut state = self.lock();
            state.waiting.clear();
            state.child.take()
        };
        if let Some(id) = child {
            // With everything it started: the program is a script that
            // starts the real one.
            let _ = Command::new("taskkill")
                .args(["/PID", &id.to_string(), "/T", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    fn run(self: &Arc<Self>, text: &str) {
        // Counted first, so that a stop while it starts is noticed too.
        let before = (self.stops)();
        self.ui.busy(Some("Starting Claude Code"));
        let _ = std::fs::create_dir_all(&self.dir);
        let again = self.lock().ran;
        let mut command = Command::new("cmd");
        // The text goes in through the pipe, never through the command
        // line, where its characters could mean something else.
        command.args(["/d", "/c", "claude", "-p", "--allowedTools", TOOLS]);
        command.args(["--append-system-prompt", BRIEF]);
        // Set when DeskPilot itself was started from Claude Code, which
        // refuses to run inside itself.
        for name in [
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "CLAUDE_CODE_SESSION_ID",
        ] {
            command.env_remove(name);
        }
        if again {
            command.arg("--continue");
        }
        let started = command
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(e) => {
                warn!("cannot start the AI program: {e}");
                self.ui
                    .notice("The AI program did not start", &e.to_string());
                return;
            }
        };
        let id = child.id();
        self.lock().child = Some(id);
        let runner = Arc::clone(self);
        std::thread::spawn(move || {
            while runner.lock().child == Some(id) {
                if (runner.stops)() != before {
                    runner.stop();
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        });
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(text.as_bytes());
        }
        self.ui.busy(Some("Claude Code is thinking"));
        match child.wait_with_output() {
            Ok(output) if output.status.success() => {
                self.lock().ran = true;
                let answer = String::from_utf8_lossy(&output.stdout);
                info!(target: "actions", chars = answer.chars().count(), "the AI program answered");
                self.ui.notice("Claude Code", &short(answer.trim(), 240));
            }
            Ok(output) => {
                // It tells some problems, such as a missing sign-in, in its
                // ordinary output.
                let errors = String::from_utf8_lossy(&output.stderr);
                let answer = String::from_utf8_lossy(&output.stdout);
                let said = match errors.trim() {
                    "" => answer.trim(),
                    said => said,
                };
                warn!("the AI program failed: {said}");
                // A stop by the user needs no message.
                if self.lock().child.is_some() {
                    let help = if said.contains("not recognized") {
                        "Claude Code is not installed on this PC. Install it, or ask in your \
                         AI app: use deskpilot and wait for my instructions."
                            .to_owned()
                    } else {
                        short(said, 240)
                    };
                    self.ui.notice("Claude Code could not do it", &help);
                }
            }
            Err(e) => warn!("lost the AI program: {e}"),
        }
    }
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let cut: String = text.chars().take(most - 1).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Said(Mutex<Vec<String>>);

    impl Said {
        fn add(&self, text: String) {
            println!("{text}");
            self.0.lock().unwrap().push(text);
        }
    }

    impl Ui for Said {
        fn light(&self, _: dp_core::platform::Light) {}
        fn step(&self, _: &str) {}
        fn pointer(&self, _: dp_core::geometry::Point) {}
        fn highlight(&self, _: Option<dp_core::geometry::Rect>) {}
        fn annotate(&self, _: Vec<dp_core::platform::Shape>, _: std::time::Duration) {}
        fn confirm(&self, _: &str, _: std::time::Duration, _: &dyn Fn() -> bool) -> bool {
            false
        }
        fn busy(&self, what: Option<&str>) {
            self.add(format!("busy: {what:?}"));
        }
        fn notice(&self, title: &str, text: &str) {
            self.add(format!("notice: {title}: {text}"));
        }
    }

    fn finish(runner: &Runner) {
        while runner.is_busy() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    /// Uses the Claude Code of this PC and its plan, and only looks.
    #[test]
    #[ignore = "needs Claude Code, signed in"]
    fn claude_code_answers_and_can_be_stopped() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let said = Arc::new(Said::default());
        let stops = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&stops);
        let runner = Runner::new(
            Arc::clone(&said) as Arc<dyn Ui>,
            std::env::temp_dir().join("deskpilot-runner-test"),
            true,
            Box::new(move || count.load(Ordering::SeqCst)),
        );
        runner.give("Only look, click and type nothing: how many windows are open?".into());
        runner.give("What was my question before this one? Use no tool.".into());
        finish(&runner);
        let notices = |said: &Said| {
            let said = said.0.lock().unwrap();
            said.iter().filter(|s| s.starts_with("notice")).count()
        };
        assert_eq!(notices(&said), 2);

        let begun = std::time::Instant::now();
        runner.give("Count slowly to five hundred, one number a line.".into());
        std::thread::sleep(std::time::Duration::from_secs(3));
        stops.fetch_add(1, Ordering::SeqCst);
        finish(&runner);
        assert!(begun.elapsed().as_secs() < 8, "stopped at once");
        assert_eq!(notices(&said), 2, "a stop needs no message");
    }

    #[test]
    fn long_answers_are_cut_at_a_character() {
        assert_eq!(short("done", 10), "done");
        assert_eq!(short("আমার সোনার বাংলা", 6), "আমার …");
        assert_eq!(short("abcdefghij", 5), "abcd…");
    }
}
