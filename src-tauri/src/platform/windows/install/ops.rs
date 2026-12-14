#![allow(dead_code)]

use serde::Serialize;
use std::ffi::c_void;
use std::fs;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::core::{w, HRESULT, HSTRING, Interface};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HWND};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWM_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FileOpenDialog, IFileOpenDialog, IShellItem,
    IShellLinkW, SHCreateItemFromParsingName, SHGetKnownFolderPath, ShellExecuteW, ShellLink,
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, KNOWN_FOLDER_FLAG, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONINFORMATION, MB_YESNO, SW_SHOWNORMAL,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::RegKey;

pub const APP_NAME: &str = "NeatSay";
pub const APP_EXE_NAME: &str = "neatsay.exe";
pub const APP_IDENTIFIER: &str = "com.neatsay.app";
pub const UNINSTALL_REG_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\NeatSay";
pub const APP_REG_KEY: &str = r"Software\NeatSay\NeatSay";
pub const APP_VENDOR_KEY: &str = r"Software\NeatSay";
pub const RUN_REG_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const WEBVIEW2_CLIENT_GUID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct ExistingInstall {
    pub install_dir: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupProgress {
    pub percent: u8,
    pub stage: String,
    pub detail: String,
}

pub fn default_install_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let trimmed = local_app_data.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(APP_NAME);
        }
    }
    PathBuf::from(r"C:\Users\Public").join(APP_NAME)
}

pub fn detect_existing_install() -> Option<ExistingInstall> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(UNINSTALL_REG_KEY, KEY_READ) {
        let raw_dir: String = key.get_value("InstallLocation").unwrap_or_default();
        let clean_dir = raw_dir.trim().trim_matches('"').to_string();
        if !clean_dir.is_empty() && Path::new(&clean_dir).join(APP_EXE_NAME).is_file() {
            let version: String = key.get_value("DisplayVersion").unwrap_or_default();
            return Some(ExistingInstall {
                install_dir: clean_dir,
                version,
            });
        }
    }

    if let Ok(key) = hkcu.open_subkey_with_flags(APP_REG_KEY, KEY_READ) {
        let raw_dir: String = key.get_value("").unwrap_or_default();
        let clean_dir = raw_dir.trim().trim_matches('"').to_string();
        if !clean_dir.is_empty() && Path::new(&clean_dir).join(APP_EXE_NAME).is_file() {
            return Some(ExistingInstall {
                install_dir: clean_dir,
                version: String::new(),
            });
        }
    }

    None
}

pub fn validate_install_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err("请选择有效的安装目录".to_string());
    }

    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err("安装路径必须为绝对路径".to_string());
    }

    // Reject bare drive roots like `C:\`
    let has_normal_component = path
        .components()
        .any(|c| matches!(c, Component::Normal(_)));
    if !has_normal_component {
        return Err("不能直接安装到磁盘根目录，请选择或新建子目录".to_string());
    }

    // Find nearest existing ancestor to verify write permissions without elevation
    let mut probe_dir = path.clone();
    while !probe_dir.exists() {
        if let Some(parent) = probe_dir.parent() {
            probe_dir = parent.to_path_buf();
        } else {
            return Err("无法访问所选磁盘或路径".to_string());
        }
    }

    let probe_file = probe_dir.join(format!(".neatsay_write_test_{}", std::process::id()));
    fs::write(&probe_file, b"ok").map_err(|e| {
        format!(
            "当前目录没有写入权限（{}），请选择用户目录或其他文件夹",
            e
        )
    })?;
    let _ = fs::remove_file(&probe_file);

    Ok(path)
}

pub fn normalize_picked_folder(selected: &Path) -> PathBuf {
    let already_named = selected
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(APP_NAME))
        .unwrap_or(false);
    if already_named {
        selected.to_path_buf()
    } else {
        selected.join(APP_NAME)
    }
}

pub fn parse_payload_header(payload: &[u8]) -> Result<(u64, &[u8]), String> {
    if payload.len() < 8 {
        return Err("安装包内置数据损坏（文件头不完整）".to_string());
    }
    let mut len_bytes = [0u8; 8];
    len_bytes.copy_from_slice(&payload[..8]);
    let uncompressed_size = u64::from_le_bytes(len_bytes);
    if uncompressed_size == 0 {
        return Err("安装包内置数据异常（大小为 0）".to_string());
    }
    Ok((uncompressed_size, &payload[8..]))
}

