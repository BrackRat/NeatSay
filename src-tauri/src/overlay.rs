//! The overlay capsule: payload, width, show and hide.

use crate::dictation::style::style_label;
use crate::models::{AppConfig, OverlayPayload, OverlayState};
use crate::platform::{apply_overlay_style_and_position, hide_overlay_window};
use crate::state::SharedState;
use crate::style_select::{AppIdentity, DictationStyle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder, WindowEvent};

static OVERLAY_CAPTURABLE: AtomicBool = AtomicBool::new(true);

/// Whether screen recorders and screenshots can see the floating capsule.
/// Controlled by `config.hide_overlay_from_capture` (default `false` => capturable);
/// `NEATSAY_OVERLAY_CAPTURABLE=1` always forces it capturable.
pub(crate) fn overlay_capturable() -> bool {
    static ENV_FORCE_CAPTURABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ENV_FORCE_CAPTURABLE.get_or_init(|| {
        std::env::var("NEATSAY_OVERLAY_CAPTURABLE").is_ok_and(|v| !v.is_empty() && v != "0")
    }) {
        return true;
    }
    OVERLAY_CAPTURABLE.load(Ordering::Relaxed)
}

pub(crate) fn set_overlay_capturable_flag(capturable: bool) {
    OVERLAY_CAPTURABLE.store(capturable, Ordering::Relaxed);
}

/// Applies `hide_from_capture` immediately to the overlay window (if already created)
/// and stores it for future overlay creation/re-styling.
pub(crate) fn sync_overlay_capture(app: &AppHandle, hide_from_capture: bool) {
    set_overlay_capturable_flag(!hide_from_capture);
    if let Some(win) = app.get_webview_window("overlay") {
        crate::platform::sync_overlay_capture_affinity(&win);
    }
}

/// Creates and configures the `"overlay"` WebView2 window on first use so it
/// does not block main-window startup.
pub(crate) fn ensure_overlay_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(win) = app.get_webview_window("overlay") {
        return Some(win);
    }
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "overlay")?
        .clone();
    config.content_protected = !overlay_capturable();
    let win = match WebviewWindowBuilder::from_config(app, &config).and_then(|b| b.build()) {
        Ok(w) => w,
        Err(_) => return app.get_webview_window("overlay"),
    };
    crate::platform::prepare_webview_window(&win);
    let _ = win.set_focusable(false);
    let _ = win.set_ignore_cursor_events(false);
    let win_clone = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = win_clone.hide();
        }
    });
    hide_overlay_window(&win);
    Some(win)
}

/// After the pointer leaves the "remember" capsule, it stays this long before hiding.
pub(crate) const DONE_HOVER_GRACE_MS: u64 = 1200;
/// Safety cap: a lost mouse-leave can't keep the done capsule up longer than this.
pub(crate) const DONE_HOVER_MAX_MS: u64 = 30_000;

/// Whether the done capsule with the "remember" offer should hide now.
/// `waited_ms` counts from when it was shown; the caller has already waited the normal delay.
pub(crate) fn done_hide_due(hovering: bool, ms_since_leave: u64, waited_ms: u64) -> bool {
    waited_ms >= DONE_HOVER_MAX_MS || (!hovering && ms_since_leave >= DONE_HOVER_GRACE_MS)
}

/// Fill the capsule's style chip; nothing when polishing is off.
pub(crate) fn overlay_style_fields(
    d: &DictationStyle,
    config: &AppConfig,
    payload: &mut OverlayPayload,
) {
    if config.skip_polish {
        return;
    }
    payload.style = Some(d.style.clone());
    payload.style_label = Some(style_label(&d.style, config));
    payload.style_source = d.source;
    payload.app_name = d.app.as_ref().map(|a| a.display_name.clone());
    payload.style_locked = d.locked;
}

