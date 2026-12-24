//! `connect`: adds this program to an AI client's list of MCP servers.

use crate::say;
use anyhow::{Context, bail};
use clap::ValueEnum;
use dp_core::product;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ClientApp {
    ClaudeDesktop,
    ClaudeCode,
    Codex,
    Cursor,
}

impl ClientApp {
    pub const ALL: [Self; 4] = [
        Self::ClaudeDesktop,
        Self::ClaudeCode,
        Self::Codex,
        Self::Cursor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeDesktop => "Claude Desktop",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
        }
    }

    /// The settings file that lists the client's MCP servers for this user.
    pub fn config_file(self) -> anyhow::Result<PathBuf> {
        let folder = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .with_context(|| format!("%{name}% is not set"))
        };
        Ok(match self {
            Self::ClaudeDesktop => {
                let file = "Claude/claude_desktop_config.json";
                // The Store version keeps its files in a folder of its own.
                let packages = folder("LOCALAPPDATA")?.join("Packages");
                let store = std::fs::read_dir(packages).ok().and_then(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .find(|p| {
                            p.file_name()
                                .is_some_and(|n| n.to_string_lossy().starts_with("Claude_"))
                        })
                        .map(|p| p.join("LocalCache/Roaming").join(file))
                });
                match store {
                    Some(store) if store.parent().is_some_and(Path::exists) => store,
                    _ => folder("APPDATA")?.join(file),
                }
            }
            Self::ClaudeCode => folder("USERPROFILE")?.join(".claude.json"),
            Self::Codex => folder("USERPROFILE")?.join(".codex/config.toml"),
            Self::Cursor => folder("USERPROFILE")?.join(".cursor/mcp.json"),
        })
    }

    /// Our entry in the form this client expects.
    fn entry(self, exe: &str) -> Value {
        match self {
            Self::ClaudeDesktop | Self::Codex => json!({ "command": exe, "args": ["mcp"] }),
            Self::ClaudeCode => {
                json!({ "type": "stdio", "command": exe, "args": ["mcp"], "env": {} })
            }
            Self::Cursor => json!({ "type": "stdio", "command": exe, "args": ["mcp"] }),
        }
    }

    /// The whole file with our entry added or replaced, and everything else
    /// as it was.
    pub fn merged(self, existing: Option<&str>, exe: &str) -> anyhow::Result<String> {
        match self {
            Self::Codex => merge_toml(existing.unwrap_or(""), exe),
            _ => merge_json(existing, self.entry(exe)),
        }
    }

    /// Whether the file lists us.
    pub fn is_registered(self, text: &str) -> bool {
        match self {
            Self::Codex => text.parse::<toml_edit::DocumentMut>().is_ok_and(|d| {
                d.get("mcp_servers")
                    .and_then(|s| s.get(product::SLUG))
                    .is_some()
            }),
            _ => serde_json::from_str::<Value>(text)
                .is_ok_and(|v| v["mcpServers"].get(product::SLUG).is_some()),
        }
    }
}

fn merge_json(existing: Option<&str>, entry: Value) -> anyhow::Result<String> {
    let mut root = match existing.map(str::trim) {
        None | Some("") => Value::Object(Map::new()),
        Some(text) => serde_json::from_str(text).context("the file is not valid JSON")?,
    };
    let servers = root
        .as_object_mut()
        .context("the file does not hold a JSON object")?
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("\"mcpServers\" is not an object")?;
    servers.insert(product::SLUG.into(), entry);
    Ok(serde_json::to_string_pretty(&root)? + "\n")
}

fn merge_toml(existing: &str, exe: &str) -> anyhow::Result<String> {
    use toml_edit::{Array, DocumentMut, Item, Table, value};
    let mut document: DocumentMut = existing.parse().context("the file is not valid TOML")?;
    let servers = document
        .entry("mcp_servers")
        .or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true); // no empty [mcp_servers] heading
            Item::Table(table)
        })
        .as_table_mut()
        .context("\"mcp_servers\" is not a table")?;
    let mut entry = Table::new();
    entry["command"] = value(exe);
    entry["args"] = value(Array::from_iter(["mcp"]));
    servers.insert(product::SLUG, Item::Table(entry));
    Ok(document.to_string())
}

