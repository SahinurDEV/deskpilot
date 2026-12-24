//! Accepts pipe connections and answers their requests.

use dp_core::config::DaemonConfig;
use dp_core::product;
use dp_core::protocol::{
    ErrorCode, Failure, PROTOCOL_VERSION, Request, RequestFrame, Response, ResponseFrame, Role,
    Status, read_frame, write_frame,
};
use dp_engine::sessions::{Session, Sessions};
use dp_platform_windows::pipe::Listener;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

/// How long a new connection may take to introduce itself.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

struct Daemon {
    sessions: Arc<Sessions>,
    started: Instant,
    shutdown: watch::Sender<bool>,
}

/// Runs until shut down or idle. Returns at once if a daemon already runs.
pub async fn run(pipe_name: String, config: &DaemonConfig) -> dp_core::Result<()> {
    let Some(mut listener) = Listener::bind(pipe_name)? else {
        info!("another daemon is already running");
        return Ok(());
    };
    let (shutdown, mut stopping) = watch::channel(false);
    let daemon = Arc::new(Daemon {
        // There is no input driver yet, so nothing can be held. The driver's
        // `release_all` belongs here.
        sessions: Sessions::new(|why| info!(?why, "input control released")),
        started: Instant::now(),
        shutdown,
    });
    info!(
        version = product::VERSION,
        pid = std::process::id(),
        "daemon started"
    );

    let mut connections = JoinSet::new();
    loop {
        let unused = connections.is_empty();
        let idle = async {
            match config.idle_exit() {
                Some(after) if unused => tokio::time::sleep(after).await,
                _ => std::future::pending().await,
            }
        };
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(pipe) => {
                    let daemon = Arc::clone(&daemon);
                    connections.spawn(async move { daemon.serve(pipe).await });
                }
                Err(e) => {
                    // Usually a client that vanished while connecting.
                    warn!("{e}");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            },
            () = idle => {
                info!("idle, exiting");
                return Ok(());
            }
            _ = stopping.wait_for(|stop| *stop) => {
                info!("shutdown requested");
                break;
            }
            Some(ended) = connections.join_next() => {
                if let Err(e) = ended {
                    warn!("a connection task failed: {e}");
                }
            }
        }
    }
    // Let the shutdown reply reach its sender, then drop everyone else.
    let _ = tokio::time::timeout(Duration::from_millis(200), async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}

impl Daemon {
    async fn serve(&self, mut pipe: NamedPipeServer) {
        if let Err(e) = self.converse(&mut pipe).await {
            // Clients are often killed rather than closed; that is routine.
            debug!("connection ended: {e}");
        }
    }

    async fn converse(&self, pipe: &mut NamedPipeServer) -> io::Result<()> {
        let first = tokio::time::timeout(HELLO_TIMEOUT, read_frame(pipe)).await??;
        let Some(RequestFrame { id, request }) = first else {
            return Ok(());
        };
        let (role, session) = match self.greet(request) {
            Ok(greeted) => greeted,
            Err(failure) => {
                warn!(code = ?failure.code, "connection refused");
                let result = Err(failure);
                return write_frame(pipe, &ResponseFrame { id, result }).await;
            }
        };
        let result = Ok(Response::Hello {
            version: product::VERSION.into(),
            pid: std::process::id(),
        });
        write_frame(pipe, &ResponseFrame { id, result }).await?;
        info!(?role, "client connected");

        let mut stopping = self.shutdown.subscribe();
        loop {
            // Agents are cut off as soon as the daemon stops. The user's
            // command line stays, to receive its reply.
            let next = tokio::select! {
                biased;
                _ = stopping.wait_for(|stop| *stop), if session.is_some() => None,
                frame = read_frame(pipe) => frame?,
            };
            let Some(RequestFrame { id, request }) = next else {
                break;
            };
            let stop = matches!(request, Request::Shutdown);
            let result = self.answer(request, session.as_ref());
            let stop = stop && result.is_ok();
            write_frame(pipe, &ResponseFrame { id, result }).await?;
            if stop {
                self.shutdown.send_replace(true);
            }
        }
        info!(?role, "client disconnected");
        Ok(())
    }

    fn greet(&self, request: Request) -> Result<(Role, Option<Session>), Failure> {
        let Request::Hello { protocol, role } = request else {
            return Err(Failure::new(ErrorCode::BadRequest, "expected hello first"));
        };
        match role {
            // The command line may always connect, so that a new version can
            // shut down an old daemon.
            Role::User => Ok((role, None)),
            Role::Agent if protocol == PROTOCOL_VERSION => {
                Ok((role, Some(self.sessions.connect())))
            }
            Role::Agent => Err(Failure::new(
                ErrorCode::VersionMismatch,
                format!(
                    "The running {name} daemon is version {version}, which does not match \
                     this client. Run `{slug} stop --daemon`, then try again.",
                    name = product::NAME,
                    slug = product::SLUG,
                    version = product::VERSION,
                ),
            )),
        }
    }

    /// `session` is present exactly for agents.
    fn answer(&self, request: Request, session: Option<&Session>) -> Result<Response, Failure> {
        match (request, session) {
            (Request::Hello { .. }, _) => {
                Err(Failure::new(ErrorCode::BadRequest, "already connected"))
            }
            (Request::Status, _) => {
                let (agent_sessions, controlled) = self.sessions.summary();
                Ok(Response::Status(Status {
                    version: product::VERSION.into(),
                    pid: std::process::id(),
                    uptime_secs: self.started.elapsed().as_secs(),
                    session: session.map(Session::state),
                    agent_sessions,
                    controlled,
                }))
            }
            (Request::AcquireControl, Some(session)) => {
                session.acquire()?;
                info!("input control granted");
                Ok(Response::Done)
            }
            (Request::ReleaseControl, Some(session)) => {
                session.release();
                Ok(Response::Done)
            }
            (Request::StopAll | Request::Shutdown, None) => {
                let sessions = self.sessions.stop_all();
                info!(sessions, "stopped by the user");
                Ok(Response::Stopped { sessions })
            }
            (Request::AcquireControl | Request::ReleaseControl, None)
            | (Request::StopAll | Request::Shutdown, Some(_)) => Err(Failure::new(
                ErrorCode::Forbidden,
                "This request is not allowed for this kind of client.",
            )),
        }
    }
}
