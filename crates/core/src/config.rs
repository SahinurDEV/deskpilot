//! User settings and folder locations.

use crate::{Error, Result, product};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where settings and logs live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_file: PathBuf,
    pub log_dir: PathBuf,
    /// Which AI clients on the internet are paired. Holds no secrets.
    pub remote_file: PathBuf,
}

impl Paths {
    pub fn from_env() -> Result<Self> {
        if let Some(home) = std::env::var_os(product::ENV_HOME) {
            return Ok(Self::under(Path::new(&home)));
        }
        let dir = |var: &'static str| {
            std::env::var_os(var)
                .map(|base| PathBuf::from(base).join(product::NAME))
                .ok_or(Error::MissingEnv(var))
        };
        Ok(Self {
            config_file: dir("APPDATA")?.join("config.toml"),
            log_dir: dir("LOCALAPPDATA")?.join("logs"),
            remote_file: dir("APPDATA")?.join("remote.json"),
        })
    }

    pub fn under(home: &Path) -> Self {
        Self {
            config_file: home.join("config.toml"),
            log_dir: home.join("logs"),
            remote_file: home.join("remote.json"),
        }
    }
}

/// Unknown keys are errors, so a misspelt setting is never silently ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub daemon: DaemonConfig,
    pub screen: ScreenConfig,
    pub privacy: PrivacyConfig,
    pub safety: SafetyConfig,
    pub panel: PanelConfig,
    pub motion: MotionConfig,
    pub remote: RemoteConfig,
    pub log: LogConfig,
}

