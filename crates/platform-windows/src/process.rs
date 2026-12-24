//! Starting the daemon as an independent background process.

use dp_core::{Error, Result};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, FILETIME, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation,
};
use windows::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, GetProcessTimes,
};

/// Processor time a child process has used so far.
pub fn cpu_time(child: &std::process::Child) -> Result<Duration> {
    use std::os::windows::io::AsRawHandle;
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the handle belongs to `child`, and the four values live
    // through the call.
    unsafe { GetProcessTimes(HANDLE(child.as_raw_handle()), created, exited, kernel, user) }
        .map_err(|e| Error::Os {
            call: "GetProcessTimes",
            message: e.message(),
        })?;
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // In units of 100 nanoseconds.
    Ok(Duration::from_nanos(
        (ticks(times[2]) + ticks(times[3])) * 100,
    ))
}

/// Starts a hidden process that outlives this one and shares nothing with it.
pub fn spawn_detached(exe: &Path, args: &[&str], working_dir: &Path) -> Result<()> {
    stop_sharing_stdio();
    let base = CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0;
    let spawn = |flags: u32| {
        Command::new(exe)
            .args(args)
            .current_dir(working_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    // Some clients kill their whole job when they exit. Leave it if allowed.
    match spawn(base | CREATE_BREAKAWAY_FROM_JOB.0) {
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32) => spawn(base),
        other => other,
    }
    .map(drop)
    .map_err(|e| Error::io(format!("cannot start {}", exe.display()), e))
}

/// Opens a text file for the user to edit.
pub fn open_in_editor(file: &Path) -> Result<()> {
    Command::new("notepad.exe")
        .arg(file)
        .spawn()
        .map(drop)
        .map_err(|e| Error::io("cannot start Notepad", e))
}

/// Windows children inherit every inheritable handle, even with redirected
/// stdio. Without this the daemon would keep the MCP client's pipes open and
/// the client would never see our stdout close.
fn stop_sharing_stdio() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: only reads this process's handle table entry.
        let Ok(handle) = (unsafe { GetStdHandle(which) }) else {
            continue;
        };
        if !handle.is_invalid() {
            // SAFETY: the standard handles stay open for the whole process.
            // Failure means there is no real handle here, so none to inherit.
            let _ =
                unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, Default::default()) };
        }
    }
}
