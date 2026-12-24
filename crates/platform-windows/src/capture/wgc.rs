//! Windows Graphics Capture. Pushes every frame, so it costs more while the
//! screen is busy, but it also handles rotated monitors.

use super::Source;
use super::gpu::{Gpu, find_output};
use crate::os_error;
use dp_core::geometry::Rect;
use dp_core::{Error, Result};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, factory};

const FIRST_FRAME: Duration = Duration::from_millis(1000);

#[derive(Default)]
struct Shared {
    /// Held until the next one arrives, which leaves a buffer for Windows.
    latest: Mutex<(Option<Direct3D11CaptureFrame>, u64)>,
    arrived: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, (Option<Direct3D11CaptureFrame>, u64)> {
        self.latest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until more than `seen` frames have arrived.
    fn wait(
        &self,
        seen: u64,
        timeout: Duration,
    ) -> MutexGuard<'_, (Option<Direct3D11CaptureFrame>, u64)> {
        self.arrived
            .wait_timeout_while(self.lock(), timeout, |(_, count)| *count <= seen)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

pub struct Session {
    bounds: Rect,
    gpu: Gpu,
    shared: Arc<Shared>,
    seen: u64,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

impl Session {
    pub fn open(bounds: Rect) -> Result<Self> {
        let (adapter, _, desc) = find_output(bounds)?;
        let gpu = Gpu::new(&adapter, bounds)?;
        let failed = |call| move |e| os_error(call)(e);
        let dxgi: IDXGIDevice = gpu.device.cast().map_err(failed("IDXGIDevice"))?;
        // SAFETY: `dxgi` is a live device.
        let device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|d| d.cast())
            .map_err(failed("CreateDirect3D11DeviceFromDXGIDevice"))?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(failed("IGraphicsCaptureItemInterop"))?;
        // SAFETY: the monitor handle was just reported by DXGI.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(desc.Monitor) }
            .map_err(failed("CreateForMonitor"))?;
        let size = item.Size().map_err(failed("GraphicsCaptureItem::Size"))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )
        .map_err(failed("CreateFreeThreaded"))?;

        let shared = Arc::new(Shared::default());
        let sink = Arc::clone(&shared);
        pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, _>::new(
            move |pool, _| {
                if let Some(pool) = pool.as_ref() {
                    let frame = pool.TryGetNextFrame()?;
                    let mut latest = sink.lock();
                    if let Some(old) = latest.0.replace(frame) {
                        old.Close()?;
                    }
                    latest.1 += 1;
                    sink.arrived.notify_all();
                }
                Ok(())
            },
        ))
        .map_err(failed("FrameArrived"))?;
        let session = pool
            .CreateCaptureSession(&item)
            .map_err(failed("CreateCaptureSession"))?;
        // Both are cosmetic and missing on older Windows versions.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture().map_err(failed("StartCapture"))?;
        Ok(Self {
            bounds,
            gpu,
            shared,
            seen: 0,
            pool,
            session,
        })
    }
}

impl Source for Session {
    fn bounds(&self) -> Rect {
        self.bounds
    }

    /// This API does not say what changed on all supported versions, so every
    /// frame counts as a change of the whole monitor.
    fn changes(&mut self, timeout: Duration) -> Result<Vec<Rect>> {
        let count = self.shared.wait(self.seen, timeout).1;
        let changed = count > self.seen;
        self.seen = count;
        Ok(if changed { vec![self.bounds] } else { vec![] })
    }

    fn image(&mut self, area: Rect, pixels: &mut Vec<u8>) -> Result<()> {
        let latest = self.shared.wait(0, FIRST_FRAME);
        let frame = latest
            .0
            .as_ref()
            .ok_or_else(|| Error::Capture("no frame arrived".into()))?;
        let texture: ID3D11Texture2D = frame
            .Surface()
            .and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>())
            // SAFETY: a method call on a live COM object.
            .and_then(|access| unsafe { access.GetInterface() })
            .map_err(os_error("Direct3D11CaptureFrame::Surface"))?;
        self.gpu.read(&texture, self.bounds, area, pixels)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Closing can only fail if already closed.
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
