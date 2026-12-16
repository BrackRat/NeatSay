//! Windows implementation of every platform capability.

mod agent_host;
mod autostart;
mod foreground;
mod hotkey;
mod input;
pub(crate) mod install;
mod overlay;
mod secrets;
mod scene;
mod screen;
mod trail;
mod selection;
mod system;
mod update;

/// Marks input events NeatSay injects itself, so its own hook ignores them.
const NEATSAY_EXTRA_INFO: usize = 0x4E53_5631; // "NSV1"

use super::{HotkeyEvent};
use crate::models::{HotkeyBinding, TriggerMode};
use std::sync::mpsc;
use tauri::WebviewWindow;
use hotkey::HotkeyController;

// ---- capability impls -----------------------------------------------------

use super::{
    Autostart, Foreground, Hotkeys, Secrets, SelectedText, Selection, SelectionTarget, SelfUpdate,
    System, TextInput, Windowing,
};
use crate::style_select::AppIdentity;
use std::path::Path;

impl Hotkeys for super::Windows {
    type Controller = HotkeyController;
    fn start_listener(
        binding: HotkeyBinding,
        mode: TriggerMode,
    ) -> Result<(HotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
        hotkey::start_hotkey_listener(binding, mode)
    }
}

impl TextInput for super::Windows {
    fn paste_text_preserving_clipboard(text: &str) -> Result<String, String> {
        input::paste_text_preserving_clipboard(text)
    }
    fn right_shift_down() -> bool {
        input::right_shift_down()
    }
}

impl SelectedText for super::Windows {
    fn read_selection() -> Option<Selection> {
        selection::read_selection()
    }
    fn selection_still_there(target: &SelectionTarget, text: &str) -> bool {
        selection::selection_still_there(target, text)
    }
}

impl Foreground for super::Windows {
    fn foreground_app() -> Option<(AppIdentity, String)> {
        foreground::foreground_app()
    }
    fn app_icon_png(path: &str) -> Option<Vec<u8>> {
        foreground::extract_exe_icon_png(path)
    }
}

impl Windowing for super::Windows {
    fn prepare_webview_window(window: &WebviewWindow) {
        install::ops::disable_default_context_menu(window)
    }
    fn apply_overlay_style_and_position(window: &WebviewWindow, width_logical: f64, height_logical: f64, clickable: bool) {
        overlay::apply_overlay_style_and_position(window, width_logical, height_logical, clickable)
    }
    fn ensure_overlay_topmost(window: &WebviewWindow) {
        overlay::ensure_overlay_topmost(window)
    }
    fn hide_overlay_window(window: &WebviewWindow) {
        overlay::hide_overlay_window(window)
    }
    fn set_overlay_region(window: &WebviewWindow, region: Option<(i32, i32, i32, i32)>) {
        overlay::set_overlay_region(window, region)
    }
    fn sync_overlay_capture_affinity(window: &WebviewWindow) {
        overlay::sync_overlay_capture_affinity(window)
    }
}

impl Autostart for super::Windows {
    fn is_enabled() -> bool {
        autostart::is_autostart_enabled()
    }
    fn set_enabled(enabled: bool) -> Result<(), String> {
        autostart::set_autostart(enabled)
    }
}

impl Secrets for super::Windows {
    fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        secrets::protect(plain, entropy)
    }
    fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        secrets::unprotect(cipher, entropy)
    }
}

impl System for super::Windows {
    fn system_idle_ms() -> u64 {
        system::system_idle_ms()
    }
    fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
        system::wait_for_pid_exit(pid, timeout_ms)
    }
    fn open_url(url: &str) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开浏览器: {e}"))
    }
    fn reveal_path(path: &Path) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        let mut arg = std::ffi::OsString::from("/select,\"");
        arg.push(path.as_os_str());
        arg.push("\"");
        std::process::Command::new("explorer.exe")
            .raw_arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开文件夹: {e}"))
    }
}

impl SelfUpdate for super::Windows {
    fn swap_in(current_exe: &Path, new_exe: &Path) -> Result<(), String> {
        update::swap_exe(current_exe, new_exe)
    }
    fn undo_swap(current_exe: &Path) -> Result<(), String> {
        update::undo_swap(current_exe)
    }
    fn discard_backup(current_exe: &Path) {
        update::discard_backup(current_exe)
    }
    fn record_installed_version(version: &str, current_exe: &Path) {
        update::record_installed_version(version, current_exe)
    }
}

impl super::AgentHost for super::Windows {
    fn fresh_path() -> std::ffi::OsString {
        agent_host::fresh_path()
    }
    fn extra_bin_dirs() -> Vec<std::path::PathBuf> {
        agent_host::extra_bin_dirs()
    }
    fn prepare_child(cmd: &mut tokio::process::Command) -> Result<(), String> {
        agent_host::prepare_child(cmd)
    }
    fn adopt_child(child: &tokio::process::Child) -> Result<(), String> {
        agent_host::adopt_child(child)
    }
}

impl super::Pointer for super::Windows {
    fn cursor_pos() -> Option<(i32, i32)> {
        screen::cursor_pos()
    }
    fn capture_monitor_at(x: i32, y: i32) -> Option<super::ScreenShot> {
        screen::capture_monitor_at(x, y)
    }
    fn show_trail(layer: super::TrailLayer) {
        trail::show(layer)
    }
    fn hide_trail() {
        trail::hide()
    }
}

impl super::Scene for super::Windows {
    fn read_scene() -> super::SceneInfo {
        scene::read_scene()
    }
    fn warm_up() {
        scene::warm_up()
    }
}

impl super::Permissions for super::Windows {
    fn status() -> super::PermissionsStatus {
        super::PermissionsStatus {
            accessibility: true,
            microphone: super::MicPermissionState::Authorized,
            screen_recording: true,
        }
    }
    fn request(_kind: &str) -> Result<(), String> {
        Ok(())
    }
}