pub fn disable_default_context_menu(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|wv| unsafe {
        if let Ok(core) = wv.controller().CoreWebView2() {
            if let Ok(settings) = core.Settings() {
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
            }
        }
    });
}

pub fn compute_fitted_physical_size(
    phys_w: u32,
    phys_h: u32,
    viewport_w: f64,
    viewport_h: f64,
    desired_css_w: f64,
    desired_css_h: f64,
    max_phys: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if phys_w == 0
        || phys_h == 0
        || !viewport_w.is_finite()
        || !viewport_h.is_finite()
        || !desired_css_w.is_finite()
        || !desired_css_h.is_finite()
        || viewport_w <= 0.0
        || viewport_h <= 0.0
        || desired_css_w <= 0.0
        || desired_css_h <= 0.0
    {
        return None;
    }

    let scale_x = phys_w as f64 / viewport_w;
    let scale_y = phys_h as f64 / viewport_h;
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return None;
    }

    let mut target_w = (desired_css_w * scale_x).round().max(1.0) as u32;
    let mut target_h = (desired_css_h * scale_y).round().max(1.0) as u32;
    if let Some((max_w, max_h)) = max_phys {
        target_w = target_w.min(max_w.max(1));
        target_h = target_h.min(max_h.max(1));
    }

    if target_w.abs_diff(phys_w) <= 1 && target_h.abs_diff(phys_h) <= 1 {
        return None;
    }
    Some((target_w, target_h))
}

/// Resize the window in physical pixels so the WebView renders at least
/// `(desired_css_w, desired_css_h)` CSS pixels, handling Windows Text Scale
/// Factor, multi-monitor DPI mismatches, and content overflow.
pub fn fit_window_to_css_viewport(
    window: &tauri::WebviewWindow,
    viewport_w: f64,
    viewport_h: f64,
    desired_css_w: f64,
    desired_css_h: f64,
    recenter: bool,
) {
    let Ok(inner) = window.inner_size() else {
        return;
    };
    let max_phys = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())
        .map(|m| {
            let wa = m.work_area().size;
            (wa.width.saturating_sub(32), wa.height.saturating_sub(32))
        });

    if let Some((target_w, target_h)) = compute_fitted_physical_size(
        inner.width,
        inner.height,
        viewport_w,
        viewport_h,
        desired_css_w,
        desired_css_h,
        max_phys,
    ) {
        let _ = window.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
            target_w, target_h,
        )));
        if recenter {
            let _ = window.center();
        }
    }
}

pub fn apply_window_chrome(window: &tauri::WebviewWindow, dark: bool) {
    disable_default_context_menu(window);
    let bg = if dark {
        tauri::window::Color(10, 10, 11, 255)
    } else {
        tauri::window::Color(243, 244, 246, 255)
    };
    let _ = window.set_background_color(Some(bg));

    if let Ok(raw_hwnd) = window.hwnd() {
        let hwnd = HWND(raw_hwnd.0 as usize as *mut c_void);
        unsafe {
            let corner_pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const c_void,
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
            let dark_val: i32 = if dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
        }
    }
}

