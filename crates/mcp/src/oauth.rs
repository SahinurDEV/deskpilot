//! Sign-in for AI clients that reach this PC over the internet: a small
//! OAuth 2.1 authorization server (RFC 6749, 7591, 7636, 8414 and 9728)
//! whose only way to say yes is the user's own click on this PC's screen.
//!
//! Nothing here talks to the network or the screen, so all of it can be
//! tested. Tokens are kept only as hashes.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use tracing::warn;

/// How long an access token works. The client renews it by itself.
pub const ACCESS_SECS: u64 = 3600;
/// How long the client has to fetch its tokens after the user said yes.
const CODE_SECS: u64 = 300;
/// A question nobody came back for is forgotten after this long.
const PENDING_SECS: u64 = 300;
/// After a renewal the old refresh token still works this long, in case the
/// answer got lost on the way: the user may be far from the PC.
const RENEW_GRACE_SECS: u64 = 120;
/// Registrations that never paired; the oldest make room.
const MOST_UNPAIRED: usize = 64;
/// After this many refusals in a row nobody can ask any more.
const MOST_REFUSALS: u32 = 5;
const LONGEST_TEXT: usize = 512;

/// Why a request was turned down, as OAuth names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("{0}")]
    Request(&'static str),
    #[error("unknown client")]
    Client,
    #[error("the code or token is not valid")]
    Grant,
    #[error("this redirect address is not allowed")]
    Redirect,
    #[error("only authorization codes and refresh tokens are supported")]
    GrantType,
    #[error("{0}")]
    Closed(&'static str),
    #[error("the system gave no random numbers")]
    Random,
}

impl Refusal {
    /// The `error` value of RFC 6749 and 7591.
    pub fn code(self) -> &'static str {
        match self {
            Self::Request(_) => "invalid_request",
            Self::Client => "invalid_client",
            Self::Grant => "invalid_grant",
            Self::Redirect => "invalid_redirect_uri",
            Self::GrantType => "unsupported_grant_type",
            Self::Closed(_) => "access_denied",
            Self::Random => "server_error",
        }
    }
}

/// An AI client that registered itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientApp {
    pub id: String,
    pub name: String,
    pub redirects: Vec<String>,
}

/// What the client sent to the authorization endpoint.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    pub response_type: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub state: Option<String>,
}

/// A question that is now waiting for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub id: String,
    /// Shown both in the browser and on the PC, so that the user approves
    /// their own request and not somebody else's.
    pub shown: String,
    pub client_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

struct Pending {
    client: String,
    redirect: String,
    challenge: String,
    state: Option<String>,
    until: u64,
}

struct Grant {
    client: String,
    redirect: String,
    challenge: String,
    until: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Refresh {
    hash: String,
    client: String,
    until: u64,
}

/// What survives a restart: who is paired, and hashes of their refresh
/// tokens. A new address starts empty.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    url: String,
    clients: Vec<ClientApp>,
    refresh: Vec<Refresh>,
}

pub struct Options {
    /// The public address, without a path.
    pub url: String,
    pub file: Option<PathBuf>,
    /// Exact redirect addresses clients may use, besides loopback ones.
    pub redirects: Vec<String>,
    pub token_days: u64,
    pub pair_minutes: u64,
}

pub struct Book {
    file: Option<PathBuf>,
    redirects: Vec<String>,
    refresh_secs: u64,
    pairing_until: u64,
    saved: Saved,
    unpaired: HashMap<String, ClientApp>,
    oldest_unpaired: VecDeque<String>,
    pending: HashMap<String, Pending>,
    grants: HashMap<String, Grant>,
    access: HashMap<String, u64>,
    refusals: u32,
}

impl Book {
    pub fn open(options: Options, now: u64) -> Self {
        let mut saved = options
            .file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .filter(|saved| saved.url == options.url)
            .unwrap_or_default();
        saved.url = options.url;
        saved.refresh.retain(|r| r.until > now);
        saved
            .clients
            .retain(|c| saved.refresh.iter().any(|r| r.client == c.id));
        Self {
            file: options.file,
            redirects: options.redirects,
            refresh_secs: options.token_days.max(1) * 24 * 3600,
            pairing_until: now + options.pair_minutes * 60,
            saved,
            unpaired: HashMap::new(),
            oldest_unpaired: VecDeque::new(),
            pending: HashMap::new(),
            grants: HashMap::new(),
            access: HashMap::new(),
            refusals: 0,
        }
    }

    /// Clients that can come back without asking again.
    pub fn paired(&self) -> usize {
        self.saved.clients.len()
    }