/// The lines of our entry as they appear in the file.
fn our_lines(client: ClientApp, text: &str) -> String {
    let (start, end) = match client {
        ClientApp::Codex => (format!("[mcp_servers.{}]", product::SLUG), "["),
        _ => (format!("\"{}\": {{", product::SLUG), "}"),
    };
    let mut lines = text.lines().skip_while(|l| l.trim() != start);
    let mut shown: Vec<&str> = lines.next().into_iter().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let depth = shown.first().map_or(0, |l| indent(l));
    for line in lines {
        let closes = line.trim().starts_with(end) && indent(line) <= depth;
        if client == ClientApp::Codex && closes {
            break;
        }
        shown.push(line);
        if closes {
            break;
        }
    }
    shown.join("\n").trim_end().to_owned()
}

pub fn run(client: ClientApp, print_only: bool) -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("cannot find own path")?;
    let exe = exe.to_string_lossy();
    let file = client.config_file()?;
    let existing = match std::fs::read_to_string(&file) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
    };
    let merged = client
        .merged(existing.as_deref(), &exe)
        .with_context(|| format!("{} was left untouched", file.display()))?;
    let entry = our_lines(client, &merged);
    let label = client.label();
    if existing.as_deref() == Some(merged.as_str()) {
        say(&format!(
            "{label} already has this entry in {}:\n\n{entry}",
            file.display()
        ));
        return Ok(());
    }
    let replaces = existing.as_deref().is_some_and(|t| client.is_registered(t));
    let verb = if replaces { "replace its entry" } else { "add" };
    if print_only {
        say(&format!(
            "Would {verb} in {} (nothing was written):\n\n{entry}",
            file.display()
        ));
        return Ok(());
    }
    let backup = match &existing {
        None => None,
        Some(text) => {
            let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            let name = format!("{}.{}-backup-{stamp}", file_name(&file), product::SLUG);
            let backup = file.with_file_name(name);
            std::fs::write(&backup, text)
                .with_context(|| format!("cannot write the backup {}", backup.display()))?;
            Some(backup)
        }
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Written beside the file and moved into place, so that a crash cannot
    // leave half a settings file.
    let partial = file.with_file_name(format!("{}.{}-new", file_name(&file), product::SLUG));
    std::fs::write(&partial, &merged)?;
    if client == ClientApp::ClaudeCode && std::fs::read_to_string(&file).ok() != existing {
        // Claude Code rewrites this file while it runs.
        let _ = std::fs::remove_file(&partial);
        bail!(
            "{} changed meanwhile; nothing was written. Try again.",
            file.display()
        );
    }
    std::fs::rename(&partial, &file)
        .with_context(|| format!("cannot replace {}", file.display()))?;
    say(&format!("Changed {}:\n\n{entry}\n", file.display()));
    match backup {
        Some(backup) => say(&format!("The file as it was: {}", backup.display())),
        None => say("The file did not exist before."),
    }
    say(&format!("Restart {label} to load it."));
    Ok(())
}

