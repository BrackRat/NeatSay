//! The onboarding playground: while a beat shows, a press is routed the way that beat
//! teaches, heard as usual, and handed back to the main window. Nothing is pasted,
//! saved, counted or sent to an agent.

use crate::dictation::style::config_for_style;
use crate::hotkey::log_hotkey;
use crate::models::{OverlayPayload, OverlayState};
use crate::overlay::{hide_overlay, show_overlay};
use crate::pipeline;
use crate::platform::HotkeyControl;
use crate::state::SharedState;
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// The beat showing, and whether the press being recorded goes to the (scripted) agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rehearsal {
    pub beat: u8,
    pub to_agent: bool,
}

/// How a beat routes its presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub to_agent: bool,
    /// Right Shift switches between dictation and the agent.
    pub flip: bool,
}

/// The chat: 1 dictates a reply, 2 rewrites the selected text, 3 starts as dictation
/// and teaches the flip. The scenes: 4 (point at a plant) and 5 (files) go to the agent.
pub fn route(beat: u8) -> Option<Route> {
    match beat {
        1 | 2 => Some(Route { to_agent: false, flip: false }),
        3 => Some(Route { to_agent: false, flip: true }),
        4 | 5 => Some(Route { to_agent: true, flip: false }),
        _ => None,
    }
}

/// The text a press rewrites: the playground's selection, in the rewrite beat only.
pub fn rewrite_source(beat: u8, selection: Option<&str>) -> Option<String> {
    selection.filter(|s| beat == 2 && !s.trim().is_empty()).map(str::to_string)
}

/// A beat as it starts, with its press routed as the beat says.
pub fn start(beat: u8) -> Option<Rehearsal> {
    route(beat).map(|r| Rehearsal { beat, to_agent: r.to_agent })
}

/// A stored beat counts only while the playground is in front: shown, not
/// minimized, focused. Otherwise a press in another app stays a real press.
pub fn honoured(visible: bool, minimized: bool, focused: bool) -> bool {
    visible && !minimized && focused
}

/// The rehearsal in force: only while the main window is in front, so one left
/// behind (window hidden or minimized mid-playground) never swallows a real press.
pub(crate) fn active(app: &AppHandle, state: &SharedState) -> Option<Rehearsal> {
    let r = (*state.rehearsal.lock().unwrap())?;
    guide_in_front(app).then_some(r)
}

/// NeatSay's main window is the one in front (shown, not minimized, focused).
pub(crate) fn guide_in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|w| {
        honoured(
            w.is_visible().unwrap_or(false),
            w.is_minimized().unwrap_or(true),
            w.is_focused().unwrap_or(false),
        )
    })
}

/// A rehearsal press clears what 重试 would replay, so an error capsule in the
/// playground can never re-run (and paste) an earlier real dictation.
pub(crate) fn forget_retry<T>(last: &mut Option<T>) {
    *last = None;
}

/// A scripted frame: the first of a run opens the panel; later ones only redraw
/// it while it is up, so a panel the user closed stays closed.
pub fn frame_shows(opens: bool, panel_up: bool) -> bool {
    opens || panel_up
}

/// The name the agent card shows: the chosen agent, bound or not, else "Agent".
pub(crate) fn agent_name(state: &SharedState) -> String {
    let id = state.config.lock().unwrap().default_agent.clone();
    id.and_then(|id| {
        state
            .agents
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.entry.id == id)
            .map(|s| s.entry.name.clone())
    })
    .unwrap_or_else(|| "Agent".to_string())
}

/// A flip for the press in `slot`: None if it is not a rehearsal press (the real
/// flip runs), Some(None) if it can't flip, Some(Some(next)) once switched.
pub(crate) fn flip_press(slot: &std::sync::Mutex<Option<Rehearsal>>, recording: bool) -> Option<Option<Rehearsal>> {
    // Copied out first: in edition 2021 a guard in an `if let` scrutinee lives to the
    // end of the block, and locking again inside it deadlocks.
    let current = *slot.lock().unwrap();
    if let Some(r) = current {
        let next = flipped(r).filter(|_| recording);
        if let Some(next) = next {
            *slot.lock().unwrap() = Some(next);
        }
        return Some(next);
    }
    None
}

/// Right Shift in a beat that teaches it switches the press; elsewhere it does nothing.
pub fn flipped(r: Rehearsal) -> Option<Rehearsal> {
    route(r.beat)?.flip.then_some(Rehearsal { to_agent: !r.to_agent, ..r })
}

/// What a heard rehearsal press leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Sent to the main window; nothing else happens to the words.
    Heard(Heard),
    Silent,
    Error(String),
}

