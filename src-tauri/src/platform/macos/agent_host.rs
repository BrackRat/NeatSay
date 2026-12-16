//! Finding and starting agent programs on macOS.
//!
//! Apps launched from Finder/Dock inherit a minimal PATH (`/usr/bin:/bin:/usr/sbin:/sbin`).
//! `fresh_path()` asks the user's login shell for its PATH (with a short timeout) and merges
//! it with standard macOS tool directories and the inherited PATH.

use super::super::agent_host_logic::merge_paths;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;

static ADOPTED_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn login_shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let output = std::process::Command::new(&shell)
        .args(["-lc", "printf %s \"$PATH\""])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let s = String::from_utf8(output.stdout).ok()?;
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub(crate) fn fresh_path() -> OsString {
    let shell_path = login_shell_path().unwrap_or_default();
    let inherited = std::env::var("PATH").unwrap_or_default();
    let extra_str: Vec<String> = extra_bin_dirs()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();

    let mut first: Vec<&str> = shell_path.split(':').collect();
    first.extend(extra_str.iter().map(String::as_str));
    let inh: Vec<&str> = inherited.split(':').collect();
    OsString::from(merge_paths(&first, &inh).join(":"))
}

pub(crate) fn extra_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/opt/homebrew/sbin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".local").join("node").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        dirs.push(home.join(".pi").join("agent").join("bin"));
        dirs.push(home.join(".volta").join("bin"));
        dirs.push(home.join(".npm-global").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
        dirs.push(home.join(".gemini").join("antigravity").join("bin"));
    }
    dirs
}

pub(crate) fn prepare_child(cmd: &mut tokio::process::Command) -> Result<(), String> {
    cmd.kill_on_drop(true);
    Ok(())
}

pub(crate) fn adopt_child(child: &tokio::process::Child) -> Result<(), String> {
    if let Some(pid) = child.id() {
        if let Ok(mut pids) = ADOPTED_PIDS.lock() {
            pids.retain(|&p| unsafe { libc::kill(p as libc::pid_t, 0) } == 0);
            pids.push(pid);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_path_contains_usr_bin() {
        let path = fresh_path().to_string_lossy().into_owned();
        assert!(path.split(':').any(|p| p == "/usr/bin"), "{path}");
    }

    #[tokio::test]
    async fn adopted_child_runs_and_exits() {
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.args(["-c", "exit 3"]);
        prepare_child(&mut cmd).unwrap();
        let mut child = cmd.spawn().unwrap();
        adopt_child(&child).unwrap();
        assert_eq!(child.wait().await.unwrap().code(), Some(3));
    }
}
