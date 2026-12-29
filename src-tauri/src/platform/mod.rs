//! Everything that differs between operating systems lives under this module.
//!
//! Each capability is a trait implemented by a zero-sized type per OS:
//! [`Windows`] (in `windows/`) and [`MacOs`] (in `macos/`). [`Current`] picks
//! one at compile time. The rest of the app calls only the plain functions at
//! the bottom of this file, never an OS API or a `cfg(windows)` of its own.

mod agent_host_logic;
mod hotkey_logic;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
pub(crate) mod overlay_geometry;
mod scene_logic;
mod selection_logic;
#[cfg(windows)]
pub(crate) mod windows;

use crate::models::{HotkeyBinding, TriggerMode};
use crate::style_select::AppIdentity;
use std::path::Path;
use std::sync::mpsc;
use tauri::WebviewWindow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    Start,
    Stop,
    /// Toggle mode: start if idle, stop if recording. The app decides, because
    /// only it knows whether a recording is really running.
    Toggle,
    /// Escape pressed while recording or polishing: abort the active dictation.
    Cancel,
    /// Key 1-4 while listening: pick quick-switch slot 0-3.
    SelectSlot(usize),
    /// Right Shift tapped while listening: switch the press between dictation and the agent.
    FlipMode,
    /// Diagnostic line emitted by the hook thread for hotkey.log.
    Diag(String),
}

/// Handle to the running global hotkey listener.
pub trait HotkeyControl: Send + Sync + 'static {
    fn update_binding(&self, binding: HotkeyBinding, mode: TriggerMode);
    /// Pauses the hotkey while the UI records a new binding.
    fn set_paused(&self, paused: bool);
    fn is_paused(&self) -> bool;
    /// A dictation is recording or polishing, so Escape cancels it.
    fn set_active(&self, active: bool);
    fn set_style_keys_enabled(&self, enabled: bool);
    /// A recording is in progress (not polishing), so style keys apply.
    fn set_listening(&self, listening: bool);
    /// An agent is ready, so tapping the flip key while listening may flip the press to it.
    fn set_flip_enabled(&self, enabled: bool);
    /// Sets the virtual-key code used to flip between dictation and the agent while listening.
    fn set_flip_vk(&self, vk: u32);
}

pub trait Hotkeys {
    type Controller: HotkeyControl;
    fn start_listener(
        binding: HotkeyBinding,
        mode: TriggerMode,
    ) -> Result<(Self::Controller, mpsc::Receiver<HotkeyEvent>), String>;
}

pub trait TextInput {
    /// Types `text` into the foreground app, restoring the user's clipboard after.
    /// Returns a short diagnostic line.
    fn paste_text_preserving_clipboard(text: &str) -> Result<String, String>;
    /// Whether the physical key `vk` is currently held down.
    fn is_vk_down(vk: u32) -> bool;
}

/// Text selected in another app, and where it was read.
#[derive(Debug, Clone)]
pub struct Selection {
    pub text: String,
    pub target: SelectionTarget,
}

/// Where a selection was read: checked again before the rewrite replaces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionTarget {
    /// The foreground window at the time (an OS handle, opaque here).
    pub window: isize,
}

pub trait SelectedText {
    /// The text selected in the focused text control of the app in front, read
    /// without touching the clipboard. `None` when there is none, it is a
    /// password field or NeatSay itself, or the app does not answer in time.
    fn read_selection() -> Option<Selection>;
    /// The same window is in front and still has exactly `text` selected.
    fn selection_still_there(target: &SelectionTarget, text: &str) -> bool;
}

pub trait Foreground {
    /// The app in front right now with its executable path; `None` when unknown or NeatSay itself.
    fn foreground_app() -> Option<(AppIdentity, String)>;
    /// PNG bytes of the icon of the app at `path`.
    fn app_icon_png(path: &str) -> Option<Vec<u8>>;
}

pub trait Windowing {
    /// One-time setup of a NeatSay webview window (e.g. no browser context menu).
    fn prepare_webview_window(window: &WebviewWindow);
    fn apply_overlay_style_and_position(window: &WebviewWindow, width_logical: f64, height_logical: f64, clickable: bool);
    fn ensure_overlay_topmost(window: &WebviewWindow);
    fn hide_overlay_window(window: &WebviewWindow);
    /// Limits where the overlay draws and takes clicks to `region` (physical px from
    /// the window's top-left); None makes the whole window count again.
    fn set_overlay_region(window: &WebviewWindow, region: Option<(i32, i32, i32, i32)>);
    /// Applies the current capture-visibility setting to the overlay window.
    fn sync_overlay_capture_affinity(window: &WebviewWindow);
}

pub trait Autostart {
    fn is_enabled() -> bool;
    fn set_enabled(enabled: bool) -> Result<(), String>;
}

/// Encryption of local data files, bound to the current user.
pub trait Secrets {
    fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String>;
    fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String>;
}

