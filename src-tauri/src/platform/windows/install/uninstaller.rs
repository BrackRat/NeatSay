//! The uninstaller UI: the installed app run with `--uninstall`.

use super::ops as install_ops;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};

struct PendingSelfDelete {
    inst_dir: PathBuf,
    delete_local_data: bool,
}

struct UninstallerState {
    install_dir: PathBuf,
    pending: Mutex<Option<PendingSelfDelete>>,
}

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

#[tauri::command]
fn get_setup_state(state: State<'_, UninstallerState>) -> SetupStateDto {
    let dir = state.install_dir.to_string_lossy().into_owned();
    SetupStateDto {
        mode: "uninstall",
        version: env!("CARGO_PKG_VERSION"),
        default_dir: dir.clone(),
        existing_install: Some(install_ops::ExistingInstall {
            install_dir: dir,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }),
        payload_size_bytes: 0,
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
fn start_uninstall(
    app: AppHandle,
    state: State<'_, UninstallerState>,
    install_dir: String,
    delete_data: bool,
) {
    let dir = PathBuf::from(install_dir.trim());
    let target_dir = if dir.as_os_str().is_empty() {
        state.install_dir.clone()
    } else {
        dir
    };
    let app_handle = app.clone();
    std::thread::spawn(move || {
        let res = install_ops::perform_uninstall(
            &target_dir,
            delete_data,
            true,
            |percent, stage, detail| {
                let _ = app_handle.emit(
                    "setup-progress",
                    install_ops::SetupProgress {
                        percent,
                        stage: stage.to_string(),
                        detail: detail.to_string(),
                    },
                );
            },
        );
        match res {
            Ok(()) => {
                let st = app_handle.state::<UninstallerState>();
                *st.pending.lock().unwrap() = Some(PendingSelfDelete {
                    inst_dir: target_dir,
                    delete_local_data: delete_data,
                });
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

pub fn run_uninstaller() {
    let install_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(install_ops::default_install_dir);

    let mut ctx = tauri::generate_context!();
    ctx.config_mut().app.windows.clear();

    let app = tauri::Builder::default()
        .manage(UninstallerState {
            install_dir,
            pending: Mutex::new(None),
        })
        .setup(|app| {
            let win = WebviewWindowBuilder::new(
                app,
                "uninstaller",
                WebviewUrl::App("installer.html?mode=uninstall".into()),
            )
            .title("卸载 NeatSay")
            .inner_size(480.0, 324.0)
            .resizable(false)
            .decorations(false)
            .center()
            .visible(false)
            .build()?;

            install_ops::apply_window_chrome(&win, true);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_setup_state,
            show_setup_window,
            fit_setup_window,
            minimize_setup_window,
            close_setup_window,
            start_uninstall,
        ])
        .build(ctx)
        .expect("failed to build NeatSay uninstaller");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            let pending = {
                let st = app_handle.state::<UninstallerState>();
                let val = st.pending.lock().unwrap().take();
                val
            };
            if let Some(pending) = pending {
                install_ops::schedule_self_delete(&pending.inst_dir, pending.delete_local_data);
            }
        }
    });
}
