//! macOS implementation of every platform capability.

mod agent_host;
mod autostart;
mod foreground;
mod hotkey;
mod input;
mod keymap;
mod overlay;
mod permissions;
mod scene;
mod screen;
mod secrets;
mod selection;
mod system;
mod trail;
mod update;

/// Marks input events NeatSay injects itself, so its own event tap ignores them.
pub(crate) const NEATSAY_EXTRA_INFO: usize = 0x4E53_5631; // "NSV1"

use super::{
    Autostart, Foreground, HotkeyEvent, Hotkeys, Secrets, SelectedText, Selection, SelectionTarget,
    SelfUpdate, System, TextInput, Windowing,
};
use crate::models::{HotkeyBinding, TriggerMode};
use crate::style_select::AppIdentity;
use hotkey::MacHotkeyController;
use std::path::Path;
use std::sync::mpsc;
use tauri::WebviewWindow;

impl Hotkeys for super::MacOs {
    type Controller = MacHotkeyController;
    fn start_listener(
        binding: HotkeyBinding,
        mode: TriggerMode,
    ) -> Result<(MacHotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
        hotkey::start_hotkey_listener(binding, mode)
    }
}

impl TextInput for super::MacOs {
    fn paste_text_preserving_clipboard(text: &str) -> Result<String, String> {
        input::paste_text_preserving_clipboard(text)
    }
    fn right_shift_down() -> bool {
        input::right_shift_down()
    }
}

impl SelectedText for super::MacOs {
    fn read_selection() -> Option<Selection> {
        selection::read_selection()
    }
    fn selection_still_there(target: &SelectionTarget, text: &str) -> bool {
        selection::selection_still_there(target, text)
    }
}

impl Foreground for super::MacOs {
    fn foreground_app() -> Option<(AppIdentity, String)> {
        foreground::foreground_app()
    }
    fn app_icon_png(path: &str) -> Option<Vec<u8>> {
        foreground::app_icon_png(path)
    }
}

impl Windowing for super::MacOs {
    fn prepare_webview_window(window: &WebviewWindow) {
        overlay::prepare_webview_window(window)
    }
    fn apply_overlay_style_and_position(
        window: &WebviewWindow,
        width_logical: f64,
        height_logical: f64,
        clickable: bool,
    ) {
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

impl Autostart for super::MacOs {
    fn is_enabled() -> bool {
        autostart::is_autostart_enabled()
    }
    fn set_enabled(enabled: bool) -> Result<(), String> {
        autostart::set_autostart(enabled)
    }
}

impl Secrets for super::MacOs {
    fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        secrets::protect(plain, entropy)
    }
    fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        secrets::unprotect(cipher, entropy)
    }
}

impl System for super::MacOs {
    fn system_idle_ms() -> u64 {
        system::system_idle_ms()
    }
    fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
        system::wait_for_pid_exit(pid, timeout_ms)
    }
    fn open_url(url: &str) -> Result<(), String> {
        system::open_url(url)
    }
    fn reveal_path(path: &Path) -> Result<(), String> {
        system::reveal_path(path)
    }
}

impl SelfUpdate for super::MacOs {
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

impl super::AgentHost for super::MacOs {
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

impl super::Pointer for super::MacOs {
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

impl super::Scene for super::MacOs {
    fn read_scene() -> super::SceneInfo {
        scene::read_scene()
    }
    fn warm_up() {
        scene::warm_up()
    }
}

impl super::Permissions for super::MacOs {
    fn status() -> super::PermissionsStatus {
        permissions::status()
    }
    fn request(kind: &str) -> Result<(), String> {
        permissions::request(kind)
    }
}
