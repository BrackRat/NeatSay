//! Tray icon menu and its style submenu.

use crate::hotkey::log_hotkey;
use crate::models::{AppConfig, PolishStyle};
use crate::state::SharedState;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::menu::{CheckMenuItem, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder};

use crate::styles;

/// Tray menu id prefix for a style in the "润色风格" submenu.
pub(crate) const TRAY_STYLE_PREFIX: &str = "style:";
pub(crate) const TRAY_MANAGE_STYLES: &str = "styles-manage";

/// What the tray's style submenu lists: the quick-switch styles, then the
/// default style when it is not one of them. (menu id, label, checked)
pub(crate) fn tray_style_entries(config: &AppConfig) -> Vec<(String, String, bool)> {
    let mut ids = styles::quick(&config.styles, config.quick_count);
    if !ids.contains(&config.polish_style) {
        ids.push(config.polish_style.clone());
    }
    ids.into_iter()
        .map(|id| {
            (
                format!("{TRAY_STYLE_PREFIX}{}", id.as_str()),
                styles::display_name(&config.styles, &id),
                id == config.polish_style,
            )
        })
        .collect()
}

/// The style a tray menu id stands for, if it names one in the library.
pub(crate) fn tray_style_from_id(config: &AppConfig, menu_id: &str) -> Option<PolishStyle> {
    let id = menu_id.strip_prefix(TRAY_STYLE_PREFIX)?;
    styles::find(&config.styles, &PolishStyle::new(id)).map(|d| d.id.clone())
}

/// The tray's style submenu, rebuilt whenever the config changes.
pub(crate) struct TrayStyleMenu(pub(crate) Submenu<tauri::Wry>);

pub(crate) fn fill_tray_style_menu(
    app: &AppHandle,
    menu: &Submenu<tauri::Wry>,
    config: &AppConfig,
) -> tauri::Result<()> {
    for item in menu.items()? {
        menu.remove(&item)?;
    }
    let entries = tray_style_entries(config);
    let quick_len = styles::quick(&config.styles, config.quick_count).len();
    for (i, (id, label, checked)) in entries.into_iter().enumerate() {
        if quick_len > 0 && i == quick_len {
            menu.append(&PredefinedMenuItem::separator(app)?)?;
        }
        menu.append(&CheckMenuItem::with_id(
            app,
            id,
            label,
            true,
            checked,
            None::<&str>,
        )?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        TRAY_MANAGE_STYLES,
        "管理风格…",
        true,
        None::<&str>,
    )?)?;
    Ok(())
}

/// Keep the tray's style list and check mark in step with the config.
pub(crate) fn sync_tray_styles(app: &AppHandle, config: &AppConfig) {
    if let Some(menu) = app.try_state::<TrayStyleMenu>() {
        let _ = fill_tray_style_menu(app, &menu.0, config);
    }
}

pub(crate) fn show_main_window(app: &AppHandle) {
    show_main_window_at(app, None);
}

