//! `doctor`: tries each thing the program depends on and says how to fix it.

use crate::connect::ClientApp;
use crate::say;
use dp_core::config::{Config, Paths};
use dp_core::product;
use dp_core::protocol::{Request, Response, Role};
use dp_daemon::client::Client;
use dp_platform_windows::{dpi, hooks, probe};
use std::time::Duration;

enum Outcome {
    Pass(String),
    /// Works, but the user may want to act.
    Note(String, String),
    Fail(String, String),
}
use Outcome::{Fail, Note, Pass};

/// Prints every check. Returns whether none failed.
pub async fn run(paths: &Paths, pipe_name: &str) -> bool {
    let checks = [
        ("Windows version", windows_version()),
        ("Screen capture (WGC)", graphics_capture()),
        ("Screen capture (DXGI)", desktop_duplication()),
        ("UI Automation", ui_automation()),
        ("Input hooks", input_hooks()),
        ("DPI and monitors", monitors()),
        ("Settings", settings(paths)),
        ("Daemon", daemon(paths, pipe_name).await),
        ("AI clients", clients()),
    ];
    say(&format!("{} {}\n", product::NAME, product::VERSION));
    let mut failures = 0;
    for (name, outcome) in checks {
        let (tag, detail, fix) = match outcome {
            Pass(detail) => ("ok  ", detail, None),
            Note(detail, fix) => ("note", detail, Some(fix)),
            Fail(detail, fix) => {
                failures += 1;
                ("FAIL", detail, Some(fix))
            }
        };
        say(&format!("[{tag}] {name:<22} {detail}"));
        if let Some(fix) = fix {
            say(&format!("       {:<22} fix: {fix}", ""));
        }
    }
    say(&match failures {
        0 => "\nNo failures.".to_owned(),
        n => format!("\n{n} check(s) failed."),
    });
    failures == 0
}

fn windows_version() -> Outcome {
    match probe::windows_build() {
        Ok(build) if build >= probe::MIN_BUILD => Pass(format!("build {build}")),
        Ok(build) => Fail(
            format!("build {build} is too old"),
            "install Windows 10 version 2004 or newer".into(),
        ),
        Err(e) => Fail(e.to_string(), "run Windows Update".into()),
    }
}

fn graphics_capture() -> Outcome {
    let fix = "update Windows and the graphics driver";
    match probe::graphics_capture_supported() {
        Ok(true) => Pass("supported".into()),
        Ok(false) => Fail("not supported".into(), fix.into()),
        Err(e) => Fail(e.to_string(), fix.into()),
    }
}

fn desktop_duplication() -> Outcome {
    let fix = "unlock the screen, close remote desktop sessions, update the graphics driver";
    match probe::desktop_duplication_outputs() {
        Ok(0) => Fail("no display output found".into(), fix.into()),
        Ok(n) => Pass(format!("opened on {n} display(s)")),
        Err(e) => Fail(e.to_string(), fix.into()),
    }
}

fn ui_automation() -> Outcome {
    match probe::ui_automation(Duration::from_secs(3)) {
        Ok(()) => Pass("desktop element readable".into()),
        Err(e) => Fail(e.to_string(), "close frozen apps or sign out and in".into()),
    }
}

fn input_hooks() -> Outcome {
    let fix = "allow this program in your security software".to_owned();
    if let Err(e) = hooks::install(|_| {}) {
        return Fail(e.to_string(), fix);
    }
    match hooks::probe() {
        (true, true) => Pass("mouse and keyboard hooks see input".into()),
        (mouse, _) => {
            let which = if mouse { "keyboard" } else { "mouse" };
            Fail(format!("the {which} hook sees no input"), fix)
        }
    }
}

fn monitors() -> Outcome {
    let fix = "clear any DPI override in the program's Compatibility settings";
    if !dpi::is_per_monitor_v2() {
        return Fail("not Per-Monitor V2 aware".into(), fix.into());
    }
    match dpi::monitors() {
        Ok(monitors) => Pass(
            monitors
                .iter()
                .map(|m| {
                    let b = m.bounds;
                    let scale = m.dpi * 100 / 96;
                    let (w, h) = (b.width(), b.height());
                    format!("{w}x{h} at {},{} {scale}%", b.left, b.top)
                })
                .collect::<Vec<_>>()
                .join("; "),
        ),
        Err(e) => Fail(e.to_string(), fix.into()),
    }
}

fn settings(paths: &Paths) -> Outcome {
    let file = &paths.config_file;
    match Config::load(file) {
        Ok(_) if file.exists() => Pass(file.display().to_string()),
        Ok(_) => Pass("defaults (no settings file)".into()),
        Err(e) => Fail(e.to_string(), "correct or delete that file".into()),
    }
}

/// Starts the daemon if needed; that is what a client would do.
async fn daemon(paths: &Paths, pipe_name: &str) -> Outcome {
    let fix = format!(
        "run `{} stop --daemon`, try again, then read {}",
        product::SLUG,
        paths.log_dir.display()
    );
    let ask = async {
        // As an agent, so that a version mismatch shows up here.
        let client = Client::connect_or_start(pipe_name, Role::Agent).await?;
        client.call(Request::Status).await
    };
    match ask.await {
        Ok(Response::Status(s)) => Pass(format!("version {}, pid {}", s.version, s.pid)),
        Ok(_) => Fail("unexpected answer".into(), fix),
        Err(e) => Fail(e.to_string(), fix),
    }
}

fn clients() -> Outcome {
    let found: Vec<&str> = ClientApp::ALL
        .into_iter()
        .filter(|client| {
            let text = client
                .config_file()
                .and_then(|f| Ok(std::fs::read_to_string(f)?));
            text.is_ok_and(|text| client.is_registered(&text))
        })
        .map(ClientApp::label)
        .collect();
    if found.is_empty() {
        Note(
            "not registered with any known client".into(),
            format!(
                "{} connect <claude-desktop|claude-code|codex|cursor>",
                product::SLUG
            ),
        )
    } else {
        Pass(format!("registered with {}", found.join(", ")))
    }
}