pub trait System {
    /// Milliseconds since the last user input anywhere on the system.
    fn system_idle_ms() -> u64;
    /// Blocks until process `pid` exits or `timeout_ms` passes.
    fn wait_for_pid_exit(pid: u32, timeout_ms: u32);
    /// Opens an http(s) URL in the default browser.
    fn open_url(url: &str) -> Result<(), String>;
    /// Shows `path` selected in the file manager, without opening it.
    fn reveal_path(path: &Path) -> Result<(), String>;
}

/// Replacing the running program with a downloaded update.
pub trait SelfUpdate {
    /// Moves the running program aside and puts `new_exe` in its place.
    /// Leaves the original in place if it fails.
    fn swap_in(current_exe: &Path, new_exe: &Path) -> Result<(), String>;
    /// Puts the original back after a swap whose relaunch must not happen.
    fn undo_swap(current_exe: &Path) -> Result<(), String>;
    /// Deletes the original kept aside by `swap_in`, once the new version started.
    fn discard_backup(current_exe: &Path);
    /// Tells the OS which version is installed now.
    fn record_installed_version(version: &str, current_exe: &Path);
}

pub use neatsay_models::{FocusKind, SceneInfo, ScreenShot, TrailLayer};

/// Where the hotkey was pressed: a text field or not, and in File Explorer
/// which folder and files. `Unknown` (the default) when it cannot be told in time.
pub trait Scene {
    fn read_scene() -> SceneInfo;
    /// Blocking: loads what the first read needs, so later reads are fast.
    fn warm_up();
}

pub fn read_scene() -> SceneInfo {
    <Current as Scene>::read_scene()
}

pub fn warm_up_scene() {
    <Current as Scene>::warm_up()
}

/// The pointer and the screen under it: what the user points at while speaking.
pub trait Pointer {
    /// Physical pixels on the virtual screen.
    fn cursor_pos() -> Option<(i32, i32)>;
    /// The whole monitor that holds this point.
    fn capture_monitor_at(x: i32, y: i32) -> Option<ScreenShot>;
    /// Shows this frame of the tail above everything, letting clicks through.
    fn show_trail(layer: TrailLayer);
    fn hide_trail();
}

pub fn show_trail(layer: TrailLayer) {
    <Current as Pointer>::show_trail(layer)
}

pub fn hide_trail() {
    <Current as Pointer>::hide_trail()
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    <Current as Pointer>::cursor_pos()
}

pub fn capture_monitor_at(x: i32, y: i32) -> Option<ScreenShot> {
    <Current as Pointer>::capture_monitor_at(x, y)
}

/// Finding and starting the user's agent programs (ACP agents and adapters).
pub trait AgentHost {
    /// PATH as a new terminal would see it now (programs installed after NeatSay
    /// started are on it), followed by what this process inherited.
    fn fresh_path() -> std::ffi::OsString;
    /// Where agent CLIs are commonly installed even when PATH misses them.
    fn extra_bin_dirs() -> Vec<std::path::PathBuf>;
    /// Child setup before spawn: no console window.
    fn prepare_child(cmd: &mut tokio::process::Command) -> Result<(), String>;
    /// Ties a spawned child to NeatSay, so it ends when NeatSay does.
    fn adopt_child(child: &tokio::process::Child) -> Result<(), String>;
}

/// Microphone permission state (macOS; always `Authorized` on Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicPermissionState {
    Authorized,
    NotDetermined,
    Denied,
    Restricted,
}

/// Live OS permission status needed for global hotkeys, pasting, recording, and Agent screenshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionsStatus {
    pub accessibility: bool,
    pub microphone: MicPermissionState,
    pub screen_recording: bool,
}

pub trait Permissions {
    fn status() -> PermissionsStatus;
    fn request(kind: &str) -> Result<(), String>;
}

/// Marker for the Windows implementation (see `windows/`).
#[allow(dead_code)]
pub struct Windows;
/// Marker for the macOS implementation (see `macos/`).
#[allow(dead_code)]
pub struct MacOs;

#[cfg(windows)]
pub type Current = Windows;
#[cfg(target_os = "macos")]
pub type Current = MacOs;
#[cfg(windows)]
pub const NAME: crate::models::Platform = crate::models::Platform::Windows;
#[cfg(target_os = "macos")]
pub const NAME: crate::models::Platform = crate::models::Platform::Macos;
#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("NeatSay 只支持 Windows 与 macOS");

pub type HotkeyController = <Current as Hotkeys>::Controller;

// ---- what the rest of the app calls ---------------------------------------

pub fn start_hotkey_listener(
    binding: HotkeyBinding,
    mode: TriggerMode,
) -> Result<(HotkeyController, mpsc::Receiver<HotkeyEvent>), String> {
    <Current as Hotkeys>::start_listener(binding, mode)
}

pub fn paste_text_preserving_clipboard(text: &str) -> Result<String, String> {
    <Current as TextInput>::paste_text_preserving_clipboard(text)
}

pub fn is_vk_down(vk: u32) -> bool {
    <Current as TextInput>::is_vk_down(vk)
}

