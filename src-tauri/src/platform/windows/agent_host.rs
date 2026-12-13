//! Finding and starting agent programs on Windows.
//!
//! NeatSay often starts at sign-in, before the user installs an agent CLI, and
//! keeps the PATH it was given. The registry holds what a new terminal would
//! get, so that is read again each time. Agent children run without a console
//! window and inside one Job Object that is closed with NeatSay, so node and
//! everything it started end with us.

use super::super::agent_host_logic::{expand_percent_vars, merge_paths};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(crate) fn fresh_path() -> OsString {
    let read = |root, key: &str| -> String {
        RegKey::predef(root)
            .open_subkey(key)
            .and_then(|k| k.get_value::<String, _>("Path"))
            .unwrap_or_default()
    };
    let system = read(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    let user = read(HKEY_CURRENT_USER, "Environment");
    let lookup = |name: &str| std::env::var(name).ok();
    let registry = expand_percent_vars(&format!("{system};{user}"), lookup);
    let inherited = std::env::var("PATH").unwrap_or_default();
    let reg_parts: Vec<&str> = registry.split(';').collect();
    let inh_parts: Vec<&str> = inherited.split(';').collect();
    OsString::from(merge_paths(&reg_parts, &inh_parts).join(";"))
}

pub(crate) fn extra_bin_dirs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut dirs = Vec::new();
    if let Some(local) = env("LOCALAPPDATA") {
        dirs.push(local.join("agy").join("bin"));
        dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
        dirs.push(local.join("Programs").join("nodejs"));
    }
    if let Some(home) = env("USERPROFILE") {
        dirs.push(home.join(".pi").join("agent").join("bin"));
        dirs.push(home.join(".local").join("bin"));
    }
    if let Some(roaming) = env("APPDATA") {
        dirs.push(roaming.join("npm"));
    }
    if let Some(pf) = env("ProgramFiles") {
        dirs.push(pf.join("nodejs"));
    }
    dirs
}

pub(crate) fn prepare_child(cmd: &mut tokio::process::Command) -> Result<(), String> {
    cmd.creation_flags(CREATE_NO_WINDOW);
    Ok(())
}

/// The one Job Object every agent child joins; its handle is never closed
/// by us, so Windows closes it (and kills the children) when NeatSay exits.
fn job() -> Result<isize, String> {
    static JOB: OnceLock<Result<isize, String>> = OnceLock::new();
    JOB.get_or_init(|| unsafe {
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(format!("CreateJobObject 失败: {}", std::io::Error::last_os_error()));
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            return Err(format!("SetInformationJobObject 失败: {}", std::io::Error::last_os_error()));
        }
        Ok(handle as isize)
    })
    .clone()
}

pub(crate) fn adopt_child(child: &tokio::process::Child) -> Result<(), String> {
    let job = job()?;
    let process = child.raw_handle().ok_or("进程已退出")?;
    let ok = unsafe {
        windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(job as _, process as _)
    };
    if ok == 0 {
        return Err(format!("AssignProcessToJobObject 失败: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_path_contains_system32() {
        let path = fresh_path().to_string_lossy().to_lowercase();
        assert!(path.contains("system32"), "{path}");
        assert!(!path.contains("%systemroot%"), "unexpanded: {path}");
    }

    #[tokio::test]
    async fn adopted_child_runs_and_exits() {
        let mut cmd = tokio::process::Command::new("cmd");
        cmd.args(["/c", "exit", "3"]);
        prepare_child(&mut cmd).unwrap();
        let mut child = cmd.spawn().unwrap();
        adopt_child(&child).unwrap();
        assert_eq!(child.wait().await.unwrap().code(), Some(3));
    }
}