fn has_webview2_runtime() -> bool {
    let subkeys = [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
        (
            HKEY_CURRENT_USER,
            format!(r"Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
    ];

    for (root, path) in subkeys {
        let rk = RegKey::predef(root);
        if let Ok(sub) = rk.open_subkey_with_flags(&path, KEY_READ) {
            if let Ok(pv) = sub.get_value::<String, _>("pv") {
                let pv = pv.trim();
                if !pv.is_empty() && pv != "0.0.0.0" {
                    return true;
                }
            }
        }
    }
    false
}

pub fn ensure_webview2_or_prompt() -> bool {
    if has_webview2_runtime() {
        return true;
    }

    unsafe {
        let title = w!("NeatSay 安装程序");
        let text = w!("当前系统缺少 Microsoft Edge WebView2 运行时，NeatSay 无法渲染界面。\n\n是否立即打开官方下载页面？安装 WebView2 后重新运行本程序即可。");
        let res = MessageBoxW(None, text, title, MB_YESNO | MB_ICONINFORMATION);
        if res == IDYES {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                w!("https://go.microsoft.com/fwlink/p/?LinkId=2124703"),
                None,
                None,
                SW_SHOWNORMAL,
            );
        }
    }
    false
}

pub fn pick_folder_dialog(owner_hwnd: isize, initial_dir: &str) -> Result<Option<String>, String> {
    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let _guard = ComGuard(hr.is_ok());

        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("无法打开文件夹选择器: {e}"))?;

        let opts = dialog
            .GetOptions()
            .map_err(|e| format!("读取选择器选项失败: {e}"))?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .map_err(|e| format!("设置选择器选项失败: {e}"))?;

        let _ = dialog.SetTitle(w!("选择 NeatSay 安装位置"));

        let initial_path = Path::new(initial_dir.trim());
        let existing_hint = if initial_path.is_dir() {
            Some(initial_path)
        } else {
            initial_path.parent().filter(|p| p.is_dir())
        };
        if let Some(hint) = existing_hint {
            if let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(hint.as_os_str()), None)
            {
                let _ = dialog.SetFolder(&item);
            }
        }

        let owner = if owner_hwnd != 0 {
            Some(HWND(owner_hwnd as usize as *mut c_void))
        } else {
            None
        };

        match dialog.Show(owner) {
            Ok(()) => {}
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            Err(e) => return Err(format!("打开文件夹选择框失败: {e}")),
        }

        let item = dialog
            .GetResult()
            .map_err(|e| format!("获取所选路径失败: {e}"))?;
        let pwstr = item
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|e| format!("读取路径名称失败: {e}"))?;
        let path_str = pwstr
            .to_string()
            .map_err(|e| format!("路径编码转换失败: {e}"))?;
        CoTaskMemFree(Some(pwstr.0 as *const c_void));

        let normalized = normalize_picked_folder(Path::new(&path_str));
        Ok(Some(normalized.to_string_lossy().into_owned()))
    }
}

pub fn close_running_neatsay(exclude_self: bool) {
    let self_pid = std::process::id();
    let mut pids = Vec::new();

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if exe_name.eq_ignore_ascii_case(APP_EXE_NAME)
                    && (!exclude_self || entry.th32ProcessID != self_pid)
                {
                    pids.push(entry.th32ProcessID);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);

        let mut any_closed = false;
        for pid in pids {
            if let Ok(proc_handle) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)
            {
                if TerminateProcess(proc_handle, 0).is_ok() {
                    let _ = WaitForSingleObject(proc_handle, 3000);
                    any_closed = true;
                }
                let _ = CloseHandle(proc_handle);
            }
        }
        if any_closed {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn known_folder_path(folder_id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let pwstr = SHGetKnownFolderPath(folder_id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const c_void));
        s.map(PathBuf::from)
    }
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    known_folder_path(&FOLDERID_Desktop).map(|p| p.join(format!("{APP_NAME}.lnk")))
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    known_folder_path(&FOLDERID_Programs).map(|p| p.join(format!("{APP_NAME}.lnk")))
}

pub fn create_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> Result<(), String> {
    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建快捷方式目录失败: {e}"))?;
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let _guard = ComGuard(hr.is_ok());

        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("创建快捷方式对象失败: {e}"))?;
        link.SetPath(&HSTRING::from(target_exe.as_os_str()))
            .map_err(|e| format!("设置快捷方式目标失败: {e}"))?;
        link.SetWorkingDirectory(&HSTRING::from(working_dir.as_os_str()))
            .map_err(|e| format!("设置快捷方式工作目录失败: {e}"))?;
        link.SetDescription(&HSTRING::from(description))
            .map_err(|e| format!("设置快捷方式描述失败: {e}"))?;
        link.SetIconLocation(&HSTRING::from(target_exe.as_os_str()), 0)
            .map_err(|e| format!("设置快捷方式图标失败: {e}"))?;

        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("获取 IPersistFile 接口失败: {e}"))?;
        persist
            .Save(&HSTRING::from(lnk_path.as_os_str()), true)
            .map_err(|e| format!("保存快捷方式失败: {e}"))?;
    }

    Ok(())
}

