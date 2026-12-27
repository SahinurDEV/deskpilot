//! Who controls input. At most one agent session does, and only the user can
//! lift a pause or a stop.

use dp_core::protocol::{ErrorCode, Failure, SessionState};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// No agent controls input.
    Idle,
    /// An agent controls input.
    Active,
    /// The user has taken over. Agents wait until the user resumes.
    Paused,
}

/// What the user sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overview {
    pub mode: Mode,
    pub sessions: usize,
    /// Some connected session was stopped and may be allowed again.
    pub stopped: bool,
}

type OnChange = Box<dyn Fn(Overview, bool) + Send + Sync>;

pub struct Control {
    inner: Mutex<Inner>,
    /// The grant that may inject input now, or 0. Checked before every event
    /// without taking a lock.
    live: AtomicU64,
    on_change: OnChange,
}

struct Holder {
    session: u64,
    last_used: Instant,
    busy: bool,
}

#[derive(Default)]
struct Inner {
    last_id: u64,
    /// Connected sessions, and whether the user stopped each.
    sessions: BTreeMap<u64, bool>,
    holder: Option<Holder>,
    paused: bool,
    /// How often the user has stopped everything.
    stops: u64,
}

/// Permission to inject input until control changes hands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grant(u64);

impl Control {
    /// `on_change` gets the new overview, and whether held input must be
    /// released now. It runs under the lock, so it must be quick and must not
    /// call back.
    pub fn new(on_change: impl Fn(Overview, bool) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::default(),
            live: AtomicU64::new(0),
            on_change: Box::new(on_change),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // The state is a few plain fields, each valid at every step.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_live(&self, grant: Grant) -> bool {
        self.live.load(Ordering::SeqCst) == grant.0
    }

    /// Ends the current grant. Returns whether there was one.
    fn revoke(&self) -> bool {
        self.live.swap(0, Ordering::SeqCst) != 0
    }

    pub fn overview(&self) -> Overview {
        self.lock().overview()
    }

    /// An agent holds control, running or paused.
    pub fn is_engaged(&self) -> bool {
        self.lock().holder.is_some()
    }

    /// Grows with every stop, so that a stop can be noticed later.
    pub fn stops(&self) -> u64 {
        self.lock().stops
    }

    pub fn connect(self: &Arc<Self>) -> Session {
        let mut inner = self.lock();
        inner.last_id += 1;
        let id = inner.last_id;
        inner.sessions.insert(id, false);
        (self.on_change)(inner.overview(), false);
        Session {
            control: Arc::clone(self),
            id,
        }
    }

    /// User: agents must wait.
    pub fn pause(&self) {
        let released = self.revoke();
        let mut inner = self.lock();
        if !inner.paused {
            inner.paused = true;
            (self.on_change)(inner.overview(), released);
        }
    }

    /// User: agents may continue. Never call this for an agent.
    pub fn resume(&self) {
        let mut inner = self.lock();
        if inner.paused {
            inner.paused = false;
            inner.touch();
            (self.on_change)(inner.overview(), false);
        }
    }

    /// User: ends every agent session. Returns how many.
    pub fn stop_all(&self) -> usize {
        let released = self.revoke();
        let mut inner = self.lock();
        inner.holder = None;
        inner.paused = false;
        inner.stops += 1;
        inner.sessions.values_mut().for_each(|s| *s = true);
        (self.on_change)(inner.overview(), released);
        inner.sessions.len()
    }

    /// User: lifts both a stop and a pause. Never call this for an agent.
    pub fn allow_again(&self) {
        let mut inner = self.lock();
        inner.sessions.values_mut().for_each(|s| *s = false);
        inner.paused = false;
        (self.on_change)(inner.overview(), false);
    }

    /// Frees control that was not used for a while, so that ordinary mouse
    /// use long after a task does not count as taking over.
    pub fn expire(&self, unused_for: Duration) {
        let mut inner = self.lock();
        let expired = !inner.paused
            && inner
                .holder
                .as_ref()
                .is_some_and(|h| !h.busy && h.last_used.elapsed() >= unused_for);
        if expired {
            let released = self.revoke();
            inner.holder = None;
            (self.on_change)(inner.overview(), released);
        }
    }
}

