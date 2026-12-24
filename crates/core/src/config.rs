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
        })
    }

    pub fn under(home: &Path) -> Self {
        Self {
            config_file: home.join("config.toml"),
            log_dir: home.join("logs"),
        }
    }
}

/// Unknown keys are errors, so a misspelt setting is never silently ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub daemon: DaemonConfig,
    pub log: LogConfig,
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
