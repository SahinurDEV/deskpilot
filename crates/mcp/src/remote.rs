//! MCP over HTTP for AI clients that reach this PC through a tunnel, such as
//! a connector in a chat app on the user's phone.
//!
//! The listener is bound to this PC only. A client gets in with a token that
//! exists only after the user clicked Allow on this PC's own screen (see
//! `oauth`). All remote clients share one connection to the daemon: once the
//! user shuts the daemon down, remote access is over too.

use crate::oauth::{self, ACCESS_SECS, Ask, Book, Refusal};
use crate::{Link, Server};
use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{
    AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, HOST, HeaderValue, LOCATION, WWW_AUTHENTICATE,
};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::json;
use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing::{info, warn};

/// The path of the MCP endpoint; the address to give the AI app ends in it.
pub const MCP_PATH: &str = "/mcp";
const LARGEST_BODY: usize = 64 * 1024;
/// How long the browser waits for the user's answer before it gives up.
const LONGEST_WAIT: Duration = Duration::from_secs(90);
const DAEMON_CHECK: Duration = Duration::from_secs(3);

type Body = BoxBody<Bytes, Infallible>;
type Answer = Response<Body>;

/// Asks the user on this PC's screen whether the named client, whose browser
/// shows the given code, may pair. Only real hardware can make it say yes.
pub type Approver =
    Arc<dyn Fn(String, String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

pub struct Settings {
    /// The public address of the tunnel, without a path.
    pub url: String,
    pub pipe_name: String,
    /// Where paired clients are remembered. `None`: only in memory.
    pub state_file: Option<PathBuf>,
    pub redirects: Vec<String>,
    pub token_days: u64,
    pub pair_minutes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The `stop` future finished.
    Asked,
    /// The user shut the daemon down. Only they may start it again.
    DaemonGone,
}

#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    #[error("the address must look like https://name.example, without a path: {0}")]
    Address(String),
    #[error("cannot accept connections: {0}")]
    Listen(#[from] std::io::Error),
}

struct App {
    url: String,
    /// What the `Host` header must say.
    authority: String,
    book: Mutex<Book>,
    approver: Approver,
    mcp: StreamableHttpService<Server, LocalSessionManager>,
    /// Where each asking browser goes once the user has answered.
    answers: Mutex<HashMap<String, watch::Receiver<Option<String>>>>,
}

/// The part of `https://host[:port]` after the scheme, if that is all there is.
fn authority(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    (!rest.is_empty() && rest.chars().all(plain)).then_some(rest)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Serves until `stop` finishes or the daemon is gone.
pub async fn serve(
    listener: TcpListener,
    settings: Settings,
    approver: Approver,
    stop: impl Future<Output = ()>,
) -> Result<Ended, RemoteError> {
    let url = settings.url.trim_end_matches('/').to_owned();
    let authority = authority(&url)
        .ok_or_else(|| RemoteError::Address(url.clone()))?
        .to_owned();
    let link = Arc::new(Link::new(settings.pipe_name, true));
    let config = StreamableHttpServerConfig::default().with_allowed_hosts([authority.clone()]);
    let cancel = config.cancellation_token.clone();
    let for_sessions = Arc::clone(&link);
    let mcp = StreamableHttpService::new(
        move || {
            Ok(Server {
                link: Arc::clone(&for_sessions),
            })
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let options = oauth::Options {
        url: url.clone(),
        file: settings.state_file,
        redirects: settings.redirects,
        token_days: settings.token_days,
        pair_minutes: settings.pair_minutes,
    };
    let app = Arc::new(App {
        url,
        authority,
        book: Mutex::new(Book::open(options, now())),
        approver,
        mcp,
        answers: Mutex::default(),
    });
    info!(paired = app.book().paired(), "remote access is on");

    // Connect now: the panel then shows that remote access is on, and the
    // daemon stays for as long as this runs.
    let daemon_gone = async {
        if let Err(e) = link.client().await {
            warn!("daemon not available yet: {e}");
        }
        loop {
            tokio::time::sleep(DAEMON_CHECK).await;
            if link.lost().await {
                break;
            }
        }
    };
    let accept = async {
        loop {
            let (stream, _) = listener.accept().await?;
            let app = Arc::clone(&app);
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let app = Arc::clone(&app);
                    async move { Ok::<_, Infallible>(app.route(request).await) }
                });
                let served = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
                if let Err(e) = served {
                    tracing::debug!("a connection ended badly: {e}");
                }
            });
        }
    };
    let ended = tokio::select! {
        () = stop => Ok(Ended::Asked),
        () = daemon_gone => Ok(Ended::DaemonGone),
        failed = accept => failed,
    };
    cancel.cancel();
    info!("remote access is off");
    ended
}

