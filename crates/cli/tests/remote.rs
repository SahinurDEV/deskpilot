//! Remote access from the first unauthenticated request to a tool call on a
//! real daemon. The user's click is played by the test; nothing else is.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use dp_core::protocol::{Role, SessionState, Status};
use dp_mcp::remote::{Approver, Ended, Settings, serve};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const CALLBACK: &str = "https://claude.ai/api/mcp/auth_callback";
/// The example of RFC 7636, appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

struct Reply {
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        // Event streams carry the message in a `data:` line.
        let text = match self.body.find("data: {") {
            Some(at) => self.body[at + 6..].lines().next().unwrap(),
            None => self.body.trim(),
        };
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }
}

struct Http {
    port: u16,
    host: String,
}

impl Http {
    async fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n",
            self.host,
            body.len()
        );
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        request.push_str(body);
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        let mut chunk = [0u8; 8192];
        // An event stream may stay open after its message.
        let done = |raw: &[u8]| {
            let text = String::from_utf8_lossy(raw);
            text.contains("text/event-stream")
                && text
                    .find("data: {")
                    .is_some_and(|at| text[at..].contains('\n'))
        };
        while !done(&raw) {
            let read = tokio::time::timeout(Duration::from_secs(30), stream.read(&mut chunk));
            match read.await.expect("no answer") {
                Ok(0) | Err(_) => break,
                Ok(n) => raw.extend_from_slice(&chunk[..n]),
            }
        }
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let mut lines = head.lines();
        let status = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let headers = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
            .collect();
        Reply {
            status,
            headers,
            body: body.to_owned(),
        }
    }

    async fn get(&self, path: &str) -> Reply {
        self.send("GET", path, &[], "").await
    }

    async fn form(&self, path: &str, body: &str) -> Reply {
        let kind = [("Content-Type", "application/x-www-form-urlencoded")];
        self.send("POST", path, &kind, body).await
    }

    async fn mcp(&self, token: &str, session: Option<&str>, message: Value) -> Reply {
        let bearer = format!("Bearer {token}");
        let mut headers = vec![
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Authorization", bearer.as_str()),
        ];
        if let Some(session) = session {
            headers.push(("Mcp-Session-Id", session));
            headers.push(("MCP-Protocol-Version", "2025-06-18"));
        }
        self.send("POST", "/mcp", &headers, &message.to_string())
            .await
    }
}

/// Registers a client and asks to pair. Returns the client, the code shown
/// in the browser and where the browser waits.
async fn ask_to_pair(http: &Http) -> (String, String, String) {
    let metadata = json!({ "client_name": "Claude", "redirect_uris": [CALLBACK] }).to_string();
    let json = [("Content-Type", "application/json")];
    let registered = http.send("POST", "/register", &json, &metadata).await;
    assert_eq!(registered.status, 201, "{}", registered.body);
    let client = registered.json()["client_id"].as_str().unwrap().to_owned();
    let page = http
        .get(&format!(
            "/authorize?response_type=code&client_id={client}&state=xyz&code_challenge={CHALLENGE}\
             &code_challenge_method=S256&redirect_uri=https%3A%2F%2Fclaude.ai%2Fapi%2Fmcp%2Fauth_callback"
        ))
        .await;
    assert_eq!(page.status, 200, "{}", page.body);
    let after = |mark: &str, end: char| {
        let from = page.body.find(mark).unwrap() + mark.len();
        page.body[from..].split(end).next().unwrap().to_owned()
    };
    (client, after("class=\"code\">", '<'), after("url=", '"'))
}

