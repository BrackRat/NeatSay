mod app_icons;
mod audio;
#[cfg(windows)]
mod install_ops;
mod models;
mod pipeline;
mod platform;
mod storage;
mod style_select;
mod styles;
mod updater;

use audio::{list_input_devices, AudioRecorder};
use chrono::{Local, Timelike, Utc};
use models::{
    AppConfig, BackupBundle, BootstrapState, DailyStat, HistoryItem, OverlayPayload, OverlayState,
    PolishStyle, ProviderId, RecordStatus,
};
use pipeline::ConnectionCheckResult;
use platform::{
    apply_overlay_style_and_position, ensure_overlay_topmost, hide_overlay_window,
    paste_text_preserving_clipboard, set_autostart, start_hotkey_listener, HotkeyController,
    HotkeyEvent,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use style_select::{AppIdentity, DictationStyle};
use storage::{
    backfill_hours_from_history, backfill_stats_from_history, prune_history_by_retention,
    record_daily_stat, Storage,
};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use uuid::Uuid;

struct SharedState {
    storage: Storage,
    config: std::sync::Mutex<AppConfig>,
    history: std::sync::Mutex<Vec<HistoryItem>>,
    dictionary: std::sync::Mutex<Vec<String>>,
    daily_stats: std::sync::Mutex<HashMap<String, DailyStat>>,
    recorder: std::sync::Mutex<Option<AudioRecorder>>,
    last_audio: std::sync::Mutex<Option<(Vec<u8>, u64)>>,
    last_raw_text: std::sync::Mutex<Option<String>>,
    last_failed_item_id: std::sync::Mutex<Option<String>>,
    hotkey_ctrl: HotkeyController,
    is_recording: AtomicBool,
    is_processing: AtomicBool,
    recording_gen: AtomicU64,
    init_abort: std::sync::Mutex<Option<Arc<AtomicBool>>>,
    pipeline_gen: AtomicU64,
    active_pipeline: std::sync::Mutex<Option<tokio::task::AbortHandle>>,
    overlay_gen: AtomicU64,
    overlay_acked_gen: AtomicU64,
    overlay_payload: std::sync::Mutex<OverlayPayload>,
    /// (time, source) of the last start/toggle trigger; see `claim_trigger`.
    last_trigger: std::sync::Mutex<(u64, TriggerSource)>,
    /// Style of the dictation being recorded; locked when recording stops.
    dictation: std::sync::Mutex<DictationStyle>,
    /// Locked style and app of the last recording, for retry and "remember".
    last_dictation: std::sync::Mutex<Option<(PolishStyle, Option<AppIdentity>)>>,
    /// Pointer is over the done capsule's "remember" offer; keeps it from hiding.
    overlay_hover: AtomicBool,
    /// monotonic_ms() when the pointer last left it; 0 = never entered.
    overlay_hover_left_at: AtomicU64,
    icons: app_icons::IconCache,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TriggerSource {
    Hook,
    Webview,
}

/// Inside a NeatSay window one key press reaches us twice: from the global hook
/// and from the window's own listener. Returns false for the second of the two
/// (the other source fired within 250 ms), so a press toggles exactly once.
/// Start/Toggle/Stop must run once per press: a second Stop would bump the
/// recording generation and silently drop the first Stop's audio. Cancel is
/// idempotent and needs no de-duplication.
fn needs_claim(evt: &HotkeyEvent) -> bool {
    matches!(evt, HotkeyEvent::Toggle | HotkeyEvent::Start | HotkeyEvent::Stop)
}

fn claim_trigger(state: &SharedState, src: TriggerSource) -> bool {
    let now = monotonic_ms();
    let mut last = state.last_trigger.lock().unwrap();
    if is_duplicate_trigger(*last, now, src) {
        return false;
    }
    *last = (now, src);
    true
}

fn is_duplicate_trigger(last: (u64, TriggerSource), now: u64, src: TriggerSource) -> bool {
    last.1 != src && last.0 > 0 && now.saturating_sub(last.0) < 250
}

#[cfg(test)]
mod trigger_dedup_tests {
    use super::{is_duplicate_trigger, TriggerSource::*};

    #[test]
    fn same_press_from_other_source_is_dropped() {
        assert!(is_duplicate_trigger((1000, Hook), 1040, Webview));
        assert!(is_duplicate_trigger((1000, Webview), 1040, Hook));
    }

    #[test]
    fn same_source_and_later_presses_pass() {
        assert!(!is_duplicate_trigger((1000, Hook), 1100, Hook));
        assert!(!is_duplicate_trigger((1000, Hook), 1300, Webview));
        assert!(!is_duplicate_trigger((0, Hook), 10, Webview));
    }
}

fn monotonic_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

#[tauri::command]
fn get_bootstrap_state(state: State<'_, Arc<SharedState>>) -> BootstrapState {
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
    }
}

#[tauri::command]
async fn list_microphones() -> Vec<String> {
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

fn apply_history_retention(
    storage: &Storage,
    history: &mut Vec<HistoryItem>,
    retention_days: u32,
) -> bool {
    let before = history.len();
    let removed_audio = prune_history_by_retention(history, retention_days, Utc::now());
    let changed = history.len() != before;
    if changed {
        let _ = storage.save_history(history);
        for audio in removed_audio {
            storage.delete_recording(&audio);
        }
    }
    changed
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    mut config: AppConfig,
) -> Result<BootstrapState, String> {
    styles::normalize(&mut config);
    let (prev_autostart, prev_retention, prev_wheel_hint) = {
        let guard = state.config.lock().unwrap();
        (guard.autostart, guard.history_retention_days, guard.wheel_style_hint_count)
    };
    config.wheel_style_hint_count = config.wheel_style_hint_count.max(prev_wheel_hint);
    if prev_autostart != config.autostart {
        set_autostart(config.autostart)?;
    }
    state.storage.save_config(&config)?;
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
    let next_retention = config.history_retention_days;
    *state.config.lock().unwrap() = config;

    if next_retention > 0 && next_retention != prev_retention {
        let pruned_snapshot = {
            let mut history = state.history.lock().unwrap();
            if apply_history_retention(&state.storage, &mut history, next_retention) {
                Some(history.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = pruned_snapshot {
            let _ = app.emit("history-updated", &snapshot);
        }
    }

    let res = get_bootstrap_state(state);
    let _ = app.emit("config-updated", &res.config);
    sync_tray_styles(&app, &res.config);
    Ok(res)
}

#[tauri::command]
fn export_backup(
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
fn import_backup(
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
    state.hotkey_ctrl.set_style_keys_enabled(
        bundle.config.style_hotkeys_enabled && !bundle.config.skip_polish,
    );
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
            state.storage.save_history(&imported_history)?;
            let old_files: Vec<String> = {
                let mut history = state.history.lock().unwrap();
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
            let _ = app.emit("history-updated", &imported_history);
        }
        if let Some(imported_stats) = bundle.daily_stats {
            state.storage.save_daily_stats(&imported_stats)?;
            *state.daily_stats.lock().unwrap() = imported_stats.clone();
            let _ = app.emit("stats-updated", &imported_stats);
        }
    } else if retention_days > 0 {
        let pruned_snapshot = {
            let mut history = state.history.lock().unwrap();
            if apply_history_retention(&state.storage, &mut history, retention_days) {
                Some(history.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = pruned_snapshot {
            let _ = app.emit("history-updated", &snapshot);
        }
    }

    let res = get_bootstrap_state(state);
    let _ = app.emit("config-updated", &res.config);
    sync_tray_styles(&app, &res.config);
    Ok(res)
}

#[tauri::command]
async fn test_provider_connection(
    config: AppConfig,
    provider: Option<ProviderId>,
) -> ConnectionCheckResult {
    match pipeline::test_connection(&config, provider).await {
        Ok(message) => ConnectionCheckResult { ok: true, message },
        Err(message) => ConnectionCheckResult { ok: false, message },
    }
}

#[tauri::command]
async fn fetch_provider_models(
    config: AppConfig,
    provider: ProviderId,
    role: String,
) -> Result<Vec<String>, String> {
    pipeline::fetch_provider_models(&config, provider, &role).await
}

#[tauri::command]
fn add_dictionary_word(
    state: State<'_, Arc<SharedState>>,
    words: Vec<String>,
) -> Result<Vec<String>, String> {
    let mut dict = state.dictionary.lock().unwrap();
    for raw in words {
        let word = raw.trim().to_string();
        if !word.is_empty() && !dict.iter().any(|existing| existing == &word) {
            dict.insert(0, word);
        }
    }
    state.storage.save_dictionary(&dict)?;
    Ok(dict.clone())
}

#[tauri::command]
fn remove_dictionary_word(
    state: State<'_, Arc<SharedState>>,
    word: String,
) -> Result<Vec<String>, String> {
    let mut dict = state.dictionary.lock().unwrap();
    dict.retain(|w| w != &word);
    state.storage.save_dictionary(&dict)?;
    Ok(dict.clone())
}

#[tauri::command]
fn delete_history_item(
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<Vec<HistoryItem>, String> {
    let mut history = state.history.lock().unwrap();
    let files_to_delete: Vec<String> = history
        .iter()
        .filter(|item| item.id == id)
        .filter_map(|item| item.audio_file.clone())
        .collect();
    history.retain(|item| item.id != id);
    state.storage.save_history(&history)?;
    for f in files_to_delete {
        state.storage.delete_recording(&f);
    }
    Ok(history.clone())
}

#[tauri::command]
fn clear_history(state: State<'_, Arc<SharedState>>) -> Result<(), String> {
    let mut history = state.history.lock().unwrap();
    let files_to_delete: Vec<String> = history
        .iter()
        .filter_map(|item| item.audio_file.clone())
        .collect();
    history.clear();
    state.storage.save_history(&history)?;
    for f in files_to_delete {
        state.storage.delete_recording(&f);
    }
    Ok(())
}

#[tauri::command]
async fn repolish_history_item(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
    style: PolishStyle,
) -> Result<HistoryItem, String> {
    let (config, dictionary, target_item) = {
        let cfg = state.config.lock().unwrap().clone();
        let dict = state.dictionary.lock().unwrap().clone();
        let history = state.history.lock().unwrap();
        let item = history
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| "未找到该记录".to_string())?;
        (cfg, dict, item)
    };

    let source = if !target_item.raw_text.trim().is_empty() {
        target_item.raw_text.clone()
    } else {
        target_item.polished_text.clone()
    };

    let new_text = pipeline::repolish_text(&config, &dictionary, &source, style.clone()).await?;
    let style_name = styles::display_name(&config.styles, &style);

    let updated = {
        let mut history = state.history.lock().unwrap();
        let Some(item) = history.iter_mut().find(|i| i.id == id) else {
            return Err("未找到该记录".to_string());
        };
        if item.raw_text.trim().is_empty() {
            item.raw_text = item.polished_text.clone();
        }
        item.polished_text = new_text;
        item.style = style;
        item.style_name = Some(style_name);
        let cloned = item.clone();
        state.storage.save_history(&history)?;
        cloned
    };

    let _ = app.emit("history-updated", &*state.history.lock().unwrap());
    Ok(updated)
}

#[tauri::command]
async fn retry_history_item(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<HistoryItem, String> {
    let (item, config, dictionary) = {
        let history = state.history.lock().unwrap();
        let found = history
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| "未找到该记录".to_string())?;
        let cfg = state.config.lock().unwrap().clone();
        let dict = state.dictionary.lock().unwrap().clone();
        (found, cfg, dict)
    };

    let (retry_style, retry_app) = retry_context(&item);
    if let Some(ref audio_file) = item.audio_file {
        if let Ok(wav_bytes) = state.storage.load_recording(audio_file) {
            return process_recorded_audio(
                app,
                state.inner().clone(),
                wav_bytes,
                item.duration_ms,
                Some(id),
                false,
                retry_style,
                retry_app,
            )
            .await;
        }
    }

    // Fallback when WAV file was pruned/missing but ASR raw_text exists
    if !item.raw_text.trim().is_empty() {
        let new_text =
            pipeline::repolish_text(&config, &dictionary, &item.raw_text, retry_style)
                .await?;
        let updated = {
            let mut history = state.history.lock().unwrap();
            let Some(entry) = history.iter_mut().find(|i| i.id == id) else {
                return Err("未找到该记录".to_string());
            };
            entry.polished_text = new_text.clone();
            entry.status = RecordStatus::Success;
            entry.error_message = None;
            entry.audio_file = None;
            let cloned = entry.clone();
            state.storage.save_history(&history)?;
            cloned
        };
        record_stat_and_emit(&app, state.inner(), &updated);
        let _ = copy_text(updated.polished_text.clone());
        let _ = app.emit("history-updated", &*state.history.lock().unwrap());
        return Ok(updated);
    }

    Err("本地缓存的失败录音已不存在，无法重试".to_string())
}

#[tauri::command]
fn set_hotkey_capture_mode(state: State<'_, Arc<SharedState>>, capturing: bool) {
    log_hotkey(state.inner(), &format!("capture_mode={capturing}"));
    state.hotkey_ctrl.set_paused(capturing);
}

#[tauri::command]
fn trigger_webview_hotkey(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    action: String,
) {
    if state.hotkey_ctrl.is_paused() {
        log_hotkey(state.inner(), &format!("webview {action} ignored (paused)"));
        return;
    }
    let evt = match action.as_str() {
        "toggle" => HotkeyEvent::Toggle,
        "start" => HotkeyEvent::Start,
        "stop" => HotkeyEvent::Stop,
        "cancel" => HotkeyEvent::Cancel,
        _ => return,
    };
    if needs_claim(&evt) && !claim_trigger(state.inner(), TriggerSource::Webview) {
        log_hotkey(state.inner(), &format!("webview {action} dup"));
        return;
    }
    log_hotkey(state.inner(), &format!("webview {action}"));
    dispatch_hotkey_event(&app, state.inner(), evt);
}

fn dispatch_hotkey_event(app: &AppHandle, state: &Arc<SharedState>, evt: HotkeyEvent) {
    match evt {
        HotkeyEvent::Start => {
            if let Err(err) = begin_recording(app, state) {
                log_hotkey(state, &format!("start failed: {err}"));
            }
        }
        HotkeyEvent::Toggle => {
            if state.is_recording.load(Ordering::SeqCst) {
                let app_for_stop = app.clone();
                let st_for_stop = state.clone();
                tauri::async_runtime::spawn(async move {
                    finish_recording(app_for_stop, st_for_stop).await;
                });
            } else if state.is_processing.load(Ordering::SeqCst) {
                cancel_active_dictation(app, state);
            } else if let Err(err) = begin_recording(app, state) {
                log_hotkey(state, &format!("start failed: {err}"));
            }
        }
        HotkeyEvent::Stop => {
            let app_for_stop = app.clone();
            let st_for_stop = state.clone();
            tauri::async_runtime::spawn(async move {
                finish_recording(app_for_stop, st_for_stop).await;
            });
        }
        HotkeyEvent::Cancel => {
            cancel_active_dictation(app, state);
        }
        HotkeyEvent::SelectSlot(slot) => {
            let style = {
                let guard = state.config.lock().unwrap();
                styles::quick_slot(&guard.styles, guard.quick_count, slot)
            };
            if let Some(style) = style {
                apply_dictation_style(app, state, style);
            }
        }
        HotkeyEvent::Diag(_) => {}
    }
}

/// Opens an http(s) link in the user's default browser. The webview itself
/// ignores `target="_blank"`, so external links go through here.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("仅支持打开网页链接".to_string());
    }
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .creation_flags(0x0800_0000)
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(&url).spawn();
    result
        .map(|_| ())
        .map_err(|e| format!("无法打开浏览器: {e}"))
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("访问剪贴板失败: {e}"))?;
    cb.set_text(text).map_err(|e| format!("复制失败: {e}"))
}

#[tauri::command]
fn dismiss_overlay(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    log_hotkey(state.inner(), "ui dismiss_overlay");
    hide_overlay(&app, state.inner());
}

#[tauri::command]
fn get_overlay_state(app: AppHandle, state: State<'_, Arc<SharedState>>) -> OverlayPayload {
    let payload = state.overlay_payload.lock().unwrap().clone();
    if payload.state == OverlayState::Hidden {
        if let Some(overlay) = app.get_webview_window("overlay") {
            if overlay.is_visible().unwrap_or(false) {
                let overlay_for_main = overlay.clone();
                let state_for_main = state.inner().clone();
                let gen = state.overlay_gen.load(Ordering::SeqCst);
                let _ = overlay.run_on_main_thread(move || {
                    if state_for_main.overlay_gen.load(Ordering::SeqCst) == gen {
                        hide_overlay_window(&overlay_for_main);
                    }
                });
            }
        }
    }
    payload
}

#[tauri::command]
fn ack_overlay_state(state: State<'_, Arc<SharedState>>, gen: u64) {
    state.overlay_acked_gen.fetch_max(gen, Ordering::SeqCst);
}

#[tauri::command]
fn cancel_dictation(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    log_hotkey(state.inner(), "ui cancel");
    cancel_active_dictation(&app, state.inner());
}

#[tauri::command]
async fn retry_last_dictation(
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
        let _ = process_recorded_audio(
            app,
            state.inner().clone(),
            wav_bytes,
            duration_ms,
            existing_id,
            true,
            style,
            app_id,
        )
        .await;
    } else {
        hide_overlay(&app, state.inner());
    }
    Ok(())
}

#[tauri::command]
fn start_manual_dictation(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<(), String> {
    log_hotkey(state.inner(), "ui start");
    begin_recording(&app, state.inner())
}

#[tauri::command]
async fn stop_manual_dictation(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<(), String> {
    log_hotkey(state.inner(), "ui stop");
    finish_recording(app, state.inner().clone()).await;
    Ok(())
}

/// Appends one line per hotkey event to hotkey.log in the data folder, so a
/// hotkey that "does nothing" leaves evidence of whether it fired at all.
fn log_hotkey(state: &SharedState, what: &str) {
    use std::io::Write;
    let Some(dir) = state
        .storage
        .history_path()
        .parent()
        .map(|p| p.to_path_buf())
    else {
        return;
    };
    let path = dir.join("hotkey.log");
    if std::fs::metadata(&path)
        .map(|m| m.len() > 64 * 1024)
        .unwrap_or(false)
    {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(
            f,
            "{} {} recording={}",
            chrono::Local::now().format("%m-%d %H:%M:%S%.3f"),
            what,
            state.is_recording.load(Ordering::SeqCst)
        );
    }
}

fn cancel_pending_mic_init(state: &SharedState) -> u64 {
    let next_gen = state.recording_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(flag) = state.init_abort.lock().unwrap().take() {
        flag.store(true, Ordering::SeqCst);
    }
    next_gen
}

fn cancel_active_dictation(app: &AppHandle, state: &Arc<SharedState>) {
    state.pipeline_gen.fetch_add(1, Ordering::SeqCst);
    cancel_pending_mic_init(state);
    if state.is_recording.swap(false, Ordering::SeqCst) {
        state.hotkey_ctrl.set_listening(false);
        let _ = state.recorder.lock().unwrap().take();
        let _ = app.emit_to("main", "recording-state", false);
    }
    if let Some(handle) = state.active_pipeline.lock().unwrap().take() {
        handle.abort();
    }
    state.is_processing.store(false, Ordering::SeqCst);
    state.hotkey_ctrl.set_active(false);
    hide_overlay(app, state);
}

fn is_silent_launch<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|arg| matches!(arg.as_ref(), "--autostart" | "--silent"))
}

/// After the pointer leaves the "remember" capsule, it stays this long before hiding.
const DONE_HOVER_GRACE_MS: u64 = 1200;
/// Safety cap: a lost mouse-leave can't keep the done capsule up longer than this.
const DONE_HOVER_MAX_MS: u64 = 30_000;

/// Whether the done capsule with the "remember" offer should hide now.
/// `waited_ms` counts from when it was shown; the caller has already waited the normal delay.
fn done_hide_due(hovering: bool, ms_since_leave: u64, waited_ms: u64) -> bool {
    waited_ms >= DONE_HOVER_MAX_MS || (!hovering && ms_since_leave >= DONE_HOVER_GRACE_MS)
}

/// The overlay reports the pointer entering/leaving the done capsule.
#[tauri::command]
fn set_overlay_hover(state: State<'_, Arc<SharedState>>, hovering: bool) {
    state.overlay_hover.store(hovering, Ordering::SeqCst);
    if !hovering {
        state.overlay_hover_left_at.store(monotonic_ms(), Ordering::SeqCst);
    }
}

/// Tray menu id prefix for a style in the "润色风格" submenu.
const TRAY_STYLE_PREFIX: &str = "style:";
const TRAY_MANAGE_STYLES: &str = "styles-manage";

/// What the tray's style submenu lists: the quick-switch styles, then the
/// default style when it is not one of them. (menu id, label, checked)
fn tray_style_entries(config: &AppConfig) -> Vec<(String, String, bool)> {
    let mut ids = styles::quick(&config.styles, config.quick_count);
    if !ids.contains(&config.polish_style) {
        ids.push(config.polish_style.clone());
    }
    ids.into_iter()
        .map(|id| {
            (
                format!("{TRAY_STYLE_PREFIX}{}", id.as_str()),
                styles::display_name(&config.styles, &id),
                id == config.polish_style,
            )
        })
        .collect()
}

/// The style a tray menu id stands for, if it names one in the library.
fn tray_style_from_id(config: &AppConfig, menu_id: &str) -> Option<PolishStyle> {
    let id = menu_id.strip_prefix(TRAY_STYLE_PREFIX)?;
    styles::find(&config.styles, &PolishStyle::new(id)).map(|d| d.id.clone())
}

/// The tray's style submenu, rebuilt whenever the config changes.
struct TrayStyleMenu(Submenu<tauri::Wry>);

fn fill_tray_style_menu(app: &AppHandle, menu: &Submenu<tauri::Wry>, config: &AppConfig) -> tauri::Result<()> {
    for item in menu.items()? {
        menu.remove(&item)?;
    }
    let entries = tray_style_entries(config);
    let quick_len = styles::quick(&config.styles, config.quick_count).len();
    for (i, (id, label, checked)) in entries.into_iter().enumerate() {
        if quick_len > 0 && i == quick_len {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        menu.append(&CheckMenuItem::with_id(app, id, label, true, checked, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, TRAY_MANAGE_STYLES, "管理风格…", true, None::<&str>)?)?;
    Ok(())
}

/// Keep the tray's style list and check mark in step with the config.
fn sync_tray_styles(app: &AppHandle, config: &AppConfig) {
    if let Some(menu) = app.try_state::<TrayStyleMenu>() {
        let _ = fill_tray_style_menu(app, &menu.0, config);
    }
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Tray pick: changes the saved default style, like the settings page does.
fn set_default_style_from_tray(app: &AppHandle, style: PolishStyle) {
    let state = app.state::<Arc<SharedState>>();
    let config = {
        let mut cfg = state.config.lock().unwrap();
        cfg.polish_style = style;
        if let Err(err) = state.storage.save_config(&cfg) {
            log_hotkey(&state, &format!("tray style save failed: {err}"));
        }
        cfg.clone()
    };
    let _ = app.emit("config-updated", &config);
    sync_tray_styles(app, &config);
}

/// The config the pipeline runs with: everything as saved, except this dictation's style.
fn config_for_style(config: &AppConfig, style: PolishStyle) -> AppConfig {
    let mut out = config.clone();
    out.polish_style = style;
    out
}

/// Display name of a style.
fn style_label(style: &PolishStyle, config: &AppConfig) -> String {
    styles::display_name(&config.styles, style)
}

/// Fill the capsule's style chip; nothing when polishing is off.
fn overlay_style_fields(d: &DictationStyle, config: &AppConfig, payload: &mut OverlayPayload) {
    if config.skip_polish {
        return;
    }
    payload.style = Some(d.style.clone());
    payload.style_label = Some(style_label(&d.style, config));
    payload.style_source = d.source;
    payload.app_name = d.app.as_ref().map(|a| a.display_name.clone());
    payload.style_locked = d.locked;
}

/// Style and app to reuse when re-running a history item.
fn retry_context(item: &HistoryItem) -> (PolishStyle, Option<AppIdentity>) {
    let app = item.app_exe.as_ref().filter(|e| !e.is_empty()).map(|exe| AppIdentity {
        exe: exe.clone(),
        display_name: item
            .app_name
            .clone()
            .unwrap_or_else(|| exe.trim_end_matches(".exe").to_string()),
    });
    (item.style.clone(), app)
}

fn listening_payload(state: &SharedState) -> OverlayPayload {
    let mut payload = OverlayPayload {
        state: OverlayState::Listening,
        ..Default::default()
    };
    let config = state.config.lock().unwrap().clone();
    let dictation = state.dictation.lock().unwrap().clone();
    overlay_style_fields(&dictation, &config, &mut payload);
    attach_app_icon(state, dictation.app.as_ref(), &mut payload);
    payload
}

/// Put the app's cached icon on a payload that shows the style chip.
fn attach_app_icon(state: &SharedState, app: Option<&AppIdentity>, payload: &mut OverlayPayload) {
    if payload.app_name.is_some() {
        payload.app_icon = app.and_then(|a| state.icons.get(&a.exe));
    }
}

/// Cached icons for these exes (missing ones are left out), for settings and history.
#[tauri::command]
fn get_app_icons(state: State<'_, Arc<SharedState>>, exes: Vec<String>) -> HashMap<String, String> {
    exes.into_iter()
        .filter_map(|exe| state.icons.get(&exe).map(|url| (exe, url)))
        .collect()
}

/// Manual style change for the dictation being recorded. False once locked.
fn apply_dictation_style(app: &AppHandle, state: &Arc<SharedState>, style: PolishStyle) -> bool {
    if !state.is_recording.load(Ordering::SeqCst) {
        return false;
    }
    let changed = state.dictation.lock().unwrap().select(style.clone());
    if changed {
        log_hotkey(state, &format!("style switched to {}", style.as_str()));
        show_overlay(app, state, listening_payload(state), true);
    }
    changed
}

/// Apps NeatSay has dictated into, newest first, for the "按应用" picker.
#[tauri::command]
fn list_recent_apps(state: State<'_, Arc<SharedState>>) -> Vec<AppIdentity> {
    style_select::recent_apps(&state.history.lock().unwrap(), 20)
}

const WHEEL_STYLE_HINT_LIMIT: u8 = 3;

fn next_wheel_style_hint_count(current: u8, via_wheel: bool) -> u8 {
    if current >= WHEEL_STYLE_HINT_LIMIT {
        current
    } else if via_wheel {
        WHEEL_STYLE_HINT_LIMIT
    } else {
        current.saturating_add(1).min(WHEEL_STYLE_HINT_LIMIT)
    }
}

fn record_wheel_style_hint(app: &AppHandle, state: &SharedState, via_wheel: bool) {
    let updated = {
        let mut cfg = state.config.lock().unwrap();
        let next = next_wheel_style_hint_count(cfg.wheel_style_hint_count, via_wheel);
        if next == cfg.wheel_style_hint_count {
            return;
        }
        cfg.wheel_style_hint_count = next;
        if let Err(err) = state.storage.save_config(&cfg) {
            log_hotkey(state, &format!("wheel hint config save failed: {err}"));
            return;
        }
        cfg.clone()
    };
    let _ = app.emit("config-updated", &updated);
}

#[tauri::command]
fn select_dictation_style(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    style: PolishStyle,
    via_wheel: Option<bool>,
) -> bool {
    let changed = apply_dictation_style(&app, state.inner(), style);
    if changed {
        record_wheel_style_hint(&app, state.inner(), via_wheel.unwrap_or(false));
    }
    changed
}

/// "Always use this in <app>": save the last dictation's style as that app's rule.
#[tauri::command]
fn remember_app_style(app: AppHandle, state: State<'_, Arc<SharedState>>) -> Result<AppConfig, String> {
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
    let _ = app.emit("config-updated", &config);
    sync_tray_styles(&app, &config);
    Ok(config)
}

fn begin_recording(app: &AppHandle, state: &Arc<SharedState>) -> Result<(), String> {
    if state.is_recording.swap(true, Ordering::SeqCst) {
        // Re-surface the capsule in case an AV/OS prompt covered it or an earlier key-up was missed.
        show_overlay(
            app,
            state,
            listening_payload(state),
            true,
        );
        return Ok(());
    }

    if state.is_processing.swap(false, Ordering::SeqCst) {
        log_hotkey(state, "start interrupts in-flight transcription");
        state.pipeline_gen.fetch_add(1, Ordering::SeqCst);
        if let Some(handle) = state.active_pipeline.lock().unwrap().take() {
            handle.abort();
        }
    }

    let config = state.config.lock().unwrap().clone();
    if !config.is_active_provider_ready() {
        state.is_recording.store(false, Ordering::SeqCst);
        state.hotkey_ctrl.set_listening(false);
        state.hotkey_ctrl.set_active(false);
        let _ = app.emit_to("main", "recording-state", false);
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
        let _ = app.emit("toast-warning", "请先选择服务商并配置 API Key");
        return Err("请先配置 API Key".to_string());
    }

    let rec_gen = state.recording_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let abort_flag = Arc::new(AtomicBool::new(false));
    if let Some(prev) = state
        .init_abort
        .lock()
        .unwrap()
        .replace(abort_flag.clone())
    {
        prev.store(true, Ordering::SeqCst);
    }

    let foreground = platform::foreground_app();
    if let Some((fg_app, fg_path)) = &foreground {
        state.icons.get_or_extract(&fg_app.exe, fg_path);
    }
    *state.dictation.lock().unwrap() = DictationStyle::begin(
        &config.app_style_rules,
        foreground.map(|(fg_app, _)| fg_app),
        config.polish_style,
    );
    state.hotkey_ctrl.set_active(true);
    state.hotkey_ctrl.set_listening(true);
    let _ = app.emit_to("main", "recording-state", true);

    show_overlay(app, state, listening_payload(state), true);

    let app_async = app.clone();
    let state_async = state.clone();
    let mic = config.microphone.clone();
    tauri::async_runtime::spawn(async move {
        let app_for_level = app_async.clone();
        let state_for_level = state_async.clone();
        let abort_for_start = abort_flag.clone();
        let started = tokio::task::spawn_blocking(move || {
            AudioRecorder::start(mic, abort_for_start, move |level, duration_ms| {
                if state_for_level.recording_gen.load(Ordering::SeqCst) != rec_gen
                    || !state_for_level.is_recording.load(Ordering::SeqCst)
                {
                    return;
                }
                let _ = app_for_level.emit_to(
                    "overlay",
                    "overlay-level",
                    serde_json::json!({ "level": level, "duration_ms": duration_ms }),
                );
            })
        })
        .await;

        match started {
            Ok(Ok(recorder)) => {
                let active = {
                    let mut guard = state_async.recorder.lock().unwrap();
                    if state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                        && state_async.is_recording.load(Ordering::SeqCst)
                    {
                        *guard = Some(recorder);
                        true
                    } else {
                        drop(recorder);
                        false
                    }
                };
                if active
                    && state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                    && state_async.is_recording.load(Ordering::SeqCst)
                {
                    // Re-raise the overlay after mic initialization (e.g. once an AV/OS prompt closes).
                    show_overlay(
                        &app_async,
                        &state_async,
                        listening_payload(&state_async),
                        true,
                    );
                }
            }
            Ok(Err(err)) => {
                if state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                    && state_async.is_recording.swap(false, Ordering::SeqCst)
                {
                    state_async.hotkey_ctrl.set_listening(false);
                    log_hotkey(&state_async, &format!("start failed: {err}"));
                    state_async.hotkey_ctrl.set_active(false);
                    let _ = app_async.emit_to("main", "recording-state", false);
                    show_overlay(
                        &app_async,
                        &state_async,
                        OverlayPayload {
                            state: OverlayState::Error,
                            error: Some(err),
                            ..Default::default()
                        },
                        true,
                    );
                }
            }
            Err(_) => {
                log_hotkey(&state_async, "start failed: mic init task crashed");
                if state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                    && state_async.is_recording.swap(false, Ordering::SeqCst)
                {
                    state_async.hotkey_ctrl.set_listening(false);
                    state_async.hotkey_ctrl.set_active(false);
                    let _ = app_async.emit_to("main", "recording-state", false);
                    hide_overlay(&app_async, &state_async);
                }
            }
        }
    });

    Ok(())
}

async fn finish_recording(app: AppHandle, state: Arc<SharedState>) {
    let finish_gen = cancel_pending_mic_init(&state);
    if !state.is_recording.swap(false, Ordering::SeqCst) {
        return;
    }
    state.hotkey_ctrl.set_listening(false);
    let (locked_style, locked_app) = {
        let mut d = state.dictation.lock().unwrap();
        d.lock();
        (d.style.clone(), d.app.clone())
    };
    *state.last_dictation.lock().unwrap() = Some((locked_style.clone(), locked_app.clone()));
    let _ = app.emit_to("main", "recording-state", false);

    let recorder = state.recorder.lock().unwrap().take();
    let Some(rec) = recorder else {
        if state.recording_gen.load(Ordering::SeqCst) == finish_gen {
            state.hotkey_ctrl.set_active(false);
            hide_overlay(&app, &state);
        }
        return;
    };

    let recorded = match tokio::task::spawn_blocking(move || rec.stop()).await {
        Ok(Ok(data)) => data,
        Ok(Err(err)) => {
            if state.recording_gen.load(Ordering::SeqCst) != finish_gen {
                return;
            }
            state.hotkey_ctrl.set_active(false);
            show_overlay(
                &app,
                &state,
                OverlayPayload {
                    state: OverlayState::Error,
                    error: Some(err),
                    ..Default::default()
                },
                true,
            );
            return;
        }
        Err(_) => {
            if state.recording_gen.load(Ordering::SeqCst) != finish_gen {
                return;
            }
            state.hotkey_ctrl.set_active(false);
            hide_overlay(&app, &state);
            return;
        }
    };

    if state.recording_gen.load(Ordering::SeqCst) != finish_gen {
        return;
    }

    if recorded.duration_ms < 350 || recorded.wav_bytes.len() <= 44 {
        log_hotkey(&state, &format!("recording too short ({} ms), dropped", recorded.duration_ms));
        state.hotkey_ctrl.set_active(false);
        hide_overlay(&app, &state);
        return;
    }

    if !recorded.has_speech {
        log_hotkey(&state, &format!("no speech detected ({} ms), dropped", recorded.duration_ms));
        state.hotkey_ctrl.set_active(false);
        let gen = show_overlay(
            &app,
            &state,
            OverlayPayload {
                state: OverlayState::Silent,
                duration_ms: recorded.duration_ms,
                ..Default::default()
            },
            false,
        );
        let app_hide = app.clone();
        let state_hide = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1100)).await;
            if state_hide.overlay_gen.load(Ordering::SeqCst) == gen {
                hide_overlay(&app_hide, &state_hide);
            }
        });
        return;
    }

    *state.last_audio.lock().unwrap() = Some((recorded.wav_bytes.clone(), recorded.duration_ms));
    *state.last_failed_item_id.lock().unwrap() = None;

    let _ = process_recorded_audio(
        app,
        state,
        recorded.wav_bytes,
        recorded.duration_ms,
        None,
        true,
        locked_style,
        locked_app,
    )
    .await;
}

async fn process_recorded_audio(
    app: AppHandle,
    state: Arc<SharedState>,
    wav_bytes: Vec<u8>,
    duration_ms: u64,
    existing_item_id: Option<String>,
    auto_paste: bool,
    style: PolishStyle,
    app_id: Option<AppIdentity>,
) -> Result<HistoryItem, String> {
    let app_exe = app_id.as_ref().map(|a| a.exe.clone());
    let app_name = app_id.as_ref().map(|a| a.display_name.clone());
    // The live dictation's style state, when this run is that dictation.
    let live = {
        let d = state.dictation.lock().unwrap();
        (d.locked && d.style == style && d.app == app_id).then(|| d.clone())
    };
    let shown = live.clone().unwrap_or_else(|| DictationStyle {
        style: style.clone(),
        app: app_id.clone(),
        locked: true,
        ..Default::default()
    });
    let my_gen = state.pipeline_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(prev) = state.active_pipeline.lock().unwrap().take() {
        prev.abort();
    }
    state.is_processing.store(true, Ordering::SeqCst);

    if auto_paste {
        state.hotkey_ctrl.set_active(true);
        show_overlay(
            &app,
            &state,
            {
                let mut p = OverlayPayload {
                    state: OverlayState::Polishing,
                    duration_ms,
                    ..Default::default()
                };
                overlay_style_fields(&shown, &state.config.lock().unwrap(), &mut p);
                attach_app_icon(&state, shown.app.as_ref(), &mut p);
                p
            },
            true,
        );
    }

    let (config, dictionary) = {
        let c = config_for_style(&state.config.lock().unwrap(), style);
        let d = state.dictionary.lock().unwrap().clone();
        (c, d)
    };

    let wav_for_task = wav_bytes.clone();
    let cfg_for_task = config.clone();
    let dict_for_task = dictionary.clone();
    let task = tokio::spawn(async move {
        pipeline::dictate_streaming(&cfg_for_task, &dict_for_task, &wav_for_task, |_, _| {}).await
    });
    *state.active_pipeline.lock().unwrap() = Some(task.abort_handle());

    let join_res = task.await;
    if state.pipeline_gen.load(Ordering::SeqCst) == my_gen {
        let _ = state.active_pipeline.lock().unwrap().take();
        state.is_processing.store(false, Ordering::SeqCst);
        if auto_paste {
            state.hotkey_ctrl.set_active(false);
        }
    } else {
        // Superseded by a cancel or a new recording. Don't let the dictation
        // vanish: keep a retryable record (with its audio) in history.
        log_hotkey(&state, &format!("transcription interrupted ({duration_ms} ms audio), kept in history"));
        if existing_item_id.is_none() {
            save_interrupted_dictation(&app, &state, &config, app_id.as_ref(), &wav_bytes, duration_ms, join_res);
        }
        return Err("已取消".to_string());
    }

    let stream_res = match join_res {
        Ok(res) => res,
        Err(_) => return Err("已取消".to_string()),
    };

    match stream_res {
        Ok(result) => {
            log_hotkey(
                &state,
                &format!(
                    "transcription ok ({} ms audio, {} chars)",
                    duration_ms,
                    result.polished_text.chars().count()
                ),
            );
            *state.last_raw_text.lock().unwrap() = Some(result.raw_text.clone());
            *state.last_failed_item_id.lock().unwrap() = None;

            let updated_item = {
                let mut history = state.history.lock().unwrap();
                if let Some(ref target_id) = existing_item_id {
                    if let Some(existing) = history.iter_mut().find(|i| &i.id == target_id) {
                        if let Some(old_file) = existing.audio_file.take() {
                            state.storage.delete_recording(&old_file);
                        }
                        existing.provider = config.effective_asr_provider();
                        existing.style = config.polish_style.clone();
                        existing.style_name = Some(style_label(&config.polish_style, &config));
                        existing.app_exe = app_exe.clone();
                        existing.app_name = app_name.clone();
                        existing.raw_text = result.raw_text;
                        existing.polished_text = result.polished_text.clone();
                        existing.status = RecordStatus::Success;
                        existing.error_message = None;
                        let cloned = existing.clone();
                        let _ = state.storage.save_history(&history);
                        cloned
                    } else {
                        let new_item = HistoryItem {
                            id: Uuid::new_v4().to_string(),
                            created_at: Utc::now().to_rfc3339(),
                            duration_ms,
                            provider: config.effective_asr_provider(),
                            style: config.polish_style.clone(),
                            raw_text: result.raw_text,
                            polished_text: result.polished_text.clone(),
                            status: RecordStatus::Success,
                            audio_file: None,
                            error_message: None,
                            app_exe: app_exe.clone(),
                            app_name: app_name.clone(),
                            style_name: Some(style_label(&config.polish_style, &config)),
                        };
                        history.insert(0, new_item.clone());
                        for audio in prune_history_by_retention(
                            &mut history,
                            config.history_retention_days,
                            Utc::now(),
                        ) {
                            state.storage.delete_recording(&audio);
                        }
                        let _ = state.storage.save_history(&history);
                        new_item
                    }
                } else {
                    let new_item = HistoryItem {
                        id: Uuid::new_v4().to_string(),
                        created_at: Utc::now().to_rfc3339(),
                        duration_ms,
                        provider: config.effective_asr_provider(),
                        style: config.polish_style.clone(),
                        raw_text: result.raw_text,
                        polished_text: result.polished_text.clone(),
                        status: RecordStatus::Success,
                        audio_file: None,
                        error_message: None,
                        app_exe: app_exe.clone(),
                        app_name: app_name.clone(),
                        style_name: Some(style_label(&config.polish_style, &config)),
                    };
                    history.insert(0, new_item.clone());
                    for audio in prune_history_by_retention(
                        &mut history,
                        config.history_retention_days,
                        Utc::now(),
                    ) {
                        state.storage.delete_recording(&audio);
                    }
                    let _ = state.storage.save_history(&history);
                    new_item
                }
            };

            record_stat_and_emit(&app, &state, &updated_item);
            let _ = app.emit("history-updated", &*state.history.lock().unwrap());

            if auto_paste {
                let text_to_paste = updated_item.polished_text.clone();
                let paste_res = tokio::task::spawn_blocking(move || {
                    paste_text_preserving_clipboard(&text_to_paste)
                })
                .await;

                match &paste_res {
                    Ok(Ok(report)) => log_hotkey(&state, report),
                    Ok(Err(err)) => log_hotkey(&state, &format!("paste failed: {err}")),
                    Err(_) => log_hotkey(&state, "paste failed: task crashed"),
                }
                if let Ok(Err(err)) = paste_res {
                    show_overlay(
                        &app,
                        &state,
                        OverlayPayload {
                            state: OverlayState::Error,
                            raw_text: Some(updated_item.polished_text.clone()),
                            error: Some(format!("文字已生成但自动粘贴失败: {err}")),
                            ..Default::default()
                        },
                        true,
                    );
                    return Ok(updated_item);
                }

                let preview = updated_item.polished_text.clone();
                let offered_rule =
                    !config.skip_polish && live.as_ref().is_some_and(|d| d.offer_rule());
                let done_gen = show_overlay(
                    &app,
                    &state,
                    {
                        let mut p = OverlayPayload {
                            state: OverlayState::Done,
                            duration_ms,
                            preview: Some(preview),
                            ..Default::default()
                        };
                        overlay_style_fields(&shown, &config, &mut p);
                        attach_app_icon(&state, shown.app.as_ref(), &mut p);
                        p.offer_rule = offered_rule;
                        p
                    },
                    false,
                );

                // Leave time to click "以后在 X 里都这样" when it is offered, and
                // don't hide while the pointer rests on the capsule.
                let hide_ms = if offered_rule { 2600 } else { 780 };
                if offered_rule {
                    state.overlay_hover.store(false, Ordering::SeqCst);
                    state.overlay_hover_left_at.store(0, Ordering::SeqCst);
                }
                let app_hide = app.clone();
                let state_hide = state.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(hide_ms)).await;
                    let mut waited = hide_ms;
                    while offered_rule && state_hide.overlay_gen.load(Ordering::SeqCst) == done_gen {
                        let left_at = state_hide.overlay_hover_left_at.load(Ordering::SeqCst);
                        let since_leave = if left_at == 0 {
                            u64::MAX
                        } else {
                            monotonic_ms().saturating_sub(left_at)
                        };
                        let hovering = state_hide.overlay_hover.load(Ordering::SeqCst);
                        if done_hide_due(hovering, since_leave, waited) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        waited += 150;
                    }
                    if state_hide.overlay_gen.load(Ordering::SeqCst) == done_gen {
                        hide_overlay(&app_hide, &state_hide);
                    }
                });
            } else {
                let _ = copy_text(updated_item.polished_text.clone());
            }

            Ok(updated_item)
        }
        Err(failure) => {
            log_hotkey(
                &state,
                &format!(
                    "transcription {} ({} ms audio): {}",
                    if failure.is_silent { "silent" } else { "failed" },
                    duration_ms,
                    failure.message.chars().take(160).collect::<String>()
                ),
            );
            if failure.is_silent {
                if auto_paste {
                    let silent_gen = show_overlay(
                        &app,
                        &state,
                        OverlayPayload {
                            state: OverlayState::Silent,
                            duration_ms,
                            ..Default::default()
                        },
                        false,
                    );
                    let app_hide = app.clone();
                    let state_hide = state.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(1100)).await;
                        if state_hide.overlay_gen.load(Ordering::SeqCst) == silent_gen {
                            hide_overlay(&app_hide, &state_hide);
                        }
                    });
                }
                return Err(failure.message);
            }

            if let Some(ref raw) = failure.raw_text {
                *state.last_raw_text.lock().unwrap() = Some(raw.clone());
            }

            let item_id = existing_item_id.unwrap_or_else(|| Uuid::new_v4().to_string());
            let saved_audio = state.storage.save_recording(&item_id, &wav_bytes).ok();

            {
                let mut history = state.history.lock().unwrap();
                if let Some(existing) = history.iter_mut().find(|i| i.id == item_id) {
                    existing.status = RecordStatus::Failed;
                    existing.error_message = Some(failure.message.clone());
                    if let Some(ref raw) = failure.raw_text {
                        existing.raw_text = raw.clone();
                    }
                    if existing.audio_file.is_none() {
                        existing.audio_file = saved_audio;
                    }
                } else {
                    history.insert(
                        0,
                        HistoryItem {
                            id: item_id.clone(),
                            created_at: Utc::now().to_rfc3339(),
                            duration_ms,
                            provider: config.effective_asr_provider(),
                            style: config.polish_style.clone(),
                            raw_text: failure.raw_text.clone().unwrap_or_default(),
                            polished_text: String::new(),
                            status: RecordStatus::Failed,
                            audio_file: saved_audio,
                            error_message: Some(failure.message.clone()),
                            app_exe: app_exe.clone(),
                            app_name: app_name.clone(),
                            style_name: Some(style_label(&config.polish_style, &config)),
                        },
                    );
                }
                for audio in prune_history_by_retention(
                    &mut history,
                    config.history_retention_days,
                    Utc::now(),
                ) {
                    state.storage.delete_recording(&audio);
                }
                let _ = state.storage.save_history(&history);
                let _ = app.emit("history-updated", &*history);
            }

            *state.last_failed_item_id.lock().unwrap() = Some(item_id);

            if auto_paste {
                show_overlay(
                    &app,
                    &state,
                    OverlayPayload {
                        state: OverlayState::Error,
                        duration_ms,
                        raw_text: failure.raw_text,
                        error: Some(failure.message.clone()),
                        ..Default::default()
                    },
                    true,
                );
            }

            Err(failure.message)
        }
    }
}

