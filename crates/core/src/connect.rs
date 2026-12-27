//! Adds this program to an AI app's list of MCP servers.
//!
//! Only the user starts this: with `connect` on the command line, or with a
//! real click in the tray menu.

use crate::product;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientApp {
    ClaudeDesktop,
    ClaudeCode,
    Codex,
    Cursor,
    Gemini,
    VsCode,
}

/// Why an app could not be connected. Its file was left as it was.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ConnectError(String);

type Result<T> = std::result::Result<T, ConnectError>;

fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(ConnectError(text.into()))
}

/// What `connect` did or would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub file: PathBuf,
    /// The lines of our entry as they are in the file.
    pub entry: String,
    pub change: Change,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The file already had exactly this entry.
    None,
    /// Nothing was written; `replaces` says whether an entry would go.
    Preview { replaces: bool },
    /// The file was written. `backup` holds the file as it was, if it was.
    Written { backup: Option<PathBuf> },
}

fn folder(name: &str) -> Result<PathBuf> {
    match std::env::var_os(name) {
        Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
        _ => fail(format!("%{name}% is not set")),
    }
}

impl ClientApp {
    pub const ALL: [Self; 6] = [
        Self::ClaudeDesktop,
        Self::ClaudeCode,
        Self::Cursor,
        Self::Codex,
        Self::Gemini,
        Self::VsCode,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeDesktop => "Claude Desktop",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Gemini => "Gemini CLI",
            Self::VsCode => "VS Code (Copilot)",
        }
    }

    /// The name on the command line.
    pub fn slug(self) -> &'static str {
        match self {
            Self::ClaudeDesktop => "claude-desktop",
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Gemini => "gemini",
            Self::VsCode => "vscode",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|app| app.slug() == slug)
    }

    /// The settings file that lists the app's MCP servers for this user.
    pub fn config_file(self) -> Result<PathBuf> {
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
            Self::Gemini => folder("USERPROFILE")?.join(".gemini/settings.json"),
            // The file that both VS Code and the Copilot CLI read.
            Self::VsCode => match folder("COPILOT_HOME") {
                Ok(home) => home.join("mcp-config.json"),
                Err(_) => folder("USERPROFILE")?.join(".copilot/mcp-config.json"),
            },
        })
    }

    /// Whether the app seems to be on this computer: it has left its
    /// settings folder here.
    pub fn installed(self) -> bool {
        let Ok(file) = self.config_file() else {
            return false;
        };
        let home = |name: &str| folder("USERPROFILE").is_ok_and(|h| h.join(name).exists());
        match self {
            Self::ClaudeCode => file.exists() || home(".claude"),
            Self::VsCode => {
                file.parent().is_some_and(Path::exists)
                    || folder("APPDATA").is_ok_and(|a| a.join("Code").exists())
            }
            _ => file.parent().is_some_and(Path::exists),
        }
    }

    /// Whether the app's file lists us.
    pub fn connected(self) -> bool {
        self.config_file()
            .ok()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .is_some_and(|text| self.is_registered(&text))
    }

    /// Our entry in the form this app expects.
    fn entry(self, exe: &str) -> Value {
        match self {
            Self::ClaudeDesktop | Self::Codex | Self::Gemini => {
                json!({ "command": exe, "args": ["mcp"] })
            }
            Self::ClaudeCode => {
                json!({ "type": "stdio", "command": exe, "args": ["mcp"], "env": {} })
            }
            Self::Cursor => json!({ "type": "stdio", "command": exe, "args": ["mcp"] }),
            Self::VsCode => {
                json!({ "type": "stdio", "command": exe, "args": ["mcp"], "tools": ["*"] })
            }
        }
    }

    /// The whole file with our entry added or replaced, and everything else
    /// as it was.
    pub fn merged(self, existing: Option<&str>, exe: &str) -> Result<String> {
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

    /// Whether the file already holds exactly the entry we would write, however
    /// the file is laid out.
    fn has_entry(self, text: &str, exe: &str) -> bool {
        match self {
            Self::Codex => text.parse::<toml_edit::DocumentMut>().is_ok_and(|d| {
                let ours = d.get("mcp_servers").and_then(|s| s.get(product::SLUG));
                let args = ours
                    .and_then(|o| o.get("args"))
                    .and_then(|a| a.as_array())
                    .map(|a| a.iter().map(|v| v.as_str()).collect::<Vec<_>>());
                ours.and_then(|o| o.get("command")).and_then(|c| c.as_str()) == Some(exe)
                    && args == Some(vec![Some("mcp")])
                    && ours
                        .and_then(|o| o.as_table_like())
                        .is_some_and(|t| t.len() == 2)
            }),
            _ => serde_json::from_str::<Value>(text)
                .is_ok_and(|v| v["mcpServers"].get(product::SLUG) == Some(&self.entry(exe))),
        }
    }

    /// Adds `exe` to the app's file, or with `preview` only says what would
    /// change. The file as it was is kept beside it.
    pub fn connect(self, exe: &str, preview: bool) -> Result<Outcome> {
        let file = self.config_file()?;
        let untouched =
            |e: ConnectError| ConnectError(format!("{} was left untouched: {e}", file.display()));
        let existing = match std::fs::read_to_string(&file) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return fail(format!("cannot read {}: {e}", file.display())),
        };
        let merged = self.merged(existing.as_deref(), exe).map_err(untouched)?;
        let entry = our_lines(self, &merged);
        let done = |change| Outcome {
            file: file.clone(),
            entry: entry.clone(),
            change,
        };
        // An entry that is already there is left alone: writing the file again
        // only to lay it out differently could cross a write by the app itself.
        if existing.as_deref() == Some(merged.as_str())
            || existing.as_deref().is_some_and(|t| self.has_entry(t, exe))
        {
            return Ok(done(Change::None));
        }
        if preview {
            let replaces = existing.as_deref().is_some_and(|t| self.is_registered(t));
            return Ok(done(Change::Preview { replaces }));
        }
        let io = |what: &str, e: std::io::Error| ConnectError(format!("{what}: {e}"));
        let backup = match &existing {
            None => None,
            Some(text) => {
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let name = format!("{}.{}-backup-{stamp}", file_name(&file), product::SLUG);
                let backup = file.with_file_name(name);
                std::fs::write(&backup, text)
                    .map_err(|e| io(&format!("cannot write the backup {}", backup.display()), e))?;
                Some(backup)
            }
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| io("cannot create the folder", e))?;
        }
        // Written beside the file and moved into place, so that a crash
        // cannot leave half a settings file.
        let partial = file.with_file_name(format!("{}.{}-new", file_name(&file), product::SLUG));
        std::fs::write(&partial, &merged).map_err(|e| io("cannot write beside the file", e))?;
        if std::fs::read_to_string(&file).ok() != existing {
            // Some apps rewrite their file while they run.
            let _ = std::fs::remove_file(&partial);
            return fail(format!(
                "{} changed meanwhile; nothing was written. Try again.",
                file.display()
            ));
        }
        std::fs::rename(&partial, &file)
            .map_err(|e| io(&format!("cannot replace {}", file.display()), e))?;
        Ok(done(Change::Written { backup }))
    }
}