/// Shows the `"main"` window, creating it on demand if it was closed to save memory.
/// If `navigate` is given, switches to that tab immediately or once the new window paints.
pub(crate) fn show_main_window_at(app: &AppHandle, navigate: Option<&str>) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        if let Some(target) = navigate {
            let _ = app.emit_to("main", crate::events::NAVIGATE, target);
        }
        return;
    }

    let state = app.state::<Arc<SharedState>>();
    if let Some(target) = navigate {
        *state.pending_navigate.lock().unwrap() = Some(target.to_string());
    }
    state.pending_initial_show.store(true, Ordering::SeqCst);

    let initial_bg = if state.config.lock().unwrap().theme == crate::models::ThemeMode::Light {
        tauri::window::Color(0xF3, 0xF4, 0xF6, 0xFF)
    } else {
        tauri::window::Color(0x0A, 0x0A, 0x0B, 0xFF)
    };
    let Some(main_cfg) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
    else {
        return;
    };
    // Build off the main thread: Tauri's WebviewWindowBuilder::build() can deadlock
    // on Windows when invoked synchronously from event handlers (e.g. tray menu/click).
    let app_build = app.clone();
    let state_show = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let win = match WebviewWindowBuilder::from_config(&app_build, &main_cfg).and_then(|b| {
            let b = b.background_color(initial_bg);
            #[cfg(target_os = "macos")]
            let b = b
                .decorations(true)
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true);
            b.build()
        }) {
            Ok(w) => w,
            Err(_) => {
                if let Some(w) = app_build.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                return;
            }
        };
        crate::platform::prepare_webview_window(&win);

        // Frontend calls `reveal_main_window` after its first painted frame to avoid
        // flashing a blank WebView2 surface; fall back after 3s if it ever stalls.
        tokio::time::sleep(Duration::from_secs(3)).await;
        if state_show.pending_initial_show.swap(false, Ordering::SeqCst) {
            if let Some(win) = app_build.get_webview_window("main") {
                let _ = win.show();
                let _ = win.set_focus();
            }
            if let Some(target) = state_show.pending_navigate.lock().unwrap().take() {
                let _ = app_build.emit_to("main", crate::events::NAVIGATE, target);
            }
        }
    });
}

/// Tray pick: changes the saved default style, like the settings page does.
pub(crate) fn set_default_style_from_tray(app: &AppHandle, style: PolishStyle) {
    let state = app.state::<Arc<SharedState>>();
    let config = {
        let mut cfg = state.config.lock().unwrap();
        cfg.polish_style = style;
        if let Err(err) = state.storage.save_config(&cfg) {
            log_hotkey(&state, &format!("tray style save failed: {err}"));
        }
        cfg.clone()
    };
    let _ = app.emit(crate::events::CONFIG_UPDATED, &config);
    sync_tray_styles(app, &config);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppConfig, PolishStyle};

    fn user(id: &str, name: &str) -> crate::models::StyleDef {
        crate::models::StyleDef {
            id: PolishStyle::new(id),
            name: name.into(),
            prompt: String::new(),
        }
    }

    #[test]
    fn tray_lists_quick_styles_then_an_outside_default() {
        let mut cfg = AppConfig::default();
        cfg.styles.insert(0, user("u-1", "邮件"));
        cfg.styles.push(user("u-2", "代码"));
        cfg.polish_style = PolishStyle::Natural;
        let entries = tray_style_entries(&cfg);
        let labels: Vec<&str> = entries.iter().map(|(_, l, _)| l.as_str()).collect();
        assert_eq!(labels, vec!["邮件", "轻度清理", "自然书面", "精炼要点"]);
        assert_eq!(entries.iter().filter(|(_, _, c)| *c).count(), 1);
        assert!(entries[2].2, "the default is checked");

        cfg.polish_style = PolishStyle::new("u-2");
        let entries = tray_style_entries(&cfg);
        assert_eq!(entries.len(), 5, "default outside the quick four is added");
        assert_eq!(entries[4].1, "代码");
        assert!(entries[4].2);

        cfg.quick_count = 2;
        let entries = tray_style_entries(&cfg);
        let labels: Vec<&str> = entries.iter().map(|(_, l, _)| l.as_str()).collect();
        assert_eq!(labels, vec!["邮件", "轻度清理", "代码"]);
    }

    #[test]
    fn tray_ids_map_back_to_styles() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件"));
        for (id, _, _) in tray_style_entries(&cfg) {
            assert!(tray_style_from_id(&cfg, &id).is_some(), "{id}");
        }
        assert_eq!(
            tray_style_from_id(&cfg, "style:u-1"),
            Some(PolishStyle::new("u-1"))
        );
        assert_eq!(tray_style_from_id(&cfg, "style:u-gone"), None);
        assert_eq!(tray_style_from_id(&cfg, "open"), None);
    }
}
