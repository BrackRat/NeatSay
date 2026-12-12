//! The overlay capsule: payload, width, show and hide.

use crate::dictation::style::style_label;
use crate::models::{AppConfig, OverlayPayload, OverlayState};
use crate::platform::{apply_overlay_style_and_position, hide_overlay_window};
use crate::state::SharedState;
use crate::style_select::{AppIdentity, DictationStyle};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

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
    payload.rewrite = state
        .rewrite
        .lock()
        .unwrap()
        .as_ref()
        .map(|j| crate::rewrite::overlay_info(&j.source));
    payload.agent_target = state.agent_job.lock().unwrap().as_ref().map(|j| j.entry.name.clone());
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
    if payload.state == OverlayState::Agent {
        return AGENT_PANEL_WIDTH;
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

pub(crate) const AGENT_PANEL_WIDTH: f64 = 520.0;
pub(crate) const AGENT_PANEL_MIN: f64 = 140.0;
pub(crate) const AGENT_PANEL_MAX: f64 = 640.0;
/// Window height around the panel: the gap below it and room for its shadow.
pub(crate) const AGENT_PANEL_MARGIN: f64 = 56.0;

/// Window height for the panel: what it measured, or the estimate until it has.
pub(crate) fn agent_window_height(view: &crate::models::AgentView, measured: Option<f64>) -> f64 {
    match measured {
        Some(px) => (px + AGENT_PANEL_MARGIN).clamp(AGENT_PANEL_MIN, AGENT_PANEL_MAX),
        None => agent_panel_height(view),
    }
}

/// A rough height for the agent panel: enough for what it shows, up to the
/// limit (past it the reply scrolls inside the panel).
pub(crate) fn agent_panel_height(view: &crate::models::AgentView) -> f64 {
    // About 30 CJK characters a line at the panel width.
    let text_lines: f64 = view
        .text
        .lines()
        .map(|l| (l.chars().count() as f64 / 30.0).ceil().max(1.0))
        .sum();
    let mut h = 96.0; // header, instruction, footer, padding
    h += view.plan.len().min(5) as f64 * 18.0;
    h += view.entries.iter().filter(|e| matches!(e, crate::models::AgentStep::Tool { .. })).count().min(3) as f64 * 24.0;
    h += text_lines * 19.0;
    if view.permission.is_some() {
        h += 64.0;
    }
    if view.error.is_some() {
        h += 20.0;
    }
    h.clamp(AGENT_PANEL_MIN, AGENT_PANEL_MAX)
}

pub(crate) fn base_overlay_height_logical(payload: &OverlayPayload) -> f64 {
    if payload.state == OverlayState::Agent {
        return payload.agent.as_ref().map(|v| agent_window_height(v, payload.panel_height)).unwrap_or(AGENT_PANEL_MIN);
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
    let h = base_overlay_height_logical(next);
    // The panel sizes itself and may shrink; other states keep the taller window.
    let both_panel = prev.state == OverlayState::Agent && next.state == OverlayState::Agent;
    let h = if !both_panel && prev.state != OverlayState::Hidden && next.state != OverlayState::Hidden {
        h.max(base_overlay_height_logical(prev))
    } else {
        h
    };
    (overlay_width_logical(prev, next), h)
}

pub(crate) fn overlay_width_logical(prev: &OverlayPayload, next: &OverlayPayload) -> f64 {
    let target = base_overlay_width_logical(next);
    if prev.state != OverlayState::Hidden && next.state != OverlayState::Hidden {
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
        let size = overlay_size_logical(&guard, &payload);
        *guard = payload.clone();
        size
    };
    if let Some(overlay) = app.get_webview_window("overlay") {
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
                queued: vec![],
                error: None,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn agent_window_fits_the_measured_panel() {
        let v = agent_payload("", 0, false).agent.unwrap();
        // The panel measured itself: the window is that plus room for the shadow and the gap below.
        assert_eq!(agent_window_height(&v, Some(200.0)), 200.0 + AGENT_PANEL_MARGIN);
        assert_eq!(agent_window_height(&v, Some(10.0)), AGENT_PANEL_MIN);
        assert_eq!(agent_window_height(&v, Some(2000.0)), AGENT_PANEL_MAX);
        // Not measured yet: the estimate.
        assert_eq!(agent_window_height(&v, None), agent_panel_height(&v));
        // The panel may shrink while it stays a panel (a finished task drops its buttons).
        let mut big = agent_payload("", 0, false);
        big.panel_height = Some(400.0);
        let mut small = agent_payload("", 0, false);
        small.panel_height = Some(150.0);
        assert_eq!(overlay_size_logical(&big, &small).1, 150.0 + AGENT_PANEL_MARGIN);
    }

    #[test]
    fn agent_panel_is_wide_and_grows_with_content() {
        let hidden = OverlayPayload::default();
        let small = agent_payload("", 0, false);
        assert_eq!(overlay_size_logical(&hidden, &small), (AGENT_PANEL_WIDTH, 140.0));
        let some = agent_payload("好的，我来看看桌面上有哪些文件。", 2, false);
        let (_, h) = overlay_size_logical(&hidden, &some);
        assert!(h > 140.0 && h < AGENT_PANEL_MAX, "{h}");
        let asking = agent_payload("好的，我来看看桌面上有哪些文件。", 2, true);
        assert!(overlay_size_logical(&hidden, &asking).1 > h);
        let long = agent_payload(&"很长的回复。".repeat(200), 5, true);
        assert_eq!(overlay_size_logical(&hidden, &long).1, AGENT_PANEL_MAX);
        // Coming from the wide listening capsule keeps the wider window.
        let listening = OverlayPayload { state: OverlayState::Listening, style: Some(PolishStyle::Natural), ..Default::default() };
        assert_eq!(overlay_width_logical(&listening, &small), 640.0);
        let _ = AGENT_PANEL_WIDTH;
    }

}
