//! Shared by the integration tests. Each test has its own daemon, settings
//! and logs, so they can run side by side.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use dp_core::product;
use dp_core::protocol::{Request, Response, Role, Status};
use dp_core::tools::{ActParams, ObserveParams, ToolReply};
use dp_daemon::client::{Client, ClientError};
use dp_platform_windows::pipe;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Env {
    tag: String,
    pub home: PathBuf,
}

impl Env {
    pub fn new(test: &str) -> Self {
        Self::with_config(test, "")
    }

    pub fn with_config(test: &str, config: &str) -> Self {
        let tag = format!("{test}-{}", std::process::id());
        let home = std::env::temp_dir().join(format!("{}-test-{tag}", product::SLUG));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("config.toml"), config).unwrap();
        Self { tag, home }
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_deskpilot"));
        command
            .args(args)
            .env(product::ENV_HOME, &self.home)
            .env(product::ENV_INSTANCE, &self.tag);
        command
    }

    pub fn pipe(&self) -> String {
        pipe::pipe_name(Some(&self.tag)).unwrap()
    }

    pub async fn start_daemon(&self) -> Child {
        // Nothing inherited: a daemon that outlives a failed test must not
        // keep the test runner's output open.
        let child = self
            .command(&["daemon"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        eventually("the daemon to listen", async || {
            self.try_connect(Role::User).await.is_some()
        })
        .await;
        child
    }

    pub async fn try_connect(&self, role: Role) -> Option<Client> {
        Client::connect(&self.pipe(), role).await.unwrap()
    }

    pub async fn connect(&self, role: Role) -> Client {
        self.try_connect(role).await.expect("no daemon")
    }

    /// Starts a daemon and connects to it as an agent.
    pub async fn agent(&self) -> Client {
        self.start_daemon().await;
        self.connect(Role::Agent).await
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

pub async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check().await {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub async fn status(client: &Client) -> Status {
    match client.call(Request::Status).await.unwrap() {
        Response::Status(status) => status,
        other => panic!("expected a status, got {other:?}"),
    }
}

pub fn refusal(result: Result<Response, ClientError>) -> dp_core::protocol::ErrorCode {
    match result {
        Err(ClientError::Refused(failure)) => failure.code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

pub async fn tool(client: &Client, request: Request) -> ToolReply {
    match client.call(request).await.unwrap() {
        Response::Tool(reply) => reply,
        other => panic!("expected a tool reply, got {other:?}"),
    }
}

pub async fn observe(client: &Client, params: Value) -> ToolReply {
    let params: ObserveParams = serde_json::from_value(params).unwrap();
    tool(client, Request::Observe(params)).await
}

/// Runs steps given as JSON.
pub async fn act(client: &Client, state_id: Option<u64>, steps: Value) -> ToolReply {
    let params: ActParams =
        serde_json::from_value(json!({ "state_id": state_id, "steps": steps })).unwrap();
    tool(client, Request::Act(params)).await
}

/// One line of the element list.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: u64,
    pub role: String,
    pub name: String,
    pub value: String,
    pub state: String,
    /// left, top, right, bottom in the state's coordinates.
    pub bounds: [i32; 4],
}

impl Row {
    pub fn center(&self) -> (i32, i32) {
        let [l, t, r, b] = self.bounds;
        ((l + r) / 2, (t + b) / 2)
    }
}

pub fn state_id(text: &str) -> u64 {
    let line = text.lines().find(|l| l.starts_with("state ")).expect(text);
    line.split(' ').nth(1).unwrap().parse().unwrap()
}

pub fn rows(text: &str) -> Vec<Row> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('|').collect();
            let [id, role, name, value, state, bounds] = fields.as_slice() else {
                return None;
            };
            let bounds: Vec<i32> = bounds.split(',').filter_map(|n| n.parse().ok()).collect();
            Some(Row {
                id: id.parse().ok()?,
                role: (*role).into(),
                name: (*name).into(),
                value: (*value).into(),
                state: (*state).into(),
                bounds: bounds.try_into().ok()?,
            })
        })
        .collect()
}

pub fn row(text: &str, role: &str, name: &str) -> Row {
    rows(text)
        .into_iter()
        .find(|r| r.role == role && r.name == name)
        .unwrap_or_else(|| panic!("no {role} \"{name}\" in:\n{text}"))
}

/// Drives `deskpilot mcp` exactly as an AI client does.
pub struct McpClient {
    pub child: Child,
    pub lines: BufReader<ChildStdout>,
    last_id: u64,
}

impl McpClient {
    pub fn start(env: &Env) -> (Self, Value) {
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

    pub fn send(&mut self, message: &Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    /// Sends a request without waiting for its answer.
    pub fn begin(&mut self, method: &str, params: Value) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.begin(method, params);
        let mut line = String::new();
        self.lines.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).expect("stdout must be pure JSON-RPC");
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"].clone()
    }

    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
    }

    pub fn session(&mut self, action: &str) -> Value {
        self.call("session", json!({ "action": action }))
    }
}
