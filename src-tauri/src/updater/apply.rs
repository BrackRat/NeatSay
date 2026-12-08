//! Applying a downloaded update: when it is safe, how the exe is swapped,
//! and the relaunch handshake.

use std::path::{Path, PathBuf};

pub const DEFAULT_IDLE_THRESHOLD_MS: u64 = 300_000;
pub const MAX_APPLY_FAILURES: u32 = 3;

pub struct ApplyConditions {
    pub auto_update: bool,
    pub busy: bool,
    pub main_visible: bool,
    pub idle_ms: u64,
    pub failures: u32,
}

pub fn should_auto_apply(c: &ApplyConditions, idle_threshold_ms: u64) -> bool {
    c.auto_update && !c.busy && !c.main_visible && c.idle_ms >= idle_threshold_ms && c.failures < MAX_APPLY_FAILURES
}

/// 5 minutes; debug builds honour `NEATSAY_UPDATE_IDLE_MS` for testing.
pub fn idle_threshold_ms() -> u64 {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("NEATSAY_UPDATE_IDLE_MS").ok().and_then(|v| v.trim().parse().ok()) {
        return ms;
    }
    DEFAULT_IDLE_THRESHOLD_MS
}

pub fn parse_wait_pid<I, S>(args: I) -> Option<u32>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if a.as_ref() == "--wait-pid" {
            return it.next().and_then(|v| v.as_ref().trim().parse().ok());
        }
    }
    None
}

pub fn old_exe_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    exe.with_file_name(name)
}

/// Renames the running exe aside and copies the new one into its place.
/// Restores the original if the copy fails.
pub fn swap_exe(current_exe: &Path, new_exe: &Path) -> Result<(), String> {
    let old = old_exe_path(current_exe);
    if old.exists() {
        std::fs::remove_file(&old).map_err(|e| format!("无法删除旧的备份文件: {e}"))?;
    }
    std::fs::rename(current_exe, &old).map_err(|e| format!("无法移开当前程序: {e}"))?;
    if let Err(e) = std::fs::copy(new_exe, current_exe) {
        let _ = std::fs::remove_file(current_exe);
        let _ = std::fs::rename(&old, current_exe);
        return Err(format!("无法写入新版本: {e}"));
    }
    Ok(())
}

/// Puts the original exe back after a swap whose relaunch must not happen.
pub fn undo_swap(current_exe: &Path) -> Result<(), String> {
    let old = old_exe_path(current_exe);
    std::fs::remove_file(current_exe).map_err(|e| format!("无法移除新版本: {e}"))?;
    std::fs::rename(&old, current_exe).map_err(|e| format!("无法恢复原程序: {e}"))
}

/// Whether a failed apply is shown in the About page: always when the user
/// asked for it, otherwise once auto-apply gives up.
pub fn apply_error_visible(failures: u32, user_initiated: bool) -> bool {
    user_initiated || failures >= MAX_APPLY_FAILURES
}

