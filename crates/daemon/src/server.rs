//! Accepts pipe connections and answers their requests.

use crate::safety::Safety;
use dp_core::config::{Config, Paths};
use dp_core::connect::Change;
use dp_core::platform::{LASTING_QUESTION, Ui, UserAction};
use dp_core::product;
use dp_core::protocol::{
    ErrorCode, Failure, PROTOCOL_VERSION, Request, RequestFrame, Response, ResponseFrame, Role,
    Status, read_frame, write_frame,
};
use dp_core::tools::ToolReply;
use dp_engine::act::Hands;
use dp_engine::control::{Mode, Session};
use dp_engine::observe::{Observer, ToolError};
use dp_platform_windows::capture::Capture;
use dp_platform_windows::desktop::WindowsDesktop;
use dp_platform_windows::pipe::Listener;
use dp_platform_windows::ui::Panel;
use dp_platform_windows::uia::Automation;
use dp_platform_windows::{hooks, process};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::{Mutex, Notify, watch};
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

/// How long a new connection may take to introduce itself.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// `next_instruction` answers within this time, as clients give up on
/// tools that stay silent for long.
const INSTRUCTION_WAIT: Duration = Duration::from_secs(45);

type Writer = Arc<Mutex<WriteHalf<NamedPipeServer>>>;

/// Text the user typed in the panel, until an agent fetches it.
#[derive(Default)]
struct Instructions {
    waiting: std::sync::Mutex<VecDeque<String>>,
    arrived: Notify,
    /// How many agents wait for the next one right now.
    awaited: std::sync::atomic::AtomicUsize,
}

impl Instructions {
    fn push(&self, text: String) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.push_back(text);
        self.arrived.notify_one();
    }

    fn pop(&self) -> Option<String> {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.pop_front()
    }

    fn is_awaited(&self) -> bool {
        self.awaited.load(Ordering::SeqCst) > 0
    }

    async fn next(&self) -> Option<String> {
        struct Waiting<'a>(&'a std::sync::atomic::AtomicUsize);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        self.awaited.fetch_add(1, Ordering::SeqCst);
        let _waiting = Waiting(&self.awaited);
        let deadline = tokio::time::Instant::now() + INSTRUCTION_WAIT;
        loop {
            if let Some(text) = self.pop() {
                return Some(text);
            }
            let arrived = tokio::time::timeout_at(deadline, self.arrived.notified());
            arrived.await.ok()?;
        }
    }
}

struct Daemon {
    hands: Hands,
    instructions: Instructions,
    /// Starts the user's AI program for text that no AI is waiting for.
    runner: Arc<crate::runner::Runner>,
    /// Remote access, turned on from the tray menu.
    reach: Arc<crate::remote_switch::Switch>,
    started: Instant,
    shutdown: watch::Sender<bool>,
    /// Sessions that serve an AI client over the internet.
    remote: Arc<Remote>,
}

/// Counts remote sessions, so that the panel can say when there is one.
struct Remote {
    sessions: std::sync::Mutex<usize>,
    ui: Arc<dyn Ui>,
    /// How long a pairing question waits for the user.
    confirm_timeout: Duration,
}

impl Remote {
    fn change(&self, by: isize) {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        *sessions = sessions.saturating_add_signed(by);
        self.ui.remote(*sessions > 0);
    }
}

/// One connected agent.
struct Agent {
    session: Session,
    may_read_clipboard: AtomicBool,
    /// Counted in `Remote` until the session ends.
    remote: AtomicBool,
    remotes: Arc<Remote>,
}

/// Ends the session when the connection ends, even while a request runs.
struct EndSession(Arc<Agent>);

impl Drop for EndSession {
    fn drop(&mut self) {
        self.0.session.end();
        if self.0.remote.swap(false, Ordering::SeqCst) {
            self.0.remotes.change(-1);
        }
    }
}