/// After a self-update: refresh the version shown in "Apps & features".
/// Does nothing when NeatSay was not installed by the setup program.
pub fn update_registry_version(version: &str, exe_bytes: u64) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(UNINSTALL_REG_KEY, KEY_WRITE) else {
        return Ok(());
    };
    key.set_value("DisplayVersion", &version)
        .map_err(|e| format!("写入 DisplayVersion 失败: {e}"))?;
    key.set_value("EstimatedSize", &((exe_bytes / 1024) as u32))
        .map_err(|e| format!("写入 EstimatedSize 失败: {e}"))?;
    Ok(())
}

pub fn autostart_command(exe: &Path) -> String {
    format!("\"{}\" --autostart", exe.display())
}

pub fn set_autostart_for_exe(exe: &Path, enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let (run_key, _) = hkcu
            .create_subkey_with_flags(RUN_REG_KEY, KEY_WRITE)
            .map_err(|e| format!("打开开机自启注册表失败: {e}"))?;
        let cmd = autostart_command(exe);
        run_key
            .set_value(APP_NAME, &cmd)
            .map_err(|e| format!("写入开机自启注册表失败: {e}"))?;
    } else if let Ok(run_key) = hkcu.open_subkey_with_flags(RUN_REG_KEY, KEY_WRITE) {
        let _ = run_key.delete_value(APP_NAME);
    }
    Ok(())
}

pub fn is_autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(run_key) = hkcu.open_subkey_with_flags(RUN_REG_KEY, KEY_READ) else {
        return false;
    };
    run_key
        .get_value::<String, _>(APP_NAME)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

pub fn write_uninstall_registry(
    inst_dir: &Path,
    version: &str,
    exe_bytes: u64,
) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let exe_path = inst_dir.join(APP_EXE_NAME);
    let exe_str = exe_path.to_string_lossy();
    let dir_str = inst_dir.to_string_lossy();

    let (uninst_key, _) = hkcu
        .create_subkey_with_flags(UNINSTALL_REG_KEY, KEY_WRITE)
        .map_err(|e| format!("写入系统卸载注册表失败: {e}"))?;
    uninst_key
        .set_value("DisplayName", &APP_NAME)
        .map_err(|e| format!("写入 DisplayName 失败: {e}"))?;
    uninst_key
        .set_value("DisplayVersion", &version)
        .map_err(|e| format!("写入 DisplayVersion 失败: {e}"))?;
    uninst_key
        .set_value("Publisher", &APP_NAME)
        .map_err(|e| format!("写入 Publisher 失败: {e}"))?;
    uninst_key
        .set_value("DisplayIcon", &format!("{exe_str},0"))
        .map_err(|e| format!("写入 DisplayIcon 失败: {e}"))?;
    uninst_key
        .set_value("InstallLocation", &dir_str.as_ref())
        .map_err(|e| format!("写入 InstallLocation 失败: {e}"))?;
    uninst_key
        .set_value("UninstallString", &format!("\"{exe_str}\" --uninstall"))
        .map_err(|e| format!("写入 UninstallString 失败: {e}"))?;
    uninst_key
        .set_value("EstimatedSize", &((exe_bytes / 1024) as u32))
        .map_err(|e| format!("写入 EstimatedSize 失败: {e}"))?;
    uninst_key
        .set_value("NoModify", &1u32)
        .map_err(|e| format!("写入 NoModify 失败: {e}"))?;
    uninst_key
        .set_value("NoRepair", &1u32)
        .map_err(|e| format!("写入 NoRepair 失败: {e}"))?;

    let (app_key, _) = hkcu
        .create_subkey_with_flags(APP_REG_KEY, KEY_WRITE)
        .map_err(|e| format!("写入应用路径注册表失败: {e}"))?;
    app_key
        .set_value("", &dir_str.as_ref())
        .map_err(|e| format!("写入默认安装目录失败: {e}"))?;

    Ok(())
}