/// `result` is the recognised text, or `(is_silent, message)` when recognition failed.
pub fn effect(beat: u8, to_agent: bool, agent_name: &str, result: Result<String, (bool, String)>) -> Effect {
    match result {
        Ok(text) if text.trim().is_empty() => Effect::Silent,
        Ok(text) => Effect::Heard(Heard { beat, text, agent: to_agent, agent_name: agent_name.to_string() }),
        Err((true, _)) => Effect::Silent,
        Err((false, message)) => Effect::Error(message),
    }
}

/// Recognises a rehearsal press and hands the words to the main window. Mirrors the
/// overlay of a real press, but never pastes, saves, counts, or starts an agent.
pub(crate) async fn process(
    app: AppHandle,
    state: Arc<SharedState>,
    wav: Vec<u8>,
    duration_ms: u64,
    live: Option<pipeline::LiveAsr>,
    r: Rehearsal,
    rewrite: Option<String>,
) {
    let name = agent_name(&state);
    let my_gen = state.pipeline_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(prev) = state.active_pipeline.lock().unwrap().take() {
        prev.abort();
    }
    state.is_processing.store(true, Ordering::SeqCst);
    let (config, dictionary) = {
        let c = state.config.lock().unwrap().clone();
        let style = c.polish_style.clone();
        (config_for_style(&c, style), state.dictionary.lock().unwrap().clone())
    };
    let start_stage = super::initial_stage(&config, rewrite.is_some(), live.is_some());
    let has_llm_step = !config.skip_polish || rewrite.is_some();

    state.hotkey_ctrl.set_active(true);
    show_overlay(
        &app,
        &state,
        OverlayPayload {
            state: OverlayState::Polishing,
            duration_ms,
            live_stage: start_stage.map(str::to_string),
            caption: live.is_some(),
            agent_target: r.to_agent.then(|| name.clone()),
            agent_window: state.press_can_flip.load(Ordering::SeqCst),
            rewrite: rewrite.as_deref().map(crate::rewrite::overlay_info),
            ..Default::default()
        },
        true,
    );

    let app_stage = app.clone();
    let state_stage = state.clone();
    let mut switched_to_llm = false;
    let task = tokio::spawn(async move {
        pipeline::dictate_streaming_live(
            &config,
            &dictionary,
            &wav,
            live,
            rewrite.as_deref(),
            |stage, _| {
                if start_stage == Some("asr") && has_llm_step && !switched_to_llm && stage == "asr" {
                    switched_to_llm = true;
                    super::set_overlay_stage(&app_stage, &state_stage, my_gen, "llm");
                }
            },
        )
        .await
    });
    *state.active_pipeline.lock().unwrap() = Some(task.abort_handle());
    let joined = task.await;
    if state.pipeline_gen.load(Ordering::SeqCst) != my_gen {
        // Superseded by a cancel or a new press: a rehearsal keeps nothing.
        return;
    }
    let _ = state.active_pipeline.lock().unwrap().take();
    state.is_processing.store(false, Ordering::SeqCst);
    state.hotkey_ctrl.set_active(false);
    let Ok(result) = joined else { return };

    let result = result.map(|r| r.polished_text).map_err(|f| (f.is_silent, f.message));
    let hide_after = |gen: u64, ms: u64| {
        let (app, state) = (app.clone(), state.clone());
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            if state.overlay_gen.load(Ordering::SeqCst) == gen {
                hide_overlay(&app, &state);
            }
        });
    };
    match effect(r.beat, r.to_agent, &name, result) {
        Effect::Heard(heard) => {
            log_hotkey(&state, &format!("rehearsal beat {} heard ({} chars)", heard.beat, heard.text.chars().count()));
            if heard.agent {
                // The capsule closes; the main window's first scripted frame opens the panel.
                // The last run's panel is dropped first, so it doesn't flash back in between.
                state.agent_panel.store(false, Ordering::SeqCst);
                *state.agent_view.lock().unwrap() = None;
                hide_overlay(&app, &state);
            } else {
                let gen = show_overlay(
                    &app,
                    &state,
                    OverlayPayload { state: OverlayState::Done, preview: Some(heard.text.clone()), ..Default::default() },
                    false,
                );
                hide_after(gen, 1100);
            }
            let _ = app.emit_to("main", crate::events::REHEARSAL_HEARD, heard);
        }
        Effect::Silent => {
            let gen = show_overlay(&app, &state, OverlayPayload { state: OverlayState::Silent, duration_ms, ..Default::default() }, false);
            hide_after(gen, 1100);
        }
        Effect::Error(message) => {
            show_overlay(&app, &state, OverlayPayload { state: OverlayState::Error, error: Some(message), ..Default::default() }, true);
        }
    }
}

