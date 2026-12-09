//! Hotkey commands from the webview.

use crate::hotkey::{dispatch_hotkey_event, log_hotkey};
use crate::platform::{HotkeyControl, HotkeyEvent};
use crate::state::{claim_trigger, needs_claim, SharedState, TriggerSource};
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn set_hotkey_capture_mode(state: State<'_, Arc<SharedState>>, capturing: bool) {
    log_hotkey(state.inner(), &format!("capture_mode={capturing}"));
    state.hotkey_ctrl.set_paused(capturing);
}

#[tauri::command]
pub fn trigger_webview_hotkey(app: AppHandle, state: State<'_, Arc<SharedState>>, action: String) {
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