pub fn remove_shortcuts_and_registry() {
    if let Some(desktop) = desktop_shortcut_path() {
        let _ = fs::remove_file(desktop);
    }
    if let Some(start_menu) = start_menu_shortcut_path() {
        let _ = fs::remove_file(start_menu);
    }
    // Also clean legacy Start Menu subfolder if it existed
    if let Some(programs) = known_folder_path(&FOLDERID_Programs) {
        let legacy_dir = programs.join(APP_NAME);
        if legacy_dir.is_dir() {
            let _ = fs::remove_dir_all(legacy_dir);
        }
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(run_key) = hkcu.open_subkey_with_flags(RUN_REG_KEY, KEY_WRITE) {
        let _ = run_key.delete_value(APP_NAME);
    }
    let _ = hkcu.delete_subkey_all(UNINSTALL_REG_KEY);
    let _ = hkcu.delete_subkey_all(APP_VENDOR_KEY);
}

pub fn app_data_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    let roaming = std::env::var("APPDATA")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| PathBuf::from(s).join(APP_IDENTIFIER));
    let local = std::env::var("LOCALAPPDATA")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| PathBuf::from(s).join(APP_IDENTIFIER));
    (roaming, local)
}

pub fn perform_uninstall<F>(
    inst_dir: &Path,
    delete_data: bool,
    self_delete: bool,
    emit: F,
) -> Result<(), String>
where
    F: Fn(u8, &str, &str),
{
    emit(15, "停止运行中的进程", "确保主程序与托盘服务已退出");
    close_running_neatsay(self_delete);

    emit(45, "清理快捷方式与注册表", "移除桌面、开始菜单与开机自启项");
    remove_shortcuts_and_registry();

    if !self_delete {
        emit(72, "删除程序文件", "移除 NeatSay 可执行文件");
        let exe_path = inst_dir.join(APP_EXE_NAME);
        if exe_path.exists() {
            fs::remove_file(&exe_path)
                .map_err(|e| format!("无法删除主程序文件（可能仍被占用）: {e}"))?;
        }
        for path in uninstall_file_targets(inst_dir) {
            if path != exe_path && path.exists() {
                let _ = fs::remove_file(&path);
            }
        }
        if inst_dir.exists() {
            let _ = fs::remove_dir(inst_dir);
        }

        if delete_data {
            emit(90, "清除本地数据", "删除配置、词典、历史记录与缓存");
            let (roaming, local) = app_data_dirs();
            if let Some(dir) = roaming.filter(|d| d.exists()) {
                let _ = fs::remove_dir_all(dir);
            }
            if let Some(dir) = local.filter(|d| d.exists()) {
                let _ = fs::remove_dir_all(dir);
            }
        }
    } else if delete_data {
        emit(80, "清除本地配置与词典", "准备在窗口关闭后清理残余缓存");
        let (roaming, _) = app_data_dirs();
        if let Some(dir) = roaming.filter(|d| d.exists()) {
            let _ = fs::remove_dir_all(dir);
        }
    }

    // Update leftovers go regardless of "delete data": they are not user data.
    if let Some(dir) = app_data_dirs().1.map(|d| d.join("updates")).filter(|d| d.exists()) {
        let _ = fs::remove_dir_all(dir);
    }
    let _ = fs::remove_file(inst_dir.join(format!("{APP_EXE_NAME}.old")));

    emit(100, "卸载已完成", "NeatSay 已从您的设备移除");
    Ok(())
}

/// Files the uninstaller removes from the install directory.
pub fn uninstall_file_targets(inst_dir: &Path) -> Vec<PathBuf> {
    vec![
        inst_dir.join(APP_EXE_NAME),
        inst_dir.join(format!("{APP_EXE_NAME}.old")),
        inst_dir.join("uninstall.exe"),
    ]
}

