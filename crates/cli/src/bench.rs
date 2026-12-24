//! `bench`: measures the parts whose speed matters, in this process.

use crate::say;
use anyhow::Context;
use dp_core::config::{CaptureApi, Config};
use dp_core::geometry::View;
use dp_core::platform::{Desktop, Eyes, Frame, UiTree};
use dp_engine::picture;
use dp_platform_windows::capture::Capture;
use dp_platform_windows::desktop::WindowsDesktop;
use dp_platform_windows::dpi;
use dp_platform_windows::uia::Automation;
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
    let exe = std::env::current_exe()?;
    let size = std::fs::metadata(exe)?.len() as f64 / 1e6;
    say(&format!("\nexecutable: {size:.1} MB (target < 15)"));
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
