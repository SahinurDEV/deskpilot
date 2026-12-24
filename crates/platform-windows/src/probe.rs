//! Read-only checks that this computer offers what the daemon needs.

use crate::os_error;
use dp_core::{Error, Result};
use std::sync::mpsc;
use std::time::Duration;
use windows::Graphics::Capture::GraphicsCaptureSession;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::{HMODULE, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_NOT_FOUND, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
};
use windows::core::Interface;

/// Windows 10 version 2004, the first with `WDA_EXCLUDEFROMCAPTURE`.
pub const MIN_BUILD: u32 = 19041;

/// Windows build number, unaffected by compatibility settings.
pub fn windows_build() -> Result<u32> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a live structure with its size field set.
    unsafe { RtlGetVersion(&mut info) }
        .ok()
        .map_err(os_error("RtlGetVersion"))?;
    Ok(info.dwBuildNumber)
}

pub fn graphics_capture_supported() -> Result<bool> {
    GraphicsCaptureSession::IsSupported().map_err(os_error("GraphicsCaptureSession::IsSupported"))
}

/// Opens and closes a Desktop Duplication session on every output. Returns
/// how many outputs worked.
pub fn desktop_duplication_outputs() -> Result<usize> {
    // SAFETY: creates a COM object; no preconditions.
    let factory: IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.map_err(os_error("CreateDXGIFactory1"))?;
    let mut working = 0;
    for index in 0.. {
        // SAFETY: a method call on a live COM object.
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(os_error("EnumAdapters1")(e)),
        };
        working += duplicate_outputs(&adapter)?;
    }
    Ok(working)
}

fn duplicate_outputs(adapter: &IDXGIAdapter1) -> Result<usize> {
    let mut device: Option<ID3D11Device> = None;
    for index in 0.. {
        // SAFETY: a method call on a live COM object.
        let output = match unsafe { adapter.EnumOutputs(index) } {
            Ok(output) => output,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => return Ok(index as usize),
            Err(e) => return Err(os_error("EnumOutputs")(e)),
        };
        if device.is_none() {
            // SAFETY: the adapter is live and `device` is a live out value.
            unsafe {
                D3D11CreateDevice(
                    adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    None,
                )
            }
            .map_err(os_error("D3D11CreateDevice"))?;
        }
        let output: IDXGIOutput1 = output.cast().map_err(os_error("IDXGIOutput1"))?;
        let Some(device) = &device else {
            continue; // created above
        };
        // SAFETY: both objects are live and belong to the same adapter.
        unsafe { output.DuplicateOutput(device) }.map_err(os_error("DuplicateOutput"))?;
    }
    Ok(0)
}

/// Reads the UI Automation root element on a separate thread, so a hung
/// provider cannot hang the caller.
pub fn ui_automation(timeout: Duration) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The receiver may have given up; then nobody needs the answer.
        let _ = tx.send(ui_automation_here());
    });
    rx.recv_timeout(timeout)
        .unwrap_or(Err(Error::Timeout("UI Automation")))
}

fn ui_automation_here() -> Result<()> {
    // SAFETY: first COM call on this new thread; paired with CoUninitialize.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(os_error("CoInitializeEx"))?;
    let check = || {
        // SAFETY: COM is initialised on this thread.
        let automation: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
                .map_err(os_error("CoCreateInstance(CUIAutomation)"))?;
        // SAFETY: method calls on live COM objects.
        unsafe {
            automation
                .GetRootElement()
                .and_then(|root| root.CurrentControlType())
        }
        .map(drop)
        .map_err(os_error("GetRootElement"))
    };
    let result = check();
    // SAFETY: balances CoInitializeEx; `check` has dropped its COM objects.
    unsafe { CoUninitialize() };
    result
}

/// Installs and at once removes the low-level input hooks.
pub fn input_hooks() -> Result<()> {
    for kind in [WH_KEYBOARD_LL, WH_MOUSE_LL] {
        // SAFETY: `pass_on` has the required signature and lives as long as
        // the program.
        let hook = unsafe { SetWindowsHookExW(kind, Some(pass_on), None, 0) }
            .map_err(os_error("SetWindowsHookExW"))?;
        // SAFETY: `hook` was just installed and is removed exactly once.
        unsafe { UnhookWindowsHookEx(hook) }.map_err(os_error("UnhookWindowsHookEx"))?;
    }
    Ok(())
}

unsafe extern "system" fn pass_on(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwards the arguments exactly as Windows supplied them.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
