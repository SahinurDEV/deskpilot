//! Security identifiers and descriptors for the daemon pipe.

use crate::os_error;
use dp_core::Result;
use std::ffi::c_void;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, OBJECT_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TOKEN_USER, TokenIntegrityLevel, TokenUser,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{HSTRING, PWSTR};

/// Memory that Windows allocated with `LocalAlloc`.
struct LocalMemory(*mut c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        // SAFETY: the pointer came from an API documented to be freed with
        // LocalFree, and this is its only owner.
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of an open handle. There is nothing
        // useful to do if closing fails.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn take_string(text: PWSTR) -> String {
    let _memory = LocalMemory(text.0.cast());
    // SAFETY: callers pass a NUL-terminated string that a Windows API just
    // allocated; it stays valid until `_memory` is dropped.
    String::from_utf16_lossy(unsafe { text.as_wide() })
}

fn sid_to_string(sid: PSID) -> Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: callers pass a valid SID; `text` receives a new allocation.
    unsafe { ConvertSidToStringSidW(sid, &mut text) }
        .map_err(os_error("ConvertSidToStringSidW"))?;
    Ok(take_string(text))
}

/// The current user's SID, for example `S-1-5-21-…-1001`.
pub fn current_user_sid() -> Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle is always valid; `token` is a live out value.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
        .map_err(os_error("OpenProcessToken"))?;
    let token = OwnedHandle(token);

    // TOKEN_USER plus the largest SID (68 bytes); u64 keeps it aligned.
    let mut buffer = [0u64; 16];
    let mut len = 0;
    // SAFETY: the pointer and size describe `buffer`, which outlives the call.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut len,
        )
    }
    .map_err(os_error("GetTokenInformation"))?;
    // SAFETY: on success the buffer starts with a TOKEN_USER and is aligned
    // for it. Its SID points into the buffer, which is still alive.
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    sid_to_string(sid)
}

/// Integrity level of a process; higher ones ignore input from lower ones.
fn integrity(process: HANDLE) -> Option<u32> {
    let mut token = HANDLE::default();
    // SAFETY: the caller's handle is open; `token` is a live out value.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let token = OwnedHandle(token);
    let mut buffer = [0u64; 16];
    let mut len = 0;
    // SAFETY: the pointer and size describe `buffer`. On success it holds an
    // aligned TOKEN_MANDATORY_LABEL whose SID points into the buffer.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut len,
        )
        .ok()?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, last))
    }
}

/// Windows would silently drop our input to this process.
pub fn is_more_trusted(pid: u32) -> bool {
    // SAFETY: a plain query; the handle is owned at once.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false; // gone, or a system process without windows
    };
    let process = OwnedHandle(process);
    // SAFETY: the pseudo handle is always valid.
    let own = integrity(unsafe { GetCurrentProcess() });
    match (integrity(process.0), own) {
        (Some(theirs), Some(own)) => theirs > own,
        // Its token is off limits to us, which is itself the sign.
        (None, _) => true,
        (_, None) => false,
    }
}

pub struct SecurityDescriptor(LocalMemory);

impl SecurityDescriptor {
    pub fn from_sddl(sddl: &str) -> Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the string is NUL-terminated by HSTRING; `descriptor`
        // receives a new allocation.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(os_error(
            "ConvertStringSecurityDescriptorToSecurityDescriptorW",
        ))?;
        Ok(Self(LocalMemory(descriptor.0)))
    }

    pub fn as_ptr(&self) -> *mut c_void {
        self.0.0
    }

    pub fn owner_sddl(&self) -> Result<String> {
        self.to_sddl(OWNER_SECURITY_INFORMATION)
    }

    fn to_sddl(&self, parts: OBJECT_SECURITY_INFORMATION) -> Result<String> {
        let mut text = PWSTR::null();
        // SAFETY: `self` holds a valid descriptor; `text` receives a new
        // allocation.
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                PSECURITY_DESCRIPTOR(self.as_ptr()),
                SDDL_REVISION_1,
                parts,
                &mut text,
                None,
            )
        }
        .map_err(os_error(
            "ConvertSecurityDescriptorToStringSecurityDescriptorW",
        ))?;
        Ok(take_string(text))
    }
}

/// Reads parts of a kernel object's security descriptor as SDDL text.
pub fn object_sddl(handle: HANDLE, parts: OBJECT_SECURITY_INFORMATION) -> Result<String> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `handle` is open for the duration of the call and `descriptor`
    // receives a new allocation.
    unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            parts,
            None,
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    }
    .ok()
    .map_err(os_error("GetSecurityInfo"))?;
    SecurityDescriptor(LocalMemory(descriptor.0)).to_sddl(parts)
}