fn full(status: StatusCode, kind: &'static str, body: impl Into<Bytes>) -> Answer {
    let mut answer = Response::new(Full::new(body.into()).boxed());
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

fn text(status: StatusCode, body: &'static str) -> Answer {
    full(status, "text/plain; charset=utf-8", body)
}

fn data(status: StatusCode, value: &serde_json::Value) -> Answer {
    full(status, "application/json", value.to_string())
}

fn refused(refusal: Refusal) -> Answer {
    let status = match refusal {
        Refusal::Client => StatusCode::UNAUTHORIZED,
        Refusal::Random => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    let body = json!({ "error": refusal.code(), "error_description": refusal.to_string() });
    data(status, &body)
}

/// A page for the user's browser. `message` and `code` hold nothing a
/// stranger wrote except what `plain` let through.
fn page(status: StatusCode, title: &str, message: &str, code: &str, next: Option<&str>) -> Answer {
    let plain = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_ascii_alphanumeric() || " .,:-_'".contains(*c))
            .collect()
    };
    let refresh = next.map_or(String::new(), |to| {
        format!("<meta http-equiv=\"refresh\" content=\"1;url={to}\">")
    });
    let code = if code.is_empty() {
        String::new()
    } else {
        format!("<div class=\"code\">{}</div>", plain(code))
    };
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">{refresh}\
         <title>DeskPilot</title><style>\
         body{{margin:0;min-height:100vh;display:grid;place-items:center;\
         background:#10151b;color:#f2f5f7;font:16px/1.5 system-ui,sans-serif}}\
         main{{max-width:26rem;margin:1.5rem;padding:2rem;border-radius:1.5rem;\
         background:#1a222b;border:1px solid #2c3742}}\
         h1{{font-size:1.25rem;margin:0 0 .75rem}}p{{margin:.5rem 0;color:#b8c2cc}}\
         .code{{font:600 2.5rem ui-monospace,monospace;letter-spacing:.2em;\
         text-align:center;margin:1.25rem 0;color:#16b09e}}</style></head>\
         <body><main><h1>{title}</h1><p>{message}</p>{code}</main></body></html>",
        title = plain(title),
        message = plain(message),
    );
    let mut answer = full(status, "text/html; charset=utf-8", html);
    let headers = answer.headers_mut();
    let policy = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'";
    headers.insert("content-security-policy", HeaderValue::from_static(policy));
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    answer
}

