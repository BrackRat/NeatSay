pub(crate) use neatsay_agents as agents;
mod app_icons;
mod audio;
pub(crate) use neatsay_models::{models, styles};
pub(crate) use neatsay_pipeline as pipeline;
mod platform;
mod storage;
mod style_select;
mod updater;
mod commands;
mod dictation;
mod events;
mod hotkey;
mod overlay;
mod rewrite;
mod state;
mod tray;

use crate::state::{SharedState, TriggerSource, needs_claim, claim_trigger};
use crate::tray::{TRAY_MANAGE_STYLES, tray_style_from_id, TrayStyleMenu, fill_tray_style_menu, show_main_window, set_default_style_from_tray};
use crate::hotkey::{dispatch_hotkey_event, log_hotkey};
use crate::models::{
    OverlayPayload, OverlayState,
};
use crate::platform::{
    ensure_overlay_topmost, start_hotkey_listener, HotkeyControl,
    HotkeyEvent,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use crate::style_select::DictationStyle;
use crate::storage::{
    backfill_hours_from_history, backfill_stats_from_history, Storage,
};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WebviewWindowBuilder, WindowEvent};

pub(crate) const AGENT_HOST: neatsay_agents::ProcessHost = neatsay_agents::ProcessHost {
    find_command: platform::find_command,
    agent_command: platform::agent_command,
    adopt_child: platform::adopt_agent_child,
};

