//! Names of the events the backend pushes to the webviews. Must match the
//! `listenEvent` calls on the frontend (`src/lib/tauri/`).

pub const CONFIG_UPDATED: &str = "config-updated";
pub const HISTORY_UPDATED: &str = "history-updated";
pub const STATS_UPDATED: &str = "stats-updated";
pub const OVERLAY_STATE: &str = "overlay-state";
pub const RECORDING_STATE: &str = "recording-state";
pub const TOAST_WARNING: &str = "toast-warning";
pub const NAVIGATE: &str = "navigate";
pub const UPDATE_STATUS: &str = "update-status";
pub const AGENT_PREPARE_LOG: &str = "agent-prepare-log";
pub const REHEARSAL_HEARD: &str = "rehearsal-heard";
/// A playground press switched mode (payload: now going to the agent).
pub const REHEARSAL_FLIPPED: &str = "rehearsal-flipped";
