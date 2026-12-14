//! Hotkey commands from the webview.

use crate::hotkey::{dispatch_hotkey_event, log_hotkey};
use crate::platform::{HotkeyControl, HotkeyEvent};
use crate::state::{claim_trigger, trigger_kind, SharedState, TriggerSource};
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
        // A right-Shift tap while recording, heard by the window (the hook can't see
        // keys while a NeatSay window is in front). The window can't tell left from
        // right Shift, so its press arms here from the key's physical state and its
        // release flips only if it armed.
        "flip-arm" => {
            let armed = crate::state::window_flip_arms(
                crate::platform::right_shift_down(),
                state.is_recording.load(std::sync::atomic::Ordering::SeqCst),
            );
            state.window_flip_armed.store(armed, std::sync::atomic::Ordering::SeqCst);
            log_hotkey(state.inner(), &format!("webview flip-arm armed={armed}"));
            return;
        }
        "flip" => {
            if !state.window_flip_armed.swap(false, std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            HotkeyEvent::FlipMode
        }
        _ => return,
    };
    if let Some(kind) = trigger_kind(&evt) {
        if !claim_trigger(state.inner(), TriggerSource::Webview, kind) {
            log_hotkey(state.inner(), &format!("webview {action} dup"));
            return;
        }
    }
    log_hotkey(state.inner(), &format!("webview {action}"));
    dispatch_hotkey_event(&app, state.inner(), evt);
}
