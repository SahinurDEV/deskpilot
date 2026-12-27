//! Turns remote access on and off for the tray menu. It is the same as
//! running `deskpilot remote` in a terminal, without the terminal.

use dp_core::platform::{Desktop, Ui};
use dp_core::product;
use dp_platform_windows::process::{self, Leash};
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tracing::warn;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Where Claude takes a new connector.
const CONNECTORS: &str = "https://claude.ai/settings/connectors";

pub struct Switch {
    ui: Arc<dyn Ui>,
    desktop: Arc<dyn Desktop>,
    /// Ends with this program, so that nothing stays reachable unseen.
    running: Mutex<Option<(Child, Option<Leash>)>>,
    /// It has said its address. Until then it is still starting.
    on: AtomicBool,
}

impl Switch {
    pub fn new(ui: Arc<dyn Ui>, desktop: Arc<dyn Desktop>) -> Arc<Self> {
        Arc::new(Self {
            ui,
            desktop,
            running: Mutex::new(None),
            on: AtomicBool::new(false),
        })
    }

    pub fn toggle(self: &Arc<Self>) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        // Someone who sees nothing happen clicks again. That must not turn
        // it off; a start that fails ends by itself.
        if running.is_some() && !self.on.load(Ordering::SeqCst) {
            drop(running);
            self.ui.notice(
                "Remote access is starting",
                "Wait until it says that it is on. Then choose the entry again to turn it off.",
            );
            return;
        }
        if let Some((mut child, _leash)) = running.take() {
            // The thread that reads its output tells the user.
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        let started = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .arg("remote")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        });
        let mut child = match started {
            Ok(child) => child,
            Err(e) => {
                self.ui
                    .notice("Remote access did not start", &e.to_string());
                return;
            }
        };
        let leash = process::leash(&child)
            .inspect_err(|e| warn!("remote access is not tied to this program: {e}"))
            .ok();
        let output = child.stdout.take();
        let errors = child.stderr.take();
        *running = Some((child, leash));
        drop(running);
        self.ui
            .notice("Turning remote access on", "This takes a few seconds.");
        let switch = Arc::clone(self);
        std::thread::spawn(move || {
            let mut on = false;
            let lines = output.map(|output| BufReader::new(output).lines());
            for line in lines.into_iter().flatten().map_while(Result::ok) {
                if let Some(address) = address_in(&line).filter(|_| !on) {
                    on = true;
                    switch.on.store(true, Ordering::SeqCst);
                    switch.is_on(address);
                }
            }
            // Its output has ended, and so has the program.
            let mut said = String::new();
            if let Some(mut errors) = errors {
                let _ = errors.read_to_string(&mut said);
            }
            {
                let mut running = switch
                    .running
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                running.take();
                switch.on.store(false, Ordering::SeqCst);
            }
            switch.ui.reachable(false);
            if on {
                switch.ui.notice(
                    "Remote access is off",
                    "Nobody can reach this PC through DeskPilot.",
                );
            } else {
                switch.ui.notice("Remote access did not start", said.trim());
            }
        });
    }

    fn is_on(&self, address: &str) {
        self.ui.reachable(true);
        let copied = self.desktop.set_clipboard(address).is_ok();
        let text = if copied {
            format!(
                "The address is copied. First time: in Claude choose Add custom connector, \
                 paste it, and click Allow on this PC. After that, just write \"use {}\" in \
                 any chat.",
                product::NAME
            )
        } else {
            format!("Address for the connector: {address}")
        };
        self.ui.notice("Remote access is on", &text);
        if let Err(e) = self.desktop.open_url(CONNECTORS) {
            warn!("cannot open the browser: {e}");
        }
    }
}

/// The connector's address, which stands alone in a line of the output.
fn address_in(line: &str) -> Option<&str> {
    let line = line.trim();
    let plain = !line.contains(char::is_whitespace);
    (plain && line.starts_with("https://") && line.ends_with("/mcp")).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::address_in;

    #[test]
    fn only_the_line_with_the_address_counts() {
        assert_eq!(
            address_in("    https://pc.example.com/mcp"),
            Some("https://pc.example.com/mcp")
        );
        assert_eq!(address_in("Add https://pc.example.com/mcp"), None);
        assert_eq!(address_in("Remote access is on."), None);
    }
}
