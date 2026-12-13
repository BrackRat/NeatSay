//! Shared ACP agent catalog data types.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentEntry {
    pub id: String,
    pub name: String,
    /// The agent's own command (e.g. "claude"): must be found for it to be usable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<String>,
    pub launch: Launch,
    /// Extra environment; values may contain `${requires_path}`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub quirks: Quirks,
    #[serde(default)]
    pub experimental: bool,
    /// Set by the loader for shipped entries; sent to the UI, never stored
    /// (custom entries are always false).
    #[serde(default, skip_deserializing, skip_serializing_if = "is_false")]
    pub builtin: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// How an agent speaks ACP on stdio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Launch {
    /// A program that speaks ACP itself, e.g. `agy acp`.
    Command {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// An npm package that bridges the agent to ACP; run with node.
    NpmAdapter {
        package: String,
        version: String,
        bin: String,
        #[serde(default)]
        args: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quirks {
    /// Some adapters fail `session/new` when given MCP servers.
    #[serde(default = "yes")]
    pub supports_mcp_servers: bool,
}

impl Default for Quirks {
    fn default() -> Self {
        Self { supports_mcp_servers: true }
    }
}

fn yes() -> bool {
    true
}
