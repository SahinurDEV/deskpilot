use anyhow::Context;
use dp_core::config::{LogLevel, Paths};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

pub enum Console {
    Off,
    Stderr,
}

/// Logs to one file per role and day, kept for a week. Never to stdout.
pub fn init(paths: &Paths, level: LogLevel, role: &str, console: Console) -> anyhow::Result<()> {
    std::fs::create_dir_all(&paths.log_dir)
        .with_context(|| format!("cannot create {}", paths.log_dir.display()))?;
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(role)
        .filename_suffix("log")
        .max_log_files(7)
        .build(&paths.log_dir)
        .with_context(|| format!("cannot write logs to {}", paths.log_dir.display()))?;
    let writer = match console {
        Console::Off => BoxMakeWriter::new(file),
        Console::Stderr => {
            let stderr = std::io::stderr.with_max_level(tracing::Level::WARN);
            BoxMakeWriter::new(file.and(stderr))
        }
    };
    // Libraries stay at `warn`: at lower levels they log message contents.
    // "actions" is the record of what the agent and the user did.
    let (slug, ours) = (dp_core::product::SLUG, level.as_str());
    let filter = EnvFilter::try_new(format!(
        "warn,actions=info,{slug}={ours},dp_core={ours},dp_engine={ours},\
         dp_platform_windows={ours},dp_daemon={ours},dp_mcp={ours}"
    ))?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init()
        .map_err(|e| anyhow::anyhow!("cannot start logging: {e}"))
}
