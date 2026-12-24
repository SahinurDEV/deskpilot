//! DPI awareness and monitor layout.

use crate::os_error;
use dp_core::Result;
use dp_core::geometry::{Monitor, Rect};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
    GetThreadDpiAwarenessContext, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

/// Makes coordinates physical pixels. Call first thing in `main`.
pub fn enable_per_monitor_v2() -> Result<()> {
    if is_per_monitor_v2() {
        return Ok(());
    }
    // SAFETY: takes a predefined constant and has no other preconditions.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .map_err(os_error("SetProcessDpiAwarenessContext"))
}

pub fn is_per_monitor_v2() -> bool {
    // SAFETY: both calls only read and compare context values.
    unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
    }
    .as_bool()
}

pub fn monitors() -> Result<Vec<Monitor>> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` matches the expected signature, and the pointer to
    // `handles` is only used during this synchronous call.
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM((&raw mut handles) as isize),
        )
    }
    .ok()
    .map_err(os_error("EnumDisplayMonitors"))?;
    handles.into_iter().map(describe).collect()
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the pointer to the vector owned by `monitors`, which
    // waits for this callback and does not touch the vector meanwhile.
    unsafe { (*(data.0 as *mut Vec<HMONITOR>)).push(monitor) };
    true.into()
}

fn describe(monitor: HMONITOR) -> Result<Monitor> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a live structure with its size field set.
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .ok()
        .map_err(os_error("GetMonitorInfoW"))?;
    let (mut x, mut y) = (0, 0);
    // SAFETY: `x` and `y` are live out values.
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) }
        .map_err(os_error("GetDpiForMonitor"))?;
    let r = info.rcMonitor;
    Ok(Monitor {
        bounds: Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        },
        dpi: x,
        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}
