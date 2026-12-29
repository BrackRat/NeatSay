//! Config, backup and startup-state commands.

use crate::audio::list_input_devices;
use crate::hotkey::log_hotkey;
use crate::models::{AppConfig, BackupBundle, BootstrapState, HistoryItem};
use crate::platform::{set_autostart, HotkeyControl};
use crate::state::SharedState;
use crate::storage::{prune_history_by_retention, Storage};
use crate::tray::sync_tray_styles;
use chrono::Utc;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

use crate::{pipeline, styles};

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, Arc<SharedState>>) -> BootstrapState {
    let config = state.config.lock().unwrap().clone();
    let history = state.history.lock().unwrap().clone();
    let dictionary = state.dictionary.lock().unwrap().clone();
    let daily_stats = state.daily_stats.lock().unwrap().clone();
    let active_provider_ready = config.is_active_provider_ready();
    BootstrapState {
        config,
        history,
        dictionary,
        microphones: Vec::new(),
        active_provider_ready,
        default_prompts: pipeline::default_prompts_map(),
        daily_stats,
        platform: crate::platform::NAME,
    }
}

#[tauri::command]
pub async fn list_microphones() -> Vec<String> {
    match tokio::time::timeout(
        Duration::from_secs(3),
        tokio::task::spawn_blocking(list_input_devices),
    )
    .await
    {
        Ok(Ok(devs)) => devs,
        _ => Vec::new(),
    }
}