/// `deskpilot remote`: letting an AI client reach this PC over the internet.
/// Nothing here matters until the user runs that command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemoteConfig {
    /// The local port the tunnel forwards to. Only this PC can reach it.
    pub port: u16,
    /// Where an AI client may receive its sign-in answer. Loopback addresses
    /// are always allowed.
    pub redirects: Vec<String>,
    /// A paired client that stays away this long must pair again.
    pub token_days: u64,
    /// New clients can pair only this long after `deskpilot remote` starts.
    pub pair_minutes: u64,
    /// The public address that always leads to this PC. Empty: a quick
    /// tunnel with a new address at every start.
    pub url: String,
    /// The name or id of the cloudflared tunnel behind `url`, which is then
    /// started and ended together with remote access. Empty: the user runs
    /// the tunnel.
    pub tunnel: String,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            port: 47821,
            redirects: vec![
                "https://claude.ai/api/mcp/auth_callback".into(),
                "https://claude.com/api/mcp/auth_callback".into(),
            ],
            token_days: 30,
            pair_minutes: 15,
            url: String::new(),
            tunnel: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonConfig {
    /// The daemon exits after this long without any connection. 0 = never.
    pub idle_exit_secs: u64,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            idle_exit_secs: 600,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScreenConfig {
    pub capture: CaptureApi,
    /// Images are scaled down until their longer side fits.
    pub image_long_edge: u32,
    /// JPEG quality, 1 to 100.
    pub image_quality: u8,
    /// Elements listed at most per observation.
    pub max_elements: usize,
}

impl Default for ScreenConfig {
    fn default() -> Self {
        Self {
            capture: CaptureApi::Auto,
            image_long_edge: 1280,
            image_quality: 75,
            max_elements: 250,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureApi {
    /// DXGI, or WGC where DXGI does not work.
    #[default]
    Auto,
    Dxgi,
    Wgc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SafetyConfig {
    /// Mouse movement in pixels that does not yet count as taking over.
    pub mouse_deadband: u32,
    /// Also ask before clicking things that cannot be identified.
    pub ask_when_unsure: bool,
    /// Control ends after this long without a step.
    pub control_idle_secs: u64,
    /// An unanswered question counts as "no" after this long.
    pub confirm_timeout_secs: u64,
    /// Kinds of risky steps that need your approval: delete, send, pay, run,
    /// system, terminal, unsaved, credentials, files, unsure.
    pub ask_before: Vec<String>,
    /// The agent works with a pointer of its own and you keep yours. Your
    /// input pauses it only while it has to borrow the real mouse or
    /// keyboard. `false`: any input of yours pauses it.
    pub work_alongside: bool,
    /// While a step uses the real mouse, the user's own mouse movement is
    /// held back instead of pausing the agent.
    pub hold_mouse: bool,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            mouse_deadband: 12,
            ask_when_unsure: true,
            control_idle_secs: 30,
            confirm_timeout_secs: 60,
            ask_before: [
                "delete",
                "send",
                "pay",
                "run",
                "system",
                "terminal",
                "unsaved",
                "credentials",
                "files",
                "unsure",
            ]
            .map(String::from)
            .into(),
            work_alongside: true,
            hold_mouse: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PanelConfig {
    /// Shows or hides the panel.
    pub shortcut: String,
    /// While nothing goes on, a small bar at the top of the screen shows
    /// that the program runs.
    pub pill: bool,
    /// How large the bar and the question are, in percent. 0 fits them to
    /// the screen: smaller on a small screen.
    pub size: u32,
    /// What the bar does with text while no AI is listening: "claude"
    /// starts Claude Code with it, "off" only keeps it for the next AI.
    pub runner: String,
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            shortcut: "ctrl+alt+d".into(),
            pill: true,
            size: 0,
            runner: "claude".into(),
        }
    }
}

/// How the agent's mouse and typing look to someone watching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MotionConfig {
    /// One word for how quickly the pointer moves and text is typed.
    pub speed: Speed,
    /// Time the pointer takes to glide to a target. 0 jumps there.
    pub cursor_ms: u64,
    /// Pause after each typed character. 0 types everything at once.
    pub key_delay_ms: u64,
    /// However long the text, typing it takes no longer than this.
    pub typing_max_ms: u64,
}

/// `fast` shortens the pointer's glide and the typing pauses to a quarter;
/// `slow` makes them two and a half times as long, to follow along easily.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl MotionConfig {
    fn paced(&self, ms: u64) -> u64 {
        match self.speed {
            Speed::Slow => ms * 5 / 2,
            Speed::Normal => ms,
            Speed::Fast => ms / 4,
        }
    }

    /// Time the pointer takes to glide to a target at the chosen speed.
    pub fn glide_ms(&self) -> u64 {
        self.paced(self.cursor_ms)
    }

    /// Pause after each typed character at the chosen speed.
    pub fn key_pause_ms(&self) -> u64 {
        self.paced(self.key_delay_ms)
    }
}

impl Default for MotionConfig {
    fn default() -> Self {
        Self {
            speed: Speed::Normal,
            cursor_ms: 220,
            key_delay_ms: 18,
            typing_max_ms: 4000,
        }
    }
}

/// Windows that are never shown to the AI and never operated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrivacyConfig {
    /// Executable names without `.exe`.
    pub blocked_apps: Vec<String>,
    /// Text in window titles, for browser tabs and store apps.
    pub blocked_titles: Vec<String>,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        let list = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
        Self {
            blocked_apps: list(&[
                "1password",
                "bitwarden",
                "dashlane",
                "enpass",
                "keepass",
                "keepassxc",
                "keeperpasswordmanager",
                "lastpass",
                "nordpass",
                "protonpass",
                "roboform",
            ]),
            blocked_titles: list(&[
                "1password",
                "bitwarden",
                "dashlane",
                "keepass",
                "lastpass",
                "password manager",
                "internet banking",
                "net banking",
                "online banking",
            ]),
        }
    }
}

impl PrivacyConfig {
    pub fn blocks(&self, app: &str, title: &str) -> bool {
        let title = title.to_lowercase();
        self.blocked_apps
            .iter()
            .any(|b| b.eq_ignore_ascii_case(app))
            || self
                .blocked_titles
                .iter()
                .any(|b| !b.is_empty() && title.contains(&b.to_lowercase()))
    }
}

