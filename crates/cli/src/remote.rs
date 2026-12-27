//! `deskpilot remote`: lets an AI app reach this PC over the internet, for
//! example a connector in a chat app on the user's phone.
//!
//! This program only listens on this PC. A tunnel program carries the
//! requests here from a public address: `cloudflared` if it is installed, or
//! whatever the user runs themselves and names with `--url`.

use anyhow::{Context, bail};
use dp_core::config::{Paths, RemoteConfig};
use dp_core::product;
use dp_core::protocol::{Request, Response, Role};
use dp_daemon::client::Client;
use dp_mcp::remote::{Approver, Ended, MCP_PATH, Settings};
use dp_platform_windows::process::{self, Leash};
use std::io::{BufRead, BufReader};
use std::net::Ipv4Addr;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use tokio::net::TcpListener;

const TUNNEL: &str = "cloudflared.exe";
const TUNNEL_START: Duration = Duration::from_secs(40);
/// No console window for the tunnel program.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The tunnel program, ended together with this one.
struct Tunnel {
    child: Child,
    _leash: Option<Leash>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn find_tunnel() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let installed = ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join("cloudflared"));
    std::env::split_paths(&path)
        .chain(installed)
        .map(|dir| dir.join(TUNNEL))
        .find(|file| file.is_file())
}

/// The public address in a line of the tunnel program's output.
fn address_in(line: &str) -> Option<&str> {
    let from = line.find("https://")?;
    let rest = &line[from..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '|')
        .unwrap_or(rest.len());
    let address = &rest[..end];
    let name = address.strip_prefix("https://")?;
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    (plain && name.ends_with(".trycloudflare.com")).then_some(address)
}

/// Starts a tunnel to the local port and waits for its public address.
fn open_tunnel(program: &PathBuf, port: u16) -> anyhow::Result<(Tunnel, String)> {
    let target = format!("http://127.0.0.1:{port}");
    let mut command = Command::new(program);
    command.args(["tunnel", "--no-autoupdate", "--url", &target]);
    start(command, |line| address_in(line).map(str::to_owned))
}

/// Starts the tunnel program and waits for the line in which `ready` finds
/// what it looks for.
fn start(
    mut command: Command,
    ready: impl Fn(&str) -> Option<String> + Send + 'static,
) -> anyhow::Result<(Tunnel, String)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("cannot start the tunnel program")?;
    // Without this a tunnel could outlive us and lead to whatever program
    // uses the port next.
    let leash = process::leash(&child)
        .inspect_err(|e| tracing::warn!("the tunnel is not tied to this program: {e}"))
        .ok();
    let output = child.stderr.take().context("no output from the tunnel")?;
    let mut tunnel = Tunnel {
        child,
        _leash: leash,
    };
    let (found, address) = mpsc::channel();
    std::thread::spawn(move || {
        let mut last = Vec::new();
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            tracing::debug!(target: "tunnel", "{line}");
            if let Some(address) = ready(&line) {
                let _ = found.send(Ok(address));
            }
            last.push(line);
            if last.len() > 6 {
                last.remove(0);
            }
        }
        // Reached when the tunnel program ends.
        let _ = found.send(Err(last.join("\n")));
    });
    match address.recv_timeout(TUNNEL_START) {
        Ok(Ok(address)) => Ok((tunnel, address)),
        Ok(Err(output)) => {
            let _ = tunnel.child.wait();
            bail!("the tunnel program stopped:\n{output}")
        }
        Err(_) => bail!("the tunnel program did not connect in {TUNNEL_START:?}"),
    }
}

/// Runs the user's own named tunnel to the local port, and waits until it is
/// connected.
fn run_tunnel(program: &PathBuf, name: &str, port: u16, paths: &Paths) -> anyhow::Result<Tunnel> {
    // A settings file of its own: the usual one may belong to another tunnel
    // of the user and would send that tunnel's requests here.
    let file = paths.log_dir.with_file_name("cloudflared.yml");
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&file, "no-autoupdate: true\n")
        .with_context(|| format!("cannot write {}", file.display()))?;
    let target = format!("http://127.0.0.1:{port}");
    let mut command = Command::new(program);
    command
        .args(["tunnel", "--config"])
        .arg(&file)
        .args(["run", "--url", &target, "--", name]);
    let ready = |line: &str| {
        line.contains("Registered tunnel connection")
            .then(String::new)
    };
    start(command, ready).map(|(tunnel, _)| tunnel)
}