impl App {
    fn book(&self) -> std::sync::MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answers(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<String, watch::Receiver<Option<String>>>> {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn route(self: &Arc<Self>, request: Request<Incoming>) -> Answer {
        // Another name for this PC means a page elsewhere is trying to reach
        // us through the user's browser.
        let host = request.headers().get(HOST).and_then(|h| h.to_str().ok());
        if !host.is_some_and(|h| h.eq_ignore_ascii_case(&self.authority)) {
            return text(StatusCode::MISDIRECTED_REQUEST, "Wrong address.");
        }
        let path = request.uri().path().to_owned();
        let get = request.method() == Method::GET;
        let post = request.method() == Method::POST;
        match path.as_str() {
            MCP_PATH => self.mcp(request).await,
            "/.well-known/oauth-protected-resource"
            | "/.well-known/oauth-protected-resource/mcp"
                if get =>
            {
                data(StatusCode::OK, &self.resource())
            }
            "/.well-known/oauth-authorization-server" | "/.well-known/openid-configuration"
                if get =>
            {
                data(StatusCode::OK, &self.issuer())
            }
            "/register" if post => match body(request).await {
                Ok(bytes) => self.register(&bytes),
                Err(answer) => answer,
            },
            "/authorize" if get => self.authorize(request.uri().query().unwrap_or("")),
            "/authorize/wait" if get => self.wait(request.uri().query().unwrap_or("")).await,
            "/token" if post => match body(request).await {
                Ok(bytes) => self.token(&bytes),
                Err(answer) => answer,
            },
            "/" if get => text(StatusCode::OK, "DeskPilot remote access."),
            _ => text(StatusCode::NOT_FOUND, "Not found."),
        }
    }

    fn resource(&self) -> serde_json::Value {
        json!({
            "resource": format!("{}{MCP_PATH}", self.url),
            "authorization_servers": [self.url],
            "bearer_methods_supported": ["header"],
        })
    }

    fn issuer(&self) -> serde_json::Value {
        json!({
            "issuer": self.url,
            "authorization_endpoint": format!("{}/authorize", self.url),
            "token_endpoint": format!("{}/token", self.url),
            "registration_endpoint": format!("{}/register", self.url),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
        })
    }

    async fn mcp(&self, request: Request<Incoming>) -> Answer {
        let bearer = request
            .headers()
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token.trim().to_owned());
        let admitted = bearer
            .as_deref()
            .is_some_and(|token| self.book().admits(token, now()));
        if admitted {
            return self.mcp.handle(request).await;
        }
        let mut answer = text(StatusCode::UNAUTHORIZED, "Sign in first.");
        let wrong = if bearer.is_some() {
            ", error=\"invalid_token\""
        } else {
            ""
        };
        let hint = format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource\"{wrong}",
            self.url
        );
        if let Ok(value) = HeaderValue::from_str(&hint) {
            answer.headers_mut().insert(WWW_AUTHENTICATE, value);
        }
        answer
    }

    fn register(&self, body: &[u8]) -> Answer {
        #[derive(serde::Deserialize)]
        struct Registration {
            #[serde(default)]
            redirect_uris: Vec<String>,
            #[serde(default)]
            client_name: String,
        }
        let Ok(asked) = serde_json::from_slice::<Registration>(body) else {
            return refused(Refusal::Request("the body must be JSON client metadata"));
        };
        match self
            .book()
            .register(&asked.client_name, &asked.redirect_uris)
        {
            Ok(client) => data(
                StatusCode::CREATED,
                &json!({
                    "client_id": client.id,
                    "client_name": client.name,
                    "redirect_uris": client.redirects,
                    "grant_types": ["authorization_code", "refresh_token"],
                    "response_types": ["code"],
                    "token_endpoint_auth_method": "none",
                }),
            ),
            Err(refusal) => refused(refusal),
        }
    }