/// After a successful start: drop the backup exe and update files for this
/// version or older. The cached manifest stays.
pub fn cleanup_after_update(current_exe: &Path, updates_dir: &Path, current_version: &str) {
    let _ = std::fs::remove_file(old_exe_path(current_exe));
    let Ok(current) = semver::Version::parse(current_version) else { return };
    let Ok(entries) = std::fs::read_dir(updates_dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "exe" && ext != "br" {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if semver::Version::parse(stem).is_ok_and(|v| v <= current) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

// ---- runtime side -------------------------------------------------------

use super::runtime::{UpdaterState, CURRENT_VERSION};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const APPLY_CHECK_INTERVAL: Duration = Duration::from_secs(60);

fn is_busy(app: &AppHandle) -> bool {
    let shared = app.state::<Arc<crate::SharedState>>();
    shared.is_recording.load(Ordering::SeqCst) || shared.is_processing.load(Ordering::SeqCst)
}

pub fn main_window_visible(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
        .unwrap_or(false)
}

/// Swaps in the ready exe, relaunches it and exits. Refuses while dictating.
pub fn apply_update(app: &AppHandle, relaunch_visible: bool) -> Result<(), String> {
    // Checked again right here: dictation may have started since the caller looked.
    if is_busy(app) {
        return Err("正在听写，请稍后再试".to_string());
    }
    let state = app.state::<UpdaterState>();
    let (version, new_exe) = state.ready_exe.lock().unwrap().clone().ok_or("没有已就绪的更新")?;
    let current_exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序: {e}"))?;

    if let Err(e) = swap_exe(&current_exe, &new_exe) {
        state.failures.fetch_add(1, Ordering::SeqCst);
        super::runtime::log(&state, &format!("apply {version} failed: {e}"));
        return Err(e);
    }
    // The copy takes a moment; a dictation started meanwhile must not be cut off.
    if is_busy(app) {
        undo_swap(&current_exe)?;
        return Err("正在听写，请稍后再试".to_string());
    }
    let mut cmd = std::process::Command::new(&current_exe);
    cmd.arg("--wait-pid").arg(std::process::id().to_string());
    if !relaunch_visible {
        cmd.arg("--silent");
    }
    if let Some(dir) = current_exe.parent() {
        cmd.current_dir(dir);
    }
    if let Err(e) = cmd.spawn() {
        // Never leave an exe on disk that would not start: put the old one back.
        let restored = undo_swap(&current_exe);
        state.failures.fetch_add(1, Ordering::SeqCst);
        super::runtime::log(&state, &format!("relaunch {version} failed: {e}; restored: {restored:?}"));
        return Err(format!("无法启动新版本: {e}"));
    }
    #[cfg(windows)]
    {
        let size = std::fs::metadata(&current_exe).map(|m| m.len()).unwrap_or(0);
        let _ = crate::install_ops::update_registry_version(&version, size);
    }
    super::runtime::log(&state, &format!("applied {version}, relaunching"));
    app.exit(0);
    Ok(())
}

pub fn spawn_apply_loop(app: AppHandle) {
    if !super::runtime::updates_active() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(APPLY_CHECK_INTERVAL).await;
            let state = app.state::<UpdaterState>();
            if state.ready_exe.lock().unwrap().is_none() {
                continue;
            }
            let auto_update = app.state::<Arc<crate::SharedState>>().config.lock().unwrap().auto_update;
            let conditions = ApplyConditions {
                auto_update,
                busy: is_busy(&app),
                main_visible: main_window_visible(&app),
                idle_ms: crate::platform::system_idle_ms(),
                failures: state.failures.load(Ordering::SeqCst),
            };
            if should_auto_apply(&conditions, idle_threshold_ms()) {
                if let Err(e) = apply_update(&app, false) {
                    if apply_error_visible(state.failures.load(Ordering::SeqCst), false) {
                        super::runtime::set_status(&app, |s| s.error = Some(e));
                    }
                }
            }
        }
    });
}

/// "立即更新": download if needed, then apply right away.
#[tauri::command]
pub async fn install_update_now(app: AppHandle) -> Result<(), String> {
    let ready = {
        let state = app.state::<UpdaterState>();
        let latest = state.manifest.lock().unwrap().as_ref().map(|m| m.latest.clone());
        let ready_exe = state.ready_exe.lock().unwrap();
        super::runtime::ready_matches_latest(&ready_exe, latest.as_deref())
    };
    if !ready {
        if app.state::<UpdaterState>().manifest.lock().unwrap().is_none() {
            super::runtime::check_now(&app, true).await;
        }
        super::runtime::download_latest(&app).await?;
    }
    // Any earlier failed attempts do not block an explicit request.
    let visible = main_window_visible(&app);
    let result = apply_update(&app, visible);
    if let Err(e) = &result {
        super::runtime::set_status(&app, |s| s.error = Some(e.clone()));
    }
    result
}