pub(crate) fn apply_history_retention(
    storage: &Storage,
    history: &mut Vec<HistoryItem>,
    retention_days: u32,
) -> Result<bool, String> {
    if retention_days == 0 {
        return Ok(false);
    }
    let mut next = history.clone();
    let removed = prune_history_by_retention(&mut next, retention_days, Utc::now());
    if next.len() == history.len() {
        return Ok(false);
    }
    storage.commit_history(history, next, removed)?;
    Ok(true)
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    mut config: AppConfig,
) -> Result<BootstrapState, String> {
    styles::normalize(&mut config);
    let (prev_autostart, prev_retention, prev_wheel_hint, agents_changed) = {
        let guard = state.config.lock().unwrap();
        (
            guard.autostart,
            guard.history_retention_days,
            guard.wheel_style_hint_count,
            guard.custom_agents != config.custom_agents || guard.disabled_agents != config.disabled_agents,
        )
    };
    config.wheel_style_hint_count = config.wheel_style_hint_count.max(prev_wheel_hint);
    if prev_autostart != config.autostart {
        set_autostart(config.autostart)?;
    }
    state.storage.save_config(&config)?;
    if agents_changed {
        // Stored before detection runs, which reads the new list.
        *state.config.lock().unwrap() = config.clone();
        let (app_r, state_r) = (app.clone(), state.inner().clone());
        tauri::async_runtime::spawn(async move {
            crate::commands::agents::refresh_agents(&app_r, &state_r).await;
        });
    }
    log_hotkey(
        state.inner(),
        &format!(
            "save_config keys={:?} mode={:?} onboarding_completed={}",
            config.hotkey.effective_keys(),
            config.trigger_mode,
            config.onboarding_completed
        ),
    );
    state
        .hotkey_ctrl
        .update_binding(config.hotkey.clone(), config.trigger_mode);
    state
        .hotkey_ctrl
        .set_style_keys_enabled(config.style_hotkeys_enabled && !config.skip_polish);
    state
        .hotkey_ctrl
        .set_flip_vk(config.flip_hotkey.vk_code);
    crate::overlay::sync_overlay_capture(&app, config.hide_overlay_from_capture);
    let next_retention = config.history_retention_days;
    *state.config.lock().unwrap() = config;

    if next_retention > 0 && next_retention != prev_retention {
        let pruned_snapshot = {
            let mut history = state.history.lock().unwrap();
            if apply_history_retention(&state.storage, &mut history, next_retention)? {
                Some(history.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = pruned_snapshot {
            let _ = app.emit(crate::events::HISTORY_UPDATED, &snapshot);
        }
    }

    let res = get_bootstrap_state(state);
    let _ = app.emit(crate::events::CONFIG_UPDATED, &res.config);
    sync_tray_styles(&app, &res.config);
    Ok(res)
}

#[tauri::command]
pub fn export_backup(
    state: State<'_, Arc<SharedState>>,
    include_history: bool,
) -> Result<String, String> {
    let config = state.config.lock().unwrap().clone();
    let dictionary = state.dictionary.lock().unwrap().clone();
    let (history, daily_stats) = if include_history {
        let hist: Vec<HistoryItem> = state
            .history
            .lock()
            .unwrap()
            .iter()
            .cloned()
            .map(|mut item| {
                item.audio_file = None;
                item
            })
            .collect();
        let stats = state.daily_stats.lock().unwrap().clone();
        (Some(hist), Some(stats))
    } else {
        (None, None)
    };

    let bundle = BackupBundle {
        version: 1,
        exported_at: Utc::now().to_rfc3339(),
        config,
        dictionary,
        history,
        daily_stats,
    };

    serde_json::to_string_pretty(&bundle).map_err(|e| format!("导出备份失败: {e}"))
}

#[tauri::command]
pub fn import_backup(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    json: String,
    include_history: bool,
) -> Result<BootstrapState, String> {
    let mut bundle: BackupBundle =
        serde_json::from_str(&json).map_err(|e| format!("备份文件格式无效: {e}"))?;
    if bundle.version < 1 {
        return Err("不支持的备份文件版本".to_string());
    }

    styles::normalize(&mut bundle.config);
    let prev_autostart = state.config.lock().unwrap().autostart;
    if prev_autostart != bundle.config.autostart {
        set_autostart(bundle.config.autostart)?;
    }

    state.storage.save_config(&bundle.config)?;
    state
        .hotkey_ctrl
        .update_binding(bundle.config.hotkey.clone(), bundle.config.trigger_mode);
    state
        .hotkey_ctrl
        .set_style_keys_enabled(bundle.config.style_hotkeys_enabled && !bundle.config.skip_polish);
    crate::overlay::sync_overlay_capture(&app, bundle.config.hide_overlay_from_capture);
    let retention_days = bundle.config.history_retention_days;
    *state.config.lock().unwrap() = bundle.config.clone();

    let mut clean_dict = Vec::with_capacity(bundle.dictionary.len());
    for raw in bundle.dictionary {
        let word = raw.trim().to_string();
        if !word.is_empty() && !clean_dict.iter().any(|w| w == &word) {
            clean_dict.push(word);
        }
    }
    state.storage.save_dictionary(&clean_dict)?;
    *state.dictionary.lock().unwrap() = clean_dict;

    if include_history {
        if let Some(mut imported_history) = bundle.history {
            for item in &mut imported_history {
                item.audio_file = None;
            }
            prune_history_by_retention(&mut imported_history, retention_days, Utc::now());
            let old_files: Vec<String> = {
                let mut history = state.history.lock().unwrap();
                state.storage.save_history(&imported_history)?;
                let files = history
                    .iter()
                    .filter_map(|i| i.audio_file.clone())
                    .collect();
                *history = imported_history.clone();
                files
            };
            for f in old_files {
                state.storage.delete_recording(&f);
            }
            let _ = app.emit(crate::events::HISTORY_UPDATED, &imported_history);
        }
        if let Some(imported_stats) = bundle.daily_stats {
            state.storage.save_daily_stats(&imported_stats)?;
            *state.daily_stats.lock().unwrap() = imported_stats.clone();
            let _ = app.emit(crate::events::STATS_UPDATED, &imported_stats);
        }
    } else if retention_days > 0 {
        let pruned_snapshot = {
            let mut history = state.history.lock().unwrap();
            if apply_history_retention(&state.storage, &mut history, retention_days)? {
                Some(history.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = pruned_snapshot {
            let _ = app.emit(crate::events::HISTORY_UPDATED, &snapshot);
        }
    }

    let res = get_bootstrap_state(state);
    let _ = app.emit(crate::events::CONFIG_UPDATED, &res.config);
    sync_tray_styles(&app, &res.config);
    Ok(res)
}
