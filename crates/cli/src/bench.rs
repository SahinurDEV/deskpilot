//! `bench`: measures the parts whose speed matters, in this process.

use crate::say;
use anyhow::Context;
use dp_core::config::{CaptureApi, Config};
use dp_core::geometry::{Point, Rect, View};
use dp_core::platform::{
    Desktop, Eyes, Frame, Input, InputDriver, Light, MouseButton, Physical, Shape, Ui, UiTree,
};
use dp_core::product;
use dp_core::protocol::SessionState;
use dp_daemon::safety::Safety;
use dp_engine::picture;
use dp_platform_windows::capture::Capture;
use dp_platform_windows::desktop::WindowsDesktop;
use dp_platform_windows::testwin::{Events, TestWindow};
use dp_platform_windows::uia::Automation;
use dp_platform_windows::{dpi, process};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Sorted samples in milliseconds.
struct Samples(Vec<f64>);

impl Samples {
    fn collect(
        count: usize,
        mut work: impl FnMut() -> anyhow::Result<Duration>,
    ) -> anyhow::Result<Self> {
        let mut all = Vec::with_capacity(count);
        for _ in 0..count {
            all.push(work()?.as_secs_f64() * 1000.0);
        }
        all.sort_by(f64::total_cmp);
        Ok(Self(all))
    }

    fn at(&self, percent: usize) -> f64 {
        let index = (self.0.len() * percent).div_ceil(100).saturating_sub(1);
        self.0.get(index).copied().unwrap_or(f64::NAN)
    }
}

fn header() {
    say(&format!(
        "{:<44} {:>8} {:>8} {:>8} {:>9}",
        "milliseconds", "p50", "p95", "max", "target"
    ));
}

fn report(name: &str, samples: &Samples, target: f64) {
    let (p50, p95, max) = (samples.at(50), samples.at(95), samples.at(100));
    let verdict = if p95 < target { "ok" } else { "MISSED" };
    say(&format!(
        "{name:<44} {p50:>8.2} {p95:>8.2} {max:>8.2} {:>9} {verdict}",
        format!("< {target}")
    ));
}

fn timed<T>(work: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<Duration> {
    let start = Instant::now();
    work()?;
    Ok(start.elapsed())
}

pub fn run(config: &Config) -> anyhow::Result<()> {
    let monitor = dpi::monitors()?
        .into_iter()
        .find(|m| m.primary)
        .context("no primary monitor")?
        .bounds;
    let view = View::fit(monitor, config.screen.image_long_edge);
    header();
    for (name, api) in [("DXGI", CaptureApi::Dxgi), ("WGC", CaptureApi::Wgc)] {
        let mut capture = Capture::new(api);
        let mut frame = Frame::default();
        capture.image(monitor, &mut frame)?; // opens and warms up
        let samples = Samples::collect(150, || {
            timed(|| {
                capture.image(monitor, &mut frame)?;
                Ok(picture::encode(&frame, &view, config.screen.image_quality)?)
            })
        })?;
        let label = format!("frame to {}x{} JPEG, {name}", view.width, view.height);
        report(&label, &samples, 30.0);
        let read = Samples::collect(50, || timed(|| Ok(capture.image(monitor, &mut frame)?)))?;
        say(&format!(
            "  of which reading the screen {:>24.2} {:>8.2}",
            read.at(50),
            read.at(95)
        ));
    }
    elements()?;
    input(config)?;
    idle()?;
    let exe = std::env::current_exe()?;
    let size = std::fs::metadata(exe)?.len() as f64 / 1e6;
    say(&format!("\nexecutable: {size:.1} MB (target < 15)"));
    Ok(())
}

/// Draws nothing.
struct NoUi;

impl Ui for NoUi {
    fn light(&self, _: Light) {}
    fn step(&self, _: &str) {}
    fn pointer(&self, _: Point) {}
    fn highlight(&self, _: Option<Rect>) {}
    fn annotate(&self, _: Vec<Shape>, _: Duration) {}
    fn confirm(&self, _: &str, _: Duration, _: &dyn Fn() -> bool) -> bool {
        false
    }
}

/// Waits until the test window reports something new.
fn await_event(window: &TestWindow, changed: impl Fn(Events) -> bool) -> anyhow::Result<()> {
    let start = Instant::now();
    while !changed(window.events()) {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(2),
            "the test window did not receive the input"
        );
        std::thread::yield_now();
    }
    Ok(())
}

