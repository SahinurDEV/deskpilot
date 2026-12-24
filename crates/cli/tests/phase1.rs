//! Runs the real executable. Each test has its own daemon, settings and logs.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dp_core::product;
use dp_core::protocol::{
    ErrorCode, Request, RequestFrame, Response, ResponseFrame, Role, SessionState, Status,
    read_frame, write_frame,
};
use dp_daemon::client::{Client, ClientError};
use dp_platform_windows::pipe;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

struct Env {
    tag: String,
    home: PathBuf,
}

impl Env {
    fn new(test: &str) -> Self {
        let tag = format!("{test}-{}", std::process::id());
        let home = std::env::temp_dir().join(format!("{}-test-{tag}", product::SLUG));
        std::fs::create_dir_all(&home).unwrap();
        Self { tag, home }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_deskpilot"));
        command
            .args(args)
            .env(product::ENV_HOME, &self.home)
            .env(product::ENV_INSTANCE, &self.tag);
        command
    }

    fn pipe(&self) -> String {
        pipe::pipe_name(Some(&self.tag)).unwrap()
    }

    async fn start_daemon(&self) -> Child {
        let child = self.command(&["daemon"]).spawn().unwrap();
        eventually("the daemon to listen", async || {
            self.try_connect(Role::User).await.is_some()
        })
        .await;
        child
    }

    async fn try_connect(&self, role: Role) -> Option<Client> {
        Client::connect(&self.pipe(), role).await.unwrap()
    }

    async fn connect(&self, role: Role) -> Client {
        self.try_connect(role).await.expect("no daemon")
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        // Also after a failed test: leave no daemon and no files behind.
        let _ = self.command(&["stop", "--daemon"]).output();
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.home).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check().await {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn status(client: &mut Client) -> Status {
    match client.call(Request::Status).await.unwrap() {
        Response::Status(status) => status,
        other => panic!("expected a status, got {other:?}"),
    }
}

fn refusal(result: Result<Response, ClientError>) -> ErrorCode {
    match result {
        Err(ClientError::Refused(failure)) => failure.code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Drives `deskpilot mcp` exactly as an AI client does.
struct McpClient {
    child: Child,
    lines: BufReader<std::process::ChildStdout>,
    last_id: u64,
}

impl McpClient {
    fn start(env: &Env) -> (Self, Value) {
        let mut child = env
            .command(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            lines,
            last_id: 0,
        };
        let hello = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" }
            }),
        );
        client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        (client, hello)
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let mut line = String::new();
        self.lines.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).expect("stdout must be pure JSON-RPC");
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"].clone()
    }

    fn session(&mut self, action: &str) -> Value {
        let params = json!({ "name": "session", "arguments": { "action": action } });
        self.request("tools/call", params)
    }
}

#[tokio::test]
async fn mcp_handshake_starts_an_independent_daemon() {
    let env = Env::new("mcp");
    let started = Instant::now();
    let (mut client, hello) = McpClient::start(&env);
    println!("initialize answered after {:?}", started.elapsed());
    assert_eq!(hello["serverInfo"]["name"], product::SLUG);
    assert_eq!(hello["protocolVersion"], "2025-06-18");
    assert!(
        hello["instructions"]
            .as_str()
            .unwrap()
            .contains("untrusted")
    );

    let tools = client.request("tools/list", json!({}));
    let tools = tools["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "session");
    assert_eq!(tools[0]["annotations"]["destructiveHint"], false);

    let result = client.session("status");
    println!("first status after {:?}: {result}", started.elapsed());
    let text = result["content"][0]["text"].as_str().unwrap();
    let status_json: Status = serde_json::from_str(text).unwrap();
    assert_eq!(status_json.session, Some(SessionState::Idle));
    assert_eq!(client.session("stop")["content"][0]["text"], "stopped");

    // Closing stdin ends the server. Its stdout must close as well, although
    // the daemon it started lives on: nothing may have been inherited.
    drop(client.child.stdin.take());
    let (tx, rx) = std::sync::mpsc::channel();
    let mut lines = client.lines;
    std::thread::spawn(move || {
        let mut rest = String::new();
        lines.read_to_string(&mut rest).unwrap();
        tx.send(rest).unwrap();
    });
    let rest = rx.recv_timeout(Duration::from_secs(5));
    assert_eq!(rest.expect("stdout stayed open"), "");
    assert!(client.child.wait().unwrap().success());
    let mut user = env.connect(Role::User).await;
    eventually("the session to end", async || {
        status(&mut user).await.agent_sessions == 0
    })
    .await;
    assert_eq!(status(&mut user).await.pid, status_json.pid);
}

#[tokio::test]
async fn agent_cannot_revive_a_daemon_the_user_shut_down() {
    let env = Env::new("revive");
    let (mut client, _) = McpClient::start(&env);
    assert_eq!(client.session("status")["isError"], false);
    let output = env.command(&["stop", "--daemon"]).output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.trim(), "Stopped 1 AI session(s) and the daemon.");
    for _ in 0..3 {
        let result = client.session("status");
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("session has ended"), "{text}");
    }
    assert!(env.try_connect(Role::User).await.is_none(), "revived");
    drop(client.child.stdin.take());
    client.child.wait().unwrap();
}