/// Startup half of the relaunch: remove what the previous version left behind.
pub fn cleanup_on_start(app: &AppHandle) {
    if !super::runtime::updates_active() {
        return;
    }
    let state = app.state::<UpdaterState>();
    if let Ok(exe) = std::env::current_exe() {
        cleanup_after_update(&exe, &state.dir, CURRENT_VERSION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn ok() -> ApplyConditions {
        ApplyConditions { auto_update: true, busy: false, main_visible: false, idle_ms: 300_000, failures: 0 }
    }

    #[test]
    fn should_auto_apply_when_all_conditions_hold() {
        assert!(should_auto_apply(&ok(), 300_000));
    }

    #[test]
    fn should_auto_apply_blocks_on_any_condition() {
        assert!(!should_auto_apply(&ApplyConditions { auto_update: false, ..ok() }, 300_000));
        assert!(!should_auto_apply(&ApplyConditions { busy: true, ..ok() }, 300_000));
        assert!(!should_auto_apply(&ApplyConditions { main_visible: true, ..ok() }, 300_000));
        assert!(!should_auto_apply(&ApplyConditions { idle_ms: 299_999, ..ok() }, 300_000));
        assert!(!should_auto_apply(&ApplyConditions { failures: 3, ..ok() }, 300_000));
    }

    #[test]
    fn parse_wait_pid_reads_value() {
        assert_eq!(parse_wait_pid(["neatsay.exe", "--wait-pid", "1234", "--silent"]), Some(1234));
        assert_eq!(parse_wait_pid(["neatsay.exe", "--wait-pid"]), None);
        assert_eq!(parse_wait_pid(["neatsay.exe", "--wait-pid", "abc"]), None);
        assert_eq!(parse_wait_pid(["neatsay.exe", "--silent"]), None);
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("neatsay-apply-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn swap_exe_handles_unicode_and_spaces() {
        let root = temp_dir("unicode");
        let inst = root.join("我的 软件");
        fs::create_dir_all(&inst).unwrap();
        let exe = inst.join("neatsay.exe");
        let new = root.join("0.3.0.exe");
        fs::write(&exe, "old").unwrap();
        fs::write(&new, "new").unwrap();

        swap_exe(&exe, &new).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(fs::read_to_string(old_exe_path(&exe)).unwrap(), "old");

        // A leftover .old from an earlier update does not block the next one.
        fs::write(&new, "newer").unwrap();
        swap_exe(&exe, &new).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "newer");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn undo_swap_restores_original() {
        let root = temp_dir("undo");
        let exe = root.join("neatsay.exe");
        let new = root.join("0.3.0.exe");
        fs::write(&exe, "old").unwrap();
        fs::write(&new, "new").unwrap();
        swap_exe(&exe, &new).unwrap();
        undo_swap(&exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert!(!old_exe_path(&exe).exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn apply_errors_surface_for_user_or_after_max_failures() {
        assert!(apply_error_visible(1, true));
        assert!(!apply_error_visible(1, false));
        assert!(!apply_error_visible(2, false));
        assert!(apply_error_visible(3, false));
    }

    #[test]
    fn swap_exe_restores_on_copy_failure() {
        let root = temp_dir("restore");
        let exe = root.join("neatsay.exe");
        fs::write(&exe, "old").unwrap();
        assert!(swap_exe(&exe, &root.join("missing.exe")).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert!(!old_exe_path(&exe).exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cleanup_removes_old_and_applied() {
        let root = temp_dir("cleanup");
        let exe = root.join("neatsay.exe");
        let updates = root.join("updates");
        fs::create_dir_all(&updates).unwrap();
        fs::write(&exe, "x").unwrap();
        fs::write(old_exe_path(&exe), "x").unwrap();
        for f in ["0.2.0.exe", "0.2.0.br", "0.1.0.exe", "0.3.0.exe", "releases.json", "releases.json.sig"] {
            fs::write(updates.join(f), "x").unwrap();
        }

        cleanup_after_update(&exe, &updates, "0.2.0");
        assert!(!old_exe_path(&exe).exists());
        assert!(!updates.join("0.2.0.exe").exists());
        assert!(!updates.join("0.2.0.br").exists());
        assert!(!updates.join("0.1.0.exe").exists());
        assert!(updates.join("0.3.0.exe").exists());
        assert!(updates.join("releases.json").exists());
        assert!(updates.join("releases.json.sig").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
