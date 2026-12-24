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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    Click,
    DoubleClick,
    RightClick,
    Hover,
    Drag,
    Scroll,
    Type,
    Keys,
    SetValue,
    FocusWindow,
    OpenApp,
    OpenUrl,
    WaitFor,
    Assert,
}

impl Do {
    pub fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::DoubleClick => "double_click",
            Self::RightClick => "right_click",
            Self::Hover => "hover",
            Self::Drag => "drag",
            Self::Scroll => "scroll",
            Self::Type => "type",
            Self::Keys => "keys",
            Self::SetValue => "set_value",
            Self::FocusWindow => "focus_window",
            Self::OpenApp => "open_app",
            Self::OpenUrl => "open_url",
            Self::WaitFor => "wait_for",
            Self::Assert => "assert",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    /// An element matches.
    Appears,
    /// No element matches.
    Disappears,
    /// `text` is shown, in the matching element if one is given.
    Text,
    /// A window matching `window` is active.
    Window,
    /// The screen stops changing.
    Settled,
}

/// One step. Give only the fields the action needs.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(rename = "do")]
    pub action: Do,
    /// Target element id. Best choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    /// Target by role and/or name, for elements that appear during the batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Target position. Only if there is no element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    /// drag: end position [x, y].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<[i32; 2]>,
    /// scroll: notches; positive is down. Default 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<f32>,
    /// scroll: notches to the right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<f32>,
    /// type, set_value, until text. A newline presses Enter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Such as "ctrl+s" or "down down enter".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<String>,
    /// Part of a window title or app name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// Start menu name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// http, https or ms-settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// wait_for and assert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Until>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Skip the step if the target is missing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub if_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActParams {
    /// State that ids and positions refer to. Omit only if the steps use none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_id: Option<u64>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    Circle,
    Box,
    Arrow,
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub kind: MarkKind,
    /// Element to mark. Best choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    /// Or an area [left, top, right, bottom] of the last state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<[i32; 4]>,
    /// Short label next to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnotateParams {
    /// Empty clears the screen.
    pub marks: Vec<Mark>,
    /// 1 to 60. Default 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardAction {
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipboardParams {
    pub action: ClipboardAction,
    /// For write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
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