pub(crate) fn listening_payload(state: &SharedState) -> OverlayPayload {
    let mut payload = OverlayPayload {
        state: OverlayState::Listening,
        ..Default::default()
    };
    let config = state.config.lock().unwrap().clone();
    let dictation = state.dictation.lock().unwrap().clone();
    overlay_style_fields(&dictation, &config, &mut payload);
    attach_app_icon(state, dictation.app.as_ref(), &mut payload);
    payload.caption = crate::dictation::live::wants_live(&config);
    payload.agent_window = state.press_can_flip.load(Ordering::SeqCst);
    payload.rewrite = state
        .rewrite
        .lock()
        .unwrap()
        .as_ref()
        .map(|j| crate::rewrite::overlay_info(&j.source));
    if let Some(job) = state.agent_job.lock().unwrap().as_ref() {
        payload.agent_target = Some(job.entry.name.clone());
        payload.agent_earlier = state.agent.continuation(&job.entry.id, &job.cwd);
        payload.agent_continuing = job.interject || payload.agent_earlier.is_some();
        if job.panel_before {
            payload.agent = state.agent_view.lock().unwrap().clone();
        }
    }
    if state.rehearsal_press.lock().unwrap().is_some_and(|r| r.to_agent) {
        payload.agent_target = Some(crate::dictation::rehearsal::agent_name(state));
        payload.agent_earlier = None;
        payload.agent_continuing = false;
    }
    payload.flip_refused = state.flip_refused.load(std::sync::atomic::Ordering::SeqCst);
    payload
}

/// Put the app's cached icon on a payload that shows the style chip.
pub(crate) fn attach_app_icon(
    state: &SharedState,
    app: Option<&AppIdentity>,
    payload: &mut OverlayPayload,
) {
    if payload.app_name.is_some() {
        payload.app_icon = app.and_then(|a| state.icons.get(&a.exe));
    }
}

pub(crate) fn base_overlay_width_logical(payload: &OverlayPayload) -> f64 {
    if agent_sized(payload) {
        return AGENT_WINDOW.0;
    }
    // The style chip/picker and the "remember" button need room beside the capsule.
    if payload.state == OverlayState::Error || payload.style.is_some() || payload.offer_rule {
        640.0
    } else {
        360.0
    }
}

/// Never shrink the OS window while transitioning between two visible states
/// (e.g. Listening -> Silent), so the capsule can animate down without clipping
/// or shifting horizontally mid-flight.
pub(crate) const OVERLAY_HEIGHT: f64 = 100.0;
/// Room for the live caption above the capsule.
pub(crate) const OVERLAY_HEIGHT_CAPTION: f64 = 174.0;

/// The window for a spoken task, from the first word to the closed panel. It never
/// resizes in between: the capsule morphs into the panel and the panel grows inside
/// it, and the transparent rest lets clicks through (see `set_overlay_region`).
pub(crate) const AGENT_WINDOW: (f64, f64) = (640.0, 640.0);

/// Shown in the agent window: the panel, or a dictation that will go to an agent.
pub(crate) fn agent_sized(payload: &OverlayPayload) -> bool {
    payload.state == OverlayState::Agent
        || (payload.agent_window && payload.state != OverlayState::Hidden)
        || (payload.agent_target.is_some()
            && matches!(payload.state, OverlayState::Listening | OverlayState::Polishing))
}

/// `next` stays in the agent window `prev` was drawn in: a shown overlay never
/// shrinks out of it (the resize would flash); it goes back to the capsule window
/// only once hidden.
pub(crate) fn carries_agent_window(prev: &OverlayPayload, next: &OverlayPayload) -> bool {
    agent_sized(prev) && prev.state != OverlayState::Hidden && next.state != OverlayState::Hidden
}

pub(crate) fn base_overlay_height_logical(payload: &OverlayPayload) -> f64 {
    if agent_sized(payload) {
        return AGENT_WINDOW.1;
    }
    let shows_caption = payload.caption
        && matches!(payload.state, OverlayState::Listening | OverlayState::Polishing);
    if shows_caption {
        OVERLAY_HEIGHT_CAPTION
    } else {
        OVERLAY_HEIGHT
    }
}

/// Window size for `next`; like the width, the height never shrinks between two visible states.
pub(crate) fn overlay_size_logical(prev: &OverlayPayload, next: &OverlayPayload) -> (f64, f64) {
    if agent_sized(next) {
        return AGENT_WINDOW;
    }
    let h = base_overlay_height_logical(next);
    let h = if !agent_sized(prev) && prev.state != OverlayState::Hidden && next.state != OverlayState::Hidden {
        h.max(base_overlay_height_logical(prev))
    } else {
        h
    };
    (overlay_width_logical(prev, next), h)
}

