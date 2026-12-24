//! Tool inputs, shared by the MCP server and the daemon. Doc comments become
//! the schema the model reads, so every word costs tokens.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObserveMode {
    #[default]
    Auto,
    Elements,
    Image,
    Both,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ObserveParams {
    /// auto: element list, plus an image only if the list is poor.
    pub mode: ObserveMode,
    /// Part of a window title or app name. Default: the active window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// Zoom into [left, top, right, bottom], in coordinates of the last state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<[i32; 4]>,
    /// Earlier state id: return only what changed since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

/// What every screen tool returns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolReply {
    pub text: String,
    /// JPEG as base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default)]
    pub is_error: bool,
}