/// Runs until shut down or idle. Returns at once if a daemon already runs.
pub async fn run(pipe_name: String, config: Config, paths: Paths) -> dp_core::Result<()> {
    let Some(mut listener) = Listener::bind(pipe_name)? else {
        info!("another daemon is already running");
        return Ok(());
    };
    let idle_exit = config.daemon.idle_exit();
    let control_idle = Duration::from_secs(config.safety.control_idle_secs);
    let (shutdown, mut stopping) = watch::channel(false);

    let (actions, user_actions) = std::sync::mpsc::channel();
    let hidden = std::env::var_os(product::ENV_VISIBLE).is_none();
    let panel = Arc::new(Panel::start(
        &config.panel.shortcut,
        config.panel.pill,
        config.panel.size,
        hidden,
        actions,
    )?);
    let ui: Arc<dyn Ui> = panel;
    let safety = Safety::new(Arc::clone(&ui), &config.safety);
    let remote = Arc::new(Remote {
        sessions: std::sync::Mutex::new(0),
        ui: Arc::clone(&ui),
        confirm_timeout: Duration::from_secs(config.safety.confirm_timeout_secs),
    });
    safety.install_hooks()?;
    let control = Arc::clone(&safety.control);
    let runner = crate::runner::Runner::new(
        Arc::clone(&ui),
        paths.log_dir.with_file_name("bar"),
        config.panel.runner == "claude",
        Box::new(move || control.stops()),
    );
    let reach = crate::remote_switch::Switch::new(Arc::clone(&ui), Arc::new(WindowsDesktop));
    let daemon = Arc::new(Daemon {
        hands: Hands {
            observer: Observer::new(
                Box::new(Capture::new(config.screen.capture)),
                Arc::new(WindowsDesktop),
                Arc::new(Automation::default()),
                config,
            ),
            control: Arc::clone(&safety.control),
            guard: Arc::clone(&safety.guard),
            input: safety.input,
            ui,
            pointer: std::sync::Mutex::new(None),
            stage: std::sync::Mutex::new(None),
            takeover_works: Box::new(hooks::ensure_working),
        },
        instructions: Instructions::default(),
        runner,
        reach,
        started: Instant::now(),
        shutdown,
        remote,
    });
    let for_user = Arc::clone(&daemon);
    std::thread::spawn(move || {
        for action in user_actions {
            for_user.user(action, &paths);
        }
    });
    info!(
        version = product::VERSION,
        pid = std::process::id(),
        "daemon started"
    );

    let mut connections = JoinSet::new();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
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
            // Only while connected: an unused daemon must be free to exit.
            _ = tick.tick(), if !unused => daemon.hands.control.expire(control_idle),
            () = idle => {
                info!("idle, exiting");
                break;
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
    daemon.hands.control.stop_all();
    // Let the shutdown reply reach its sender, then drop everyone else.
    let _ = tokio::time::timeout(Duration::from_millis(200), async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}

impl Daemon {
    /// Carries out what the user did in the panel or the tray menu. These
    /// arrive only after a real click or key press.
    fn user(&self, action: UserAction, paths: &Paths) {
        info!(target: "actions", action = kind(&action), "user");
        let control = &self.hands.control;
        match action {
            UserAction::Start => control.allow_again(),
            UserAction::Pause => control.pause(),
            UserAction::Resume => control.resume(),
            UserAction::Stop => {
                self.runner.stop();
                control.stop_all();
            }
            UserAction::Instruct(text) => {
                // An AI that is at work or waiting gets it. Otherwise the
                // user's own AI program is started with it.
                let listening = control.is_engaged() || self.instructions.is_awaited();
                if self.runner.is_enabled() && (self.runner.is_busy() || !listening) {
                    // Only a pause is lifted. Another AI that the user has
                    // stopped stays stopped.
                    control.resume();
                    self.runner.give(text);
                } else {
                    self.instructions.push(text);
                    // Telling the agent what to do next lets it continue.
                    control.resume();
                }
            }
            UserAction::Settings => {
                let file = &paths.config_file;
                if !file.exists() {
                    let dir = file.parent().unwrap_or(file);
                    let written = std::fs::create_dir_all(dir)
                        .and_then(|()| std::fs::write(file, Config::TEMPLATE));
                    if let Err(e) = written {
                        warn!("cannot create {}: {e}", file.display());
                    }
                }
                if let Err(e) = process::open_in_editor(file) {
                    warn!("{e}");
                }
            }
            UserAction::Connect(app) => {
                let exe = std::env::current_exe().unwrap_or_default();
                let (title, text) = match app.connect(&exe.to_string_lossy(), false) {
                    Ok(done) if done.change == Change::None => (
                        format!("{} is already connected", app.label()),
                        "Nothing was changed.".to_owned(),
                    ),
                    Ok(_) => (
                        format!("Connected to {}", app.label()),
                        format!("Restart {} to load it.", app.label()),
                    ),
                    Err(e) => {
                        warn!("connect {}: {e}", app.slug());
                        (format!("{} was not connected", app.label()), e.to_string())
                    }
                };
                self.remote.ui.notice(&title, &text);
            }
            UserAction::Remote => self.reach.toggle(),
            UserAction::Quit => {
                control.stop_all();
                self.shutdown.send_replace(true);
            }
        }
    }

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
        let (role, agent) = match self.greet(request) {
            Ok(greeted) => greeted,
            Err(failure) => {
                warn!(code = ?failure.code, "connection refused");
                return reply(writer, id, Err(failure)).await;
            }
        };
        let agent = agent.map(|a| EndSession(Arc::new(a)));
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
                _ = stopping.wait_for(|stop| *stop), if agent.is_some() => None,
                frame = read_frame(reader) => frame?,
            };
            let Some(RequestFrame { id, request }) = next else {
                break;
            };
            while running.try_join_next().is_some() {}
            let daemon = Arc::clone(self);
            let agent = agent.as_ref().map(|a| Arc::clone(&a.0));
            let writer = Arc::clone(writer);
            running.spawn(async move {
                let stop = matches!(request, Request::Shutdown);
                let result = daemon.answer(request, agent).await;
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

    fn greet(&self, request: Request) -> Result<(Role, Option<Agent>), Failure> {
        let Request::Hello { protocol, role } = request else {
            return Err(Failure::new(ErrorCode::BadRequest, "expected hello first"));
        };
        match role {
            // The command line may always connect, so that a new version can
            // shut down an old daemon.
            Role::User => Ok((role, None)),
            Role::Agent if protocol == PROTOCOL_VERSION => {
                let agent = Agent {
                    session: self.hands.control.connect(),
                    may_read_clipboard: AtomicBool::new(false),
                    remote: AtomicBool::new(false),
                    remotes: Arc::clone(&self.remote),
                };
                Ok((role, Some(agent)))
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

    /// `agent` is present exactly for agents.
    async fn answer(
        self: &Arc<Self>,
        request: Request,
        agent: Option<Arc<Agent>>,
    ) -> Result<Response, Failure> {
        let control = &self.hands.control;
        match (request, agent) {
            (Request::Hello { .. }, _) => {
                Err(Failure::new(ErrorCode::BadRequest, "already connected"))
            }
            (Request::Status, agent) => {
                let overview = control.overview();
                Ok(Response::Status(Status {
                    version: product::VERSION.into(),
                    pid: std::process::id(),
                    uptime_secs: self.started.elapsed().as_secs(),
                    session: agent.map(|a| a.session.state()),
                    agent_sessions: overview.sessions,
                    controlled: overview.mode == Mode::Active,
                }))
            }
            (Request::ReleaseControl, Some(agent)) => {
                agent.session.release();
                Ok(Response::Done)
            }
            (Request::Observe(params), Some(agent)) => {
                agent.session.check_not_stopped()?;
                self.tool(agent, move |d, _| d.hands.observer.observe(&params))
                    .await
            }
            (Request::Act(params), Some(agent)) => {
                self.tool(agent, move |d, a| d.hands.act(&a.session, &params))
                    .await
            }
            (Request::Annotate(params), Some(agent)) => {
                agent.session.check_not_stopped()?;
                self.tool(agent, move |d, _| d.hands.annotate(&params))
                    .await
            }
            (Request::Clipboard(params), Some(agent)) => {
                agent.session.check_not_stopped()?;
                self.tool(agent, move |d, a| {
                    let stopped = || a.session.check_not_stopped().is_err();
                    d.hands.clipboard(&params, &a.may_read_clipboard, &stopped)
                })
                .await
            }
            (Request::NextInstruction, Some(agent)) => {
                agent.session.check_not_stopped()?;
                let text = match self.instructions.next().await {
                    Some(text) => format!("<user_instruction>\n{text}\n</user_instruction>"),
                    None => "No instruction yet. Call again to keep waiting.".into(),
                };
                Ok(Response::Tool(ToolReply {
                    text,
                    image: None,
                    is_error: false,
                }))
            }
            (Request::MarkRemote, Some(agent)) => {
                if !agent.remote.swap(true, Ordering::SeqCst) {
                    agent.remotes.change(1);
                }
                Ok(Response::Done)
            }
            (Request::Pair { client, code }, None) => {
                let daemon = Arc::clone(self);
                let asked = tokio::task::spawn_blocking(move || daemon.pair(&client, &code));
                let allowed = asked.await.unwrap_or(false);
                info!(allowed, "the user answered a pairing request");
                Ok(Response::Answer { allowed })
            }
            (Request::Pause, None) => {
                control.pause();
                Ok(Response::Done)
            }
            (Request::StopAll | Request::Shutdown, None) => {
                let sessions = control.stop_all();
                info!(sessions, "stopped by the user");
                Ok(Response::Stopped { sessions })
            }
            (_, None)
            | (
                Request::Pause | Request::StopAll | Request::Shutdown | Request::Pair { .. },
                Some(_),
            ) => Err(Failure::new(
                ErrorCode::Forbidden,
                "This request is not allowed for this kind of client.",
            )),
        }
    }

    /// Asks on the screen whether an AI client on the internet may operate
    /// this PC. The name comes from the internet, so only plain characters
    /// of it are shown.
    fn pair(&self, client: &str, code: &str) -> bool {
        let plain = |text: &str, most: usize| -> String {
            text.chars()
                .filter(|c| c.is_ascii_alphanumeric() || " .-_".contains(*c))
                .take(most)
                .collect()
        };
        let question = format!(
            "{LASTING_QUESTION}\n\n\"{client}\" asks to operate this PC over the internet.\n\n\
             Code: {code}\n\n\
             Allow only if you are adding {name} to your own AI app right now and its \
             browser page shows this same code. Whoever is allowed can see the screen and \
             use the mouse and keyboard until you run `{slug} remote --forget`.",
            client = plain(client, 40),
            code = plain(code, 12),
            name = product::NAME,
            slug = product::SLUG,
        );
        let hands = &self.hands;
        let timeout = self.remote.confirm_timeout;
        let stopping = self.shutdown.subscribe();
        hands.guard.question(true);
        let allowed = hands.ui.confirm(&question, timeout, &|| *stopping.borrow());
        hands.guard.question(false);
        allowed
    }

    /// Runs blocking work off the async thread.
    async fn tool(
        self: &Arc<Self>,
        agent: Arc<Agent>,
        work: impl FnOnce(&Self, &Agent) -> Result<ToolReply, ToolError> + Send + 'static,
    ) -> Result<Response, Failure> {
        let daemon = Arc::clone(self);
        let worker = Arc::clone(&agent);
        let result = tokio::task::spawn_blocking(move || work(&daemon, &worker)).await;
        Ok(Response::Tool(match result {
            Ok(Ok(reply)) => reply,
            Ok(Err(e)) => failed(e.to_string()),
            Err(e) => {
                warn!("a tool crashed: {e}");
                // Whatever it was holding down must not stay down.
                agent.session.release();
                failed("Internal error; see the daemon log.".into())
            }
        }))
    }
}

/// For the log, which never holds what the user typed.
fn kind(action: &UserAction) -> &'static str {
    match action {
        UserAction::Start => "start",
        UserAction::Pause => "pause",
        UserAction::Resume => "resume",
        UserAction::Stop => "stop",
        UserAction::Settings => "settings",
        UserAction::Remote => "remote",
        UserAction::Quit => "quit",
        UserAction::Instruct(_) => "instruct",
        UserAction::Connect(_) => "connect",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn instructions_arrive_in_order_or_not_within_the_wait() {
        let instructions = Arc::new(Instructions::default());
        instructions.push("first".into());
        instructions.push("second".into());
        assert_eq!(instructions.next().await.as_deref(), Some("first"));
        assert_eq!(instructions.next().await.as_deref(), Some("second"));

        let waiting = tokio::spawn({
            let instructions = Arc::clone(&instructions);
            async move { instructions.next().await }
        });
        tokio::time::sleep(Duration::from_secs(10)).await;
        instructions.push("late".into());
        assert_eq!(waiting.await.unwrap().as_deref(), Some("late"));

        let started = tokio::time::Instant::now();
        assert_eq!(instructions.next().await, None);
        assert_eq!(started.elapsed(), INSTRUCTION_WAIT);
    }
}