pub(crate) fn overlay_width_logical(prev: &OverlayPayload, next: &OverlayPayload) -> f64 {
    let target = base_overlay_width_logical(next);
    if !agent_sized(prev) && prev.state != OverlayState::Hidden && next.state != OverlayState::Hidden {
        target.max(base_overlay_width_logical(prev))
    } else {
        target
    }
}

pub(crate) fn show_overlay(
    app: &AppHandle,
    state: &Arc<SharedState>,
    mut payload: OverlayPayload,
    clickable: bool,
) -> u64 {
    let gen = state.overlay_gen.fetch_add(1, Ordering::SeqCst) + 1;
    payload.gen = gen;
    let (width_logical, height_logical) = {
        let mut guard = state.overlay_payload.lock().unwrap();
        payload.agent_window |= carries_agent_window(&guard, &payload);
        let size = overlay_size_logical(&guard, &payload);
        *guard = payload.clone();
        size
    };
    if let Some(overlay) = ensure_overlay_window(app) {
        let _ = overlay.emit(crate::events::OVERLAY_STATE, &payload);
        let overlay_for_main = overlay.clone();
        let state_for_main = state.clone();
        let payload_for_main = payload.clone();
        let _ = overlay.run_on_main_thread(move || {
            if state_for_main.overlay_gen.load(Ordering::SeqCst) == gen {
                apply_overlay_style_and_position(&overlay_for_main, width_logical, height_logical, clickable);
                let _ = overlay_for_main.emit(crate::events::OVERLAY_STATE, &payload_for_main);
            }
        });

        // Watchdog: verify the overlay WebView2 rendered this state; recover or clear ghost HWND.
        if payload.state != OverlayState::Hidden {
            let app_watch = app.clone();
            let state_watch = state.clone();
            let overlay_watch = overlay.clone();
            let payload_watch = payload;
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                if state_watch.overlay_gen.load(Ordering::SeqCst) != gen
                    || state_watch.overlay_acked_gen.load(Ordering::SeqCst) >= gen
                {
                    return;
                }
                let _ = overlay_watch.emit(crate::events::OVERLAY_STATE, &payload_watch);
                let ov_main = overlay_watch.clone();
                let st_main = state_watch.clone();
                let pl_main = payload_watch.clone();
                let _ = overlay_watch.run_on_main_thread(move || {
                    if st_main.overlay_gen.load(Ordering::SeqCst) == gen {
                        apply_overlay_style_and_position(&ov_main, width_logical, height_logical, clickable);
                        let _ = ov_main.emit(crate::events::OVERLAY_STATE, &pl_main);
                    }
                });

                tokio::time::sleep(Duration::from_millis(800)).await;
                if state_watch.overlay_gen.load(Ordering::SeqCst) != gen
                    || state_watch.overlay_acked_gen.load(Ordering::SeqCst) >= gen
                {
                    return;
                }
                let _ = overlay_watch.eval("window.location.reload()");

                tokio::time::sleep(Duration::from_millis(1400)).await;
                if state_watch.overlay_gen.load(Ordering::SeqCst) != gen
                    || state_watch.overlay_acked_gen.load(Ordering::SeqCst) >= gen
                {
                    return;
                }
                let ov_hide = overlay_watch.clone();
                let st_hide = state_watch.clone();
                let _ = overlay_watch.run_on_main_thread(move || {
                    if st_hide.overlay_gen.load(Ordering::SeqCst) == gen {
                        hide_overlay_window(&ov_hide);
                    }
                });
                if state_watch.is_recording.load(Ordering::SeqCst) {
                    let _ = app_watch.emit_to(
                        "main",
                        crate::events::TOAST_WARNING,
                        "悬浮胶囊未能显示，麦克风仍在录制中",
                    );
                }
            });
        }
    }
    gen
}