/// Records a dictation whose pipeline was cancelled or superseded, without
/// touching the overlay or pasting. A finished result is kept as a success; an
/// unfinished or failed one is kept as a failure with its audio, so it can be
/// retried from history. Silent results are dropped as usual.
fn save_interrupted_dictation(
    app: &AppHandle,
    state: &Arc<SharedState>,
    config: &AppConfig,
    app_id: Option<&AppIdentity>,
    wav_bytes: &[u8],
    duration_ms: u64,
    join_res: Result<
        Result<pipeline::DictationSuccess, pipeline::PipelineFailure>,
        tokio::task::JoinError,
    >,
) {
    let id = Uuid::new_v4().to_string();
    let mut item = HistoryItem {
        id: id.clone(),
        created_at: Utc::now().to_rfc3339(),
        duration_ms,
        provider: config.effective_asr_provider(),
        style: config.polish_style.clone(),
        raw_text: String::new(),
        polished_text: String::new(),
        status: RecordStatus::Failed,
        audio_file: None,
        error_message: Some("转写被中断，可点击重试".to_string()),
        app_exe: app_id.map(|a| a.exe.clone()),
        app_name: app_id.map(|a| a.display_name.clone()),
        style_name: Some(style_label(&config.polish_style, &config)),
    };
    match join_res {
        Ok(Ok(result)) => {
            item.raw_text = result.raw_text;
            item.polished_text = result.polished_text;
            item.status = RecordStatus::Success;
            item.error_message = None;
        }
        Ok(Err(failure)) if failure.is_silent => return,
        Ok(Err(failure)) => {
            item.raw_text = failure.raw_text.unwrap_or_default();
            item.error_message = Some(failure.message);
        }
        Err(_) => {}
    }
    if item.status == RecordStatus::Failed {
        item.audio_file = state.storage.save_recording(&id, wav_bytes).ok();
    }
    {
        let mut history = state.history.lock().unwrap();
        history.insert(0, item.clone());
        for audio in
            prune_history_by_retention(&mut history, config.history_retention_days, Utc::now())
        {
            state.storage.delete_recording(&audio);
        }
        let _ = state.storage.save_history(&history);
        let _ = app.emit("history-updated", &*history);
    }
    if item.status == RecordStatus::Success {
        record_stat_and_emit(app, state, &item);
    } else {
        *state.last_failed_item_id.lock().unwrap() = Some(id);
    }
}