    /// Dynamic client registration (RFC 7591).
    pub fn register(&mut self, name: &str, redirects: &[String]) -> Result<ClientApp, Refusal> {
        if redirects.is_empty() || redirects.len() > 8 {
            return Err(Refusal::Redirect);
        }
        if !redirects.iter().all(|uri| self.may_redirect(uri)) {
            return Err(Refusal::Redirect);
        }
        let name: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || " .-_".contains(*c))
            .take(40)
            .collect();
        let client = ClientApp {
            id: secret()?,
            name: if name.trim().is_empty() {
                "An AI app".into()
            } else {
                name
            },
            redirects: redirects.to_vec(),
        };
        while self.oldest_unpaired.len() >= MOST_UNPAIRED {
            if let Some(old) = self.oldest_unpaired.pop_front() {
                self.unpaired.remove(&old);
            }
        }
        self.oldest_unpaired.push_back(client.id.clone());
        self.unpaired.insert(client.id.clone(), client.clone());
        Ok(client)
    }

    /// The first half of the authorization request: checks it and makes the
    /// question for the user. `finish` must follow.
    pub fn begin(&mut self, ask: &Ask, now: u64) -> Result<Asked, Refusal> {
        let client = self.client(&ask.client_id).ok_or(Refusal::Client)?.clone();
        if !client
            .redirects
            .iter()
            .any(|registered| same_redirect(registered, &ask.redirect_uri))
        {
            return Err(Refusal::Redirect);
        }
        if ask.response_type != "code" {
            return Err(Refusal::Request("response_type must be code"));
        }
        let challenge = &ask.code_challenge;
        let plain = |c: char| c.is_ascii_alphanumeric() || "-._~".contains(c);
        if ask.code_challenge_method != "S256"
            || !(43..=128).contains(&challenge.len())
            || !challenge.chars().all(plain)
        {
            return Err(Refusal::Request("a PKCE S256 code_challenge is required"));
        }
        if ask.state.as_ref().is_some_and(|s| s.len() > LONGEST_TEXT) {
            return Err(Refusal::Request("state is too long"));
        }
        if now > self.pairing_until {
            return Err(Refusal::Closed(
                "Pairing is closed. Start remote access again at the PC to pair a new app.",
            ));
        }
        if self.refusals >= MOST_REFUSALS {
            return Err(Refusal::Closed(
                "Too many requests were refused. Start remote access again at the PC.",
            ));
        }
        self.pending.retain(|_, p| p.until > now);
        if !self.pending.is_empty() {
            return Err(Refusal::Closed(
                "Another request is waiting on the PC's screen. Try again in a minute.",
            ));
        }
        let mut digits = [0u8; 4];
        getrandom::fill(&mut digits).map_err(|_| Refusal::Random)?;
        let number = u32::from_le_bytes(digits) % 10_000;
        let asked = Asked {
            id: secret()?,
            shown: format!("{:02} {:02}", number / 100, number % 100),
            client_name: client.name,
        };
        self.pending.insert(
            asked.id.clone(),
            Pending {
                client: client.id,
                redirect: ask.redirect_uri.clone(),
                challenge: challenge.clone(),
                state: ask.state.clone(),
                until: now + PENDING_SECS,
            },
        );
        Ok(asked)
    }

    /// The user answered. Returns where the browser goes next.
    pub fn finish(&mut self, id: &str, allowed: bool, now: u64) -> Option<String> {
        let pending = self.pending.remove(id)?;
        let mut target = pending.redirect.clone();
        target.push(if target.contains('?') { '&' } else { '?' });
        match (allowed, secret()) {
            (true, Ok(code)) => {
                self.refusals = 0;
                self.grants.retain(|_, g| g.until > now);
                self.grants.insert(
                    digest(&code),
                    Grant {
                        client: pending.client,
                        redirect: pending.redirect,
                        challenge: pending.challenge,
                        until: now + CODE_SECS,
                    },
                );
                target.push_str(&format!("code={}", encode(&code)));
            }
            _ => {
                self.refusals += 1;
                target.push_str("error=access_denied");
            }
        }
        if let Some(state) = &pending.state {
            target.push_str(&format!("&state={}", encode(state)));
        }
        Some(target)
    }

    /// Authorization code for tokens. A code works once.
    pub fn exchange(
        &mut self,
        client_id: &str,
        code: &str,
        verifier: &str,
        redirect: &str,
        now: u64,
    ) -> Result<Tokens, Refusal> {
        let grant = self.grants.remove(&digest(code)).ok_or(Refusal::Grant)?;
        if grant.until <= now
            || grant.client != client_id
            || grant.redirect != redirect
            || digest(verifier) != grant.challenge
        {
            return Err(Refusal::Grant);
        }
        if let Some(client) = self.unpaired.remove(client_id) {
            self.oldest_unpaired.retain(|id| *id != client.id);
            self.saved.clients.push(client);
        }
        self.issue(client_id, now)
    }

    /// A refresh token for new tokens. The old one stops working soon after.
    pub fn renew(&mut self, client_id: &str, refresh: &str, now: u64) -> Result<Tokens, Refusal> {
        let hash = digest(refresh);
        let known = self
            .saved
            .refresh
            .iter_mut()
            .find(|r| r.hash == hash && r.client == client_id && r.until > now)
            .ok_or(Refusal::Grant)?;
        known.until = known.until.min(now + RENEW_GRACE_SECS);
        self.issue(client_id, now)
    }

    fn issue(&mut self, client_id: &str, now: u64) -> Result<Tokens, Refusal> {
        let tokens = Tokens {
            access: secret()?,
            refresh: secret()?,
        };
        self.access.retain(|_, until| *until > now);
        self.access
            .insert(digest(&tokens.access), now + ACCESS_SECS);
        self.saved.refresh.retain(|r| r.until > now);
        self.saved.refresh.push(Refresh {
            hash: digest(&tokens.refresh),
            client: client_id.to_owned(),
            until: now + self.refresh_secs,
        });
        self.save();
        Ok(tokens)
    }

    /// Whether a request with this bearer token may use the PC.
    pub fn admits(&self, bearer: &str, now: u64) -> bool {
        self.access
            .get(&digest(bearer))
            .is_some_and(|until| *until > now)
    }

    fn client(&self, id: &str) -> Option<&ClientApp> {
        self.unpaired
            .get(id)
            .or_else(|| self.saved.clients.iter().find(|c| c.id == id))
    }

    fn may_redirect(&self, uri: &str) -> bool {
        uri.len() <= LONGEST_TEXT
            && (self.redirects.iter().any(|allowed| allowed == uri) || loopback(uri).is_some())
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let write = || -> std::io::Result<()> {
            let text = serde_json::to_vec_pretty(&self.saved)?;
            let draft = file.with_extension("json.new");
            std::fs::write(&draft, text)?;
            std::fs::rename(&draft, file)
        };
        if let Err(e) = write() {
            warn!("cannot save the paired clients: {e}");
        }
    }
}

