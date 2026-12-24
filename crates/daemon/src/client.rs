//! Connecting to the daemon, starting it first if necessary.

use dp_core::protocol::{
    Failure, PROTOCOL_VERSION, Request, RequestFrame, Response, ResponseFrame, Role, read_frame,
    write_frame,
};
use dp_core::{Error, product};
use dp_platform_windows::{pipe, process};
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::sync::oneshot;

const START_TIMEOUT: Duration = Duration::from_secs(5);
/// For requests the daemon answers by itself.
const QUICK_TIMEOUT: Duration = Duration::from_secs(5);
/// For tools, which wait for programs and for the user. They limit their own
/// steps; this only catches a daemon that hangs.
const TOOL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The daemon answered, and refused.
    #[error(transparent)]
    Refused(#[from] Failure),
    #[error(transparent)]
    Platform(#[from] Error),
    #[error("lost the connection to the {name} daemon: {0}", name = product::NAME)]
    Connection(#[from] io::Error),
}

type Answer = Result<Response, Failure>;

/// Calls waiting for their answer; `None` once the connection is gone.
struct Waiting {
    last_id: u64,
    calls: Option<HashMap<u64, oneshot::Sender<Answer>>>,
}

/// A connection. Clones share it, and calls may overlap.
#[derive(Clone)]
pub struct Client {
    writer: Arc<tokio::sync::Mutex<WriteHalf<NamedPipeClient>>>,
    waiting: Arc<Mutex<Waiting>>,
    _reader: Arc<AbortOnDrop>,
}

/// Closes the pipe with the last clone: the reader task owns its other half.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn deliver(mut reader: ReadHalf<NamedPipeClient>, waiting: Arc<Mutex<Waiting>>) {
    while let Ok(Some(ResponseFrame { id, result })) = read_frame(&mut reader).await {
        let call = lock(&waiting).calls.as_mut().and_then(|c| c.remove(&id));
        if let Some(call) = call {
            // The caller may have given up.
            let _ = call.send(result);
        }
    }
    // Dropping the senders wakes every caller with an error.
    lock(&waiting).calls = None;
}

impl Client {
    /// Connects to a running daemon. `None` means there is none.
    pub async fn connect(pipe_name: &str, role: Role) -> Result<Option<Self>, ClientError> {
        let Some(pipe) = pipe::connect(pipe_name).await? else {
            return Ok(None);
        };
        let (reader, writer) = tokio::io::split(pipe);
        let waiting = Arc::new(Mutex::new(Waiting {
            last_id: 0,
            calls: Some(HashMap::new()),
        }));
        let task = tokio::spawn(deliver(reader, Arc::clone(&waiting)));
        let client = Self {
            writer: Arc::new(tokio::sync::Mutex::new(writer)),
            waiting,
            _reader: Arc::new(AbortOnDrop(task)),
        };
        let protocol = PROTOCOL_VERSION;
        client.call(Request::Hello { protocol, role }).await?;
        Ok(Some(client))
    }

    /// Connects, starting the daemon from this executable if none is running.
    pub async fn connect_or_start(pipe_name: &str, role: Role) -> Result<Self, ClientError> {
        if let Some(client) = Self::connect(pipe_name, role).await? {
            return Ok(client);
        }
        let exe = std::env::current_exe().map_err(|e| Error::io("cannot find own path", e))?;
        // Not the caller's folder, which the daemon would otherwise lock.
        let dir = exe.parent().unwrap_or(&exe);
        process::spawn_detached(&exe, &["daemon"], dir)?;
        let deadline = Instant::now() + START_TIMEOUT;
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
            if let Some(client) = Self::connect(pipe_name, role).await? {
                return Ok(client);
            }
        }
        Err(Error::Timeout("the daemon (see its log file)").into())
    }

    /// Sends one request and waits for its answer.
    pub async fn call(&self, request: Request) -> Result<Response, ClientError> {
        let limit = match request {
            Request::Observe(_)
            | Request::Act(_)
            | Request::Annotate(_)
            | Request::Clipboard(_)
            | Request::Pair { .. }
            | Request::NextInstruction => TOOL_TIMEOUT,
            _ => QUICK_TIMEOUT,
        };
        let closed = || io::Error::from(io::ErrorKind::UnexpectedEof);
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut waiting = lock(&self.waiting);
            waiting.last_id += 1;
            let id = waiting.last_id;
            waiting.calls.as_mut().ok_or_else(closed)?.insert(id, tx);
            id
        };
        let exchange = async {
            let frame = RequestFrame { id, request };
            write_frame(&mut *self.writer.lock().await, &frame).await?;
            rx.await.map_err(|_| closed())
        };
        let answer = tokio::time::timeout(limit, exchange).await;
        if let Some(calls) = &mut lock(&self.waiting).calls {
            calls.remove(&id);
        }
        Ok(answer.map_err(io::Error::from)???)
    }
}