fn record_stat_and_emit(app: &AppHandle, state: &Arc<SharedState>, item: &HistoryItem) {
    let now = Local::now();
    let today_key = now.format("%Y-%m-%d").to_string();
    let chars = item.polished_text.chars().count() as u64;
    let snapshot = {
        let mut stats = state.daily_stats.lock().unwrap();
        record_daily_stat(&mut stats, &today_key, now.hour(), chars, item.duration_ms);
        let _ = state.storage.save_daily_stats(&stats);
        stats.clone()
    };
    let _ = app.emit("stats-updated", &snapshot);
}

fn base_overlay_width_logical(payload: &OverlayPayload) -> f64 {
    // The style chip/picker and the "remember" button need room beside the capsule.
    if payload.state == OverlayState::Error
        || payload.style.is_some()
        || payload.offer_rule
    {
        640.0
    } else {
        360.0
    }
}

/// Never shrink the OS window while transitioning between two visible states
/// (e.g. Listening -> Silent), so the capsule can animate down without clipping
/// or shifting horizontally mid-flight.
fn overlay_width_logical(prev: &OverlayPayload, next: &OverlayPayload) -> f64 {
    let target = base_overlay_width_logical(next);
    if prev.state != OverlayState::Hidden && next.state != OverlayState::Hidden {
        target.max(base_overlay_width_logical(prev))
    } else {
        target
    }
}