#[tokio::test]
async fn pairing_signs_in_and_reaches_the_daemon() {
    let env = Env::new("remote");
    env.start_daemon().await;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let host = format!("127.0.0.1:{port}");
    let url = format!("http://{host}");
    let settings = Settings {
        url: url.clone(),
        pipe_name: env.pipe(),
        state_file: Some(env.home.join("remote.json")),
        redirects: vec![CALLBACK.into()],
        token_days: 30,
        pair_minutes: 15,
    };
    // The user: sees a question, and answers as the test says.
    let allow = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (answer, questions) = (Arc::clone(&allow), Arc::clone(&seen));
    let approver: Approver = Arc::new(move |client, code| {
        questions.lock().unwrap().push((client, code));
        let allowed = answer.load(Ordering::SeqCst);
        Box::pin(async move { allowed })
    });
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, settings, approver, async {
        let _ = stopped.await;
    }));
    let http = Http { port, host };

    // Nothing works without a token, and the answer says where to sign in.
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    for token in ["", "guess"] {
        let shut = http.mcp(token, None, call.clone()).await;
        assert_eq!(shut.status, 401);
        let hint = &shut.headers["www-authenticate"];
        assert!(
            hint.contains(&format!("{url}/.well-known/oauth-protected-resource")),
            "{hint}"
        );
    }
    let resource = http
        .get("/.well-known/oauth-protected-resource")
        .await
        .json();
    assert_eq!(resource["resource"], format!("{url}/mcp"));
    assert_eq!(resource["authorization_servers"][0], url);
    let issuer = http
        .get("/.well-known/oauth-authorization-server")
        .await
        .json();
    assert_eq!(issuer["issuer"], url);
    assert_eq!(issuer["code_challenge_methods_supported"][0], "S256");
    // Another name for this PC is a page elsewhere using the user's browser.
    let stranger = Http {
        port,
        host: "evil.example".into(),
    };
    assert_eq!(
        stranger
            .get("/.well-known/oauth-protected-resource")
            .await
            .status,
        421
    );
    assert_eq!(stranger.mcp("", None, call.clone()).await.status, 421);
    let elsewhere = json!({ "redirect_uris": ["https://evil.example/cb"] }).to_string();
    let json = [("Content-Type", "application/json")];
    assert_eq!(
        http.send("POST", "/register", &json, &elsewhere)
            .await
            .status,
        400
    );

    // The user says no: no code, so no token.
    let (client, shown, wait) = ask_to_pair(&http).await;
    let refused = http.get(&wait).await;
    assert_eq!(refused.status, 302);
    let target = &refused.headers["location"];
    assert!(
        target.starts_with(CALLBACK) && target.contains("error=access_denied"),
        "{target}"
    );
    assert!(
        target.contains("state=xyz") && !target.contains("code="),
        "{target}"
    );
    assert_eq!(*seen.lock().unwrap(), [("Claude".to_owned(), shown)]);
    let nothing = format!(
        "grant_type=authorization_code&client_id={client}&code=x&code_verifier={VERIFIER}\
         &redirect_uri={CALLBACK}"
    );
    let denied = http.form("/token", &nothing).await;
    assert_eq!(
        (denied.status, denied.json()["error"].as_str()),
        (400, Some("invalid_grant"))
    );

    // The user says yes, to the code their browser shows.
    allow.store(true, Ordering::SeqCst);
    let (client, shown, wait) = ask_to_pair(&http).await;
    let allowed = http.get(&wait).await;
    assert_eq!(seen.lock().unwrap()[1], ("Claude".to_owned(), shown));
    let target = &allowed.headers["location"];
    let code = target
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let exchange = format!(
        "grant_type=authorization_code&client_id={client}&code={code}&code_verifier={VERIFIER}\
         &redirect_uri=https%3A%2F%2Fclaude.ai%2Fapi%2Fmcp%2Fauth_callback"
    );
    let tokens = http.form("/token", &exchange).await;
    assert_eq!(tokens.status, 200, "{}", tokens.body);
    let tokens = tokens.json();
    let access = tokens["access_token"].as_str().unwrap();
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(
        http.form("/token", &exchange).await.status,
        400,
        "a code works once"
    );

    // With the token it is the same MCP server as on stdin and stdout.
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": "test", "version": "1" } } });
    let hello = http.mcp(access, None, hello).await;
    assert_eq!(hello.status, 200, "{}", hello.body);
    assert_eq!(hello.json()["result"]["serverInfo"]["name"], "deskpilot");
    let session = hello.headers["mcp-session-id"].clone();
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert_eq!(http.mcp(access, Some(&session), ready).await.status, 202);
    let status = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "session", "arguments": { "action": "status" } } });
    let status = http.mcp(access, Some(&session), status).await.json();
    let text = status["result"]["content"][0]["text"].as_str().unwrap();
    let status: Status = serde_json::from_str(text).unwrap();
    assert_eq!(status.session, Some(SessionState::Idle));
    assert_eq!(status.agent_sessions, 1);

    // A new refresh token replaces the old access by a new one.
    let renew = format!(
        "grant_type=refresh_token&client_id={client}&refresh_token={}",
        tokens["refresh_token"].as_str().unwrap()
    );
    let renewed = http.form("/token", &renew).await.json();
    let list = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" });
    let fresh = renewed["access_token"].as_str().unwrap();
    let tools = http.mcp(fresh, Some(&session), list).await.json();
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 6);
    let saved = std::fs::read_to_string(env.home.join("remote.json")).unwrap();
    assert!(
        !saved.contains(access) && !saved.contains(fresh),
        "tokens on disk"
    );

    // Shutting the daemon down ends remote access; it does not start again.
    let output = env.command(&["stop", "--daemon"]).output().unwrap();
    assert!(output.status.success());
    let ended = tokio::time::timeout(Duration::from_secs(15), server).await;
    assert_eq!(ended.unwrap().unwrap().unwrap(), Ended::DaemonGone);
    assert!(env.try_connect(Role::User).await.is_none(), "revived");
    drop(stop);
}