/// What the main window hears from a rehearsal press.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Heard {
    pub beat: u8,
    pub text: String,
    pub agent: bool,
    pub agent_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flip_reads_and_writes_the_press_without_deadlocking() {
        let slot = std::sync::Arc::new(std::sync::Mutex::new(start(3)));
        let (tx, rx) = std::sync::mpsc::channel();
        let s = slot.clone();
        std::thread::spawn(move || {
            let _ = tx.send(flip_press(&s, true));
        });
        let out = rx.recv_timeout(std::time::Duration::from_secs(2)).expect("flip_press deadlocked");
        assert_eq!(out, Some(Some(Rehearsal { beat: 3, to_agent: true })));
        assert_eq!(*slot.lock().unwrap(), Some(Rehearsal { beat: 3, to_agent: true }));
        // Not a rehearsal press: the real flip path runs instead.
        assert_eq!(flip_press(&std::sync::Mutex::new(None), true), None);
        // A rehearsal press that can't flip (beat 1, or released) stays as it was.
        assert_eq!(flip_press(&std::sync::Mutex::new(start(4)), true), Some(None));
        assert_eq!(flip_press(&std::sync::Mutex::new(start(3)), false), Some(None));
    }

    #[test]
    fn a_rehearsal_press_leaves_nothing_to_retry() {
        let mut audio = Some((vec![1u8, 2, 3], 900));
        forget_retry(&mut audio);
        assert_eq!(audio, None);
    }

    #[test]
    fn rehearsal_counts_only_with_the_window_in_front() {
        assert!(honoured(true, false, true));
        assert!(!honoured(false, false, true));
        assert!(!honoured(true, true, true));
        assert!(!honoured(true, false, false));
    }

    #[test]
    fn only_a_runs_first_frame_opens_the_panel() {
        assert!(frame_shows(true, false));
        assert!(frame_shows(true, true));
        assert!(frame_shows(false, true));
        assert!(!frame_shows(false, false));
    }

    #[test]
    fn each_beat_has_its_route() {
        // 1 dictate, 2 rewrite the selection, 3 dictate then flip, 4 point at a plant, 5 files.
        assert_eq!(route(1), Some(Route { to_agent: false, flip: false }));
        assert_eq!(route(2), Some(Route { to_agent: false, flip: false }));
        assert_eq!(route(3), Some(Route { to_agent: false, flip: true }));
        assert_eq!(route(4), Some(Route { to_agent: true, flip: false }));
        assert_eq!(route(5), Some(Route { to_agent: true, flip: false }));
        assert_eq!(route(0), None);
        assert_eq!(route(6), None);
    }

    #[test]
    fn only_the_rewrite_beat_rewrites_a_selection() {
        assert_eq!(rewrite_source(2, Some("八点去接你们")), Some("八点去接你们".to_string()));
        assert_eq!(rewrite_source(2, Some("  ")), None);
        assert_eq!(rewrite_source(2, None), None);
        assert_eq!(rewrite_source(1, Some("八点去接你们")), None);
        assert_eq!(rewrite_source(3, Some("八点去接你们")), None);
    }

    #[test]
    fn effect_sends_heard_only_on_text() {
        let heard = effect(1, true, "Agent", Ok("把截图收进文件夹".into()));
        assert_eq!(
            heard,
            Effect::Heard(Heard { beat: 1, text: "把截图收进文件夹".into(), agent: true, agent_name: "Agent".into() })
        );
        assert_eq!(effect(3, false, "Agent", Ok("  ".into())), Effect::Silent);
        assert_eq!(effect(2, true, "Agent", Err((true, "没有听到".into()))), Effect::Silent);
        assert_eq!(effect(2, true, "Agent", Err((false, "网络超时".into()))), Effect::Error("网络超时".into()));
    }

    #[test]
    fn flip_toggles_only_in_a_flip_beat() {
        let dictating = Rehearsal { beat: 3, to_agent: false };
        assert_eq!(flipped(dictating), Some(Rehearsal { beat: 3, to_agent: true }));
        assert_eq!(flipped(Rehearsal { beat: 3, to_agent: true }), Some(dictating));
        assert_eq!(flipped(Rehearsal { beat: 1, to_agent: false }), None);
        assert_eq!(flipped(Rehearsal { beat: 2, to_agent: false }), None);
        assert_eq!(flipped(Rehearsal { beat: 4, to_agent: true }), None);
    }
}