fn show_overlay(
    app: &AppHandle,
    state: &Arc<SharedState>,
    mut payload: OverlayPayload,
    clickable: bool,
) -> u64 {
    let gen = state.overlay_gen.fetch_add(1, Ordering::SeqCst) + 1;
    payload.gen = gen;
    let width_logical = {
        let mut guard = state.overlay_payload.lock().unwrap();
        let width = overlay_width_logical(&guard, &payload);
        *guard = payload.clone();
        width
    };
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.emit("overlay-state", &payload);
        let overlay_for_main = overlay.clone();
        let state_for_main = state.clone();
        let payload_for_main = payload.clone();
        let _ = overlay.run_on_main_thread(move || {
            if state_for_main.overlay_gen.load(Ordering::SeqCst) == gen {
                apply_overlay_style_and_position(&overlay_for_main, width_logical, clickable);
                let _ = overlay_for_main.emit("overlay-state", &payload_for_main);
            }
        });

        // Watchdog: verify the overlay WebView2 rendered this state; recover or clear ghost HWND.
        if payload.state != OverlayState::Hidden {
            let app_watch = app.clone();
            let state_watch = state.clone();
            let overlay_watch = overlay.clone();
            let payload_watch = payload;
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                if state_watch.overlay_gen.load(Ordering::SeqCst) != gen
                    || state_watch.overlay_acked_gen.load(Ordering::SeqCst) >= gen
                {
                    return;
                }
                let _ = overlay_watch.emit("overlay-state", &payload_watch);
                let ov_main = overlay_watch.clone();
                let st_main = state_watch.clone();
                let pl_main = payload_watch.clone();
                let _ = overlay_watch.run_on_main_thread(move || {
                    if st_main.overlay_gen.load(Ordering::SeqCst) == gen {
                        apply_overlay_style_and_position(&ov_main, width_logical, clickable);
                        let _ = ov_main.emit("overlay-state", &pl_main);
                    }
                });

                tokio::time::sleep(Duration::from_millis(800)).await;
                if state_watch.overlay_gen.load(Ordering::SeqCst) != gen
                    || state_watch.overlay_acked_gen.load(Ordering::SeqCst) >= gen
                {
                    return;
                }
                let _ = overlay_watch.eval("window.location.reload()");

                tokio::time::sleep(Duration::from_millis(1400)).await;
                if state_watch.overlay_gen.load(Ordering::SeqCst) != gen
                    || state_watch.overlay_acked_gen.load(Ordering::SeqCst) >= gen
                {
                    return;
                }
                let ov_hide = overlay_watch.clone();
                let st_hide = state_watch.clone();
                let _ = overlay_watch.run_on_main_thread(move || {
                    if st_hide.overlay_gen.load(Ordering::SeqCst) == gen {
                        hide_overlay_window(&ov_hide);
                    }
                });
                if state_watch.is_recording.load(Ordering::SeqCst) {
                    let _ = app_watch.emit_to(
                        "main",
                        "toast-warning",
                        "悬浮胶囊未能显示，麦克风仍在录制中",
                    );
                }
            });
        }
    }
    gen
}