/// Clicks, and stopping, measured on a small window of our own.
fn input(config: &Config) -> anyhow::Result<()> {
    let window = TestWindow::open("DeskPilot bench", Point { x: 160, y: 160 })?;
    std::thread::sleep(Duration::from_millis(300));
    let safety = Safety::new(Arc::new(NoUi), &config.safety);
    let session = safety.control.connect();

    let button = window.count_button();
    let click = [
        Input::Move(button),
        Input::Button(MouseButton::Left, true),
        Input::Button(MouseButton::Left, false),
    ];
    let mut sending = Vec::new();
    let clicks = Samples::collect(100, || {
        std::thread::sleep(Duration::from_millis(5));
        let before = window.events().counted;
        let in_use = session.acquire().map_err(|f| anyhow::anyhow!(f.message))?;
        let grant = in_use.grant;
        let start = Instant::now();
        safety
            .input
            .send(&click, &|| safety.control.is_live(grant))?;
        sending.push(start.elapsed().as_secs_f64() * 1000.0);
        await_event(&window, |e| e.counted != before)?;
        Ok(start.elapsed())
    })?;
    report("click: request to received by the app", &clicks, 10.0);
    sending.sort_by(f64::total_cmp);
    let sending = Samples(sending);
    say(&format!(
        "  of which handing it to Windows {:>21.2} {:>8.2}",
        sending.at(50),
        sending.at(95)
    ));

    // The hook cannot be fed real key presses by a program, so this starts
    // where the hook hands over what it saw.
    let on_physical = safety.on_physical();
    let blank = window.on_screen(Point { x: 600, y: 230 });
    let escape = |down| on_physical(Physical::Key { escape: true, down });
    let stops = Samples::collect(50, || {
        let before = window.events();
        let in_use = session.acquire().map_err(|f| anyhow::anyhow!(f.message))?;
        let grant = in_use.grant;
        let hold = [Input::Move(blank), Input::Button(MouseButton::Left, true)];
        safety
            .input
            .send(&hold, &|| safety.control.is_live(grant))?;
        await_event(&window, |e| e.pressed != before.pressed)?;
        let start = Instant::now();
        escape(true);
        escape(false);
        escape(true);
        await_event(&window, |e| e.released != before.released)?;
        let took = start.elapsed();
        escape(false);
        std::thread::sleep(Duration::from_millis(5));
        anyhow::ensure!(
            session.state() == SessionState::StoppedByUser,
            "double Esc did not stop the session"
        );
        safety.control.allow_again();
        Ok(took)
    })?;
    report("double Esc: hook to held button released", &stops, 50.0);
    Ok(())
}

/// Processor use of a daemon that nobody talks to.
fn idle() -> anyhow::Result<()> {
    const WATCH: Duration = Duration::from_secs(10);
    let tag = format!("bench-{}", std::process::id());
    let home = std::env::temp_dir().join(format!("{}-{tag}", product::SLUG));
    std::fs::create_dir_all(&home)?;
    let run = |arguments: &[&str]| {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args(arguments)
            .env(product::ENV_HOME, &home)
            .env(product::ENV_INSTANCE, &tag)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        anyhow::Ok(command)
    };
    let mut daemon = run(&["daemon"])?.spawn()?;
    std::thread::sleep(Duration::from_secs(2)); // start-up is not idling
    let before = process::cpu_time(&daemon);
    std::thread::sleep(WATCH);
    let after = process::cpu_time(&daemon);
    run(&["stop", "--daemon"])?.status()?;
    daemon.wait()?;
    let _ = std::fs::remove_dir_all(&home);
    let used = after?.saturating_sub(before?);
    let percent = used.as_secs_f64() / WATCH.as_secs_f64() * 100.0;
    let verdict = if percent < 1.0 { "ok" } else { "MISSED" };
    say(&format!(
        "\nidle daemon: {percent:.2} % of one processor core over {} s (target < 1) {verdict}",
        WATCH.as_secs()
    ));
    Ok(())
}

fn elements() -> anyhow::Result<()> {
    let tree = Automation::default();
    let mut windows = WindowsDesktop.windows();
    windows.retain(|w| !w.title.is_empty() && w.opaque);
    let mut apps = std::collections::HashSet::new();
    windows.retain(|w| apps.insert(w.app.clone()));
    for w in windows.iter().take(6) {
        let Ok(count) = tree.elements(w.id).map(|e| e.len()) else {
            say(&format!("elements of {:<32} did not answer", w.app));
            continue;
        };
        let samples = Samples::collect(20, || timed(|| Ok(tree.elements(w.id)?)))?;
        report(&format!("{count} elements of {}", w.app), &samples, 100.0);
    }
    Ok(())
}
