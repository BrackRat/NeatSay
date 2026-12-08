#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{
    apply_overlay_style_and_position, ensure_overlay_topmost, hide_overlay_window,
    extract_exe_icon_png, foreground_app, paste_text_preserving_clipboard, set_autostart,
    start_hotkey_listener, system_idle_ms, wait_for_pid_exit, HotkeyController,
};
#[cfg(all(windows, not(debug_assertions)))]
pub use windows::is_autostart_enabled;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    Start,
    Stop,
    /// Toggle mode: start if idle, stop if recording. The app decides, because
    /// only it knows whether a recording is really running.
    Toggle,
    /// Escape pressed while recording or polishing: abort the active dictation.
    Cancel,
    /// Key 1-4 pressed while listening: use this style for the current dictation.
    /// Key 1-4 while listening: pick quick-switch slot 0-3.
    SelectSlot(usize),
    /// Diagnostic line emitted by the hook thread for hotkey.log.
    Diag(String),
}

#[cfg(not(windows))]
mod stub {
    use super::HotkeyEvent;
    use crate::models::{HotkeyBinding, TriggerMode};
    use std::sync::mpsc;

    pub struct HotkeyController;

    impl HotkeyController {
        pub fn update_binding(&self, _binding: HotkeyBinding, _mode: TriggerMode) {}
        pub fn set_paused(&self, _paused: bool) {}
        pub fn is_paused(&self) -> bool {
            false
        }
        pub fn set_active(&self, _active: bool) {}
        pub fn set_style_keys_enabled(&self, _enabled: bool) {}
        pub fn set_listening(&self, _listening: bool) {}
    }

    pub fn start_hotkey_listener(
        _binding: HotkeyBinding,
        _mode: TriggerMode,
    ) -> Result<(HotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
        let (_tx, rx) = mpsc::channel();
        Ok((HotkeyController, rx))
    }

    pub fn apply_overlay_style_and_position(
        _window: &tauri::WebviewWindow,
        _width_logical: f64,
        _clickable: bool,
    ) {
    }

    pub fn ensure_overlay_topmost(_window: &tauri::WebviewWindow) {}

    pub fn foreground_app() -> Option<(crate::style_select::AppIdentity, String)> {
        None
    }

    pub fn extract_exe_icon_png(_path: &str) -> Option<Vec<u8>> {
        None
    }

    pub fn hide_overlay_window(window: &tauri::WebviewWindow) {
        let _ = window.hide();
    }

    pub fn paste_text_preserving_clipboard(_text: &str) -> Result<String, String> {
        Err("当前仅在 Windows 平台支持自动粘贴".to_string())
    }

    pub fn is_autostart_enabled() -> bool {
        false
    }

    pub fn set_autostart(_enabled: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn system_idle_ms() -> u64 {
        0
    }

    pub fn wait_for_pid_exit(_pid: u32, _timeout_ms: u32) {}
}

#[cfg(not(windows))]
pub use stub::{
    apply_overlay_style_and_position, ensure_overlay_topmost, hide_overlay_window,
    extract_exe_icon_png, foreground_app, paste_text_preserving_clipboard, set_autostart,
    start_hotkey_listener, system_idle_ms, wait_for_pid_exit, HotkeyController,
};
#[cfg(all(not(windows), not(debug_assertions)))]
pub use stub::is_autostart_enabled;