fn file_name(file: &Path) -> String {
    file.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\DeskPilot\deskpilot.exe";

    #[test]
    fn json_keeps_everything_else_in_order() {
        let before = r#"{
  "theme": "dark",
  "mcpServers": {
    "zeta": { "command": "z", "args": ["--a"] },
    "alpha": { "url": "https://example.com/mcp" }
  },
  "numbers": [3, 1, 2]
}"#;
        let after = ClientApp::Cursor.merged(Some(before), EXE).unwrap();
        let value: Value = serde_json::from_str(&after).unwrap();
        let original: Value = serde_json::from_str(before).unwrap();
        assert_eq!(value["theme"], original["theme"]);
        assert_eq!(value["numbers"], original["numbers"]);
        assert_eq!(value["mcpServers"]["zeta"], original["mcpServers"]["zeta"]);
        assert_eq!(value["mcpServers"]["deskpilot"]["command"], EXE);
        assert_eq!(value["mcpServers"]["deskpilot"]["args"], json!(["mcp"]));
        let order: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(order, ["theme", "mcpServers", "numbers"]);
        let servers: Vec<&String> = value["mcpServers"].as_object().unwrap().keys().collect();
        assert_eq!(servers, ["zeta", "alpha", "deskpilot"]);
        assert!(ClientApp::Cursor.is_registered(&after));
        assert!(!ClientApp::Cursor.is_registered(before));
        // Doing it again changes nothing.
        assert_eq!(ClientApp::Cursor.merged(Some(&after), EXE).unwrap(), after);
    }

    #[test]
    fn json_starts_a_new_file_and_replaces_an_old_entry() {
        for empty in [None, Some(""), Some("{}")] {
            let text = ClientApp::ClaudeDesktop.merged(empty, EXE).unwrap();
            let value: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                value,
                json!({ "mcpServers": { "deskpilot": { "command": EXE, "args": ["mcp"] } } })
            );
        }
        let old = r#"{"mcpServers":{"deskpilot":{"command":"old.exe","args":["x"]}}}"#;
        let text = ClientApp::ClaudeCode.merged(Some(old), EXE).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["mcpServers"]["deskpilot"]["command"], EXE);
        assert_eq!(value["mcpServers"]["deskpilot"]["type"], "stdio");
    }

    #[test]
    fn broken_files_are_refused_not_overwritten() {
        for broken in ["{ \"mcpServers\": ", "[1, 2]", r#"{"mcpServers": 5}"#] {
            assert!(
                ClientApp::Cursor.merged(Some(broken), EXE).is_err(),
                "{broken}"
            );
        }
        assert!(ClientApp::Codex.merged(Some("[mcp_servers"), EXE).is_err());
        assert!(
            ClientApp::Codex
                .merged(Some("mcp_servers = 5"), EXE)
                .is_err()
        );
    }

    #[test]
    fn toml_keeps_comments_and_other_servers() {
        let before = "# my settings\nmodel = \"x\"  # keep\n\n[mcp_servers.other]\n\
                      command = \"o\"\nargs = [\"a\"]\n\n[mcp_servers.other.env]\nKEY = \"v\"\n";
        let after = ClientApp::Codex.merged(Some(before), EXE).unwrap();
        assert!(after.starts_with(before), "{after}");
        let added = &after[before.len()..];
        assert_eq!(
            added.trim(),
            "[mcp_servers.deskpilot]\ncommand = 'C:\\Program Files\\DeskPilot\\deskpilot.exe'\n\
             args = [\"mcp\"]"
        );
        assert!(ClientApp::Codex.is_registered(&after));
        assert_eq!(ClientApp::Codex.merged(Some(&after), EXE).unwrap(), after);

        let fresh = ClientApp::Codex.merged(None, EXE).unwrap();
        assert!(fresh.starts_with("[mcp_servers.deskpilot]\n"), "{fresh}");
    }

    #[test]
    fn the_change_is_shown_as_it_is_in_the_file() {
        let json = ClientApp::Cursor
            .merged(Some(r#"{"mcpServers":{"a":{}},"z":1}"#), EXE)
            .unwrap();
        let shown = our_lines(ClientApp::Cursor, &json);
        assert!(
            shown.starts_with("\"deskpilot\": {") || shown.trim().starts_with("\"deskpilot\": {")
        );
        assert!(
            shown.contains("\"mcp\"") && shown.trim_end().ends_with('}'),
            "{shown}"
        );
        assert!(!shown.contains("\"z\""), "{shown}");
        let toml = ClientApp::Codex
            .merged(Some("[mcp_servers.a]\ncommand = \"a\"\n"), EXE)
            .unwrap();
        let toml = format!("{toml}\n[other]\nx = 1\n");
        let shown = our_lines(ClientApp::Codex, &toml);
        assert!(
            shown.starts_with("[mcp_servers.deskpilot]") && shown.ends_with("args = [\"mcp\"]"),
            "{shown}"
        );
    }
}
