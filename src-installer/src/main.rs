#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src-tauri/src/platform/windows/install/ops.rs"]
mod install_ops;

use serde::Serialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};

static PAYLOAD: &[u8] = include_bytes!("../payload/neatsay.exe.br");

#[derive(Serialize)]
struct SetupStateDto {
    mode: &'static str,
    version: &'static str,
    default_dir: String,
    existing_install: Option<install_ops::ExistingInstall>,
    payload_size_bytes: u64,
}

#[derive(Clone, Serialize)]
struct SetupDonePayload {
    ok: bool,
    error: Option<String>,
}

fn emit_progress(app: &AppHandle, percent: u8, stage: &str, detail: &str) {
    let _ = app.emit(
        "setup-progress",
        install_ops::SetupProgress {
            percent,
            stage: stage.to_string(),
            detail: detail.to_string(),
        },
    );
}

#[tauri::command]
fn get_setup_state() -> SetupStateDto {
    let payload_size_bytes = install_ops::parse_payload_header(PAYLOAD)
        .map(|(sz, _)| sz)
        .unwrap_or(0);
    SetupStateDto {
        mode: "install",
        version: env!("CARGO_PKG_VERSION"),
        default_dir: install_ops::default_install_dir()
            .to_string_lossy()
            .into_owned(),
        existing_install: install_ops::detect_existing_install(),
        payload_size_bytes,
    }
}

#[tauri::command]
fn show_setup_window(
    window: tauri::WebviewWindow,
    viewport_w: Option<f64>,
    viewport_h: Option<f64>,
    desired_w: Option<f64>,
    desired_h: Option<f64>,
) {
    install_ops::apply_window_chrome(&window, true);
    if let (Some(vw), Some(vh), Some(dw), Some(dh)) = (viewport_w, viewport_h, desired_w, desired_h) {
        install_ops::fit_window_to_css_viewport(&window, vw, vh, dw, dh, true);
    }
    let _ = window.show();
    let _ = window.set_focus();
}

#[tauri::command]
fn fit_setup_window(
    window: tauri::WebviewWindow,
    viewport_w: f64,
    viewport_h: f64,
    desired_w: f64,
    desired_h: f64,
) {
    install_ops::fit_window_to_css_viewport(&window, viewport_w, viewport_h, desired_w, desired_h, false);
}