/// One connected agent. Dropping it, even during a panic, frees control.
pub struct Session {
    control: Arc<Control>,
    id: u64,
}

/// Marks control as in use, so that it does not expire during a long step.
pub struct InUse<'a> {
    session: &'a Session,
    pub grant: Grant,
}

impl Drop for InUse<'_> {
    fn drop(&mut self) {
        let mut inner = self.session.control.lock();
        if inner.holds(self.session.id) {
            inner.touch();
        }
    }
}

impl Session {
    /// Takes control, or keeps it, for as long as the result lives.
    pub fn acquire(&self) -> Result<InUse<'_>, Failure> {
        let mut inner = self.control.lock();
        inner.check_allowed(self.id)?;
        if inner.holder.is_some() && !inner.holds(self.id) {
            return Err(Failure::new(
                ErrorCode::Busy,
                "Another session is controlling this computer.",
            ));
        }
        let mut live = self.control.live.load(Ordering::SeqCst);
        let fresh = inner.holder.is_none();
        if live == 0 {
            inner.last_id += 1;
            live = inner.last_id;
            self.control.live.store(live, Ordering::SeqCst);
        }
        inner.holder = Some(Holder {
            session: self.id,
            last_used: Instant::now(),
            busy: true,
        });
        if fresh {
            (self.control.on_change)(inner.overview(), false);
        }
        Ok(InUse {
            session: self,
            grant: Grant(live),
        })
    }

    /// Fails once the user has stopped this session. Looking is still fine
    /// while the user has merely taken over.
    pub fn check_not_stopped(&self) -> Result<(), Failure> {
        self.control.lock().check_not_stopped(self.id)
    }

    pub fn state(&self) -> SessionState {
        let inner = self.control.lock();
        if inner.is_stopped(self.id) {
            SessionState::StoppedByUser
        } else if inner.paused {
            SessionState::PausedByUser
        } else if inner.holds(self.id) {
            SessionState::Controlling
        } else {
            SessionState::Idle
        }
    }

    /// Gives control back. A pause by the user stays in force.
    pub fn release(&self) {
        self.give_up(&mut self.control.lock());
    }

    /// Ends the session for good. Safe to call more than once.
    pub fn end(&self) {
        let mut inner = self.control.lock();
        if inner.sessions.remove(&self.id).is_some() {
            if inner.sessions.is_empty() {
                inner.paused = false;
            }
            if !self.give_up(&mut inner) {
                (self.control.on_change)(inner.overview(), false);
            }
        }
    }

    fn give_up(&self, inner: &mut Inner) -> bool {
        let held = inner.holds(self.id);
        if held {
            let released = self.control.revoke();
            inner.holder = None;
            (self.control.on_change)(inner.overview(), released);
        }
        held
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

impl Inner {
    fn overview(&self) -> Overview {
        let mode = match (&self.holder, self.paused) {
            (_, true) => Mode::Paused,
            (Some(_), false) => Mode::Active,
            (None, false) => Mode::Idle,
        };
        Overview {
            mode,
            sessions: self.sessions.len(),
            stopped: self.sessions.values().any(|s| *s),
        }
    }

    fn holds(&self, id: u64) -> bool {
        self.holder.as_ref().is_some_and(|h| h.session == id)
    }

    fn touch(&mut self) {
        if let Some(holder) = &mut self.holder {
            holder.last_used = Instant::now();
            holder.busy = false;
        }
    }

    fn is_stopped(&self, id: u64) -> bool {
        self.sessions.get(&id).copied().unwrap_or(true)
    }

    fn check_not_stopped(&self, id: u64) -> Result<(), Failure> {
        if self.is_stopped(id) {
            return Err(Failure::new(
                ErrorCode::StoppedByUser,
                "The user stopped this session. Do not retry; ask the user.",
            ));
        }
        Ok(())
    }

    fn check_allowed(&self, id: u64) -> Result<(), Failure> {
        self.check_not_stopped(id)?;
        if self.paused {
            Err(Failure::new(
                ErrorCode::PausedByUser,
                "The user has taken over. Only the user can resume, from the panel. \
                 Do not retry in a loop; tell the user, or wait with next_instruction.",
            ))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Log = Arc<Mutex<Vec<(Mode, bool)>>>;

    fn recorded() -> (Arc<Control>, Log) {
        let log = Log::default();
        let sink = Arc::clone(&log);
        let control = Control::new(move |o, r| sink.lock().unwrap().push((o.mode, r)));
        (control, log)
    }

    fn releases(log: &Log) -> usize {
        log.lock().unwrap().iter().filter(|(_, r)| *r).count()
    }

    fn code(result: Result<InUse, Failure>) -> ErrorCode {
        result.err().unwrap().code
    }

    #[test]
    fn second_session_is_busy_until_the_first_releases() {
        let (control, log) = recorded();
        let (a, b) = (control.connect(), control.connect());
        let grant = a.acquire().unwrap().grant;
        assert_eq!(a.acquire().unwrap().grant, grant);
        assert_eq!(code(b.acquire()), ErrorCode::Busy);
        b.release(); // not the holder: no effect
        assert!(control.is_live(grant));
        a.release();
        assert!(!control.is_live(grant));
        assert_ne!(b.acquire().unwrap().grant, grant);
        assert_eq!(releases(&log), 1);
    }

    #[test]
    fn disconnect_revokes_even_while_a_step_runs() {
        let (control, log) = recorded();
        let a = control.connect();
        let running = a.acquire().unwrap();
        a.end();
        assert!(!control.is_live(running.grant));
        drop(running);
        a.end();
        assert_eq!(releases(&log), 1);
        assert_eq!(control.overview().sessions, 0);
        assert_eq!(code(a.acquire()), ErrorCode::StoppedByUser);
    }

    #[test]
    fn panic_while_controlling_frees_control() {
        let (control, log) = recorded();
        let a = control.connect();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _use = a.acquire().unwrap();
            panic!("test panic");
        }));
        assert!(result.is_err());
        assert_eq!(releases(&log), 1);
        assert!(!control.is_engaged());
    }

    #[test]
    fn pause_revokes_and_only_resume_lifts_it() {
        let (control, log) = recorded();
        let a = control.connect();
        let old = a.acquire().unwrap().grant;
        control.pause();
        control.pause();
        assert!(!control.is_live(old));
        assert_eq!(releases(&log), 1);
        a.release();
        assert_eq!(code(a.acquire()), ErrorCode::PausedByUser);
        assert_eq!(a.state(), SessionState::PausedByUser);
        control.resume();
        let new = a.acquire().unwrap().grant;
        assert_ne!(old, new);
        assert!(!control.is_live(old));
    }

    #[test]
    fn stop_is_final_until_the_user_allows_again() {
        let (control, _) = recorded();
        let a = control.connect();
        let grant = a.acquire().unwrap().grant;
        assert_eq!(control.stop_all(), 1);
        assert!(!control.is_live(grant));
        control.resume();
        assert_eq!(code(a.acquire()), ErrorCode::StoppedByUser);
        control.connect().acquire().unwrap();
        control.allow_again();
        a.acquire().unwrap();
    }

    #[test]
    fn unused_control_expires_but_not_during_a_step_or_pause() {
        let (control, _) = recorded();
        let a = control.connect();
        let running = a.acquire().unwrap();
        control.expire(Duration::ZERO);
        assert!(control.is_engaged());
        drop(running);
        control.pause();
        control.expire(Duration::ZERO);
        assert!(control.is_engaged());
        control.resume();
        control.expire(Duration::from_secs(60));
        assert!(control.is_engaged());
        control.expire(Duration::ZERO);
        assert!(!control.is_engaged());
    }
}