impl DaemonConfig {
    pub fn idle_exit(&self) -> Option<Duration> {
        (self.idle_exit_secs > 0).then(|| Duration::from_secs(self.idle_exit_secs))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogConfig {
    pub level: LogLevel,
}

impl Config {
    /// Written when the user first opens the settings.
    pub const TEMPLATE: &str = "\
# Settings. Remove the # in front of a line to change it, then run
# `deskpilot stop --daemon`; the next use starts with the new settings.

[safety]
# mouse_deadband = 12        # pixels the mouse may move without taking over
# ask_when_unsure = true     # also ask before clicking unidentifiable things
# control_idle_secs = 30     # control ends after this long without a step
# confirm_timeout_secs = 60  # an unanswered question counts as no
## Kinds of risky steps that need your click. Leaving one out lets the AI do
## such steps without asking.
# ask_before = [\"delete\", \"send\", \"pay\", \"run\", \"system\", \"terminal\", \"unsaved\", \"credentials\", \"files\", \"unsure\"]
# work_alongside = true      # false: any touch of mouse or keyboard pauses the AI
## true: while a step uses the real mouse (a fraction of a second), your own
## mouse is held still instead of pausing the AI. Esc twice still stops it.
# hold_mouse = false

[privacy]
# These replace the built-in lists.
# blocked_apps = [\"keepassxc\", \"1password\"]        # program names without .exe
# blocked_titles = [\"online banking\", \"my bank\"]   # text in window titles

[screen]
# capture = \"auto\"        # auto, dxgi or wgc
# image_long_edge = 1280
# image_quality = 75
# max_elements = 250

[motion]
# speed = \"normal\"         # \"fast\" or \"slow\": how quickly the pointer moves and text is typed
# cursor_ms = 220           # time the pointer glides to a target; 0 = jump
# key_delay_ms = 18         # pause after each typed character; 0 = at once
# typing_max_ms = 4000      # long texts speed up to finish within this time

[panel]
# shortcut = \"ctrl+alt+d\"
# pill = true               # false: no small bar while nothing goes on
# size = 0                  # percent, 50 to 150; 0 fits the bar to the screen
# runner = \"claude\"         # the bar starts Claude Code with what you write; \"off\": it does not

[remote]
## Used only while you run `deskpilot remote`.
# port = 47821              # local port the tunnel forwards to
# token_days = 30           # a paired AI client that stays away this long pairs again
# pair_minutes = 15         # new clients can pair only this long after the start
# url = \"https://pc.example.com\"   # an address of your own that stays; see docs/REMOTE.md
# tunnel = \"deskpilot\"      # the cloudflared tunnel behind it, started and ended for you

[daemon]
# idle_exit_secs = 600      # exit after this long without connections; 0 = never

[log]
# level = \"info\"          # error, warn, info, debug
";

    /// Loads the settings; a missing file means defaults.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(Error::io(format!("cannot read {}", path.display()), e)),
        };
        // Windows editors may add a byte order mark.
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| Error::Config {
            path: path.to_owned(),
            message: e.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_keeps_other_defaults() {
        let c: Config = toml::from_str("[log]\nlevel = \"debug\"").unwrap();
        assert_eq!(c.log.level, LogLevel::Debug);
        assert_eq!(c.daemon, DaemonConfig::default());
    }

    #[test]
    fn unknown_key_is_rejected() {
        assert!(toml::from_str::<Config>("[daemon]\nidle_exit = 5").is_err());
    }

    #[test]
    fn blocklist_matches_app_exactly_and_title_loosely() {
        let p = PrivacyConfig::default();
        assert!(p.blocks("KeePassXC", "x"));
        assert!(p.blocks("chrome", "City Bank - Internet Banking"));
        assert!(!p.blocks("notepad", "shopping list"));
    }

    #[test]
    fn template_is_valid_and_changes_nothing() {
        let c: Config = toml::from_str(Config::TEMPLATE).unwrap();
        assert_eq!(c, Config::default());
        let enabled = Config::TEMPLATE
            .replace("\n# These", "\n# - These")
            .replace("\n# ", "\n");
        let enabled = enabled.replace("\n- These", "\n# These");
        let enabled = enabled.split("[safety]").nth(1).unwrap();
        let c: Config = toml::from_str(&format!("[safety]{enabled}")).unwrap();
        assert_eq!(c.privacy.blocked_apps, ["keepassxc", "1password"]);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let c = Config::load(Path::new("Z:/does/not/exist.toml"));
        // A missing drive is reported as "not found" too.
        assert_eq!(c.unwrap(), Config::default());
    }

    #[test]
    fn zero_disables_idle_exit() {
        assert_eq!(DaemonConfig { idle_exit_secs: 0 }.idle_exit(), None);
    }
}