fn hide_overlay(app: &AppHandle, state: &Arc<SharedState>) {
    let gen = state.overlay_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let hidden = OverlayPayload::default();
    *state.overlay_payload.lock().unwrap() = hidden.clone();
    let Some(overlay) = app.get_webview_window("overlay") else {
        return;
    };
    let _ = overlay.emit("overlay-state", hidden);
    // Let the capsule play its exit animation before the window itself disappears.
    // If a new overlay state arrives in the meantime, keep the window visible.
    let state = state.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(OVERLAY_EXIT_MS)).await;
        if state.overlay_gen.load(Ordering::SeqCst) == gen {
            let overlay_for_main = overlay.clone();
            let state_for_main = state.clone();
            let _ = overlay.run_on_main_thread(move || {
                if state_for_main.overlay_gen.load(Ordering::SeqCst) == gen {
                    hide_overlay_window(&overlay_for_main);
                }
            });
        }
    });
}

const OVERLAY_EXIT_MS: u64 = 260;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--uninstall") {
        uninstaller::run_uninstaller();
        return;
    }

    // Relaunched by a self-update: let the old process exit (and release the
    // single-instance lock) before starting.
    if let Some(pid) = updater::apply::parse_wait_pid(std::env::args()) {
        platform::wait_for_pid_exit(pid, 10_000);
    }

    tauri::Builder::default()
        // Must be registered first: a second launch just surfaces the running window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_silent_launch(args.iter()) {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        }))
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("无法获取应用数据目录: {e}"))?;
            let storage = Storage::new(data_dir)?;
            #[allow(unused_mut)]
            let mut config = storage.load_config();
            #[cfg(not(debug_assertions))]
            {
                let reg_autostart = platform::is_autostart_enabled();
                if config.autostart != reg_autostart {
                    config.autostart = reg_autostart;
                    if storage.config_path().exists() {
                        let _ = storage.save_config(&config);
                    }
                }
                if config.autostart {
                    let _ = set_autostart(true);
                }
            }
            let (whats_new_from, record_version) =
                updater::whats_new_from(&config.last_seen_version, updater::runtime::CURRENT_VERSION);
            if record_version {
                config.last_seen_version = updater::runtime::CURRENT_VERSION.to_string();
                if storage.config_path().exists() {
                    let _ = storage.save_config(&config);
                }
            }
            let updates_dir = app
                .path()
                .app_local_data_dir()
                .map_err(|e| format!("无法获取本地数据目录: {e}"))?
                .join("updates");
            let updater_state = updater::runtime::UpdaterState::new(updates_dir, whats_new_from);
            updater_state.load_cache();
            app.manage(updater_state);
            let mut history = storage.load_history();
            let dictionary = storage.load_dictionary();
            let mut daily_stats = storage.load_daily_stats();
            if daily_stats.is_empty() && !history.is_empty() {
                daily_stats = backfill_stats_from_history(&history);
                let _ = storage.save_daily_stats(&daily_stats);
            } else if backfill_hours_from_history(&mut daily_stats, &history) {
                let _ = storage.save_daily_stats(&daily_stats);
            }
            apply_history_retention(&storage, &mut history, config.history_retention_days);

            let icons_dir = storage
                .history_path()
                .parent()
                .map(|d| d.join("icons"))
                .unwrap_or_else(|| std::env::temp_dir().join("neatsay-icons"));
            let (hotkey_ctrl, hotkey_rx) =
                start_hotkey_listener(config.hotkey.clone(), config.trigger_mode)?;
            hotkey_ctrl.set_style_keys_enabled(config.style_hotkeys_enabled && !config.skip_polish);

            let shared = Arc::new(SharedState {
                storage,
                config: std::sync::Mutex::new(config),
                history: std::sync::Mutex::new(history),
                dictionary: std::sync::Mutex::new(dictionary),
                daily_stats: std::sync::Mutex::new(daily_stats),
                recorder: std::sync::Mutex::new(None),
                last_audio: std::sync::Mutex::new(None),
                last_raw_text: std::sync::Mutex::new(None),
                last_failed_item_id: std::sync::Mutex::new(None),
                hotkey_ctrl,
                is_recording: AtomicBool::new(false),
                is_processing: AtomicBool::new(false),
                recording_gen: AtomicU64::new(0),
                init_abort: std::sync::Mutex::new(None),
                pipeline_gen: AtomicU64::new(0),
                active_pipeline: std::sync::Mutex::new(None),
                overlay_gen: AtomicU64::new(0),
                overlay_acked_gen: AtomicU64::new(0),
                overlay_payload: std::sync::Mutex::new(OverlayPayload::default()),
                last_trigger: std::sync::Mutex::new((0, TriggerSource::Hook)),
                dictation: std::sync::Mutex::new(DictationStyle::default()),
                last_dictation: std::sync::Mutex::new(None),
                overlay_hover: AtomicBool::new(false),
                overlay_hover_left_at: AtomicU64::new(0),
                icons: app_icons::IconCache::new(icons_dir),
            });

            app.manage(shared.clone());
            updater::runtime::spawn_update_loop(app.handle().clone());

            // Tray setup
            let open_item = MenuItem::with_id(app, "open", "打开 NeatSay", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出 NeatSay", true, None::<&str>)?;
            let tray_config = shared.config.lock().unwrap().clone();
            let style_menu = Submenu::with_items(app, "润色风格", true, &[])?;
            fill_tray_style_menu(app.handle(), &style_menu, &tray_config)?;
            app.manage(TrayStyleMenu(style_menu.clone()));
            let sep = PredefinedMenuItem::separator(app)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &style_menu, &sep, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("NeatSay — AI 语音输入")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main_window(app),
                    "quit" => {
                        app.exit(0);
                    }
                    TRAY_MANAGE_STYLES => {
                        show_main_window(app);
                        let _ = app.emit("navigate", "styles");
                    }
                    other => {
                        let config = app.state::<Arc<SharedState>>().config.lock().unwrap().clone();
                        if let Some(style) = tray_style_from_id(&config, other) {
                            set_default_style_from_tray(app, style);
                        }
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            // Main window close -> hide to tray; keep hidden when launched silently at boot.
            if let Some(main_win) = app.get_webview_window("main") {
                #[cfg(windows)]
                install_ops::disable_default_context_menu(&main_win);
                let win_clone = main_win.clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
                if !is_silent_launch(std::env::args()) {
                    let _ = main_win.show();
                    let _ = main_win.set_focus();
                }
            }

            // Overlay window: keep unfocusable, clickable, and prevent accidental close.
            if let Some(overlay_win) = app.get_webview_window("overlay") {
                #[cfg(windows)]
                install_ops::disable_default_context_menu(&overlay_win);
                let _ = overlay_win.set_focusable(false);
                let _ = overlay_win.set_ignore_cursor_events(false);
                let win_clone = overlay_win.clone();
                overlay_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
                hide_overlay_window(&overlay_win);
            }

            // Topmost keepalive while actively recording or polishing so taskbar clicks or
            // OS/antivirus toasts never bury the live capsule.
            let app_keepalive = app.handle().clone();
            let state_keepalive = shared.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    let active_overlay = (state_keepalive.is_recording.load(Ordering::SeqCst)
                        || state_keepalive.is_processing.load(Ordering::SeqCst))
                        && matches!(
                            state_keepalive.overlay_payload.lock().unwrap().state,
                            OverlayState::Listening | OverlayState::Polishing
                        );
                    if active_overlay {
                        if let Some(overlay) = app_keepalive.get_webview_window("overlay") {
                            let ov_main = overlay.clone();
                            let st_main = state_keepalive.clone();
                            let _ = overlay.run_on_main_thread(move || {
                                if matches!(
                                    st_main.overlay_payload.lock().unwrap().state,
                                    OverlayState::Listening | OverlayState::Polishing
                                ) {
                                    ensure_overlay_topmost(&ov_main);
                                }
                            });
                        }
                    }
                }
            });

            // Spawn hotkey event loop
            let app_handle = app.handle().clone();
            let state_clone = shared.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let evt = {
                        let rx = &hotkey_rx;
                        rx.try_recv()
                    };
                    match evt {
                        Ok(HotkeyEvent::Diag(msg)) => {
                            log_hotkey(&state_clone, &format!("diag: {msg}"));
                        }
                        Ok(e) => {
                            if needs_claim(&e)
                                && !claim_trigger(&state_clone, TriggerSource::Hook)
                            {
                                log_hotkey(&state_clone, &format!("{:?} dup", e));
                                continue;
                            }
                            log_hotkey(&state_clone, &format!("{:?}", e));
                            dispatch_hotkey_event(&app_handle, &state_clone, e);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            tokio::time::sleep(Duration::from_millis(12)).await;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            });

            // Started fine: drop what the previous version left behind.
            updater::apply::cleanup_on_start(app.handle());
            updater::apply::spawn_apply_loop(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            list_microphones,
            save_config,
            test_provider_connection,
            fetch_provider_models,
            add_dictionary_word,
            remove_dictionary_word,
            delete_history_item,
            clear_history,
            repolish_history_item,
            retry_history_item,
            set_hotkey_capture_mode,
            trigger_webview_hotkey,
            copy_text,
            dismiss_overlay,
            get_overlay_state,
            ack_overlay_state,
            cancel_dictation,
            open_url,
            retry_last_dictation,
            select_dictation_style,
            list_recent_apps,
            set_overlay_hover,
            get_app_icons,
            remember_app_style,
            start_manual_dictation,
            stop_manual_dictation,
            export_backup,
            import_backup,
            updater::runtime::get_update_status,
            updater::runtime::check_for_updates,
            updater::runtime::get_release_notes,
            updater::runtime::ack_whats_new,
            updater::apply::install_update_now,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NeatSay");
}