#[tokio::test]
async fn killed_client_frees_control_for_the_next() {
    let env = Env::new("busy");
    let mut daemon = env.start_daemon().await;
    let mut a = env.connect(Role::Agent).await;
    let mut b = env.connect(Role::Agent).await;
    a.call(Request::AcquireControl).await.unwrap();
    assert_eq!(
        refusal(b.call(Request::AcquireControl).await),
        ErrorCode::Busy
    );
    drop(a); // the pipe breaks, just as when the process is killed
    eventually("control to be free", async || {
        b.call(Request::AcquireControl).await.is_ok()
    })
    .await;
    assert_eq!(
        status(&mut b).await.session,
        Some(SessionState::Controlling)
    );

    let output = env.command(&["stop", "--daemon"]).output().unwrap();
    assert!(output.status.success());
    assert!(daemon.wait().unwrap().success());
}

#[tokio::test]
async fn user_stop_is_final_and_agents_cannot_administer() {
    let env = Env::new("stop");
    let mut daemon = env.start_daemon().await;
    let mut agent = env.connect(Role::Agent).await;
    agent.call(Request::AcquireControl).await.unwrap();
    for request in [Request::StopAll, Request::Shutdown] {
        assert_eq!(refusal(agent.call(request).await), ErrorCode::Forbidden);
    }

    let output = env.command(&["stop"]).output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.trim(), "Stopped 1 AI session(s).");
    assert_eq!(
        refusal(agent.call(Request::AcquireControl).await),
        ErrorCode::StoppedByUser
    );
    let mut fresh = env.connect(Role::Agent).await;
    fresh.call(Request::AcquireControl).await.unwrap();

    env.command(&["stop", "--daemon"]).output().unwrap();
    assert!(daemon.wait().unwrap().success());
}

#[tokio::test]
async fn daemon_survives_bad_input_and_wrong_versions() {
    let env = Env::new("bad");
    let mut daemon = env.start_daemon().await;

    let mut raw = pipe::connect(&env.pipe()).await.unwrap().unwrap();
    raw.write_all(&[255; 64]).await.unwrap();
    let mut raw = pipe::connect(&env.pipe()).await.unwrap().unwrap();
    raw.write_all(b"\x03\0\0\0{{{").await.unwrap();

    for (request, expected) in [
        (Request::Status, ErrorCode::BadRequest),
        (
            Request::Hello {
                protocol: 9999,
                role: Role::Agent,
            },
            ErrorCode::VersionMismatch,
        ),
    ] {
        let mut raw = pipe::connect(&env.pipe()).await.unwrap().unwrap();
        write_frame(&mut raw, &RequestFrame { id: 7, request })
            .await
            .unwrap();
        let reply: ResponseFrame = read_frame(&mut raw).await.unwrap().unwrap();
        assert_eq!(reply.id, 7);
        assert_eq!(reply.result.unwrap_err().code, expected);
    }

    let mut user = env.connect(Role::User).await;
    assert_eq!(status(&mut user).await.pid, daemon.id());
    env.command(&["stop", "--daemon"]).output().unwrap();
    assert!(daemon.wait().unwrap().success());
}

#[tokio::test]
async fn only_one_daemon_runs_and_it_exits_when_idle() {
    let env = Env::new("idle");
    std::fs::write(env.home.join("config.toml"), "[daemon]\nidle_exit_secs = 1").unwrap();
    let mut first = env.start_daemon().await;
    let mut user = env.connect(Role::User).await;
    assert!(env.command(&["daemon"]).status().unwrap().success());
    // A connected client keeps it alive beyond the idle time.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(status(&mut user).await.pid, first.id());
    drop(user);
    eventually("the idle exit", async || {
        first.try_wait().unwrap().is_some()
    })
    .await;
}

#[test]
fn broken_settings_are_reported_not_ignored() {
    let env = Env::new("config");
    std::fs::write(env.home.join("config.toml"), "[daemon]\nidle = 1").unwrap();
    let output = env.command(&["mcp"]).output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "stdout is for the protocol only");
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("unknown field `idle`"), "{message}");
}
