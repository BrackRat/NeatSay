//! Everything that differs between operating systems lives under this module.
//!
//! Each capability is a trait implemented by a zero-sized type per OS:
//! [`Windows`] (in `windows/`) and [`MacOs`] (in `macos.rs`). [`Current`] picks
//! one at compile time. The rest of the app calls only the plain functions at
//! the bottom of this file, never an OS API or a `cfg(windows)` of its own.
//!
//! `macos.rs` has no `cfg` and no Mac-only dependency, so every Windows build
//! type-checks it too: when a trait changes, the Mac side fails to compile
//! instead of silently falling behind.

mod agent_host_logic;
mod hotkey_logic;
// Only the tests use it on Windows; it exists to be type-checked.
#[cfg_attr(windows, allow(dead_code))]
mod macos;
pub(crate) mod overlay_geometry;
mod scene_logic;
#[cfg(windows)]
pub(crate) mod windows;

use crate::models::{HotkeyBinding, TriggerMode};
use crate::style_select::AppIdentity;
use std::path::Path;
use std::sync::mpsc;
use tauri::WebviewWindow;

#[cfg(any(test, target_os = "macos"))]
use macos::MacOs;

/// Error returned by every capability the macOS build does not have yet.
#[cfg_attr(windows, allow(dead_code))]
pub const UNSUPPORTED: &str = "macOS 尚未支持";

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
    /// An agent is ready, so a right-Shift tap while listening may flip the press to it.
    fn set_flip_enabled(&self, enabled: bool);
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
    /// The right Shift key is physically held now.
    fn right_shift_down() -> bool;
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

pub use scene_logic::{FocusKind, SceneInfo};

/// One monitor's pixels: its place on the virtual screen (physical px) and BGRA rows.
#[derive(Debug, Clone)]
pub struct ScreenShot {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// One frame of the pointer's on-screen tail: where it sits (physical px) and its
/// premultiplied BGRA rows.
#[derive(Debug, Clone)]
pub struct TrailLayer {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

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

/// Marker for the Windows implementation (see `windows/`).
pub struct Windows;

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

pub fn right_shift_down() -> bool {
    <Current as TextInput>::right_shift_down()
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

    #[test]
    fn macos_stubs_never_fake_success() {
        assert_eq!(<MacOs as TextInput>::paste_text_preserving_clipboard("x").unwrap_err(), UNSUPPORTED);
        assert!(<MacOs as Secrets>::protect(b"k", b"e").is_err());
        assert!(<MacOs as Secrets>::unprotect(b"k", b"e").is_err());
        assert!(<MacOs as Autostart>::set_enabled(true).is_err());
        // Turning autostart off is honestly done (it was never on); save_config calls it every time.
        assert!(<MacOs as Autostart>::set_enabled(false).is_ok());
        assert!(!<MacOs as Autostart>::is_enabled());
        assert!(<MacOs as SelfUpdate>::swap_in(Path::new("a"), Path::new("b")).is_err());
        assert!(<MacOs as SelfUpdate>::undo_swap(Path::new("a")).is_err());
        assert!(<MacOs as Foreground>::foreground_app().is_none());
        assert!(<MacOs as SelectedText>::read_selection().is_none());
        assert!(!<MacOs as SelectedText>::selection_still_there(&SelectionTarget { window: 1 }, "x"));
        assert!(<MacOs as Foreground>::app_icon_png("a").is_none());
        assert_eq!(<MacOs as System>::system_idle_ms(), 0);
        let mut cmd = tokio::process::Command::new("x");
        assert_eq!(<MacOs as AgentHost>::prepare_child(&mut cmd).unwrap_err(), UNSUPPORTED);
        assert!(<MacOs as AgentHost>::extra_bin_dirs().is_empty());
        assert_eq!(<MacOs as Scene>::read_scene().kind, FocusKind::Unknown);
    }

    #[cfg(windows)]
    #[test]
    fn windows_finds_cmd_on_fresh_path() {
        // cmd.exe is on every Windows PATH (System32).
        let found = find_command("cmd").expect("cmd on PATH");
        assert!(found.to_string_lossy().to_lowercase().ends_with("cmd.exe"));
        assert!(find_command("neatsay-no-such-program").is_none());
    }

    #[test]
    fn macos_hotkey_listener_never_fires() {
        let (ctrl, rx) = <MacOs as Hotkeys>::start_listener(HotkeyBinding::default(), TriggerMode::Hold).unwrap();
        assert!(!ctrl.is_paused());
        assert!(rx.try_recv().is_err());
    }
}
