//! Handing a spoken task to the user's own coding agent over ACP.

pub mod acp;
pub mod attention;
pub mod catalog;
pub mod detect;
pub mod rpc;
pub mod runtime;
pub mod view;

pub(crate) use neatsay_models::models;

use std::path::{Path, PathBuf};

/// OS-specific process hooks injected by the host app so `neatsay-agents`
/// stays free of Win32 / Tauri dependencies.
#[derive(Clone, Copy)]
pub struct ProcessHost {
    pub find_command: fn(&str) -> Option<PathBuf>,
    pub agent_command: fn(&Path, &[String]) -> Result<tokio::process::Command, String>,
    pub adopt_child: fn(&tokio::process::Child) -> Result<(), String>,
}

impl ProcessHost {
    /// Plain `tokio::process::Command` fallback (useful in tests).
    pub const DEFAULT: Self = Self {
        find_command: |_| None,
        agent_command: |program, args| {
            let mut cmd = tokio::process::Command::new(program);
            cmd.args(args);
            Ok(cmd)
        },
        adopt_child: |_| Ok(()),
    };
}

impl Default for ProcessHost {
    fn default() -> Self {
        Self::DEFAULT
    }
}
