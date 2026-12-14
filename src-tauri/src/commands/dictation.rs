//! Dictation commands: manual start/stop, cancel, retry, style choice.

use crate::dictation::style::{apply_dictation_style, record_wheel_style_hint};
use crate::dictation::{
    begin_recording, cancel_active_dictation, finish_recording, process_recorded_audio,
};
use crate::hotkey::log_hotkey;
use crate::models::{AppConfig, PolishStyle};
use crate::overlay::hide_overlay;
use crate::state::SharedState;
use crate::style_select::AppIdentity;
use crate::tray::sync_tray_styles;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

use crate::style_select;

#[tauri::command]
pub fn cancel_dictation(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    log_hotkey(state.inner(), "ui cancel");
    cancel_active_dictation(&app, state.inner());
}

#[tauri::command]
pub async fn retry_last_dictation(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<(), String> {
    log_hotkey(state.inner(), "ui retry_last");
    let saved = state.last_audio.lock().unwrap().clone();
    let existing_id = state.last_failed_item_id.lock().unwrap().clone();
    if let Some((wav_bytes, duration_ms)) = saved {
        let default_style = state.config.lock().unwrap().polish_style.clone();
        let (style, app_id) = state
            .last_dictation
            .lock()
            .unwrap()
            .clone()
            .unwrap_or((default_style, None));
        let rewrite = state.last_rewrite.lock().unwrap().clone();
        // A press that went to the agent goes there again.
        let agent_job = state.last_agent_job.lock().unwrap().clone();
        let _ = process_recorded_audio(
            app,
            state.inner().clone(),
            wav_bytes,
            duration_ms,
            existing_id,
            true,
            style,
            app_id,
            None,
            rewrite,
            agent_job,
        )
        .await;
    } else {
        hide_overlay(&app, state.inner());
    }
    Ok(())
}

#[tauri::command]
pub async fn start_manual_dictation(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<(), String> {
    log_hotkey(state.inner(), "ui start");
    begin_recording(&app, state.inner())
}

#[tauri::command]
pub async fn stop_manual_dictation(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<(), String> {
    log_hotkey(state.inner(), "ui stop");
    finish_recording(app, state.inner().clone()).await;
    Ok(())
}

/// Cached icons for these exes (missing ones are left out), for settings and history.
#[tauri::command]
pub fn get_app_icons(
    state: State<'_, Arc<SharedState>>,
    exes: Vec<String>,
) -> HashMap<String, String> {
    exes.into_iter()
        .filter_map(|exe| state.icons.get(&exe).map(|url| (exe, url)))
        .collect()
}

/// Apps NeatSay has dictated into, newest first, for the "按应用" picker.
#[tauri::command]
pub fn list_recent_apps(state: State<'_, Arc<SharedState>>) -> Vec<AppIdentity> {
    style_select::recent_apps(&state.history.lock().unwrap(), 20)
}

#[tauri::command]
pub async fn select_dictation_style(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    style: PolishStyle,
    via_wheel: Option<bool>,
) -> Result<bool, String> {
    let changed = apply_dictation_style(&app, state.inner(), style);
    if changed {
        record_wheel_style_hint(&app, state.inner(), via_wheel.unwrap_or(false));
    }
    Ok(changed)
}

/// "Always use this in <app>": save the last dictation's style as that app's rule.
#[tauri::command]
pub fn remember_app_style(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<AppConfig, String> {
    let (style, app_id) = state
        .last_dictation
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "没有可记住的听写".to_string())?;
    let app_id = app_id.ok_or_else(|| "未识别到应用".to_string())?;
    let config = {
        let mut cfg = state.config.lock().unwrap();
        style_select::upsert_rule(&mut cfg.app_style_rules, &app_id, style);
        state.storage.save_config(&cfg)?;
        cfg.clone()
    };
    let _ = app.emit(crate::events::CONFIG_UPDATED, &config);
    sync_tray_styles(&app, &config);
    Ok(config)
}
