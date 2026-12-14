//! Process-wide state shared by commands, the hotkey thread and the dictation pipeline.

use crate::audio::AudioRecorder;
use crate::models::{AppConfig, DailyStat, HistoryItem, OverlayPayload, PolishStyle};
use crate::platform::{HotkeyController, HotkeyEvent};
use crate::storage::Storage;
use crate::style_select::{AppIdentity, DictationStyle};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::Arc;

pub(crate) struct SharedState {
    pub(crate) storage: Storage,
    pub(crate) config: std::sync::Mutex<AppConfig>,
    pub(crate) history: std::sync::Mutex<Vec<HistoryItem>>,
    pub(crate) dictionary: std::sync::Mutex<Vec<String>>,
    pub(crate) daily_stats: std::sync::Mutex<HashMap<String, DailyStat>>,
    pub(crate) recorder: std::sync::Mutex<Option<AudioRecorder>>,
    /// Recognition running alongside the current recording, if any.
    pub(crate) live: std::sync::Mutex<Option<crate::dictation::live::LiveDictation>>,
    pub(crate) last_audio: std::sync::Mutex<Option<(Vec<u8>, u64)>>,
    pub(crate) last_raw_text: std::sync::Mutex<Option<String>>,
    pub(crate) last_failed_item_id: std::sync::Mutex<Option<String>>,
    pub(crate) hotkey_ctrl: HotkeyController,
    pub(crate) is_recording: AtomicBool,
    pub(crate) is_processing: AtomicBool,
    pub(crate) recording_gen: AtomicU64,
    pub(crate) init_abort: std::sync::Mutex<Option<Arc<AtomicBool>>>,
    pub(crate) pipeline_gen: AtomicU64,
    pub(crate) active_pipeline: std::sync::Mutex<Option<tokio::task::AbortHandle>>,
    pub(crate) overlay_gen: AtomicU64,
    pub(crate) overlay_acked_gen: AtomicU64,
    pub(crate) overlay_payload: std::sync::Mutex<OverlayPayload>,
    /// (time, source) of the last start/toggle trigger; see `claim_trigger`.
    /// The playground's selected text, rewritten by a press in the rewrite beat.
    pub(crate) rehearsal_source: std::sync::Mutex<Option<String>>,
    /// The press being recorded started with NeatSay's main window in front.
    pub(crate) press_in_guide: AtomicBool,
    /// Right Shift can flip the press being recorded (see `OverlayPayload::agent_window`).
    pub(crate) press_can_flip: AtomicBool,
    /// The window saw a right-Shift press while recording; its release flips.
    pub(crate) window_flip_armed: AtomicBool,
    pub(crate) last_trigger: std::sync::Mutex<(u64, TriggerSource, TriggerKind)>,
    /// Style of the dictation being recorded; locked when recording stops.
    pub(crate) dictation: std::sync::Mutex<DictationStyle>,
    /// Locked style and app of the last recording, for retry and "remember".
    pub(crate) last_dictation: std::sync::Mutex<Option<(PolishStyle, Option<AppIdentity>)>>,
    /// The selection the dictation being recorded rewrites, read at the hotkey press.
    pub(crate) rewrite: std::sync::Mutex<Option<crate::rewrite::RewriteJob>>,
    /// The last recording's rewrite, for retry from the capsule.
    pub(crate) last_rewrite: std::sync::Mutex<Option<crate::rewrite::RewriteJob>>,
    /// Pointer is over the done capsule's "remember" offer; keeps it from hiding.
    pub(crate) overlay_hover: AtomicBool,
    /// monotonic_ms() when the pointer last left it; 0 = never entered.
    pub(crate) overlay_hover_left_at: AtomicU64,
    pub(crate) icons: crate::app_icons::IconCache,
    /// What the last agent detection found (settings refresh it; the hotkey reads it).
    pub(crate) agents: std::sync::Mutex<Vec<crate::commands::agents::AgentSlot>>,
    /// The agent process and the task it runs.
    pub(crate) agent: crate::agents::runtime::AgentRuntime,
    /// Set at a press that goes to the agent; taken when recording stops.
    pub(crate) agent_job: std::sync::Mutex<Option<crate::dictation::agent::AgentJob>>,
    /// The agent panel is open (a dictation may cover it for a while).
    pub(crate) agent_panel: AtomicBool,
    /// What the panel last showed, to bring it back after a dictation.
    pub(crate) agent_view: std::sync::Mutex<Option<crate::models::AgentView>>,
    /// The agent the last press went to, so retrying it goes there again.
    pub(crate) last_agent_job: std::sync::Mutex<Option<crate::dictation::agent::AgentJob>>,
    /// Where the current press happened (read only when an agent is ready), so a
    /// right-Shift flip can hand the press to the agent.
    pub(crate) press_scene: std::sync::Mutex<Option<crate::dictation::agent::SceneInfo>>,
    /// Counts flips to the agent that couldn't happen; the capsule shakes on each.
    pub(crate) flip_refused: std::sync::atomic::AtomicU32,
    /// The onboarding playground beat showing; its presses are scripted, never real.
    pub(crate) rehearsal: std::sync::Mutex<Option<crate::dictation::rehearsal::Rehearsal>>,
    /// The press being recorded is a rehearsal one (set at its start, taken at release).
    pub(crate) rehearsal_press: std::sync::Mutex<Option<crate::dictation::rehearsal::Rehearsal>>,
    /// True until the main window has been revealed once after initial paint (false on silent launch).
    pub(crate) pending_initial_show: AtomicBool,
    /// Tab to navigate to once a freshly created main window finishes its first paint.
    pub(crate) pending_navigate: std::sync::Mutex<Option<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriggerSource {
    Hook,
    Webview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriggerKind {
    Toggle,
    Start,
    Stop,
    FlipMode,
}

/// Inside a NeatSay window one key press reaches us twice: from the global hook
/// and from the window's own listener. Returns false for the second of the two
/// (the other source fired the same kind within 250 ms), so a press toggles
/// exactly once while distinct kinds (e.g. Start followed by Stop) never collide.
pub(crate) fn trigger_kind(evt: &HotkeyEvent) -> Option<TriggerKind> {
    match evt {
        HotkeyEvent::Toggle => Some(TriggerKind::Toggle),
        HotkeyEvent::Start => Some(TriggerKind::Start),
        HotkeyEvent::Stop => Some(TriggerKind::Stop),
        HotkeyEvent::FlipMode => Some(TriggerKind::FlipMode),
        _ => None,
    }
}

/// The window saw Shift go down while recording: it arms a flip only if the right
/// Shift is physically held (WebView2 reports the IME-re-sent key without a side).
pub(crate) fn window_flip_arms(right_shift_down: bool, recording: bool) -> bool {
    right_shift_down && recording
}

pub(crate) fn claim_trigger(state: &SharedState, src: TriggerSource, kind: TriggerKind) -> bool {
    let now = monotonic_ms();
    let mut last = state.last_trigger.lock().unwrap();
    if is_duplicate_trigger(*last, now, src, kind) {
        return false;
    }
    *last = (now, src, kind);
    true
}

pub(crate) fn is_duplicate_trigger(
    last: (u64, TriggerSource, TriggerKind),
    now: u64,
    src: TriggerSource,
    kind: TriggerKind,
) -> bool {
    last.2 == kind && last.1 != src && last.0 > 0 && now.saturating_sub(last.0) < 250
}

#[cfg(test)]
mod trigger_dedup_tests {
    use super::{is_duplicate_trigger, TriggerKind::*, TriggerSource::*};

    #[test]
    fn same_press_from_other_source_is_dropped() {
        assert!(is_duplicate_trigger((1000, Hook, Toggle), 1040, Webview, Toggle));
        assert!(is_duplicate_trigger((1000, Webview, Start), 1040, Hook, Start));
    }

    #[test]
    fn different_kinds_within_window_are_not_dropped() {
        // Start claimed by Webview must not drop a Stop from Hook 130 ms later.
        assert!(!is_duplicate_trigger((1000, Webview, Start), 1130, Hook, Stop));
        assert!(!is_duplicate_trigger((1000, Webview, Start), 1130, Hook, FlipMode));
    }

    #[test]
    fn only_a_held_right_shift_while_recording_arms_a_window_flip() {
        // The window can't tell left from right Shift (the IME re-sends it without a
        // code), so the key's physical state decides.
        assert!(super::window_flip_arms(true, true));
        assert!(!super::window_flip_arms(false, true));
        assert!(!super::window_flip_arms(true, false));
    }

    #[test]
    fn a_flip_tap_is_claimed_like_a_press() {
        // The window's listener and the hook may both report one right-Shift tap.
        assert_eq!(
            super::trigger_kind(&crate::platform::HotkeyEvent::FlipMode),
            Some(FlipMode)
        );
    }

    #[test]
    fn same_source_and_later_presses_pass() {
        assert!(!is_duplicate_trigger((1000, Hook, Toggle), 1100, Hook, Toggle));
        assert!(!is_duplicate_trigger((1000, Hook, Toggle), 1300, Webview, Toggle));
        assert!(!is_duplicate_trigger((0, Hook, Toggle), 10, Webview, Toggle));
    }
}

pub(crate) fn monotonic_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}