#[tauri::command]
fn minimize_setup_window(window: tauri::WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
fn close_setup_window(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
async fn pick_install_dir(
    window: tauri::WebviewWindow,
    current_dir: String,
) -> Result<Option<String>, String> {
    let owner_hwnd = window.hwnd().map(|h| h.0 as usize as isize).unwrap_or(0);
    tauri::async_runtime::spawn_blocking(move || {
        install_ops::pick_folder_dialog(owner_hwnd, &current_dir)
    })
    .await
    .map_err(|e| format!("目录选择器执行失败: {e}"))?
}

fn run_install_pipeline(
    app: &AppHandle,
    install_dir: &str,
    create_desktop_shortcut: bool,
    autostart: bool,
) -> Result<(), String> {
    emit_progress(app, 5, "检查安装路径", install_dir);
    let target_dir = install_ops::validate_install_dir(install_dir)?;
    fs::create_dir_all(&target_dir).map_err(|e| format!("创建安装目录失败: {e}"))?;

    emit_progress(app, 10, "检查运行中的 NeatSay", "确保覆盖写入不被文件锁占用");
    install_ops::close_running_neatsay(false);

    let (total_bytes, brotli_slice) = install_ops::parse_payload_header(PAYLOAD)?;
    let tmp_exe = target_dir.join("neatsay.exe.tmp");
    let final_exe = target_dir.join(install_ops::APP_EXE_NAME);

    {
        let mut out =
            File::create(&tmp_exe).map_err(|e| format!("创建目标程序文件失败: {e}"))?;
        let mut decoder = brotli_decompressor::Decompressor::new(brotli_slice, 65536);
        let mut buf = vec![0u8; 65536];
        let mut written: u64 = 0;
        let mut last_emit_bytes: u64 = 0;

        emit_progress(
            app,
            12,
            "正在解压并写入主程序",
            &format!("0.0 MB / {:.1} MB", total_bytes as f64 / (1024.0 * 1024.0)),
        );

        loop {
            let n = decoder
                .read(&mut buf)
                .map_err(|e| format!("解压安装数据失败: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("写入程序文件失败: {e}"))?;
            written += n as u64;

            if written - last_emit_bytes >= 512 * 1024 || written == total_bytes {
                last_emit_bytes = written;
                let ratio = (written as f64 / total_bytes as f64).clamp(0.0, 1.0);
                let pct = 12 + (ratio * 70.0).round() as u8;
                emit_progress(
                    app,
                    pct.min(82),
                    "正在写入主程序",
                    &format!(
                        "{:.1} MB / {:.1} MB",
                        written as f64 / (1024.0 * 1024.0),
                        total_bytes as f64 / (1024.0 * 1024.0)
                    ),
                );
            }
        }
        out.flush()
            .map_err(|e| format!("刷新磁盘缓冲区失败: {e}"))?;
    }

    if final_exe.exists() {
        if let Err(e) = fs::remove_file(&final_exe) {
            let _ = fs::remove_file(&tmp_exe);
            return Err(format!("旧版本程序文件被占用，请先完全退出 NeatSay 后重试（{e}）"));
        }
    }
    fs::rename(&tmp_exe, &final_exe).map_err(|e| {
        let _ = fs::remove_file(&tmp_exe);
        format!("重命名程序文件失败: {e}")
    })?;

    // Remove legacy NSIS uninstaller if upgrading from an older NSIS install
    let legacy_uninst = target_dir.join("uninstall.exe");
    if legacy_uninst.exists() {
        let _ = fs::remove_file(&legacy_uninst);
    }

    emit_progress(app, 88, "创建快捷方式", "添加到开始菜单与桌面");
    if let Some(start_lnk) = install_ops::start_menu_shortcut_path() {
        install_ops::create_shortcut(
            &start_lnk,
            &final_exe,
            &target_dir,
            "NeatSay — AI 语音输入",
        )?;
    }
    if create_desktop_shortcut {
        if let Some(desktop_lnk) = install_ops::desktop_shortcut_path() {
            install_ops::create_shortcut(
                &desktop_lnk,
                &final_exe,
                &target_dir,
                "NeatSay — AI 语音输入",
            )?;
        }
    }

    emit_progress(app, 95, "注册系统信息", "配置 Windows 应用列表与系统选项");
    install_ops::write_uninstall_registry(&target_dir, env!("CARGO_PKG_VERSION"), total_bytes)?;
    install_ops::set_autostart_for_exe(&final_exe, autostart)?;

    emit_progress(app, 100, "安装已完成", "NeatSay 已就绪");
    Ok(())
}

#[tauri::command]
fn start_install(
    app: AppHandle,
    install_dir: String,
    create_desktop_shortcut: bool,
    autostart: bool,
) {
    let app_handle = app.clone();
    std::thread::spawn(move || {
        match run_install_pipeline(
            &app_handle,
            &install_dir,
            create_desktop_shortcut,
            autostart,
        ) {
            Ok(()) => {
                let _ = app_handle.emit(
                    "setup-done",
                    SetupDonePayload {
                        ok: true,
                        error: None,
                    },
                );
            }
            Err(err) => {
                let _ = app_handle.emit(
                    "setup-done",
                    SetupDonePayload {
                        ok: false,
                        error: Some(err),
                    },
                );
            }
        }
    });
}

#[tauri::command]
fn start_uninstall(app: AppHandle, install_dir: String, delete_data: bool) {
    let dir = PathBuf::from(install_dir.trim());
    let app_handle = app.clone();
    std::thread::spawn(move || {
        let res = install_ops::perform_uninstall(&dir, delete_data, false, |percent, stage, detail| {
            emit_progress(&app_handle, percent, stage, detail);
        });
        match res {
            Ok(()) => {
                let _ = app_handle.emit(
                    "setup-done",
                    SetupDonePayload {
                        ok: true,
                        error: None,
                    },
                );
            }
            Err(err) => {
                let _ = app_handle.emit(
                    "setup-done",
                    SetupDonePayload {
                        ok: false,
                        error: Some(err),
                    },
                );
            }
        }
    });
}

#[tauri::command]
fn launch_app(app: AppHandle, install_dir: String) -> Result<(), String> {
    let exe = PathBuf::from(install_dir.trim()).join(install_ops::APP_EXE_NAME);
    install_ops::launch_installed_app(&exe)?;
    app.exit(0);
    Ok(())
}

fn main() {
    if !install_ops::ensure_webview2_or_prompt() {
        return;
    }

    tauri::Builder::default()
        .setup(|app| {
            if let Some(win) = app.get_webview_window("installer") {
                install_ops::apply_window_chrome(&win, true);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_setup_state,
            show_setup_window,
            fit_setup_window,
            minimize_setup_window,
            close_setup_window,
            pick_install_dir,
            start_install,
            start_uninstall,
            launch_app,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NeatSay Setup");
}
