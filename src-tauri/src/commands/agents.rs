//! Agents in settings: what is installed, preparing and removing adapters.

use crate::agents::catalog::{effective_entries, AgentEntry};
use crate::agents::detect::{self, AgentStatus, Detected};
use crate::state::SharedState;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

/// One agent as the settings page shows it.
#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub entry: AgentEntry,
    pub status: AgentStatus,
    pub version: Option<String>,
    pub adapter_source: Option<String>,
    /// A built-in agent the user turned off (listed so it can be turned back on).
    pub disabled: bool,
}

/// What the last detection found, kept for the hotkey (which never probes).
#[derive(Debug, Clone)]
pub struct AgentSlot {
    pub entry: AgentEntry,
    pub detected: Detected,
    pub version: Option<String>,
}

pub fn adapters_root(app: &AppHandle) -> PathBuf {
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("neatsay"))
        .join("agents")
}

/// Detects every agent again (versions included) and stores the result.
pub async fn refresh_agents(app: &AppHandle, state: &Arc<SharedState>) -> Vec<AgentInfo> {
    let (entries, disabled) = {
        let cfg = state.config.lock().unwrap();
        let disabled: Vec<AgentEntry> = crate::agents::catalog::builtin_entries()
            .into_iter()
            .filter(|e| cfg.disabled_agents.contains(&e.id) && !cfg.custom_agents.iter().any(|c| c.id == e.id))
            .collect();
        (effective_entries(&cfg), disabled)
    };
    let root = adapters_root(app);
    let detected = tauri::async_runtime::spawn_blocking(move || {
        entries
            .into_iter()
            .map(|e| {
                let d = detect::detect(&e, &root, crate::platform::find_command);
                (e, d)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let mut slots = Vec::with_capacity(detected.len());
    let probes = detected.iter().map(|(_, d)| {
        let path = d.requires_path.clone();
        async move {
            match path {
                Some(p) => detect::probe_version(&p).await,
                None => None,
            }
        }
    });
    let versions = futures_util::future::join_all(probes).await;
    for ((entry, detected), version) in detected.into_iter().zip(versions) {
        slots.push(AgentSlot { entry, detected, version });
    }
    let mut infos: Vec<AgentInfo> = slots.iter().map(info_of).collect();
    infos.extend(disabled.into_iter().map(|entry| AgentInfo {
        entry,
        status: AgentStatus::Missing,
        version: None,
        adapter_source: None,
        disabled: true,
    }));
    *state.agents.lock().unwrap() = slots;
    infos
}

fn info_of(slot: &AgentSlot) -> AgentInfo {
    AgentInfo {
        entry: slot.entry.clone(),
        status: slot.detected.status.clone(),
        version: slot.version.clone(),
        adapter_source: slot.detected.adapter_source.clone(),
        disabled: false,
    }
}

#[tauri::command]
pub async fn list_agents(app: AppHandle, state: State<'_, Arc<SharedState>>) -> Result<Vec<AgentInfo>, String> {
    Ok(refresh_agents(&app, &state).await)
}

#[tauri::command]
pub async fn prepare_agent_adapter(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<Vec<AgentInfo>, String> {
    let entry = effective_entries(&state.config.lock().unwrap())
        .into_iter()
        .find(|e| e.id == id)
        .ok_or("没有这个 Agent")?;
    let root = adapters_root(&app);
    let app_log = app.clone();
    detect::prepare_adapter(&root, &entry, move |line| {
        let _ = app_log.emit_to("main", crate::events::AGENT_PREPARE_LOG, serde_json::json!({ "id": id, "line": line }));
    })
    .await?;
    Ok(refresh_agents(&app, &state).await)
}

#[tauri::command]
pub async fn remove_agent_adapter(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<Vec<AgentInfo>, String> {
    detect::remove_adapter(&adapters_root(&app), &id)?;
    Ok(refresh_agents(&app, &state).await)
}

/// Removes every adapter NeatSay prepared.
#[tauri::command]
pub async fn clear_agent_adapters(app: AppHandle, state: State<'_, Arc<SharedState>>) -> Result<Vec<AgentInfo>, String> {
    let root = adapters_root(&app);
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(|e| format!("清除失败: {e}"))?;
    }
    Ok(refresh_agents(&app, &state).await)
}

#[tauri::command]
pub fn agent_adapters_size(app: AppHandle) -> u64 {
    detect::adapters_size_bytes(&adapters_root(&app))
}

#[tauri::command]
pub fn agent_answer_permission(state: State<'_, Arc<SharedState>>, request_id: u64, option_id: Option<String>) {
    state.agent.answer(request_id, option_id);
}

#[tauri::command]
pub fn agent_cancel(state: State<'_, Arc<SharedState>>) {
    state.agent.cancel();
}

/// The panel reports its own height so the window fits it.
#[tauri::command]
pub fn set_agent_panel_height(app: AppHandle, state: State<'_, Arc<SharedState>>, height: f64) {
    if height.is_finite() && height > 0.0 {
        crate::dictation::agent::panel_measured(&app, &state, height);
    }
}

#[tauri::command]
pub fn agent_close(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    crate::dictation::agent::close_panel(&app, &state);
}