/// Puts the pairing question on this PC's screen, through the daemon.
fn approver(pipe_name: String) -> Approver {
    std::sync::Arc::new(move |client: String, code: String| {
        let pipe_name = pipe_name.clone();
        Box::pin(async move {
            let ask = async {
                let daemon = Client::connect_or_start(&pipe_name, Role::User).await?;
                daemon.call(Request::Pair { client, code }).await
            };
            match ask.await {
                Ok(Response::Answer { allowed }) => allowed,
                Ok(_) => false,
                Err(e) => {
                    tracing::warn!("cannot ask the user: {e}");
                    false
                }
            }
        })
    })
}

async fn listen(port: u16) -> anyhow::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| {
            format!(
                "port {port} on this PC is in use. Is `{slug} remote` already running? \
                 Otherwise set another `port` under [remote] in the settings",
                slug = product::SLUG
            )
        })
}

/// Makes every paired app pair again.
pub async fn forget(config: &RemoteConfig, paths: &Paths) -> anyhow::Result<String> {
    // The running program keeps its list in memory, so it has to end first.
    if TcpListener::bind((Ipv4Addr::LOCALHOST, config.port))
        .await
        .is_err()
    {
        bail!(
            "remote access seems to be running. Press Ctrl+C in its window first, \
             then run this again"
        );
    }
    match std::fs::remove_file(&paths.remote_file) {
        Ok(()) => Ok("Forgotten. Every AI app has to pair again.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok("Nothing to forget: no AI app is paired.".into())
        }
        Err(e) => Err(e).context("cannot remove the list of paired apps"),
    }
}

pub async fn run(
    pipe_name: String,
    config: &RemoteConfig,
    paths: &Paths,
    url: Option<String>,
    say: fn(&str),
) -> anyhow::Result<String> {
    let listener = listen(config.port).await?;
    // What is given here goes before the settings, and then the tunnel is the
    // user's business too.
    let named = url.is_none() && !config.tunnel.is_empty();
    let url = url.or_else(|| Some(config.url.clone()).filter(|url| !url.is_empty()));
    let own_tunnel = url.is_none();
    let (_tunnel, url) = match url {
        Some(url) if named => {
            let program = find_tunnel()
                .context("cloudflared is not installed (winget install Cloudflare.cloudflared)")?;
            say("Connecting your tunnel with cloudflared ...");
            let tunnel = run_tunnel(&program, &config.tunnel, config.port, paths)?;
            (Some(tunnel), url.trim_end_matches('/').to_owned())
        }
        Some(url) => (None, url.trim_end_matches('/').to_owned()),
        None => {
            let Some(program) = find_tunnel() else {
                bail!(
                    "no tunnel program found. Install cloudflared \
                     (winget install Cloudflare.cloudflared) and run this again, or run a \
                     tunnel of your own to http://127.0.0.1:{port} and pass its public \
                     address with --url",
                    port = config.port
                );
            };
            say("Opening a tunnel with cloudflared ...");
            let (tunnel, url) = open_tunnel(&program, config.port)?;
            (Some(tunnel), url)
        }
    };
    let settings = Settings {
        url: url.clone(),
        pipe_name: pipe_name.clone(),
        state_file: Some(paths.remote_file.clone()),
        redirects: config.redirects.clone(),
        token_days: config.token_days,
        pair_minutes: config.pair_minutes,
    };
    say(&format!(
        "\nRemote access is on.\n\n    {url}{MCP_PATH}\n\n\
         Add this address as a custom connector in your AI app (in Claude: Settings, \
         Connectors, Add custom connector). While you add it, {name} asks on this PC's \
         screen: compare the code with your browser and click Allow.\n\
         New apps can pair for the next {minutes} minutes.",
        name = product::NAME,
        minutes = config.pair_minutes,
    ));
    if own_tunnel {
        say("This address is new every time. See docs/REMOTE.md for one that stays.");
    }
    say("Keep this window open. Ctrl+C turns remote access off.\n");
    let stop = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let ended = dp_mcp::remote::serve(listener, settings, approver(pipe_name), stop).await?;
    Ok(match ended {
        Ended::Asked => "Remote access is off.".into(),
        Ended::DaemonGone => format!(
            "{name} was shut down, so remote access is off.",
            name = product::NAME
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::address_in;

    #[test]
    fn finds_the_tunnel_address_and_nothing_else() {
        let line = "2026-01-01T00:00:00Z INF |  https://ab-cd-12.trycloudflare.com   |";
        assert_eq!(address_in(line), Some("https://ab-cd-12.trycloudflare.com"));
        let terms = "INF ... https://www.cloudflare.com/website-terms/), and Cloudflare";
        assert_eq!(address_in(terms), None);
        assert_eq!(address_in("https://evil.example/x.trycloudflare.com"), None);
        assert_eq!(address_in("no address"), None);
    }
}
