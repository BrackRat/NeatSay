//! macOS implementation: not written yet. Deliberately compiled on every OS
//! (no `cfg`, no Mac-only crates) so it keeps up with the traits.
//!
//! Rule for every stub: never pretend to succeed. `Result` → `Err(UNSUPPORTED)`,
//! `Option` → `None`, side effects → do nothing. A Mac build that silently
//! "saved" secrets in plain text or "pasted" nothing would be worse than one
//! that says it can't.

use super::{
    Autostart, Foreground, HotkeyControl, HotkeyEvent, Hotkeys, Secrets, SelectedText, Selection,
    SelectionTarget, SelfUpdate, System, TextInput, Windowing, UNSUPPORTED,
};
use crate::models::{HotkeyBinding, TriggerMode};
use crate::style_select::AppIdentity;
use std::path::Path;
use std::sync::mpsc;
use tauri::WebviewWindow;

pub struct MacOs;

pub struct MacHotkeyController;

impl HotkeyControl for MacHotkeyController {
    fn update_binding(&self, _binding: HotkeyBinding, _mode: TriggerMode) {}
    fn set_paused(&self, _paused: bool) {}
    fn is_paused(&self) -> bool {
        false
    }
    fn set_active(&self, _active: bool) {}
    fn set_style_keys_enabled(&self, _enabled: bool) {}
    fn set_listening(&self, _listening: bool) {}
    fn set_flip_enabled(&self, _enabled: bool) {}
}

impl Hotkeys for MacOs {
    type Controller = MacHotkeyController;

    /// No global hotkey yet: a channel that never delivers an event.
    fn start_listener(
        _binding: HotkeyBinding,
        _mode: TriggerMode,
    ) -> Result<(MacHotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
        let (_tx, rx) = mpsc::channel();
        Ok((MacHotkeyController, rx))
    }
}

impl TextInput for MacOs {
    fn paste_text_preserving_clipboard(_text: &str) -> Result<String, String> {
        Err(UNSUPPORTED.to_string())
    }
    fn right_shift_down() -> bool {
        false
    }
}

// No selection is ever read: every dictation stays plain dictation.
impl SelectedText for MacOs {
    fn read_selection() -> Option<Selection> {
        None
    }

    fn selection_still_there(_target: &SelectionTarget, _text: &str) -> bool {
        false
    }
}

impl Foreground for MacOs {
    fn foreground_app() -> Option<(AppIdentity, String)> {
        None
    }

    fn app_icon_png(_path: &str) -> Option<Vec<u8>> {
        None
    }
}

impl Windowing for MacOs {
    fn prepare_webview_window(_window: &WebviewWindow) {}

    fn apply_overlay_style_and_position(_window: &WebviewWindow, _width_logical: f64, _height_logical: f64, _clickable: bool) {}

    fn ensure_overlay_topmost(_window: &WebviewWindow) {}

    fn hide_overlay_window(window: &WebviewWindow) {
        let _ = window.hide();
    }

    fn set_overlay_region(_window: &WebviewWindow, _region: Option<(i32, i32, i32, i32)>) {}

    fn sync_overlay_capture_affinity(_window: &WebviewWindow) {}
}

impl Autostart for MacOs {
    fn is_enabled() -> bool {
        false
    }

    /// Disabling is true as stated (it is never on); enabling is not available.
    fn set_enabled(enabled: bool) -> Result<(), String> {
        if enabled {
            Err(UNSUPPORTED.to_string())
        } else {
            Ok(())
        }
    }
}

impl Secrets for MacOs {
    fn protect(_plain: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, String> {
        Err(UNSUPPORTED.to_string())
    }

    fn unprotect(_cipher: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, String> {
        Err(UNSUPPORTED.to_string())
    }
}

impl System for MacOs {
    /// 0 keeps the self-updater from ever deciding the user is away.
    fn system_idle_ms() -> u64 {
        0
    }

    fn wait_for_pid_exit(_pid: u32, _timeout_ms: u32) {}

    /// Real implementation: `open` ships with every macOS.
    fn open_url(url: &str) -> Result<(), String> {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开浏览器: {e}"))
    }

    fn reveal_path(_path: &Path) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }
}

impl SelfUpdate for MacOs {
    fn swap_in(_current_exe: &Path, _new_exe: &Path) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    fn undo_swap(_current_exe: &Path) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    fn discard_backup(_current_exe: &Path) {}

    fn record_installed_version(_version: &str, _current_exe: &Path) {}
}

// Agents are not started on macOS yet: nothing is found, nothing is spawned.
impl super::AgentHost for MacOs {
    fn fresh_path() -> std::ffi::OsString {
        std::env::var_os("PATH").unwrap_or_default()
    }

    fn extra_bin_dirs() -> Vec<std::path::PathBuf> {
        Vec::new()
    }

    fn prepare_child(_cmd: &mut tokio::process::Command) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    fn adopt_child(_child: &tokio::process::Child) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }
}

// The scene is never known: every press is treated as being in a text field.
impl super::Pointer for MacOs {
    fn cursor_pos() -> Option<(i32, i32)> {
        None
    }
    fn capture_monitor_at(_x: i32, _y: i32) -> Option<super::ScreenShot> {
        None
    }
    fn show_trail(_layer: super::TrailLayer) {}
    fn hide_trail() {}
}

impl super::Scene for MacOs {
    fn read_scene() -> super::SceneInfo {
        super::SceneInfo::default()
    }

    fn warm_up() {}
}