fn merge_json(existing: Option<&str>, entry: Value) -> Result<String> {
    let mut root = match existing.map(str::trim) {
        None | Some("") => Value::Object(Map::new()),
        Some(text) => match serde_json::from_str(text) {
            Ok(root) => root,
            Err(_) => return fail("the file is not valid JSON"),
        },
    };
    let Some(root_object) = root.as_object_mut() else {
        return fail("the file does not hold a JSON object");
    };
    let servers = root_object
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers) = servers.as_object_mut() else {
        return fail("\"mcpServers\" is not an object");
    };
    servers.insert(product::SLUG.into(), entry);
    match serde_json::to_string_pretty(&root) {
        Ok(text) => Ok(text + "\n"),
        Err(e) => fail(e.to_string()),
    }
}

fn merge_toml(existing: &str, exe: &str) -> Result<String> {
    use toml_edit::{Array, DocumentMut, Item, Table, value};
    let Ok(mut document) = existing.parse::<DocumentMut>() else {
        return fail("the file is not valid TOML");
    };
    let servers = document.entry("mcp_servers").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true); // no empty [mcp_servers] heading
        Item::Table(table)
    });
    let Some(servers) = servers.as_table_mut() else {
        return fail("\"mcp_servers\" is not a table");
    };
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

    #[test]
    fn an_entry_already_there_counts_whatever_the_layout() {
        for app in ClientApp::ALL {
            let written = app.merged(None, EXE).unwrap();
            assert!(app.has_entry(&written, EXE), "{}", app.slug());
            assert!(!app.has_entry(&written, "other.exe"), "{}", app.slug());
        }
        let compact = format!(
            r#"{{"mcpServers":{{"deskpilot":{{"command":{},"args":["mcp"]}}}}}}"#,
            serde_json::to_string(EXE).unwrap()
        );
        assert!(ClientApp::ClaudeDesktop.has_entry(&compact, EXE));
        assert!(!ClientApp::Cursor.has_entry(&compact, EXE));
        assert!(!ClientApp::Codex.has_entry("[mcp_servers.other]\ncommand = 'x'\n", EXE));
    }

    #[test]
    fn every_app_has_its_own_name_and_entry() {
        for app in ClientApp::ALL {
            assert_eq!(ClientApp::from_slug(app.slug()), Some(app));
            let text = app.merged(None, EXE).unwrap();
            assert!(app.is_registered(&text), "{app:?}");
            assert_eq!(app.merged(Some(&text), EXE).unwrap(), text, "{app:?}");
            assert!(our_lines(app, &text).contains("mcp"), "{app:?}");
        }
        assert_eq!(ClientApp::from_slug("word"), None);
        let gemini = ClientApp::Gemini
            .merged(Some(r#"{"theme":"Dark"}"#), EXE)
            .unwrap();
        assert!(gemini.contains("\"theme\": \"Dark\""));
        let code = ClientApp::VsCode.merged(None, EXE).unwrap();
        assert!(code.contains("\"tools\""));
    }
}