pub fn read_selection() -> Option<Selection> {
    <Current as SelectedText>::read_selection()
}

pub fn selection_still_there(target: &SelectionTarget, text: &str) -> bool {
    <Current as SelectedText>::selection_still_there(target, text)
}

pub fn foreground_app() -> Option<(AppIdentity, String)> {
    <Current as Foreground>::foreground_app()
}

pub fn app_icon_png(path: &str) -> Option<Vec<u8>> {
    <Current as Foreground>::app_icon_png(path)
}

pub fn prepare_webview_window(window: &WebviewWindow) {
    <Current as Windowing>::prepare_webview_window(window)
}

pub fn apply_overlay_style_and_position(window: &WebviewWindow, width_logical: f64, height_logical: f64, clickable: bool) {
    <Current as Windowing>::apply_overlay_style_and_position(window, width_logical, height_logical, clickable)
}

pub fn ensure_overlay_topmost(window: &WebviewWindow) {
    <Current as Windowing>::ensure_overlay_topmost(window)
}

pub fn hide_overlay_window(window: &WebviewWindow) {
    <Current as Windowing>::hide_overlay_window(window)
}

pub fn set_overlay_region(window: &WebviewWindow, region: Option<(i32, i32, i32, i32)>) {
    <Current as Windowing>::set_overlay_region(window, region)
}

pub fn sync_overlay_capture_affinity(window: &WebviewWindow) {
    <Current as Windowing>::sync_overlay_capture_affinity(window)
}

#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn is_autostart_enabled() -> bool {
    <Current as Autostart>::is_enabled()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    <Current as Autostart>::set_enabled(enabled)
}

pub fn protect_secret(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    <Current as Secrets>::protect(plain, entropy)
}

pub fn unprotect_secret(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    <Current as Secrets>::unprotect(cipher, entropy)
}

pub fn system_idle_ms() -> u64 {
    <Current as System>::system_idle_ms()
}

pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    <Current as System>::wait_for_pid_exit(pid, timeout_ms)
}

pub fn open_url(url: &str) -> Result<(), String> {
    <Current as System>::open_url(url)
}

pub fn reveal_path(path: &Path) -> Result<(), String> {
    <Current as System>::reveal_path(path)
}

pub fn fresh_path() -> std::ffi::OsString {
    <Current as AgentHost>::fresh_path()
}

/// Program extensions tried, in order, when a command name has none.
#[cfg(windows)]
const PROGRAM_EXTS: &[&str] = &[".exe", ".cmd", ".bat", ""];
#[cfg(not(windows))]
const PROGRAM_EXTS: &[&str] = &[""];

/// A command by name, on the fresh PATH or in the usual install folders.
pub fn find_command(name: &str) -> Option<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = std::env::split_paths(&fresh_path()).collect();
    dirs.extend(<Current as AgentHost>::extra_bin_dirs());
    agent_host_logic::find_in_dirs(name, &dirs, PROGRAM_EXTS)
}

/// A command for `program` with the fresh PATH, ready for an agent child.
/// Batch files (`.cmd`) run through cmd.exe; std escapes their arguments.
pub fn agent_command(program: &Path, args: &[String]) -> Result<tokio::process::Command, String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args).env("PATH", fresh_path());
    <Current as AgentHost>::prepare_child(&mut cmd)?;
    Ok(cmd)
}

pub fn adopt_agent_child(child: &tokio::process::Child) -> Result<(), String> {
    <Current as AgentHost>::adopt_child(child)
}

pub fn permissions_status() -> PermissionsStatus {
    <Current as Permissions>::status()
}

pub fn request_permission(kind: &str) -> Result<(), String> {
    <Current as Permissions>::request(kind)
}

pub mod update {
    use super::{Current, SelfUpdate};
    use std::path::Path;

    pub fn swap_in(current_exe: &Path, new_exe: &Path) -> Result<(), String> {
        <Current as SelfUpdate>::swap_in(current_exe, new_exe)
    }

    pub fn undo_swap(current_exe: &Path) -> Result<(), String> {
        <Current as SelfUpdate>::undo_swap(current_exe)
    }

    pub fn discard_backup(current_exe: &Path) {
        <Current as SelfUpdate>::discard_backup(current_exe)
    }

    pub fn record_installed_version(version: &str, current_exe: &Path) {
        <Current as SelfUpdate>::record_installed_version(version, current_exe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_finds_cmd_on_fresh_path() {
        // cmd.exe is on every Windows PATH (System32).
        let found = find_command("cmd").expect("cmd on PATH");
        assert!(found.to_string_lossy().to_lowercase().ends_with("cmd.exe"));
        assert!(find_command("neatsay-no-such-program").is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_finds_sh_on_fresh_path() {
        let found = find_command("sh").expect("sh on PATH");
        assert!(found.to_string_lossy().ends_with("/sh"));
        assert!(find_command("neatsay-no-such-program").is_none());
    }
}