/// Host and path of an `http://localhost` or `http://127.0.0.1` address. Apps
/// on the user's own computer receive their answer there (RFC 8252), on a
/// port they pick at that moment.
fn loopback(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
    let plain_port = port.chars().all(|c| c.is_ascii_digit());
    (matches!(host, "localhost" | "127.0.0.1") && plain_port).then_some((host, path))
}

/// The address given now is the registered one; only a loopback port may
/// differ.
fn same_redirect(registered: &str, given: &str) -> bool {
    registered == given
        || loopback(registered)
            .zip(loopback(given))
            .is_some_and(|(a, b)| a == b)
}

/// 256 random bits as text.
fn secret() -> Result<String, Refusal> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Refusal::Random)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// SHA-256 as PKCE writes it. Also how tokens are stored.
fn digest(text: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(text.as_bytes()))
}

/// Percent-encodes everything but unreserved characters.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Reads `a=1&b=two+words` as browsers and OAuth clients write it.
pub fn parse_form(text: &str) -> HashMap<String, String> {
    let decode = |part: &str| {
        let bytes = part.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            let hex = |i: usize| bytes.get(i).and_then(|b| char::from(*b).to_digit(16));
            match (bytes[at], hex(at + 1), hex(at + 2)) {
                (b'%', Some(high), Some(low)) => {
                    out.push((high * 16 + low) as u8);
                    at += 2;
                }
                (b'+', ..) => out.push(b' '),
                (other, ..) => out.push(other),
            }
            at += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name), decode(value))
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const CLAUDE: &str = "https://claude.ai/api/mcp/auth_callback";
    /// The example of RFC 7636, appendix B.
    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

    fn book(file: Option<PathBuf>, now: u64) -> Book {
        let options = Options {
            url: "https://pc.example".into(),
            file,
            redirects: vec![CLAUDE.into()],
            token_days: 30,
            pair_minutes: 15,
        };
        Book::open(options, now)
    }

    fn ask(client: &ClientApp) -> Ask {
        Ask {
            response_type: "code".into(),
            client_id: client.id.clone(),
            redirect_uri: client.redirects[0].clone(),
            code_challenge: CHALLENGE.into(),
            code_challenge_method: "S256".into(),
            state: Some("s t/1".into()),
        }
    }

    /// Registers, asks, lets the user allow, and returns the code.
    fn paired(book: &mut Book, now: u64) -> (ClientApp, String) {
        let client = book.register("Claude", &[CLAUDE.into()]).unwrap();
        let asked = book.begin(&ask(&client), now).unwrap();
        let target = book.finish(&asked.id, true, now).unwrap();
        let query = parse_form(target.split_once('?').unwrap().1);
        assert!(target.starts_with(CLAUDE));
        assert_eq!(query["state"], "s t/1");
        (client, query["code"].clone())
    }

    #[test]
    fn the_whole_sign_in_works_and_a_code_works_once() {
        let mut book = book(None, 1000);
        let (client, code) = paired(&mut book, 1000);
        let tokens = book
            .exchange(&client.id, &code, VERIFIER, CLAUDE, 1010)
            .unwrap();
        assert!(book.admits(&tokens.access, 1010));
        assert!(!book.admits(&tokens.refresh, 1010));
        assert!(!book.admits("guess", 1010));
        assert!(!book.admits(&tokens.access, 1010 + ACCESS_SECS));
        let again = book.exchange(&client.id, &code, VERIFIER, CLAUDE, 1011);
        assert_eq!(again, Err(Refusal::Grant));
        assert_eq!(book.paired(), 1);
    }

    #[test]
    fn a_code_needs_its_verifier_client_address_and_time() {
        for (verifier, redirect, late, other_client) in [
            (
                "wrong-verifier-wrong-verifier-wrong-verifier1",
                CLAUDE,
                0,
                false,
            ),
            (VERIFIER, "https://claude.ai/other", 0, false),
            (VERIFIER, CLAUDE, CODE_SECS, false),
            (VERIFIER, CLAUDE, 0, true),
        ] {
            let mut book = book(None, 1000);
            let (client, code) = paired(&mut book, 1000);
            let other = book.register("Other", &[CLAUDE.into()]).unwrap();
            let id = if other_client { &other.id } else { &client.id };
            let result = book.exchange(id, &code, verifier, redirect, 1000 + late);
            assert_eq!(result, Err(Refusal::Grant));
            assert_eq!(book.paired(), 0);
        }
    }

    #[test]
    fn a_refusal_gives_no_code_and_five_close_the_door() {
        let mut book = book(None, 0);
        let client = book.register("Claude", &[CLAUDE.into()]).unwrap();
        for _ in 0..MOST_REFUSALS {
            let asked = book.begin(&ask(&client), 0).unwrap();
            let target = book.finish(&asked.id, false, 0).unwrap();
            assert!(target.contains("error=access_denied"), "{target}");
            assert!(!target.contains("code="), "{target}");
        }
        assert!(matches!(
            book.begin(&ask(&client), 0),
            Err(Refusal::Closed(_))
        ));
    }

    #[test]
    fn only_one_question_at_a_time_and_only_while_pairing_is_open() {
        let mut book = book(None, 0);
        let client = book.register("Claude", &[CLAUDE.into()]).unwrap();
        let first = book.begin(&ask(&client), 0).unwrap();
        assert!(matches!(
            book.begin(&ask(&client), 1),
            Err(Refusal::Closed(_))
        ));
        // An abandoned question makes room after a while.
        let second = book.begin(&ask(&client), PENDING_SECS + 1).unwrap();
        assert_eq!(book.finish(&first.id, true, PENDING_SECS + 1), None);
        book.finish(&second.id, false, PENDING_SECS + 1).unwrap();
        let late = book.begin(&ask(&client), 15 * 60 + 1);
        assert!(matches!(late, Err(Refusal::Closed(_))));
    }

    #[test]
    fn requests_must_be_well_formed() {
        let mut book = book(None, 0);
        let client = book.register("Claude", &[CLAUDE.into()]).unwrap();
        let change = |edit: fn(&mut Ask)| {
            let mut ask = ask(&client);
            edit(&mut ask);
            ask
        };
        let unknown = change(|a| a.client_id = "nobody".into());
        assert_eq!(book.begin(&unknown, 0), Err(Refusal::Client));
        let elsewhere = change(|a| a.redirect_uri = "https://evil.example/cb".into());
        assert_eq!(book.begin(&elsewhere, 0), Err(Refusal::Redirect));
        let plain = change(|a| a.code_challenge_method = "plain".into());
        assert!(matches!(book.begin(&plain, 0), Err(Refusal::Request(_))));
        let none = change(|a| a.code_challenge = String::new());
        assert!(matches!(book.begin(&none, 0), Err(Refusal::Request(_))));
        let token = change(|a| a.response_type = "token".into());
        assert!(matches!(book.begin(&token, 0), Err(Refusal::Request(_))));
    }

    #[test]
    fn registration_takes_only_allowed_addresses() {
        let mut book = book(None, 0);
        let refused = |book: &mut Book, uri: &str| {
            assert_eq!(book.register("x", &[uri.into()]), Err(Refusal::Redirect));
        };
        refused(&mut book, "https://evil.example/api/mcp/auth_callback");
        refused(&mut book, "https://claude.ai/api/mcp/auth_callback/..");
        refused(&mut book, "http://localhost.evil.example/callback");
        refused(&mut book, "http://user@localhost/callback");
        refused(&mut book, "https://localhost/callback");
        assert_eq!(book.register("x", &[]), Err(Refusal::Redirect));
        // An app on the user's own computer picks its port when it asks.
        let local = book
            .register("<b>Code</b>", &["http://localhost/callback".into()])
            .unwrap();
        assert_eq!(local.name, "bCodeb");
        let mut ask = ask(&local);
        ask.redirect_uri = "http://localhost:3118/callback".into();
        let asked = book.begin(&ask, 0).unwrap();
        book.finish(&asked.id, false, 0).unwrap();
        ask.redirect_uri = "http://localhost:3118/elsewhere".into();
        assert_eq!(book.begin(&ask, 0), Err(Refusal::Redirect));
        ask.redirect_uri = "http://127.0.0.1:3118/callback".into();
        assert_eq!(book.begin(&ask, 0), Err(Refusal::Redirect));
    }

    #[test]
    fn unpaired_registrations_do_not_pile_up() {
        let mut book = book(None, 0);
        let first = book.register("first", &[CLAUDE.into()]).unwrap();
        for _ in 0..MOST_UNPAIRED {
            book.register("more", &[CLAUDE.into()]).unwrap();
        }
        assert_eq!(book.unpaired.len(), MOST_UNPAIRED);
        assert_eq!(book.begin(&ask(&first), 0), Err(Refusal::Client));
    }

    #[test]
    fn refresh_tokens_rotate_and_survive_a_restart_as_hashes() {
        let home = std::env::temp_dir().join(format!("dp-oauth-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join("remote.json");
        let mut first = book(Some(file.clone()), 1000);
        let (client, code) = paired(&mut first, 1000);
        let tokens = first
            .exchange(&client.id, &code, VERIFIER, CLAUDE, 1000)
            .unwrap();
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains(&tokens.refresh) && !written.contains(&tokens.access));

        // After a restart the access token is gone and the refresh token works.
        let mut second = book(Some(file.clone()), 2000);
        assert_eq!(second.paired(), 1);
        assert!(!second.admits(&tokens.access, 2000));
        let wrong_client = second.renew("someone", &tokens.refresh, 2000);
        assert_eq!(wrong_client, Err(Refusal::Grant));
        let renewed = second.renew(&client.id, &tokens.refresh, 2000).unwrap();
        assert!(second.admits(&renewed.access, 2000));
        // The old one works a little longer, then never again.
        second.renew(&client.id, &tokens.refresh, 2060).unwrap();
        let late = second.renew(&client.id, &tokens.refresh, 2000 + RENEW_GRACE_SECS);
        assert_eq!(late, Err(Refusal::Grant));
        let month = 31 * 24 * 3600;
        let expired = second.renew(&client.id, &renewed.refresh, 2000 + month);
        assert_eq!(expired, Err(Refusal::Grant));

        // Another address knows nobody, and so does a stale file.
        let mut options = Options {
            url: "https://other.example".into(),
            file: Some(file),
            redirects: vec![],
            token_days: 30,
            pair_minutes: 15,
        };
        assert_eq!(Book::open(options, 2000).paired(), 0);
        options = Options {
            url: "https://pc.example".into(),
            file: Some(home.join("remote.json")),
            redirects: vec![],
            token_days: 30,
            pair_minutes: 15,
        };
        assert_eq!(Book::open(options, 2000 + 2 * month).paired(), 0);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn forms_and_encoding() {
        let form = parse_form("a=1&b=two+words&c=%2Fx%3D%26&d&e=%zz&=");
        assert_eq!(form["a"], "1");
        assert_eq!(form["b"], "two words");
        assert_eq!(form["c"], "/x=&");
        assert_eq!(form["d"], "");
        assert_eq!(form["e"], "%zz");
        assert_eq!(encode("a b/ç~"), "a%20b%2F%C3%A7~");
        assert_eq!(digest(VERIFIER), CHALLENGE);
    }
}
