//! Which style a dictation uses, and how it is shown.

use crate::hotkey::log_hotkey;
use crate::models::{AppConfig, HistoryItem, PolishStyle};
use crate::overlay::{listening_payload, show_overlay};
use crate::state::SharedState;
use crate::style_select::AppIdentity;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

use crate::styles;

/// The config the pipeline runs with: everything as saved, except this dictation's style.
pub(crate) fn config_for_style(config: &AppConfig, style: PolishStyle) -> AppConfig {
    let mut out = config.clone();
    out.polish_style = style;
    out
}

/// Display name of a style.
pub(crate) fn style_label(style: &PolishStyle, config: &AppConfig) -> String {
    styles::display_name(&config.styles, style)
}

/// Style and app to reuse when re-running a history item.
pub(crate) fn retry_context(item: &HistoryItem) -> (PolishStyle, Option<AppIdentity>) {
    let app = item
        .app_exe
        .as_ref()
        .filter(|e| !e.is_empty())
        .map(|exe| AppIdentity {
            exe: exe.clone(),
            display_name: item
                .app_name
                .clone()
                .unwrap_or_else(|| exe.trim_end_matches(".exe").to_string()),
        });
    (item.style.clone(), app)
}

/// Manual style change for the dictation being recorded. False once locked.
pub(crate) fn apply_dictation_style(
    app: &AppHandle,
    state: &Arc<SharedState>,
    style: PolishStyle,
) -> bool {
    if !state.is_recording.load(Ordering::SeqCst) {
        return false;
    }
    let changed = state.dictation.lock().unwrap().select(style.clone());
    if changed {
        log_hotkey(state, &format!("style switched to {}", style.as_str()));
        show_overlay(app, state, listening_payload(state), true);
    }
    changed
}

pub(crate) const WHEEL_STYLE_HINT_LIMIT: u8 = 3;

pub(crate) fn next_wheel_style_hint_count(current: u8, via_wheel: bool) -> u8 {
    if current >= WHEEL_STYLE_HINT_LIMIT {
        current
    } else if via_wheel {
        WHEEL_STYLE_HINT_LIMIT
    } else {
        current.saturating_add(1).min(WHEEL_STYLE_HINT_LIMIT)
    }
}

pub(crate) fn record_wheel_style_hint(app: &AppHandle, state: &SharedState, via_wheel: bool) {
    let updated = {
        let mut cfg = state.config.lock().unwrap();
        let next = next_wheel_style_hint_count(cfg.wheel_style_hint_count, via_wheel);
        if next == cfg.wheel_style_hint_count {
            return;
        }
        cfg.wheel_style_hint_count = next;
        if let Err(err) = state.storage.save_config(&cfg) {
            log_hotkey(state, &format!("wheel hint config save failed: {err}"));
            return;
        }
        cfg.clone()
    };
    let _ = app.emit(crate::events::CONFIG_UPDATED, &updated);
}

#[cfg(test)]
mod tests {
    fn user(id: &str, name: &str) -> crate::models::StyleDef {
        crate::models::StyleDef {
            id: PolishStyle::new(id),
            name: name.into(),
            prompt: String::new(),
        }
    }
    use super::*;
    use crate::models::{AppConfig, HistoryItem, PolishStyle, ProviderId, RecordStatus};
    use crate::style_select::AppIdentity;
    #[test]
    fn config_for_style_overrides_only_style() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件"));
        cfg.skip_polish = true;
        let out = config_for_style(&cfg, PolishStyle::Concise);
        assert_eq!(out.polish_style, PolishStyle::Concise);
        assert_eq!(out.styles, cfg.styles);
        assert!(out.skip_polish);
    }

    #[test]
    fn style_label_uses_the_library_name() {
        let mut cfg = AppConfig::default();
        cfg.styles.push(user("u-1", "邮件"));
        assert_eq!(style_label(&PolishStyle::new("u-1"), &cfg), "邮件");
        assert_eq!(style_label(&PolishStyle::Concise, &cfg), "精炼要点");
    }

    #[test]
    fn retry_style_uses_item_style() {
        let item = HistoryItem {
            id: "1".into(),
            created_at: String::new(),
            duration_ms: 1,
            provider: ProviderId::Gemini,
            style: PolishStyle::Light,
            raw_text: String::new(),
            polished_text: String::new(),
            status: RecordStatus::Failed,
            audio_file: None,
            error_message: None,
            app_exe: Some("wechat.exe".into()),
            app_name: Some("微信".into()),
            style_name: None,
            rewrite_source: None,
            agent: None,
        };
        let (style, app) = retry_context(&item);
        assert_eq!(style, PolishStyle::Light);
        assert_eq!(
            app,
            Some(AppIdentity {
                exe: "wechat.exe".into(),
                display_name: "微信".into()
            })
        );
    }

    #[test]
    fn wheel_hint_count_increments_on_click_and_retires_on_wheel() {
        use super::{next_wheel_style_hint_count, WHEEL_STYLE_HINT_LIMIT};

        assert_eq!(next_wheel_style_hint_count(0, false), 1);
        assert_eq!(next_wheel_style_hint_count(2, false), 3);
        assert_eq!(next_wheel_style_hint_count(3, false), 3);
        assert_eq!(next_wheel_style_hint_count(0, true), WHEEL_STYLE_HINT_LIMIT);
        assert_eq!(
            next_wheel_style_hint_count(WHEEL_STYLE_HINT_LIMIT, true),
            WHEEL_STYLE_HINT_LIMIT
        );
    }
}
