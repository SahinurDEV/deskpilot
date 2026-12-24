//! The product name lives here, and only here. The one thing Cargo cannot read
//! from Rust is the binary name in `crates/cli/Cargo.toml`.

/// Display name, also used for the settings and log folders.
pub const NAME: &str = "DeskPilot";
/// Lower-case name: binary, pipe name, MCP server name.
pub const SLUG: &str = "deskpilot";
/// Overrides both the settings and log folders (used by tests).
pub const ENV_HOME: &str = "DESKPILOT_HOME";
/// Separates parallel daemons of one user (used by tests).
pub const ENV_INSTANCE: &str = "DESKPILOT_INSTANCE";

/// Lets screenshots show our windows (used by tests).
pub const ENV_VISIBLE: &str = "DESKPILOT_VISIBLE_IN_CAPTURE";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