#[cfg(windows)]
mod uninstaller {
    use crate::install_ops;
    use serde::Serialize;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};

    struct PendingSelfDelete {
        inst_dir: PathBuf,
        delete_local_data: bool,
    }

    struct UninstallerState {
        install_dir: PathBuf,
        pending: Mutex<Option<PendingSelfDelete>>,
    }

    #[derive(Serialize)]
    struct SetupStateDto {
        mode: &'static str,
        version: &'static str,
        default_dir: String,
        existing_install: Option<install_ops::ExistingInstall>,
        payload_size_bytes: u64,
    }

    #[derive(Clone, Serialize)]
    struct SetupDonePayload {
        ok: bool,
        error: Option<String>,
    }

    #[tauri::command]
    fn get_setup_state(state: State<'_, UninstallerState>) -> SetupStateDto {
        let dir = state.install_dir.to_string_lossy().into_owned();
        SetupStateDto {
            mode: "uninstall",
            version: env!("CARGO_PKG_VERSION"),
            default_dir: dir.clone(),
            existing_install: Some(install_ops::ExistingInstall {
                install_dir: dir,
                version: env!("CARGO_PKG_VERSION").to_string(),
            }),
            payload_size_bytes: 0,
        }
    }

    #[tauri::command]
    fn show_setup_window(window: tauri::WebviewWindow) {
        install_ops::apply_window_chrome(&window, true);
        let _ = window.show();
        let _ = window.set_focus();
    }

    #[tauri::command]
    fn minimize_setup_window(window: tauri::WebviewWindow) {
        let _ = window.minimize();
    }

    #[tauri::command]
    fn close_setup_window(app: AppHandle) {
        app.exit(0);
    }

    #[tauri::command]
    fn start_uninstall(
        app: AppHandle,
        state: State<'_, UninstallerState>,
        install_dir: String,
        delete_data: bool,
    ) {
        let dir = PathBuf::from(install_dir.trim());
        let target_dir = if dir.as_os_str().is_empty() {
            state.install_dir.clone()
        } else {
            dir
        };
        let app_handle = app.clone();
        std::thread::spawn(move || {
            let res = install_ops::perform_uninstall(
                &target_dir,
                delete_data,
                true,
                |percent, stage, detail| {
                    let _ = app_handle.emit(
                        "setup-progress",
                        install_ops::SetupProgress {
                            percent,
                            stage: stage.to_string(),
                            detail: detail.to_string(),
                        },
                    );
                },
            );
            match res {
                Ok(()) => {
                    let st = app_handle.state::<UninstallerState>();
                    *st.pending.lock().unwrap() = Some(PendingSelfDelete {
                        inst_dir: target_dir,
                        delete_local_data: delete_data,
                    });
                    let _ = app_handle.emit(
                        "setup-done",
                        SetupDonePayload {
                            ok: true,
                            error: None,
                        },
                    );
                }
                Err(err) => {
                    let _ = app_handle.emit(
                        "setup-done",
                        SetupDonePayload {
                            ok: false,
                            error: Some(err),
                        },
                    );
                }
            }
        });
    }

    pub fn run_uninstaller() {
        let install_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(install_ops::default_install_dir);

        let mut ctx = tauri::generate_context!();
        ctx.config_mut().app.windows.clear();

        let app = tauri::Builder::default()
            .manage(UninstallerState {
                install_dir,
                pending: Mutex::new(None),
            })
            .setup(|app| {
                let win = WebviewWindowBuilder::new(
                    app,
                    "uninstaller",
                    WebviewUrl::App("installer.html?mode=uninstall".into()),
                )
                .title("卸载 NeatSay")
                .inner_size(480.0, 324.0)
                .resizable(false)
                .decorations(false)
                .center()
                .visible(false)
                .build()?;

                install_ops::apply_window_chrome(&win, true);
                Ok(())
            })
            .invoke_handler(tauri::generate_handler![
                get_setup_state,
                show_setup_window,
                minimize_setup_window,
                close_setup_window,
                start_uninstall,
            ])
            .build(ctx)
            .expect("failed to build NeatSay uninstaller");

        app.run(|app_handle, event| {
            if let RunEvent::Exit = event {
                let pending = {
                    let st = app_handle.state::<UninstallerState>();
                    let val = st.pending.lock().unwrap().take();
                    val
                };
                if let Some(pending) = pending {
                    install_ops::schedule_self_delete(&pending.inst_dir, pending.delete_local_data);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::is_silent_launch;
    use super::{config_for_style, overlay_style_fields, retry_context, style_label, tray_style_entries, tray_style_from_id};

    #[test]
    fn done_offer_stays_while_hovered() {
        use super::{done_hide_due, DONE_HOVER_GRACE_MS, DONE_HOVER_MAX_MS};
        // Pointer on the capsule: never hide (until the safety cap).
        assert!(!done_hide_due(true, u64::MAX, 5_000));
        // Pointer just left: wait out the grace period first.
        assert!(!done_hide_due(false, DONE_HOVER_GRACE_MS - 1, 5_000));
        assert!(done_hide_due(false, DONE_HOVER_GRACE_MS, 5_000));
        // Never hovered: hide as soon as the normal delay is over.
        assert!(done_hide_due(false, u64::MAX, 2_600));
        // A lost mouse-leave can't keep the capsule up forever.
        assert!(done_hide_due(true, 0, DONE_HOVER_MAX_MS));
    }

    fn user(id: &str, name: &str) -> crate::models::StyleDef {
        crate::models::StyleDef { id: PolishStyle::new(id), name: name.into(), prompt: String::new() }
    }

    #[test]
    fn tray_lists_quick_styles_then_an_outside_default() {
        let mut cfg = AppConfig::default();
        cfg.styles.insert(0, user("u-1", "邮件"));
        cfg.styles.push(user("u-2", "代码"));
        cfg.polish_style = PolishStyle::Natural;
        let entries = tray_style_entries(&cfg);
        let labels: Vec<&str> = entries.iter().map(|(_, l, _)| l.as_str()).collect();
        assert_eq!(labels, vec!["邮件", "轻度清理", "自然书面", "精炼要点"]);
        assert_eq!(entries.iter().filter(|(_, _, c)| *c).count(), 1);
        assert!(entries[2].2, "the default is checked");

        cfg.polish_style = PolishStyle::new("u-2");
        let entries = tray_style_entries(&cfg);
        assert_eq!(entries.len(), 5, "default outside the quick four is added");
        assert_eq!(entries[4].1, "代码");
        assert!(entries[4].2);

        cfg.quick_count = 2;
        let entries = tray_style_entries(&cfg);
        let labels: Vec<&str> = entries.iter().map(|(_, l, _)| l.as_str()).collect();
        assert_eq!(labels, vec!["邮件", "轻度清理", "代码"]);
    }

    #[test]
    fn tray_ids_map_back_to_styles() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件"));
        for (id, _, _) in tray_style_entries(&cfg) {
            assert!(tray_style_from_id(&cfg, &id).is_some(), "{id}");
        }
        assert_eq!(tray_style_from_id(&cfg, "style:u-1"), Some(PolishStyle::new("u-1")));
        assert_eq!(tray_style_from_id(&cfg, "style:u-gone"), None);
        assert_eq!(tray_style_from_id(&cfg, "open"), None);
    }

    use crate::models::{
        AppConfig, HistoryItem, OverlayPayload, PolishStyle, ProviderId, RecordStatus,
    };
    use crate::style_select::{AppIdentity, DictationStyle};

    #[test]
    fn config_for_style_overrides_only_style() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件"));
        cfg.skip_polish = true;
        let out = config_for_style(&cfg, PolishStyle::Concise);
        assert_eq!(out.polish_style, PolishStyle::Concise);
        assert_eq!(out.styles, cfg.styles);
        assert!(out.skip_polish);
    }

    #[test]
    fn style_label_uses_the_library_name() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件"));
        assert_eq!(style_label(&PolishStyle::new("u-1"), &cfg), "邮件");
        assert_eq!(style_label(&PolishStyle::Concise, &cfg), "精炼要点");
    }

    #[test]
    fn overlay_fields_hidden_when_skip_polish() {
        let mut cfg = AppConfig::default();
        cfg.skip_polish = true;
        let d = DictationStyle::begin(&[], None, PolishStyle::Natural);
        let mut p = OverlayPayload::default();
        overlay_style_fields(&d, &cfg, &mut p);
        assert_eq!(p.style, None);

        cfg.skip_polish = false;
        let app = AppIdentity { exe: "wechat.exe".into(), display_name: "微信".into() };
        let d = DictationStyle::begin(&[], Some(app), PolishStyle::Light);
        overlay_style_fields(&d, &cfg, &mut p);
        assert_eq!(p.style, Some(PolishStyle::Light));
        assert_eq!(p.style_label.as_deref(), Some("轻度清理"));
        assert_eq!(p.app_name.as_deref(), Some("微信"));
    }

    #[test]
    fn retry_style_uses_item_style() {
        let item = HistoryItem {
            id: "1".into(),
            created_at: String::new(),
            duration_ms: 1,
            provider: ProviderId::Gemini,
            style: PolishStyle::Light,
            raw_text: String::new(),
            polished_text: String::new(),
            status: RecordStatus::Failed,
            audio_file: None,
            error_message: None,
            app_exe: Some("wechat.exe".into()),
            app_name: Some("微信".into()),
            style_name: None,
        };
        let (style, app) = retry_context(&item);
        assert_eq!(style, PolishStyle::Light);
        assert_eq!(
            app,
            Some(AppIdentity { exe: "wechat.exe".into(), display_name: "微信".into() })
        );
    }

    #[test]
    fn silent_launch_detects_autostart_and_silent_flags() {
        assert!(is_silent_launch(["neatsay.exe", "--autostart"]));
        assert!(is_silent_launch(["neatsay.exe", "--silent"]));
        assert!(!is_silent_launch(["neatsay.exe"]));
        assert!(!is_silent_launch(["neatsay.exe", "--other"]));
    }

    #[test]
    fn wheel_hint_count_increments_on_click_and_retires_on_wheel() {
        use super::{next_wheel_style_hint_count, WHEEL_STYLE_HINT_LIMIT};

        assert_eq!(next_wheel_style_hint_count(0, false), 1);
        assert_eq!(next_wheel_style_hint_count(2, false), 3);
        assert_eq!(next_wheel_style_hint_count(3, false), 3);
        assert_eq!(next_wheel_style_hint_count(0, true), WHEEL_STYLE_HINT_LIMIT);
        assert_eq!(next_wheel_style_hint_count(WHEEL_STYLE_HINT_LIMIT, true), WHEEL_STYLE_HINT_LIMIT);
    }

    #[test]
    fn overlay_width_does_not_shrink_mid_transition() {
        use super::overlay_width_logical;
        use crate::models::OverlayState;

        let hidden = OverlayPayload::default();
        let listening_styled = OverlayPayload {
            state: OverlayState::Listening,
            style: Some(PolishStyle::Natural),
            ..Default::default()
        };
        let listening_plain = OverlayPayload {
            state: OverlayState::Listening,
            ..Default::default()
        };
        let silent = OverlayPayload {
            state: OverlayState::Silent,
            ..Default::default()
        };

        assert_eq!(overlay_width_logical(&hidden, &silent), 360.0);
        assert_eq!(overlay_width_logical(&listening_plain, &silent), 360.0);
        assert_eq!(overlay_width_logical(&listening_styled, &silent), 640.0);
    }
}
