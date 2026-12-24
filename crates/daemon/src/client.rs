//! Connecting to the daemon, starting it first if necessary.

use dp_core::protocol::{
    Failure, PROTOCOL_VERSION, Request, RequestFrame, Response, ResponseFrame, Role, read_frame,
    write_frame,
};
use dp_core::{Error, product};
use dp_platform_windows::{pipe, process};
use std::io;
use std::time::{Duration, Instant};
use tokio::net::windows::named_pipe::NamedPipeClient;

const START_TIMEOUT: Duration = Duration::from_secs(5);
const CALL_TIMEOUT: Duration = Duration::from_secs(5);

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

pub struct Client {
    pipe: NamedPipeClient,
    last_id: u64,
}

impl Client {
    /// Connects to a running daemon. `None` means there is none.
    pub async fn connect(pipe_name: &str, role: Role) -> Result<Option<Self>, ClientError> {
        let Some(pipe) = pipe::connect(pipe_name).await? else {
            return Ok(None);
        };
        let mut client = Self { pipe, last_id: 0 };
        let hello = Request::Hello {
            protocol: PROTOCOL_VERSION,
            role,
        };
        client.call(hello).await?;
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

    /// Sends one request and waits for its answer. After a `Connection` error
    /// or if the future is dropped midway, discard the client.
    pub async fn call(&mut self, request: Request) -> Result<Response, ClientError> {
        self.last_id += 1;
        let id = self.last_id;
        let exchange = async {
            write_frame(&mut self.pipe, &RequestFrame { id, request }).await?;
            read_frame::<_, ResponseFrame>(&mut self.pipe).await
        };
        let reply = tokio::time::timeout(CALL_TIMEOUT, exchange)
            .await
            .map_err(io::Error::from)??;
        match reply {
            Some(reply) if reply.id == id => Ok(reply.result?),
            Some(_) => Err(io::Error::other("the reply does not match the request").into()),
            None => Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
        }
    }
}
