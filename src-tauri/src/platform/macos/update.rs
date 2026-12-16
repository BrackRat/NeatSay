//! Self-update binary swap on macOS.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub fn old_exe_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    exe.with_file_name(name)
}

/// Moves the running binary aside to `<name>.old` and copies `new_exe` into its place
/// with executable permissions. Restores the original if copying fails.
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
    let _ = std::fs::set_permissions(current_exe, std::fs::Permissions::from_mode(0o755));
    // Re-sign ad-hoc when updating inside a `.app` bundle so macOS accepts the replaced binary.
    if let Some(bundle) = app_bundle_root(current_exe) {
        let _ = std::process::Command::new("codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&bundle)
            .output();
    }
    Ok(())
}

fn app_bundle_root(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()? != "Contents" {
        return None;
    }
    let bundle = contents_dir.parent()?;
    bundle
        .extension()
        .is_some_and(|e| e == "app")
        .then(|| bundle.to_path_buf())
}

/// Puts the original binary back after a swap whose relaunch must not happen.
pub fn undo_swap(current_exe: &Path) -> Result<(), String> {
    let old = old_exe_path(current_exe);
    std::fs::remove_file(current_exe).map_err(|e| format!("无法移除新版本: {e}"))?;
    std::fs::rename(&old, current_exe).map_err(|e| format!("无法恢复原程序: {e}"))
}

pub fn discard_backup(current_exe: &Path) {
    let _ = std::fs::remove_file(old_exe_path(current_exe));
}

pub fn record_installed_version(_version: &str, _current_exe: &Path) {
    // macOS reads version metadata from the app bundle's Info.plist; no registry to update.
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("neatsay-mac-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn swap_and_undo_preserve_binary() {
        let root = temp_dir("swap");
        let exe = root.join("neatsay");
        let new = root.join("0.13.0");
        fs::write(&exe, "old").unwrap();
        fs::write(&new, "new").unwrap();

        swap_exe(&exe, &new).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(fs::read_to_string(old_exe_path(&exe)).unwrap(), "old");

        undo_swap(&exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert!(!old_exe_path(&exe).exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
