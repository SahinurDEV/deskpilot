#![forbid(unsafe_code)]

mod bench;
mod connect;
mod doctor;
mod logging;
mod remote;

use anyhow::Context;
use clap::{Parser, Subcommand};
use dp_core::config::{Config, Paths};
use dp_core::product;
use dp_core::protocol::{Request, Response, Role};
use dp_daemon::client::Client;
use dp_platform_windows::{dpi, pipe};
use logging::Console;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[command(name = product::SLUG, version, about = "Lets AI clients operate this PC through MCP")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve MCP on stdin/stdout. AI clients run this.
    Mcp,
    /// Run the background process. Started automatically when needed.
    Daemon,
    /// Add this program to an AI app's MCP servers. Without a name, to
    /// every AI app found on this computer.
    Connect {
        /// claude-desktop, claude-code, cursor, codex, gemini or vscode.
        #[arg(value_parser = connect::parse)]
        client: Option<dp_core::connect::ClientApp>,
        /// Show the change without writing anything.
        #[arg(long)]
        print: bool,
        /// Only list the known apps and whether each is connected.
        #[arg(long)]
        list: bool,
    },
    /// Check that everything works on this computer.
    Doctor,
    /// Measure speed on this computer.
    Bench,
    /// Make AI sessions wait. Only the panel's Resume button lets them go on.
    Pause,
    /// Let an AI app reach this PC over the internet, for example from
    /// your phone. Off unless this runs; pairing needs your click on this PC.
    Remote {
        /// The public address of a tunnel you run yourself to the local
        /// port. Without it a cloudflared quick tunnel is opened.
        #[arg(long)]
        url: Option<String>,
        /// Make every paired AI app pair again, then exit.
        #[arg(long)]
        forget: bool,
    },
    /// End every AI session now.
    Stop {
        /// Also exit the background process.
        #[arg(long)]
        daemon: bool,
    },
}

fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    dpi::enable_per_monitor_v2()?;
    let paths = Paths::from_env()?;
    // `doctor` and `stop` must work even when the settings file is broken.
    let load = || Config::load(&paths.config_file);
    let instance = std::env::var(product::ENV_INSTANCE).ok();
    let pipe_name = pipe::pipe_name(instance.as_deref())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("cannot start the async runtime")?;

    match cli.command {
        Command::Mcp => {
            let config = load()?;
            logging::init(&paths, config.log.level, "mcp", Console::Stderr)?;
            runtime.block_on(dp_mcp::serve_stdio(pipe_name))?;
        }
        Command::Daemon => {
            let config = load()?;
            logging::init(&paths, config.log.level, "daemon", Console::Off)?;
            let result = runtime.block_on(dp_daemon::server::run(pipe_name, config, paths.clone()));
            if let Err(e) = &result {
                tracing::error!("daemon failed: {e}");
            }
            result?;
        }
        Command::Doctor => {
            let healthy = runtime.block_on(doctor::run(&paths, &pipe_name));
            return Ok(if healthy {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        Command::Connect {
            client,
            print,
            list,
        } => connect::run(client, print, list)?,
        Command::Bench => bench::run(&load()?)?,
        Command::Remote { url, forget } => {
            let config = load()?;
            logging::init(&paths, config.log.level, "remote", Console::Off)?;
            let work = async {
                if forget {
                    remote::forget(&config.remote, &paths).await
                } else {
                    remote::run(pipe_name.clone(), &config.remote, &paths, url, say).await
                }
            };
            say(&runtime.block_on(work)?);
        }
        Command::Pause => say(&runtime.block_on(pause(&pipe_name))?),
        Command::Stop { daemon } => say(&runtime.block_on(stop(&pipe_name, daemon))?),
    }
    Ok(ExitCode::SUCCESS)
}

async fn pause(pipe_name: &str) -> anyhow::Result<String> {
    let Some(client) = Client::connect(pipe_name, Role::User).await? else {
        return Ok("Nothing to pause: the daemon is not running.".into());
    };
    client.call(Request::Pause).await?;
    Ok("Paused. Press Resume in the panel to let the AI continue.".into())
}

async fn stop(pipe_name: &str, daemon: bool) -> anyhow::Result<String> {
    let connected = Client::connect(pipe_name, Role::User).await?;
    let Some(client) = connected else {
        return Ok("Nothing to stop: the daemon is not running.".into());
    };
    let request = if daemon {
        Request::Shutdown
    } else {
        Request::StopAll
    };
    let Response::Stopped { sessions } = client.call(request).await? else {
        anyhow::bail!("the daemon gave an unexpected answer");
    };
    if !daemon {
        return Ok(format!("Stopped {sessions} AI session(s)."));
    }
    drop(client);
    for _ in 0..100 {
        if pipe::connect(pipe_name).await?.is_none() {
            return Ok(format!("Stopped {sessions} AI session(s) and the daemon."));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    anyhow::bail!("the daemon was told to exit but is still running")
}

/// The only place that prints. Never reached by `mcp`, whose stdout belongs
/// to the protocol.
#[allow(clippy::print_stdout)]
fn say(line: &str) {
    println!("{line}");
}

#[cfg(test)]
mod tests {
    #[test]
    fn binary_is_named_after_the_product() {
        assert_eq!(env!("CARGO_BIN_NAME"), dp_core::product::SLUG);
    }
}