    /// Shows the user's browser a code and puts the question on the PC's
    /// screen. The browser then waits at `/authorize/wait`.
    fn authorize(self: &Arc<Self>, query: &str) -> Answer {
        let mut form = oauth::parse_form(query);
        let mut take = |name: &str| form.remove(name).unwrap_or_default();
        let ask = Ask {
            response_type: take("response_type"),
            client_id: take("client_id"),
            redirect_uri: take("redirect_uri"),
            code_challenge: take("code_challenge"),
            code_challenge_method: take("code_challenge_method"),
            state: form.remove("state"),
        };
        let asked = match self.book().begin(&ask, now()) {
            Ok(asked) => asked,
            // Never send the browser to an address that was not checked.
            Err(refusal) => {
                let message = refusal.to_string();
                return page(StatusCode::BAD_REQUEST, "Not possible", &message, "", None);
            }
        };
        info!(client = asked.client_name, "asking the user to pair");
        let (answered, answer) = watch::channel(None);
        self.answers().insert(asked.id.clone(), answer);
        let app = Arc::clone(self);
        let question = (self.approver)(asked.client_name.clone(), asked.shown.clone());
        let id = asked.id.clone();
        tokio::spawn(async move {
            let allowed = question.await;
            let target = app.book().finish(&id, allowed, now());
            info!(allowed, "the user answered");
            answered.send_replace(target);
            // Whoever waits has the answer now. Later nobody needs it.
            tokio::time::sleep(LONGEST_WAIT).await;
            app.answers().remove(&id);
        });
        let next = format!("/authorize/wait?id={}", oauth::encode(&asked.id));
        let message = "Look at the screen of your PC. If DeskPilot shows this same code there, \
                       click Allow on the PC. This page goes on by itself.";
        page(
            StatusCode::OK,
            "Confirm on your PC",
            message,
            &asked.shown,
            Some(&next),
        )
    }

    async fn wait(&self, query: &str) -> Answer {
        let id = oauth::parse_form(query).remove("id").unwrap_or_default();
        let Some(mut answer) = self.answers().get(&id).cloned() else {
            let message = "This request is over. Start again from your AI app.";
            return page(StatusCode::GONE, "Not possible", message, "", None);
        };
        let waited = tokio::time::timeout(LONGEST_WAIT, answer.wait_for(Option::is_some)).await;
        let target = match waited {
            Ok(Ok(target)) => target.clone(),
            _ => None,
        };
        match target.and_then(|to| HeaderValue::from_str(&to).ok()) {
            Some(to) => {
                let mut answer = text(StatusCode::FOUND, "Continue in your AI app.");
                answer.headers_mut().insert(LOCATION, to);
                answer
            }
            None => {
                let message = "There was no answer on the PC. Start again from your AI app.";
                page(StatusCode::GATEWAY_TIMEOUT, "No answer", message, "", None)
            }
        }
    }

    fn token(&self, body: &[u8]) -> Answer {
        let form = oauth::parse_form(&String::from_utf8_lossy(body));
        let field = |name: &str| form.get(name).map_or("", String::as_str);
        let mut book = self.book();
        let issued = match field("grant_type") {
            "authorization_code" => book.exchange(
                field("client_id"),
                field("code"),
                field("code_verifier"),
                field("redirect_uri"),
                now(),
            ),
            "refresh_token" => book.renew(field("client_id"), field("refresh_token"), now()),
            _ => Err(Refusal::GrantType),
        };
        drop(book);
        match issued {
            Ok(tokens) => {
                info!(grant = field("grant_type"), "tokens issued");
                data(
                    StatusCode::OK,
                    &json!({
                        "access_token": tokens.access,
                        "token_type": "Bearer",
                        "expires_in": ACCESS_SECS,
                        "refresh_token": tokens.refresh,
                    }),
                )
            }
            Err(refusal) => refused(refusal),
        }
    }
}

async fn body(request: Request<Incoming>) -> Result<Bytes, Answer> {
    Limited::new(request.into_body(), LARGEST_BODY)
        .collect()
        .await
        .map(http_body_util::Collected::to_bytes)
        .map_err(|_| text(StatusCode::PAYLOAD_TOO_LARGE, "The request is too large."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bare_addresses_are_taken() {
        assert_eq!(authority("https://a-b.example"), Some("a-b.example"));
        assert_eq!(authority("http://127.0.0.1:4000"), Some("127.0.0.1:4000"));
        for bad in ["a.example", "https://", "https://a.example/mcp", "ftp://a"] {
            assert_eq!(authority(bad), None, "{bad}");
        }
        assert_eq!(authority("https://a.example?x"), None);
        assert_eq!(authority("https://user@a.example"), None);
    }
}
