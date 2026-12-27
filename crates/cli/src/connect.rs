//! `connect`: adds this program to an AI app's list of MCP servers.

use crate::say;
use anyhow::{Context, bail};
use dp_core::connect::{Change, ClientApp};
use dp_core::product;

/// Reads an app's name from the command line.
pub fn parse(name: &str) -> Result<ClientApp, String> {
    ClientApp::from_slug(name).ok_or_else(|| format!("choose one of: {}", names()))
}

pub fn names() -> String {
    let names: Vec<&str> = ClientApp::ALL.into_iter().map(ClientApp::slug).collect();
    names.join(", ")
}

/// Connects one app, or with none named every app found on this computer.
pub fn run(client: Option<ClientApp>, print_only: bool, list: bool) -> anyhow::Result<()> {
    if list {
        for app in ClientApp::ALL {
            let state = match (app.installed(), app.connected()) {
                (_, true) => "connected",
                (true, false) => "found, not connected",
                (false, false) => "not found",
            };
            say(&format!("{:<16} {:<18} {state}", app.slug(), app.label()));
        }
        return Ok(());
    }
    let exe = std::env::current_exe().context("cannot find own path")?;
    let exe = exe.to_string_lossy();
    if let Some(app) = client {
        return one(app, &exe, print_only);
    }
    let found: Vec<ClientApp> = ClientApp::ALL
        .into_iter()
        .filter(|app| app.installed())
        .collect();
    if found.is_empty() {
        bail!(
            "No known AI app was found on this computer. Name one to connect it anyway: {} connect <{}>",
            product::SLUG,
            names().replace(", ", "|")
        );
    }
    let mut failed = 0;
    for app in found {
        say(&format!("== {} ==", app.label()));
        if let Err(e) = one(app, &exe, print_only) {
            failed += 1;
            say(&format!("Not connected: {e:#}"));
        }
        say("");
    }
    if failed > 0 {
        bail!("{failed} app(s) could not be connected");
    }
    Ok(())
}

fn one(app: ClientApp, exe: &str, print_only: bool) -> anyhow::Result<()> {
    let label = app.label();
    let done = app.connect(exe, print_only)?;
    let (file, entry) = (done.file.display(), &done.entry);
    match done.change {
        Change::None => say(&format!(
            "{label} already has this entry in {file}:\n\n{entry}"
        )),
        Change::Preview { replaces } => {
            let verb = if replaces { "replace its entry" } else { "add" };
            say(&format!(
                "Would {verb} in {file} (nothing was written):\n\n{entry}"
            ));
        }
        Change::Written { backup } => {
            say(&format!("Changed {file}:\n\n{entry}\n"));
            match backup {
                Some(backup) => say(&format!("The file as it was: {}", backup.display())),
                None => say("The file did not exist before."),
            }
            say(&format!("Restart {label} to load it."));
        }
    }
    Ok(())
}
