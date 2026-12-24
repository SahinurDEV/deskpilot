//! Desktop Duplication. Windows collects changes between our calls, so
//! nothing runs while nobody asks.

use super::Source;
use super::gpu::{Gpu, find_output, texture};
use crate::os_error;
use dp_core::geometry::Rect;
use dp_core::{Error, Result};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_MOVE_RECT, IDXGIOutput1,
    IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::Interface;

/// How long the first picture may take.
const FIRST_FRAME: Duration = Duration::from_millis(500);

pub struct Duplication {
    bounds: Rect,
    gpu: Gpu,
    duplication: IDXGIOutputDuplication,
    /// Copy of the newest frame; frames themselves must be returned quickly.
    latest: ID3D11Texture2D,
    has_picture: bool,
    pending: Vec<Rect>,
}

impl Duplication {
    pub fn open(bounds: Rect) -> Result<Self> {
        let (adapter, output, desc) = find_output(bounds)?;
        if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
            && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED
        {
            // Frames would arrive unrotated. The other backend handles it.
            return Err(Error::Capture("rotated monitor".into()));
        }
        let gpu = Gpu::new(&adapter, bounds)?;
        let output: IDXGIOutput1 = output.cast().map_err(os_error("IDXGIOutput1"))?;
        // SAFETY: the device was created on the adapter of this output.
        let duplication =
            unsafe { output.DuplicateOutput(&gpu.device) }.map_err(os_error("DuplicateOutput"))?;
        let latest = texture(&gpu.device, bounds, false)?;
        Ok(Self {
            bounds,
            gpu,
            duplication,
            latest,
            has_picture: false,
            pending: Vec::new(),
        })
    }

    /// Takes over the next frame. `false` means none came in time.
    fn advance(&mut self, timeout: Duration) -> Result<bool> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let millis = timeout.as_micros().div_ceil(1000) as u32;
        // SAFETY: the out values live through the call, and no frame is held.
        match unsafe {
            self.duplication
                .AcquireNextFrame(millis, &mut info, &mut resource)
        } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(e) => return Err(os_error("AcquireNextFrame")(e)),
        }
        // Without a present time only the mouse pointer moved.
        let result = if info.LastPresentTime != 0 || !self.has_picture {
            self.take(&info, resource)
        } else {
            Ok(())
        };
        // SAFETY: pairs with the successful AcquireNextFrame above.
        unsafe { self.duplication.ReleaseFrame() }.map_err(os_error("ReleaseFrame"))?;
        result.map(|()| true)
    }

    fn take(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
    ) -> Result<()> {
        let frame: ID3D11Texture2D = resource
            .ok_or_else(|| Error::Capture("empty frame".into()))?
            .cast()
            .map_err(os_error("ID3D11Texture2D"))?;
        // SAFETY: both textures belong to this device and match in size and
        // format, because duplication always delivers B8G8R8A8.
        unsafe { self.gpu.context.CopyResource(&self.latest, &frame) };
        if info.LastPresentTime != 0 {
            self.has_picture = true;
        }
        let areas = self.changed_areas(info.TotalMetadataBufferSize)?;
        self.pending.extend(areas);
        Ok(())
    }

    fn changed_areas(&self, bytes: u32) -> Result<Vec<Rect>> {
        if bytes == 0 {
            return Ok(Vec::new());
        }
        let count = |size: usize| (bytes as usize).div_ceil(size);
        let mut moves =
            vec![DXGI_OUTDUPL_MOVE_RECT::default(); count(size_of::<DXGI_OUTDUPL_MOVE_RECT>())];
        let mut dirty = vec![RECT::default(); count(size_of::<RECT>())];
        let (mut moved, mut used) = (0, 0);
        // SAFETY: a frame is held, and each size describes its buffer.
        unsafe {
            self.duplication
                .GetFrameMoveRects(
                    size_of_val(moves.as_slice()) as u32,
                    moves.as_mut_ptr(),
                    &mut moved,
                )
                .and_then(|()| {
                    self.duplication.GetFrameDirtyRects(
                        size_of_val(dirty.as_slice()) as u32,
                        dirty.as_mut_ptr(),
                        &mut used,
                    )
                })
        }
        .map_err(os_error("GetFrameDirtyRects"))?;
        moves.truncate(moved as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>());
        dirty.truncate(used as usize / size_of::<RECT>());
        let (x, y) = (self.bounds.left, self.bounds.top);
        Ok(moves
            .iter()
            .map(|m| &m.DestinationRect)
            .chain(&dirty)
            .filter_map(|r| {
                Rect::new(r.left + x, r.top + y, r.right + x, r.bottom + y).intersect(&self.bounds)
            })
            .collect())
    }
}

impl Source for Duplication {
    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn changes(&mut self, timeout: Duration) -> Result<Vec<Rect>> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let more = self.advance(left)?;
            // Pointer movement alone is not a change: keep waiting.
            if !self.pending.is_empty() || !more {
                return Ok(std::mem::take(&mut self.pending));
            }
        }
    }

    fn image(&mut self, area: Rect, pixels: &mut Vec<u8>) -> Result<()> {
        let deadline = Instant::now() + FIRST_FRAME;
        // Catch up with everything already on screen. Each pass takes one
        // frame, and a busy screen may always have another, hence the limit.
        for _ in 0..3 {
            if !self.advance(Duration::ZERO)? {
                break;
            }
        }
        while !self.has_picture && Instant::now() < deadline {
            if !self.advance(Duration::from_millis(50))? {
                // An unchanged screen still delivers one complete frame.
                self.has_picture = true;
            }
        }
        self.gpu.read(&self.latest, self.bounds, area, pixels)
    }
}
