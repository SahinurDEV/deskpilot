//! Accepts pipe connections and answers their requests.

use dp_core::config::Config;
use dp_core::product;
use dp_core::protocol::{
    ErrorCode, Failure, PROTOCOL_VERSION, Request, RequestFrame, Response, ResponseFrame, Role,
    Status, read_frame, write_frame,
};
use dp_core::tools::ToolReply;
use dp_engine::observe::{Observer, ToolError};
use dp_engine::sessions::{Session, Sessions};
use dp_platform_windows::capture::Capture;
use dp_platform_windows::desktop::WindowsDesktop;
use dp_platform_windows::pipe::Listener;
use dp_platform_windows::uia::Automation;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

/// How long a new connection may take to introduce itself.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

type Writer = Arc<Mutex<WriteHalf<NamedPipeServer>>>;

struct Daemon {
    sessions: Arc<Sessions>,
    observer: Observer,
    started: Instant,
    shutdown: watch::Sender<bool>,
}

/// Runs until shut down or idle. Returns at once if a daemon already runs.
pub async fn run(pipe_name: String, config: Config) -> dp_core::Result<()> {
    let Some(mut listener) = Listener::bind(pipe_name)? else {
        info!("another daemon is already running");
        return Ok(());
    };
    let idle_exit = config.daemon.idle_exit();
    let (shutdown, mut stopping) = watch::channel(false);
    let daemon = Arc::new(Daemon {
        // There is no input driver yet, so nothing can be held. The driver's
        // `release_all` belongs here.
        sessions: Sessions::new(|why| info!(?why, "input control released")),
        observer: Observer::new(
            Box::new(Capture::new(config.screen.capture)),
            Arc::new(WindowsDesktop),
            Arc::new(Automation::default()),
            config,
        ),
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
            match idle_exit {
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

/// Ends the session when the connection ends, even while a request runs.
struct EndSession(Arc<Session>);

impl Drop for EndSession {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Daemon {
    async fn serve(self: Arc<Self>, pipe: NamedPipeServer) {
        let (mut reader, writer) = tokio::io::split(pipe);
        let writer = Arc::new(Mutex::new(writer));
        if let Err(e) = self.converse(&mut reader, &writer).await {
            // Clients are often killed rather than closed; that is routine.
            debug!("connection ended: {e}");
        }
    }

    async fn converse(
        self: &Arc<Self>,
        reader: &mut ReadHalf<NamedPipeServer>,
        writer: &Writer,
    ) -> io::Result<()> {
        let first = tokio::time::timeout(HELLO_TIMEOUT, read_frame(reader)).await??;
        let Some(RequestFrame { id, request }) = first else {
            return Ok(());
        };
        let (role, session) = match self.greet(request) {
            Ok(greeted) => greeted,
            Err(failure) => {
                warn!(code = ?failure.code, "connection refused");
                return reply(writer, id, Err(failure)).await;
            }
        };
        let session = session.map(|s| EndSession(Arc::new(s)));
        let hello = Response::Hello {
            version: product::VERSION.into(),
            pid: std::process::id(),
        };
        reply(writer, id, Ok(hello)).await?;
        info!(?role, "client connected");

        // Dropping the set on return cancels what is still waiting.
        let mut running = JoinSet::new();
        let mut stopping = self.shutdown.subscribe();
        loop {
            // Agents are cut off as soon as the daemon stops. The user's
            // command line stays, to receive its reply.
            let next = tokio::select! {
                biased;
                _ = stopping.wait_for(|stop| *stop), if session.is_some() => None,
                frame = read_frame(reader) => frame?,
            };
            let Some(RequestFrame { id, request }) = next else {
                break;
            };
            while running.try_join_next().is_some() {}
            let daemon = Arc::clone(self);
            let session = session.as_ref().map(|s| Arc::clone(&s.0));
            let writer = Arc::clone(writer);
            running.spawn(async move {
                let stop = matches!(request, Request::Shutdown);
                let result = daemon.answer(request, session).await;
                let stop = stop && result.is_ok();
                if let Err(e) = reply(&writer, id, result).await {
                    debug!("cannot deliver a reply: {e}");
                }
                if stop {
                    daemon.shutdown.send_replace(true);
                }
            });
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
    async fn answer(
        self: &Arc<Self>,
        request: Request,
        session: Option<Arc<Session>>,
    ) -> Result<Response, Failure> {
        match (request, session) {
            (Request::Hello { .. }, _) => {
                Err(Failure::new(ErrorCode::BadRequest, "already connected"))
            }
            (Request::Status, session) => {
                let (agent_sessions, controlled) = self.sessions.summary();
                Ok(Response::Status(Status {
                    version: product::VERSION.into(),
                    pid: std::process::id(),
                    uptime_secs: self.started.elapsed().as_secs(),
                    session: session.map(|s| s.state()),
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
            (Request::Observe(params), Some(session)) => {
                session.check_allowed()?;
                self.tool(move |d| d.observer.observe(&params)).await
            }
            (Request::StopAll | Request::Shutdown, None) => {
                let sessions = self.sessions.stop_all();
                info!(sessions, "stopped by the user");
                Ok(Response::Stopped { sessions })
            }
            (_, None) | (Request::StopAll | Request::Shutdown, Some(_)) => Err(Failure::new(
                ErrorCode::Forbidden,
                "This request is not allowed for this kind of client.",
            )),
        }
    }

    /// Runs blocking work off the async thread.
    async fn tool(
        self: &Arc<Self>,
        work: impl FnOnce(&Self) -> Result<ToolReply, ToolError> + Send + 'static,
    ) -> Result<Response, Failure> {
        let daemon = Arc::clone(self);
        let result = tokio::task::spawn_blocking(move || work(&daemon)).await;
        Ok(Response::Tool(match result {
            Ok(Ok(reply)) => reply,
            Ok(Err(e)) => failed(e.to_string()),
            Err(e) => {
                warn!("a tool crashed: {e}");
                failed("Internal error; see the daemon log.".into())
            }
        }))
    }
}

fn failed(text: String) -> ToolReply {
    ToolReply {
        text,
        image: None,
        is_error: true,
    }
}

async fn reply(writer: &Writer, id: u64, result: Result<Response, Failure>) -> io::Result<()> {
    write_frame(&mut *writer.lock().await, &ResponseFrame { id, result }).await
}
