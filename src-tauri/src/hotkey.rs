//! Turning hotkey events into dictation actions.

use crate::dictation::style::apply_dictation_style;
use crate::dictation::{begin_recording, cancel_active_dictation, finish_recording};
use crate::platform::HotkeyEvent;
use crate::state::SharedState;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::AppHandle;

use crate::styles;

pub(crate) fn dispatch_hotkey_event(app: &AppHandle, state: &Arc<SharedState>, evt: HotkeyEvent) {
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
            if !crate::dictation::agent::on_escape(app, state) {
                cancel_active_dictation(app, state);
            }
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
        // Re-routing the press comes with the flip handling in dictation::agent.
        HotkeyEvent::FlipMode => {}
        HotkeyEvent::Diag(_) => {}
    }
}

/// Appends one line per hotkey event to hotkey.log in the data folder, so a
/// hotkey that "does nothing" leaves evidence of whether it fired at all.
pub(crate) fn log_hotkey(state: &SharedState, what: &str) {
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