pub(crate) fn hide_overlay(app: &AppHandle, state: &Arc<SharedState>) {
    // An open agent panel comes back instead of hiding.
    if let Some(panel) = crate::dictation::agent::panel_to_restore(state) {
        show_overlay(app, state, panel, true);
        crate::dictation::agent::refresh_esc(state);
        return;
    }
    let gen = state.overlay_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let hidden = OverlayPayload::default();
    *state.overlay_payload.lock().unwrap() = hidden.clone();
    let Some(overlay) = app.get_webview_window("overlay") else {
        return;
    };
    let _ = overlay.emit(crate::events::OVERLAY_STATE, hidden);
    // Let the capsule play its exit animation before the window itself disappears.
    // If a new overlay state arrives in the meantime, keep the window visible.
    let state = state.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(OVERLAY_EXIT_MS)).await;
        if state.overlay_gen.load(Ordering::SeqCst) == gen {
            let overlay_for_main = overlay.clone();
            let state_for_main = state.clone();
            let _ = overlay.run_on_main_thread(move || {
                if state_for_main.overlay_gen.load(Ordering::SeqCst) == gen {
                    hide_overlay_window(&overlay_for_main);
                }
            });
        }
    });
}

pub(crate) const OVERLAY_EXIT_MS: u64 = 260;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppConfig, OverlayPayload, PolishStyle};
    use crate::style_select::{AppIdentity, DictationStyle};
    #[test]
    fn done_offer_stays_while_hovered() {
        use super::{done_hide_due, DONE_HOVER_GRACE_MS, DONE_HOVER_MAX_MS};
        // Pointer on the capsule: never hide (until the safety cap).
        assert!(!done_hide_due(true, u64::MAX, 5_000));
        // Pointer just left: wait out the grace period first.
        assert!(!done_hide_due(false, DONE_HOVER_GRACE_MS - 1, 5_000));
        assert!(done_hide_due(false, DONE_HOVER_GRACE_MS, 5_000));
        // Never hovered: hide as soon as the normal delay is over.
        assert!(done_hide_due(false, u64::MAX, 2_600));
        // A lost mouse-leave can't keep the capsule up forever.
        assert!(done_hide_due(true, 0, DONE_HOVER_MAX_MS));
    }

    #[test]
    fn overlay_fields_hidden_when_skip_polish() {
        let mut cfg = AppConfig::default();
        cfg.skip_polish = true;
        let d = DictationStyle::begin(&[], None, PolishStyle::Natural);
        let mut p = OverlayPayload::default();
        overlay_style_fields(&d, &cfg, &mut p);
        assert_eq!(p.style, None);

        cfg.skip_polish = false;
        let app = AppIdentity {
            exe: "wechat.exe".into(),
            display_name: "微信".into(),
        };
        let d = DictationStyle::begin(&[], Some(app), PolishStyle::Light);
        overlay_style_fields(&d, &cfg, &mut p);
        assert_eq!(p.style, Some(PolishStyle::Light));
        assert_eq!(p.style_label.as_deref(), Some("轻度清理"));
        assert_eq!(p.app_name.as_deref(), Some("微信"));
    }

    #[test]
    fn overlay_width_does_not_shrink_mid_transition() {
        use super::overlay_width_logical;
        use crate::models::OverlayState;

        let hidden = OverlayPayload::default();
        let listening_styled = OverlayPayload {
            state: OverlayState::Listening,
            style: Some(PolishStyle::Natural),
            ..Default::default()
        };
        let listening_plain = OverlayPayload {
            state: OverlayState::Listening,
            ..Default::default()
        };
        let silent = OverlayPayload {
            state: OverlayState::Silent,
            ..Default::default()
        };

        assert_eq!(overlay_width_logical(&hidden, &silent), 360.0);
        assert_eq!(overlay_width_logical(&listening_plain, &silent), 360.0);
        assert_eq!(overlay_width_logical(&listening_styled, &silent), 640.0);
    }

    #[test]
    fn caption_raises_the_window_only_while_it_shows() {
        let listening = OverlayPayload { state: OverlayState::Listening, caption: true, ..Default::default() };
        let polishing = OverlayPayload { state: OverlayState::Polishing, caption: true, ..Default::default() };
        let done = OverlayPayload { state: OverlayState::Done, ..Default::default() };
        let hidden = OverlayPayload::default();
        assert_eq!(overlay_size_logical(&hidden, &listening).1, 174.0);
        assert_eq!(overlay_size_logical(&listening, &polishing).1, 174.0);
        // Done keeps the taller window it came from, so the capsule does not jump.
        assert_eq!(overlay_size_logical(&polishing, &done).1, 174.0);
        assert_eq!(overlay_size_logical(&hidden, &done).1, 100.0);
    }

    fn agent_payload(text: &str, tools: usize, permission: bool) -> OverlayPayload {
        use crate::models::{AgentStep, AgentPermissionView, AgentPhase, AgentToolView, AgentView};
        OverlayPayload {
            state: OverlayState::Agent,
            agent: Some(AgentView {
                agent_id: "claude".into(),
                agent_name: "Claude Code".into(),
                instruction: "整理桌面".into(),
                phase: AgentPhase::Working,
                text: text.into(),
                entries: (0..tools)
                    .map(|i| AgentStep::Tool {
                        tool: AgentToolView { id: i.to_string(), title: "读取文件".into(), status: "completed".into(), ..Default::default() },
                    })
                    .collect(),
                dropped: 0,
                plan: vec![],
                permission: permission.then(|| AgentPermissionView { request_id: 1, title: "删除".into(), options: vec![] }),
                earlier: vec![],
                attention_thumb: None,
                queued: vec![],
                error: None,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn agent_mode_keeps_one_fixed_window() {
        let hidden = OverlayPayload::default();
        let to_agent = |state| OverlayPayload { state, caption: true, agent_target: Some("Pi".into()), ..Default::default() };
        let listening = to_agent(OverlayState::Listening);
        let polishing = to_agent(OverlayState::Polishing);
        let small = agent_payload("", 0, false);
        let long = agent_payload(&"很长的回复。".repeat(200), 5, true);
        // Sized once when a spoken task starts; the panel then grows and morphs inside it.
        assert_eq!(overlay_size_logical(&hidden, &listening), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&listening, &polishing), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&polishing, &small), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&small, &long), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&long, &small), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&hidden, &small), AGENT_WINDOW);
    }

    #[test]
    fn a_press_that_can_flip_never_resizes_the_window() {
        let hidden = OverlayPayload::default();
        let flippable = |state, target: Option<&str>| OverlayPayload {
            state,
            agent_window: true,
            agent_target: target.map(Into::into),
            ..Default::default()
        };
        let plain = flippable(OverlayState::Listening, None);
        let flipped = flippable(OverlayState::Listening, Some("Pi"));
        // Sized once at the press; right Shift only morphs the capsule inside it.
        assert_eq!(overlay_size_logical(&hidden, &plain), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&plain, &flipped), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&flipped, &plain), AGENT_WINDOW);
        assert_eq!(overlay_size_logical(&plain, &flippable(OverlayState::Polishing, None)), AGENT_WINDOW);
    }

    #[test]
    fn the_agent_window_stays_until_the_overlay_hides() {
        let panel = agent_payload("", 0, false);
        let flippable = OverlayPayload { state: OverlayState::Polishing, agent_window: true, ..Default::default() };
        let done = OverlayPayload { state: OverlayState::Done, style: Some(PolishStyle::Natural), ..Default::default() };
        let plain = OverlayPayload { state: OverlayState::Listening, ..Default::default() };
        // A visible overlay never shrinks out of the agent window: it would flash.
        assert!(carries_agent_window(&flippable, &done));
        assert!(carries_agent_window(&panel, &plain));
        let carried = OverlayPayload { agent_window: true, ..done.clone() };
        assert_eq!(overlay_size_logical(&flippable, &carried), AGENT_WINDOW);
        // Once hidden, the next press starts from the capsule window.
        let hidden = OverlayPayload::default();
        assert!(!carries_agent_window(&hidden, &plain));
        assert!(!carries_agent_window(&flippable, &hidden));
        assert_eq!(overlay_size_logical(&hidden, &plain), (360.0, OVERLAY_HEIGHT));
    }

}
