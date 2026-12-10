//! Self-update on Windows: the running exe can be renamed but not overwritten,
//! so it is moved aside to `<name>.old` and the new exe copied into its place.

use std::path::{Path, PathBuf};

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

pub fn discard_backup(current_exe: &Path) {
    let _ = std::fs::remove_file(old_exe_path(current_exe));
}

/// Keeps the "Apps & features" entry's version and size current.
pub fn record_installed_version(version: &str, current_exe: &Path) {
    let size = std::fs::metadata(current_exe).map(|m| m.len()).unwrap_or(0);
    let _ = super::install::ops::update_registry_version(version, size);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
    fn discard_backup_removes_old_exe() {
        let root = temp_dir("discard");
        let exe = root.join("neatsay.exe");
        fs::write(&exe, "x").unwrap();
        fs::write(old_exe_path(&exe), "x").unwrap();
        discard_backup(&exe);
        assert!(!old_exe_path(&exe).exists());
        assert!(exe.exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
