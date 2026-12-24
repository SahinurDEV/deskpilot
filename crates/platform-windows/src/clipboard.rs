//! Clipboard text.

use crate::os_error;
use dp_core::{Error, Result};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

const FORMAT: u32 = CF_UNICODETEXT.0 as u32;

/// Open access to the clipboard, closed when dropped.
struct Opened;

impl Opened {
    fn new() -> Result<Self> {
        for _ in 0..20 {
            // SAFETY: no preconditions; closed by Drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            // Another program is using it for a moment.
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(Error::Timeout("the clipboard"))
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: this value exists only while the clipboard is open.
        let _ = unsafe { CloseClipboard() };
    }
}

/// `None` if it holds no text.
pub fn read() -> Result<Option<String>> {
    let _open = Opened::new()?;
    // SAFETY: the clipboard is open.
    if unsafe { IsClipboardFormatAvailable(FORMAT) }.is_err() {
        return Ok(None);
    }
    // SAFETY: the clipboard is open and owns the memory. It is locked while
    // read, and its size limits the slice.
    unsafe {
        let handle = GetClipboardData(FORMAT).map_err(os_error("GetClipboardData"))?;
        let memory = windows::Win32::Foundation::HGLOBAL(handle.0);
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return Ok(None);
        }
        let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
        let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        let _ = GlobalUnlock(memory);
        Ok(Some(text))
    }
}

pub fn write(text: &str) -> Result<()> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let _open = Opened::new()?;
    // SAFETY: the memory is allocated with room for `units` and locked while
    // written. On success the clipboard takes ownership of it.
    unsafe {
        let memory =
            GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).map_err(os_error("GlobalAlloc"))?;
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return Err(Error::Timeout("the clipboard memory"));
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), start, units.len());
        let _ = GlobalUnlock(memory);
        EmptyClipboard().map_err(os_error("EmptyClipboard"))?;
        SetClipboardData(FORMAT, Some(HANDLE(memory.0))).map_err(os_error("SetClipboardData"))?;
    }
    Ok(())
}