fn is_silent_launch<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|arg| matches!(arg.as_ref(), "--autostart" | "--silent"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--uninstall") {
        platform::windows::install::uninstaller::run_uninstaller();
        return;
    }

    // Relaunched by a self-update: let the old process exit (and release the
    // single-instance lock) before starting.
    if let Some(pid) = updater::apply::parse_wait_pid(std::env::args()) {
        platform::wait_for_pid_exit(pid, 10_000);
    }

    tauri::Builder::default()
        // Must be registered first: a second launch just surfaces the running window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_silent_launch(args.iter()) {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        }))
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("无法获取应用数据目录: {e}"))?;
            let storage = Storage::new(data_dir)?;
            #[allow(unused_mut)]
            let mut config = storage.load_config();
            #[cfg(not(debug_assertions))]
            {
                let reg_autostart = platform::is_autostart_enabled();
                if config.autostart != reg_autostart {
                    config.autostart = reg_autostart;
                    if storage.config_path().exists() {
                        let _ = storage.save_config(&config);
                    }
                }
                if config.autostart {
                    let _ = platform::set_autostart(true);
                }
            }
            let (whats_new_from, record_version) =
                updater::whats_new_from(&config.last_seen_version, updater::runtime::CURRENT_VERSION);
            if record_version {
                config.last_seen_version = updater::runtime::CURRENT_VERSION.to_string();
                if storage.config_path().exists() {
                    let _ = storage.save_config(&config);
                }
            }
            let updates_dir = app
                .path()
                .app_local_data_dir()
                .map_err(|e| format!("无法获取本地数据目录: {e}"))?
                .join("updates");
            let updater_state = updater::runtime::UpdaterState::new(updates_dir, whats_new_from);
            updater_state.load_cache();
            app.manage(updater_state);
            let mut history = storage.load_history();
            let dictionary = storage.load_dictionary();
            let mut daily_stats = storage.load_daily_stats();
            if daily_stats.is_empty() && !history.is_empty() {
                daily_stats = backfill_stats_from_history(&history);
                let _ = storage.save_daily_stats(&daily_stats);
            } else if backfill_hours_from_history(&mut daily_stats, &history) {
                let _ = storage.save_daily_stats(&daily_stats);
            }
            commands::config::apply_history_retention(&storage, &mut history, config.history_retention_days);

            let icons_dir = storage
                .history_path()
                .parent()
                .map(|d| d.join("icons"))
                .unwrap_or_else(|| std::env::temp_dir().join("neatsay-icons"));
            let (hotkey_ctrl, hotkey_rx) =
                start_hotkey_listener(config.hotkey.clone(), config.trigger_mode)?;
            hotkey_ctrl.set_style_keys_enabled(config.style_hotkeys_enabled && !config.skip_polish);

            let shared = Arc::new(SharedState {
                storage,
                config: std::sync::Mutex::new(config),
                history: std::sync::Mutex::new(history),
                dictionary: std::sync::Mutex::new(dictionary),
                daily_stats: std::sync::Mutex::new(daily_stats),
                recorder: std::sync::Mutex::new(None),
                live: std::sync::Mutex::new(None),
                last_audio: std::sync::Mutex::new(None),
                last_raw_text: std::sync::Mutex::new(None),
                last_failed_item_id: std::sync::Mutex::new(None),
                hotkey_ctrl,
                is_recording: AtomicBool::new(false),
                is_processing: AtomicBool::new(false),
                recording_gen: AtomicU64::new(0),
                init_abort: std::sync::Mutex::new(None),
                pipeline_gen: AtomicU64::new(0),
                active_pipeline: std::sync::Mutex::new(None),
                overlay_gen: AtomicU64::new(0),
                overlay_acked_gen: AtomicU64::new(0),
                overlay_payload: std::sync::Mutex::new(OverlayPayload::default()),
                window_flip_armed: AtomicBool::new(false),
                rehearsal_source: std::sync::Mutex::new(None),
                press_in_guide: AtomicBool::new(false),
                press_can_flip: AtomicBool::new(false),
                last_trigger: std::sync::Mutex::new((0, TriggerSource::Hook)),
                dictation: std::sync::Mutex::new(DictationStyle::default()),
                last_dictation: std::sync::Mutex::new(None),
                rewrite: std::sync::Mutex::new(None),
                last_rewrite: std::sync::Mutex::new(None),
                overlay_hover: AtomicBool::new(false),
                overlay_hover_left_at: AtomicU64::new(0),
                icons: app_icons::IconCache::new(icons_dir),
                agents: std::sync::Mutex::new(Vec::new()),
                agent: crate::agents::runtime::AgentRuntime::with_host(AGENT_HOST),
                agent_job: std::sync::Mutex::new(None),
                agent_panel: AtomicBool::new(false),
                agent_view: std::sync::Mutex::new(None),
                last_agent_job: std::sync::Mutex::new(None),
                press_scene: std::sync::Mutex::new(None),
                flip_refused: std::sync::atomic::AtomicU32::new(0),
                rehearsal: std::sync::Mutex::new(None),
                rehearsal_press: std::sync::Mutex::new(None),
                pending_initial_show: AtomicBool::new(!is_silent_launch(std::env::args())),
            });

            app.manage(shared.clone());
            {
                // Delay background agent detection & UIA warm-up so they don't compete with
                // WebView2 cold start for CPU/disk/Windows Defender.
                let (app_a, state_a) = (app.handle().clone(), shared.clone());
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    crate::commands::agents::refresh_agents(&app_a, &state_a).await;
                    let _ = tauri::async_runtime::spawn_blocking(platform::warm_up_scene).await;
                    let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
                    loop {
                        tick.tick().await;
                        state_a.agent.reap_idle(crate::agents::runtime::now_ms());
                    }
                });
            }
            // Windows are `create: false` in tauri.conf.json and built only now: Tauri
            // builds config windows before this closure runs, and a page that invokes a
            // command before `SharedState` is managed gets "state not managed" and never
            // leaves its loading screen.
            // Only build `"main"` synchronously here; `"overlay"` is created lazily after
            // `"main"` reveals (or on first hotkey press) so two WebView2 renderers don't
            // race during startup.
            let initial_bg = {
                if shared.config.lock().unwrap().theme == crate::models::ThemeMode::Light {
                    tauri::window::Color(0xF3, 0xF4, 0xF6, 0xFF)
                } else {
                    tauri::window::Color(0x0A, 0x0A, 0x0B, 0xFF)
                }
            };
            if let Some(main_cfg) = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .cloned()
            {
                WebviewWindowBuilder::from_config(app.handle(), &main_cfg)?
                    .background_color(initial_bg)
                    .build()?;
            }
            updater::runtime::spawn_update_loop(app.handle().clone());
            // Screenshots handed to agents last only for their session; none survive a restart.
            std::thread::spawn(|| {
                let _ = std::fs::remove_dir_all(crate::agents::attention::root());
            });

            // Tray setup
            let open_item = MenuItem::with_id(app, "open", "打开 NeatSay", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出 NeatSay", true, None::<&str>)?;
            let tray_config = shared.config.lock().unwrap().clone();
            let style_menu = Submenu::with_items(app, "润色风格", true, &[])?;
            fill_tray_style_menu(app.handle(), &style_menu, &tray_config)?;
            app.manage(TrayStyleMenu(style_menu.clone()));
            let sep = PredefinedMenuItem::separator(app)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &style_menu, &sep, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("NeatSay — AI 语音输入")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main_window(app),
                    "quit" => {
                        app.exit(0);
                    }
                    TRAY_MANAGE_STYLES => {
                        show_main_window(app);
                        let _ = app.emit(crate::events::NAVIGATE, "styles");
                    }
                    other => {
                        let config = app.state::<Arc<SharedState>>().config.lock().unwrap().clone();
                        if let Some(style) = tray_style_from_id(&config, other) {
                            set_default_style_from_tray(app, style);
                        }
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            // Main window close -> hide to tray; keep hidden when launched silently at boot.
            if let Some(main_win) = app.get_webview_window("main") {
                platform::prepare_webview_window(&main_win);
                let win_clone = main_win.clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
                // Frontend calls `reveal_main_window` after its first painted frame to avoid
                // flashing a blank WebView2 surface; fall back after 3s if it ever stalls.
                if shared.pending_initial_show.load(Ordering::SeqCst) {
                    let app_show = app.handle().clone();
                    let state_show = shared.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        if state_show.pending_initial_show.swap(false, Ordering::SeqCst) {
                            if let Some(win) = app_show.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                            let _ = crate::overlay::ensure_overlay_window(&app_show);
                        }
                    });
                } else {
                    // Silent/autostart launch: pre-warm the overlay in the background.
                    let app_ov = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let _ = crate::overlay::ensure_overlay_window(&app_ov);
                    });
                }
            }

            // Topmost keepalive while actively recording or polishing so taskbar clicks or
            // OS/antivirus toasts never bury the live capsule.
            let app_keepalive = app.handle().clone();
            let state_keepalive = shared.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    let active_overlay = (state_keepalive.is_recording.load(Ordering::SeqCst)
                        || state_keepalive.is_processing.load(Ordering::SeqCst))
                        && matches!(
                            state_keepalive.overlay_payload.lock().unwrap().state,
                            OverlayState::Listening | OverlayState::Polishing
                        );
                    if active_overlay {
                        if let Some(overlay) = app_keepalive.get_webview_window("overlay") {
                            let ov_main = overlay.clone();
                            let st_main = state_keepalive.clone();
                            let _ = overlay.run_on_main_thread(move || {
                                if matches!(
                                    st_main.overlay_payload.lock().unwrap().state,
                                    OverlayState::Listening | OverlayState::Polishing
                                ) {
                                    ensure_overlay_topmost(&ov_main);
                                }
                            });
                        }
                    }
                }
            });

            // Spawn hotkey event loop
            let app_handle = app.handle().clone();
            let state_clone = shared.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let evt = {
                        let rx = &hotkey_rx;
                        rx.try_recv()
                    };
                    match evt {
                        Ok(HotkeyEvent::Diag(msg)) => {
                            log_hotkey(&state_clone, &format!("diag: {msg}"));
                        }
                        Ok(e) => {
                            if needs_claim(&e)
                                && !claim_trigger(&state_clone, TriggerSource::Hook)
                            {
                                log_hotkey(&state_clone, &format!("{:?} dup", e));
                                continue;
                            }
                            log_hotkey(&state_clone, &format!("{:?}", e));
                            dispatch_hotkey_event(&app_handle, &state_clone, e);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            tokio::time::sleep(Duration::from_millis(12)).await;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            });

            // Started fine: drop what the previous version left behind.
            updater::apply::cleanup_on_start(app.handle());
            updater::apply::spawn_apply_loop(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::agents::list_agents,
            commands::agents::prepare_agent_adapter,
            commands::agents::remove_agent_adapter,
            commands::agents::clear_agent_adapters,
            commands::agents::agent_adapters_size,
            commands::agents::agent_answer_permission,
            commands::agents::agent_cancel,
            commands::agents::agent_close,
            commands::rehearsal::set_rehearsal,
            commands::rehearsal::rehearsal_show,
            commands::rehearsal::rehearsal_close,
            commands::misc::reveal_file,
            commands::config::get_bootstrap_state,
            commands::config::list_microphones,
            commands::config::save_config,
            commands::provider::test_provider_connection,
            commands::provider::fetch_provider_models,
            commands::provider::doubao_default_params,
            commands::dictionary::add_dictionary_word,
            commands::dictionary::remove_dictionary_word,
            commands::history::delete_history_item,
            commands::history::clear_history,
            commands::history::repolish_history_item,
            commands::history::retry_history_item,
            commands::hotkey::set_hotkey_capture_mode,
            commands::hotkey::trigger_webview_hotkey,
            commands::misc::copy_text,
            commands::misc::reveal_main_window,
            commands::overlay::dismiss_overlay,
            commands::overlay::get_overlay_state,
            commands::overlay::ack_overlay_state,
            commands::dictation::cancel_dictation,
            commands::misc::open_url,
            commands::dictation::retry_last_dictation,
            commands::dictation::select_dictation_style,
            commands::dictation::list_recent_apps,
            commands::overlay::set_overlay_hover,
            commands::overlay::set_overlay_region,
            commands::dictation::get_app_icons,
            commands::dictation::remember_app_style,
            commands::dictation::start_manual_dictation,
            commands::dictation::stop_manual_dictation,
            commands::config::export_backup,
            commands::config::import_backup,
            updater::runtime::get_update_status,
            updater::runtime::check_for_updates,
            updater::runtime::get_release_notes,
            updater::runtime::ack_whats_new,
            updater::apply::install_update_now,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NeatSay");
}

#[cfg(test)]
mod tests {
    use super::is_silent_launch;
    #[test]
    fn silent_launch_detects_autostart_and_silent_flags() {
        assert!(is_silent_launch(["neatsay.exe", "--autostart"]));
        assert!(is_silent_launch(["neatsay.exe", "--silent"]));
        assert!(!is_silent_launch(["neatsay.exe"]));
        assert!(!is_silent_launch(["neatsay.exe", "--other"]));
    }

}