pub fn schedule_self_delete(inst_dir: &Path, delete_local_webview_data: bool) {
    let mut cmds = vec!["ping 127.0.0.1 -n 3 >NUL".to_string()];
    for path in uninstall_file_targets(inst_dir) {
        cmds.push(format!("del /F /Q \"{}\"", path.display()));
    }
    cmds.push(format!("rmdir \"{}\"", inst_dir.display()));
    if delete_local_webview_data {
        let (_, local) = app_data_dirs();
        if let Some(dir) = local {
            cmds.push(format!("rmdir /S /Q \"{}\"", dir.display()));
        }
    }
    let joined = cmds.join(" & ");
    let _ = Command::new("cmd.exe")
        .arg("/C")
        .raw_arg(format!("\"{joined}\""))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn launch_installed_app(exe_path: &Path) -> Result<(), String> {
    let mut cmd = Command::new(exe_path);
    if let Some(dir) = exe_path.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("启动 NeatSay 失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_paths_include_update_leftovers() {
        let dir = Path::new(r"D:\我的 软件\NeatSay");
        let targets = uninstall_file_targets(dir);
        assert!(targets.contains(&dir.join("neatsay.exe")));
        assert!(targets.contains(&dir.join("neatsay.exe.old")));
        assert!(targets.contains(&dir.join("uninstall.exe")));
    }

    #[test]
    fn rejects_empty_and_drive_root_paths() {
        assert!(validate_install_dir("").is_err());
        assert!(validate_install_dir("   ").is_err());
        assert!(validate_install_dir(r"C:\").is_err());
        assert!(validate_install_dir("relative/path").is_err());
    }

    #[test]
    fn validates_writable_temp_subfolder() {
        let base = std::env::temp_dir().join(format!("neatsay_test_{}", std::process::id()));
        let res = validate_install_dir(&base.to_string_lossy());
        assert!(res.is_ok());
        assert_eq!(res.unwrap(), base);
    }

    #[test]
    fn normalizes_picked_folder_name() {
        assert_eq!(
            normalize_picked_folder(Path::new(r"D:\Apps")),
            PathBuf::from(r"D:\Apps\NeatSay")
        );
        assert_eq!(
            normalize_picked_folder(Path::new(r"D:\Apps\neatsay")),
            PathBuf::from(r"D:\Apps\neatsay")
        );
    }

    #[test]
    fn parses_payload_header_correctly() {
        assert!(parse_payload_header(&[1, 2, 3]).is_err());
        assert!(parse_payload_header(&0u64.to_le_bytes()).is_err());

        let mut buf = Vec::new();
        buf.extend_from_slice(&12345u64.to_le_bytes());
        buf.extend_from_slice(&[0xaa, 0xbb, 0xcc]);
        let (sz, rest) = parse_payload_header(&buf).unwrap();
        assert_eq!(sz, 12345);
        assert_eq!(rest, &[0xaa, 0xbb, 0xcc]);
    }

    #[test]
    fn autostart_command_quotes_exe_and_appends_flag() {
        let cmd = autostart_command(Path::new(r"C:\Program Files\NeatSay\neatsay.exe"));
        assert_eq!(
            cmd,
            "\"C:\\Program Files\\NeatSay\\neatsay.exe\" --autostart"
        );
    }

    #[test]
    fn fitted_physical_size_handles_scaling_and_clamping() {
        // Normal 100% and 125% display scaling: viewport already matches desired -> no-op
        assert_eq!(
            compute_fitted_physical_size(480, 368, 480.0, 368.0, 480.0, 368.0, Some((1888, 1008))),
            None
        );
        assert_eq!(
            compute_fitted_physical_size(600, 460, 480.0, 368.0, 480.0, 368.0, Some((1888, 1008))),
            None
        );

        // 125% TextScaleFactor or DPI mismatch: 480x368 physical window with 384x294.4 CSS viewport
        assert_eq!(
            compute_fitted_physical_size(480, 368, 384.0, 294.4, 480.0, 368.0, Some((1888, 1008))),
            Some((600, 460))
        );

        // 125% display scaling + 125% TextScaleFactor (effective 1.5625x)
        assert_eq!(
            compute_fitted_physical_size(600, 460, 384.0, 294.4, 480.0, 368.0, Some((1888, 1008))),
            Some((750, 575))
        );

        // Clamped to monitor work area on small screens
        assert_eq!(
            compute_fitted_physical_size(480, 368, 240.0, 184.0, 480.0, 368.0, Some((800, 600))),
            Some((800, 600))
        );
    }
}
