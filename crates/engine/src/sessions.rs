//! Tracks connected agent sessions and grants input control to at most one.

use dp_core::protocol::{ErrorCode, Failure, SessionState};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Why a session lost control of input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Released {
    ByAgent,
    ByUser,
    Disconnected,
}

type OnRelease = Box<dyn Fn(Released) + Send + Sync>;

pub struct Sessions {
    inner: Mutex<Inner>,
    on_release: OnRelease,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    /// Connected sessions, and whether the user stopped each.
    live: BTreeMap<u64, bool>,
    holder: Option<u64>,
}

impl Sessions {
    /// `on_release` runs whenever control ends, before anyone else can take
    /// it. It must release held input and must not call back into `Sessions`.
    pub fn new(on_release: impl Fn(Released) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::default(),
            on_release: Box::new(on_release),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // The state is a few plain fields, each valid at every step.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Registers a session, which ends when the returned guard is dropped.
    pub fn connect(self: &Arc<Self>) -> Session {
        let mut inner = self.lock();
        inner.next_id += 1;
        let id = inner.next_id;
        inner.live.insert(id, false);
        Session {
            sessions: Arc::clone(self),
            id,
        }
    }

    /// Ends every agent session on the user's behalf. Returns how many.
    pub fn stop_all(&self) -> usize {
        let mut inner = self.lock();
        if inner.holder.take().is_some() {
            (self.on_release)(Released::ByUser);
        }
        inner.live.values_mut().for_each(|stopped| *stopped = true);
        inner.live.len()
    }

    /// Number of connected sessions, and whether one controls input.
    pub fn summary(&self) -> (usize, bool) {
        let inner = self.lock();
        (inner.live.len(), inner.holder.is_some())
    }
}

/// One connected agent. Dropping it, even during a panic, releases control.
pub struct Session {
    sessions: Arc<Sessions>,
    id: u64,
}

impl Session {
    pub fn acquire(&self) -> Result<(), Failure> {
        let mut inner = self.sessions.lock();
        inner.check_not_stopped(self.id)?;
        match inner.holder {
            Some(holder) if holder != self.id => Err(Failure::new(
                ErrorCode::Busy,
                "Another session is controlling this computer.",
            )),
            _ => {
                inner.holder = Some(self.id);
                Ok(())
            }
        }
    }

    /// Fails once the user has stopped this session.
    pub fn check_allowed(&self) -> Result<(), Failure> {
        self.sessions.lock().check_not_stopped(self.id)
    }

    pub fn release(&self) {
        self.give_up(&mut self.sessions.lock(), Released::ByAgent);
    }

    pub fn state(&self) -> SessionState {
        let inner = self.sessions.lock();
        if inner.is_stopped(self.id) {
            SessionState::StoppedByUser
        } else if inner.holder == Some(self.id) {
            SessionState::Controlling
        } else {
            SessionState::Idle
        }
    }

    /// Ends the session for good. Safe to call more than once.
    pub fn end(&self) {
        let mut inner = self.sessions.lock();
        inner.live.remove(&self.id);
        self.give_up(&mut inner, Released::Disconnected);
    }

    fn give_up(&self, inner: &mut Inner, why: Released) {
        if inner.holder == Some(self.id) {
            inner.holder = None;
            (self.sessions.on_release)(why);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

impl Inner {
    fn check_not_stopped(&self, id: u64) -> Result<(), Failure> {
        if self.is_stopped(id) {
            return Err(Failure::new(
                ErrorCode::StoppedByUser,
                "The user stopped this session. Do not retry; ask the user.",
            ));
        }
        Ok(())
    }

    fn is_stopped(&self, id: u64) -> bool {
        self.live.get(&id).copied().unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded() -> (Arc<Sessions>, Arc<Mutex<Vec<Released>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        (Sessions::new(move |r| sink.lock().unwrap().push(r)), log)
    }

    #[test]
    fn second_session_is_busy_until_the_first_releases() {
        let (sessions, log) = recorded();
        let a = sessions.connect();
        let b = sessions.connect();
        a.acquire().unwrap();
        a.acquire().unwrap();
        assert_eq!(b.acquire().unwrap_err().code, ErrorCode::Busy);
        b.release(); // not the holder: no effect
        assert_eq!(a.state(), SessionState::Controlling);
        a.release();
        b.acquire().unwrap();
        assert_eq!(*log.lock().unwrap(), [Released::ByAgent]);
    }

    #[test]
    fn disconnect_releases_control_once() {
        let (sessions, log) = recorded();
        let a = sessions.connect();
        let idle = sessions.connect();
        a.acquire().unwrap();
        drop(a);
        drop(idle);
        assert_eq!(*log.lock().unwrap(), [Released::Disconnected]);
        assert_eq!(sessions.summary(), (0, false));
    }

    #[test]
    fn panic_while_controlling_releases_control() {
        let (sessions, log) = recorded();
        let a = sessions.connect();
        a.acquire().unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _a = a;
            panic!("test panic");
        }));
        assert!(result.is_err());
        assert_eq!(*log.lock().unwrap(), [Released::Disconnected]);
    }

    #[test]
    fn user_stop_is_final_for_connected_sessions() {
        let (sessions, log) = recorded();
        let a = sessions.connect();
        a.acquire().unwrap();
        assert_eq!(sessions.stop_all(), 1);
        assert_eq!(a.state(), SessionState::StoppedByUser);
        assert_eq!(a.acquire().unwrap_err().code, ErrorCode::StoppedByUser);
        drop(a);
        sessions.connect().acquire().unwrap();
        let log = log.lock().unwrap();
        assert_eq!(*log, [Released::ByUser, Released::Disconnected]);
    }
}
