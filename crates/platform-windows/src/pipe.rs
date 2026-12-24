//! The local named pipe between daemon and clients.
//!
//! Only the current user may open it, never over the network and never from a
//! sandboxed (low integrity) process. Clients in turn check who owns the pipe,
//! so another user cannot pose as the daemon.

use crate::os_error;
use crate::security::{SecurityDescriptor, current_user_sid, object_sddl};
use dp_core::{Error, Result, product};
use std::io;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;
use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, HANDLE};
use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, SECURITY_ATTRIBUTES};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

/// Pipe name for this user and desktop session. `instance` separates parallel
/// daemons in tests.
pub fn pipe_name(instance: Option<&str>) -> Result<String> {
    let sid = current_user_sid()?;
    let mut session = 0;
    // SAFETY: `session` is a live out value for the duration of the call.
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }
        .map_err(os_error("ProcessIdToSessionId"))?;
    let slug = product::SLUG;
    let suffix = instance.map(|i| format!("-{i}")).unwrap_or_default();
    Ok(format!(r"\\.\pipe\{slug}-{sid}-{session}{suffix}"))
}

/// Creates pipe instances that share one restrictive security descriptor.
pub struct Listener {
    name: String,
    descriptor: SecurityDescriptor,
    next: NamedPipeServer,
}

impl Listener {
    /// Claims the pipe name. `None` means another daemon already has it.
    pub fn bind(name: String) -> Result<Option<Self>> {
        let sid = current_user_sid()?;
        // Deny network logons, allow only this user, and require at least
        // medium integrity for both reading and writing.
        let descriptor = SecurityDescriptor::from_sddl(&format!(
            "O:{sid}G:{sid}D:P(D;;GA;;;NU)(A;;GA;;;{sid})S:(ML;;NWNR;;;ME)"
        ))?;
        match create(&name, &descriptor, true) {
            Ok(next) => Ok(Some(Self {
                name,
                descriptor,
                next,
            })),
            Err(e) if is_code(&e, ERROR_ACCESS_DENIED.0) => Ok(None),
            Err(e) => Err(Error::io("cannot create the daemon pipe", e)),
        }
    }

    /// Waits for the next client. Cancel safe.
    pub async fn accept(&mut self) -> Result<NamedPipeServer> {
        let failed = |e| Error::io("cannot accept a pipe client", e);
        self.next.connect().await.map_err(failed)?;
        // The next instance must exist before this one is handed over, or
        // clients would briefly find no pipe at all.
        let next = create(&self.name, &self.descriptor, false).map_err(failed)?;
        Ok(std::mem::replace(&mut self.next, next))
    }
}

fn create(name: &str, descriptor: &SecurityDescriptor, first: bool) -> io::Result<NamedPipeServer> {
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.as_ptr(),
        bInheritHandle: false.into(),
    };
    // SAFETY: `attributes` is fully initialised, and it and the descriptor it
    // points to outlive the call. Windows copies the descriptor.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
    }
}

/// Connects to a running daemon. `None` means there is none.
pub async fn connect(name: &str) -> Result<Option<NamedPipeClient>> {
    let failed = |e| Error::io("cannot connect to the daemon pipe", e);
    for _ in 0..100 {
        match ClientOptions::new().open(name) {
            Ok(client) => {
                verify_owner(&client)?;
                return Ok(Some(client));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            // Every instance is taken; the daemon is about to add another.
            Err(e) if is_code(&e, ERROR_PIPE_BUSY.0) => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(e) => return Err(failed(e)),
        }
    }
    Err(Error::Timeout("the daemon pipe"))
}

fn verify_owner(client: &NamedPipeClient) -> Result<()> {
    let owner = object_sddl(HANDLE(client.as_raw_handle()), OWNER_SECURITY_INFORMATION)?;
    // SDDL abbreviates well-known accounts, so convert our own SID the same
    // way instead of comparing it with the raw text.
    let expected = SecurityDescriptor::from_sddl(&format!("O:{}", current_user_sid()?))?;
    if owner == expected.owner_sddl()? {
        Ok(())
    } else {
        Err(Error::Os {
            call: "pipe owner check",
            message: "the daemon pipe belongs to another user".into(),
        })
    }
}

fn is_code(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, LABEL_SECURITY_INFORMATION};

    fn test_name(tag: &str) -> String {
        pipe_name(Some(&format!("unit-{tag}-{}", std::process::id()))).unwrap()
    }

    #[tokio::test]
    async fn pipe_acl_allows_only_the_current_user() {
        let listener = Listener::bind(test_name("acl")).unwrap().unwrap();
        let handle = HANDLE(listener.next.as_raw_handle());
        let sddl = object_sddl(
            handle,
            DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION,
        )
        .unwrap();
        println!("effective pipe descriptor: {sddl}");
        assert_eq!(sddl.matches("(A;").count(), 1, "one allow entry: {sddl}");
        assert_eq!(sddl.matches("(D;").count(), 1, "one deny entry: {sddl}");
        assert!(sddl.contains(";;;NU)"), "network is denied: {sddl}");
        assert!(sddl.contains("(ML;;NWNR;;;ME)") || sddl.contains("(ML;;NRNW;;;ME)"));
    }

    #[tokio::test]
    async fn name_can_be_claimed_once() {
        let name = test_name("once");
        let first = Listener::bind(name.clone()).unwrap();
        assert!(first.is_some());
        assert!(Listener::bind(name.clone()).unwrap().is_none());
        drop(first);
        assert!(Listener::bind(name).unwrap().is_some());
    }

    #[tokio::test]
    async fn connect_reports_a_missing_daemon() {
        assert!(connect(&test_name("none")).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn owner_check_accepts_our_own_daemon() {
        let name = test_name("owner");
        let mut listener = Listener::bind(name.clone()).unwrap().unwrap();
        let (server, client) = tokio::join!(listener.accept(), connect(&name));
        server.unwrap();
        assert!(client.unwrap().is_some());
    }
}
