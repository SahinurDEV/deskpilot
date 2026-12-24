//! Starting the daemon as an independent background process.

use dp_core::{Error, Result};
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FILETIME, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetProcessTimes, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::core::{HSTRING, PWSTR};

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

/// Starts a hidden process that outlives this one and shares nothing with
/// it: no window, no input or output, and none of our open handles. A handle
/// passed on would keep the pipes of whoever started us open for as long as
/// the new process lives.
pub fn spawn_detached(exe: &Path, args: &[&str], working_dir: &Path) -> Result<()> {
    let quoted = |text: &str| format!("\"{text}\"");
    let mut line = quoted(&exe.to_string_lossy());
    for arg in args {
        // Only plain words are ever passed, so no escaping rules apply.
        debug_assert!(!arg.contains(['"', ' ', '\\']));
        line.push(' ');
        line.push_str(arg);
    }
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let dir = HSTRING::from(working_dir.as_os_str());
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let base = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
    let mut spawn = |flags| {
        let mut created = PROCESS_INFORMATION::default();
        // SAFETY: the command line is a writable, NUL-terminated buffer, as
        // required; every pointer outlives the call. Handles are not
        // inherited. The two returned handles are closed at once.
        unsafe {
            CreateProcessW(
                None,
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags,
                None,
                &dir,
                &startup,
                &mut created,
            )?;
            let _ = CloseHandle(created.hThread);
            let _ = CloseHandle(created.hProcess);
        }
        windows::core::Result::Ok(())
    };
    // Some clients kill their whole job when they exit. Leave it if allowed.
    match spawn(base | CREATE_BREAKAWAY_FROM_JOB) {
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => spawn(base),
        other => other,
    }
    .map_err(|e| Error::Os {
        call: "CreateProcessW",
        message: format!("cannot start {}: {}", exe.display(), e.message()),
    })
}

/// Opens a text file for the user to edit.
pub fn open_in_editor(file: &Path) -> Result<()> {
    Command::new("notepad.exe")
        .arg(file)
        .spawn()
        .map(drop)
        .map_err(|e| Error::io("cannot start Notepad", e))
}
