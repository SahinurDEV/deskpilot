//! The daemon, its pipe and the MCP server, without touching the desktop.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use dp_core::product;
use dp_core::protocol::{
    ErrorCode, Request, RequestFrame, ResponseFrame, Role, SessionState, Status, read_frame,
    write_frame,
};
use dp_platform_windows::pipe;
use serde_json::json;
use std::io::Read;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// A step that takes control without moving anything.
fn idle_step() -> serde_json::Value {
    json!([{ "do": "wait_for", "until": "settled" }])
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
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let expected = [
        "act",
        "annotate",
        "clipboard",
        "next_instruction",
        "observe",
        "session",
    ];
    assert_eq!(names, expected);
    let hint = |tool: &str, hint: &str| {
        let tool = tools.iter().find(|t| t["name"] == tool).unwrap();
        tool["annotations"][hint].clone()
    };
    assert_eq!(hint("observe", "readOnlyHint"), true);
    assert_eq!(hint("act", "destructiveHint"), true);
    assert_eq!(hint("session", "destructiveHint"), false);
    let schemas = serde_json::to_string(tools).unwrap();
    println!("tool definitions: {} bytes", schemas.len());
    // No tool may let the AI approve, resume or allow anything.
    for forbidden in ["approve", "resume", "allow", "confirm"] {
        assert!(!names.iter().any(|n| n.contains(forbidden)));
        let session = tools.iter().find(|t| t["name"] == "session").unwrap();
        assert!(!session["inputSchema"].to_string().contains(forbidden));
    }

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
    let user = env.connect(Role::User).await;
    eventually("the session to end", async || {
        status(&user).await.agent_sessions == 0
    })
    .await;
    assert_eq!(status(&user).await.pid, status_json.pid);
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
async fn second_session_is_busy_until_the_first_disconnects() {
    let env = Env::new("busy");
    let mut daemon = env.start_daemon().await;
    let a = env.connect(Role::Agent).await;
    let b = env.connect(Role::Agent).await;
    assert!(!act(&a, None, idle_step()).await.is_error);
    assert_eq!(status(&a).await.session, Some(SessionState::Controlling));
    let refused = act(&b, None, idle_step()).await;
    assert!(refused.is_error);
    assert!(refused.text.contains("Another session"), "{}", refused.text);
    drop(a); // the pipe breaks, just as when the process is killed
    eventually("control to be free", async || {
        !act(&b, None, idle_step()).await.is_error
    })
    .await;

    let output = env.command(&["stop", "--daemon"]).output().unwrap();
    assert!(output.status.success());
    assert!(daemon.wait().unwrap().success());
}

#[tokio::test]
async fn user_stop_and_pause_are_final_and_agents_cannot_administer() {
    let env = Env::new("stop");
    let mut daemon = env.start_daemon().await;
    let agent = env.connect(Role::Agent).await;
    assert!(!act(&agent, None, idle_step()).await.is_error);
    for request in [Request::StopAll, Request::Shutdown, Request::Pause] {
        assert_eq!(refusal(agent.call(request).await), ErrorCode::Forbidden);
    }

    let output = env.command(&["pause"]).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        status(&agent).await.session,
        Some(SessionState::PausedByUser)
    );
    let paused = act(&agent, None, idle_step()).await;
    assert!(
        paused.is_error && paused.text.contains("taken over"),
        "{}",
        paused.text
    );
    // Giving control back does not lift the pause, and looking is allowed.
    agent.call(Request::ReleaseControl).await.unwrap();
    assert!(act(&agent, None, idle_step()).await.is_error);
    assert!(
        !observe(&agent, json!({ "mode": "elements" }))
            .await
            .is_error
    );
    let other = env.connect(Role::Agent).await;
    assert!(act(&other, None, idle_step()).await.is_error);

    let output = env.command(&["stop"]).output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.trim(), "Stopped 2 AI session(s).");
    assert_eq!(
        status(&agent).await.session,
        Some(SessionState::StoppedByUser)
    );
    let stopped = act(&agent, None, idle_step()).await;
    assert!(
        stopped.text.contains("stopped this session"),
        "{}",
        stopped.text
    );
    let looked = agent.call(Request::Observe(Default::default())).await;
    assert_eq!(refusal(looked), ErrorCode::StoppedByUser);
    let fresh = env.connect(Role::Agent).await;
    assert!(!act(&fresh, None, idle_step()).await.is_error);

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

    let user = env.connect(Role::User).await;
    assert_eq!(status(&user).await.pid, daemon.id());
    env.command(&["stop", "--daemon"]).output().unwrap();
    assert!(daemon.wait().unwrap().success());
}

#[tokio::test]
async fn only_one_daemon_runs_and_it_exits_when_idle() {
    let env = Env::with_config("idle", "[daemon]\nidle_exit_secs = 1");
    let mut first = env.start_daemon().await;
    let user = env.connect(Role::User).await;
    assert!(env.command(&["daemon"]).status().unwrap().success());
    // A connected client keeps it alive beyond the idle time.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(status(&user).await.pid, first.id());
    drop(user);
    eventually("the idle exit", async || {
        first.try_wait().unwrap().is_some()
    })
    .await;
}

#[tokio::test]
async fn unused_control_ends_by_itself() {
    let env = Env::with_config(
        "expire",
        "[safety]\ncontrol_idle_secs = 1\nmouse_deadband = 100000",
    );
    let agent = env.agent().await;
    assert!(!act(&agent, None, idle_step()).await.is_error);
    assert!(status(&agent).await.controlled);
    eventually("control to expire", async || {
        !status(&agent).await.controlled
    })
    .await;
    assert_eq!(status(&agent).await.session, Some(SessionState::Idle));
}

#[test]
fn broken_settings_are_reported_not_ignored() {
    let env = Env::with_config("config", "[daemon]\nidle = 1");
    let output = env.command(&["mcp"]).output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "stdout is for the protocol only");
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("unknown field `idle`"), "{message}");
}

/// The daemon must not keep open what its starter merely inherited, such as
/// the pipe of a script that ran the command which started it.
#[test]
fn a_started_daemon_does_not_hold_the_callers_pipes() {
    let env = Env::new("pipes");
    let exe = env.command(&[]).get_program().to_owned();
    let mut shell = std::process::Command::new("cmd");
    shell.arg("/C").arg(exe).arg("doctor");
    for (key, value) in env.command(&[]).get_envs() {
        shell.env(key, value.unwrap());
    }
    let mut child = shell.stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        output.read_to_string(&mut text).unwrap();
        tx.send(text).unwrap();
    });
    let text = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("the pipe stayed open");
    assert!(text.contains("[ok  ] Daemon"), "{text}");
    child.wait().unwrap();
}
