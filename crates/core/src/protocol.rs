//! Messages between the daemon and its clients.
//!
//! Each frame is a little-endian `u32` length followed by that many bytes of
//! JSON. A connection starts with [`Request::Hello`].

use crate::tools::{ActParams, AnnotateParams, ClipboardParams, ObserveParams, ToolReply};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Raised on every incompatible change.
pub const PROTOCOL_VERSION: u32 = 3;
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Acts for an AI client. May take control but not administer the daemon.
    Agent,
    /// The user's own command line.
    User,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Hello {
        protocol: u32,
        role: Role,
    },
    Status,
    /// Agent: give control back.
    ReleaseControl,
    /// Agent: read the screen.
    Observe(ObserveParams),
    /// Agent: run steps.
    Act(ActParams),
    Annotate(AnnotateParams),
    Clipboard(ClipboardParams),
    /// Agent: wait for text the user typed in the panel.
    NextInstruction,
    /// Agent: this session serves an AI client over the internet, which the
    /// panel then shows.
    MarkRemote,
    /// User: ask on the screen whether an AI client on the internet may pair
    /// with this PC. Only real hardware can say yes.
    Pair {
        client: String,
        code: String,
    },
    /// User: make agents wait. Deliberately there is no request to resume:
    /// that takes a real click in the panel.
    Pause,
    /// User: end every agent session.
    StopAll,
    /// User: end every agent session and exit the daemon.
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestFrame {
    pub id: u64,
    pub request: Request,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    Hello {
        version: String,
        pid: u32,
    },
    Status(Status),
    Done,
    Stopped {
        sessions: usize,
    },
    Tool(ToolReply),
    /// What the user answered on the screen.
    Answer {
        allowed: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// Connected, not controlling input.
    Idle,
    /// Controls input.
    Controlling,
    /// The user has taken over; every agent waits.
    PausedByUser,
    /// The user stopped it; it cannot take control again.
    StoppedByUser,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub pid: u32,
    pub uptime_secs: u64,
    /// State of the asking session; absent for the command line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionState>,
    pub agent_sessions: usize,
    /// Some session controls input right now.
    pub controlled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Busy,
    StoppedByUser,
    PausedByUser,
    Forbidden,
    VersionMismatch,
    BadRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct Failure {
    pub code: ErrorCode,
    pub message: String,
}

impl Failure {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseFrame {
    pub id: u64,
    pub result: Result<Response, Failure>,
}

pub async fn write_frame<W, T>(writer: &mut W, message: &T) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let mut frame = vec![0u8; 4];
    serde_json::to_writer(&mut frame, message)?;
    let len = frame.len() - 4;
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    frame[..4].copy_from_slice(&(len as u32).to_le_bytes());
    writer.write_all(&frame).await?;
    writer.flush().await
}

/// Reads one frame. `None` means the peer closed the connection cleanly.
pub async fn read_frame<R, T>(reader: &mut R) -> io::Result<Option<T>>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut header = [0u8; 4];
    if reader.read(&mut header[..1]).await? == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut header[1..]).await?;
    let len = u32::from_le_bytes(header) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    Ok(Some(serde_json::from_slice(&body)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_round_trip_then_report_close() {
        let (mut a, mut b) = tokio::io::duplex(8);
        let writer = tokio::spawn(async move {
            for id in 1..=2 {
                let request = Request::Status;
                write_frame(&mut a, &RequestFrame { id, request })
                    .await
                    .unwrap();
            }
        });
        for id in 1..=2 {
            let frame: RequestFrame = read_frame(&mut b).await.unwrap().unwrap();
            assert_eq!(frame.id, id);
        }
        writer.await.unwrap();
        assert!(
            read_frame::<_, RequestFrame>(&mut b)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn oversized_length_is_refused_before_allocating() {
        let mut bytes: &[u8] = &u32::MAX.to_le_bytes();
        let e = read_frame::<_, RequestFrame>(&mut bytes).await.unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn truncated_frame_is_an_error() {
        let mut bytes: &[u8] = &[9, 0, 0, 0, b'{'];
        let e = read_frame::<_, RequestFrame>(&mut bytes).await.unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
    }
}
