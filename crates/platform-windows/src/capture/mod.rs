//! Screen capture. Two backends; one source per monitor, opened on first use
//! and kept warm.

mod dxgi;
mod gpu;
mod wgc;

use crate::dpi;
use dp_core::config::CaptureApi;
use dp_core::geometry::{Monitor, Rect};
use dp_core::platform::{Eyes, Frame};
use dp_core::{Error, Result};
use std::time::Duration;

trait Source: Send {
    fn bounds(&self) -> Rect;
    fn changes(&mut self, timeout: Duration) -> Result<Vec<Rect>>;
    /// `area` lies inside `bounds`.
    fn image(&mut self, area: Rect, pixels: &mut Vec<u8>) -> Result<()>;
}

pub struct Capture {
    api: CaptureApi,
    sources: Vec<Box<dyn Source>>,
}

impl Capture {
    pub fn new(api: CaptureApi) -> Self {
        Self {
            api,
            sources: Vec::new(),
        }
    }

    fn open(&self, bounds: Rect) -> Result<Box<dyn Source>> {
        let dxgi = || dxgi::Duplication::open(bounds).map(|s| Box::new(s) as Box<dyn Source>);
        let wgc = || wgc::Session::open(bounds).map(|s| Box::new(s) as Box<dyn Source>);
        match self.api {
            CaptureApi::Dxgi => dxgi(),
            CaptureApi::Wgc => wgc(),
            CaptureApi::Auto => dxgi().or_else(|first| {
                wgc().map_err(|second| Error::Capture(format!("{first}; {second}")))
            }),
        }
    }

    /// Runs `work` on the monitor that shows most of `area`, and once more on
    /// a fresh source if the old one broke (mode change, lock screen).
    fn with_source<T>(
        &mut self,
        area: Rect,
        mut work: impl FnMut(&mut dyn Source) -> Result<T>,
    ) -> Result<T> {
        let shown = |m: &Monitor| m.bounds.intersect(&area).map_or(0, |r| r.area());
        let bounds = dpi::monitors()?
            .iter()
            .max_by_key(|m| (shown(m), m.primary))
            .map(|m| m.bounds)
            .ok_or_else(|| Error::Capture("no monitor is connected".into()))?;
        if let Some(i) = self.sources.iter().position(|s| s.bounds() == bounds) {
            if let Ok(value) = work(self.sources[i].as_mut()) {
                return Ok(value);
            }
            self.sources.remove(i);
        }
        let mut source = self.open(bounds)?;
        let value = work(source.as_mut())?;
        self.sources.push(source);
        Ok(value)
    }
}

impl Eyes for Capture {
    fn monitors(&self) -> Result<Vec<Monitor>> {
        dpi::monitors()
    }

    fn changes(&mut self, area: Rect, timeout: Duration) -> Result<Vec<Rect>> {
        self.with_source(area, |s| s.changes(timeout))
    }

    fn image(&mut self, area: Rect, into: &mut Frame) -> Result<()> {
        self.with_source(area, |s| {
            let clipped = area
                .intersect(&s.bounds())
                .ok_or_else(|| Error::Capture("the area is not on any monitor".into()))?;
            into.bounds = clipped;
            s.image(clipped, &mut into.pixels)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an unlocked desktop, like every capture.
    #[test]
    fn both_backends_see_the_same_static_corner_size() {
        let monitor = dpi::monitors().unwrap().remove(0).bounds;
        let area = Rect::new(
            monitor.left,
            monitor.top,
            monitor.left + 320,
            monitor.top + 200,
        );
        for api in [CaptureApi::Dxgi, CaptureApi::Wgc] {
            let mut capture = Capture::new(api);
            let mut frame = Frame::default();
            capture.image(area, &mut frame).unwrap();
            assert_eq!(frame.bounds, area, "{api:?}");
            assert_eq!(frame.pixels.len(), 320 * 200 * 4, "{api:?}");
            let wait = Duration::from_millis(5);
            for r in capture.changes(area, wait).unwrap() {
                assert!(r.intersect(&monitor) == Some(r), "{api:?}: {r:?}");
            }
        }
    }
}
