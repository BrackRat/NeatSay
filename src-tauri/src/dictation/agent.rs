//! A press outside any text field hands the spoken task to the user's agent:
//! routing the press, then running the task and showing it in the capsule.

use crate::agents::catalog::AgentEntry;
use crate::agents::detect::{AgentStatus, Launchable};
use crate::agents::view;
use crate::models::{AgentPhase, AgentRecord, AgentView, HistoryItem, OverlayPayload, OverlayState, RecordStatus};
use crate::overlay::{hide_overlay, show_overlay};
pub use crate::platform::{FocusKind, SceneInfo};
use crate::platform::HotkeyControl;
use crate::state::SharedState;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressRoute {
    Rewrite,
    Agent,
    Dictate,
}

pub fn route_press(has_selection: bool, scene: FocusKind, agent_ready: bool, panel_open: bool) -> PressRoute {
    if has_selection {
        PressRoute::Rewrite
    } else if agent_ready && (scene == FocusKind::NotEditable || (panel_open && scene == FocusKind::Unknown)) {
        // Also while the agent works: then it is an interjection (`AgentJob::interject`).
        PressRoute::Agent
    } else {
        PressRoute::Dictate
    }
}

/// What a press routed to the agent carries until the instruction is ready.
#[derive(Debug, Clone)]
pub struct AgentJob {
    pub entry: AgentEntry,
    pub launch: Launchable,
    pub scene: SceneInfo,
    pub cwd: PathBuf,
    /// Said while the agent still worked: it stops that turn and goes to the same session.
    pub interject: bool,
    /// The screen and the pointer's path while it was said.
    pub attention: Option<crate::agents::attention::SharedCapture>,
    /// The agent panel was open at the press; a flip back to dictation reopens it.
    pub panel_before: bool,
}

/// How often the pointer is sampled while the user speaks, and for how long at most.
const SAMPLE_EVERY: Duration = Duration::from_millis(16);
const SAMPLE_FOR: Duration = Duration::from_secs(90);

/// The newest agent turn started; see `start_task`.
static TURN_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The newest capture; an older one still fading stops drawing.
static CAPTURE_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The capture generation `stop_capture` ended; its thread clears the trail on the way out.
static CAPTURE_STOPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The tail's half-width in physical pixels.
const TAIL_RADIUS: f64 = 2.5;

/// Captures the monitor under the pointer now, then follows the pointer until recording
/// stops, drawing its faint tail; on release the area it covered glows once.
pub(crate) fn start_capture(state: &Arc<SharedState>) -> crate::agents::attention::SharedCapture {
    use crate::agents::attention::{self, Capture, Sample};
    let gen = CAPTURE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let cap: attention::SharedCapture = Arc::new(std::sync::Mutex::new(Capture::default()));
    let (cap_t, state) = (cap.clone(), state.clone());
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let now = || started.elapsed().as_millis() as u32;
        let Some((x, y)) = crate::platform::cursor_pos() else { return };
        cap_t.lock().unwrap().samples.push(Sample { t_ms: 0, x, y });
        let shot = crate::platform::capture_monitor_at(x, y);
        cap_t.lock().unwrap().shot = shot;
        let current = || CAPTURE_GEN.load(Ordering::SeqCst) == gen;
        // A frame drawn after this capture was stopped or replaced is dropped.
        let draw = |frame: Option<attention::Layer>| match frame {
            Some(l) if current() => crate::platform::show_trail(l),
            Some(_) => {}
            None => crate::platform::hide_trail(),
        };
        let mut last = (x, y);
        while state.is_recording.load(Ordering::SeqCst) && started.elapsed() < SAMPLE_FOR && current() {
            std::thread::sleep(SAMPLE_EVERY);
            let t_ms = now();
            if let Some(p) = crate::platform::cursor_pos().filter(|p| *p != last) {
                last = p;
                cap_t.lock().unwrap().samples.push(Sample { t_ms, x: p.0, y: p.1 });
            }
            let samples = cap_t.lock().unwrap().samples.clone();
            draw(attention::render_layer(&attention::tail(&samples, t_ms), None, TAIL_RADIUS));
        }
        // Released: the tail fades out and the covered area glows once.
        let released = now();
        let samples = cap_t.lock().unwrap().samples.clone();
        while current() {
            let t_ms = now();
            let glow = attention::glow(&samples, t_ms - released);
            let tail = attention::tail(&samples, t_ms);
            if glow.is_none() && tail.is_empty() {
                break;
            }
            draw(attention::render_layer(&tail, glow, TAIL_RADIUS));
            std::thread::sleep(SAMPLE_EVERY);
        }
        // Ended here, or stopped by a flip back to dictation (nothing newer took over):
        // clear the trail, after any frame this thread drew.
        let latest = CAPTURE_GEN.load(Ordering::SeqCst);
        if current() || CAPTURE_STOPPED.load(Ordering::SeqCst) == latest {
            crate::platform::hide_trail();
        }
    });
    cap
}

/// Agent tasks are not dictation: they don't count toward the typing stats.
pub fn counts_in_stats(item: &HistoryItem) -> bool {
    item.agent.is_none()
}

pub fn outcome_of(phase: AgentPhase) -> &'static str {
    match phase {
        AgentPhase::Done => "done",
        AgentPhase::Cancelled => "cancelled",
        _ => "failed",
    }
}

/// Runs `first` here and `second` on its own thread, at the same time.
pub fn read_together<A, B: Send + 'static>(first: impl FnOnce() -> A, second: impl FnOnce() -> B + Send + 'static) -> (A, B) {
    let handle = std::thread::spawn(second);
    let a = first();
    let b = handle.join().expect("scene read panicked");
    (a, b)
}

/// How a press that went to `job` is recorded in history.
pub fn record(job: &AgentJob, outcome: &str) -> AgentRecord {
    AgentRecord {
        agent_id: job.entry.id.clone(),
        agent_name: job.entry.name.clone(),
        cwd: job.cwd.display().to_string(),
        outcome: outcome.to_string(),
    }
}

/// The default agent, when agent mode is on and it was last seen ready.
/// Uses what the last detection found; never probes at the press.
/// The real agent never takes a press made in the unfinished guide (its playground
/// has a scripted one); in other apps it works as usual, even while the guide is open.
pub fn agent_allowed(agent_mode: bool, onboarding_completed: bool, guide_in_front: bool) -> bool {
    agent_mode && (onboarding_completed || !guide_in_front)
}

pub(crate) fn ready_agent(state: &SharedState) -> Option<(AgentEntry, Launchable)> {
    let id = {
        let cfg = state.config.lock().unwrap();
        if !agent_allowed(cfg.agent_mode, cfg.onboarding_completed, state.press_in_guide.load(Ordering::SeqCst)) {
            return None;
        }
        cfg.default_agent.clone()?
    };
    let slots = state.agents.lock().unwrap();
    let slot = slots.iter().find(|s| s.entry.id == id && s.detected.status == AgentStatus::Ready)?;
    Some((slot.entry.clone(), slot.detected.launch.clone()?))
}

/// For a press with no selection: decides whether it goes to the agent.
/// `scene` was read at the press (only when an agent is ready).
pub(crate) fn route_agent_press(app: &AppHandle, state: &Arc<SharedState>, scene: Option<SceneInfo>) {
    *state.agent_job.lock().unwrap() = None;
    let Some((entry, launch)) = ready_agent(state) else { return };
    let Some(scene) = scene else { return };
    let panel_open = state.agent_panel.load(Ordering::SeqCst);
    if route_press(false, scene.kind, true, panel_open) != PressRoute::Agent {
        return;
    }
    let job = make_job(app, state, entry, launch, scene);
    *state.agent_job.lock().unwrap() = Some(job);
}

/// The job for a press handed to the agent, its pointer capture started.
fn make_job(app: &AppHandle, state: &Arc<SharedState>, entry: AgentEntry, launch: Launchable, scene: SceneInfo) -> AgentJob {
    // While the agent works the words go to its session, wherever the press was.
    let interject = state.agent.is_busy();
    // A new task replaces the last one's panel; the capsule takes over while listening.
    let panel_before = state.agent_panel.swap(false, Ordering::SeqCst);
    let cwd = match state.agent.current_cwd().filter(|_| interject) {
        Some(cwd) => cwd,
        None => {
            let fallback = panel_before
                .then(|| state.agent.reusable_cwd(&entry.id))
                .flatten()
                .unwrap_or_else(|| app.path().home_dir().unwrap_or_else(|_| PathBuf::from("C:\\")));
            view::task_cwd(&scene, &fallback)
        }
    };
    crate::hotkey::log_hotkey(
        state,
        &format!("press goes to agent {} in {}{}", entry.id, cwd.display(), if interject { " (interjection)" } else { "" }),
    );
    if !interject {
        let agent = state.agent.clone();
        let (entry, launch, cwd) = (entry.clone(), launch.clone(), cwd.clone());
        tauri::async_runtime::spawn(async move {
            agent.prewarm(&entry, launch, cwd).await;
        });
    }
    let attention = Some(start_capture(state));
    AgentJob { entry, launch, scene, cwd, interject, attention, panel_before }
}

/// What a right-Shift flip does to the press being recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flip {
    ToAgent,
    ToDictation,
    /// Wanted the agent, but none is ready (or the press had no scene): the capsule shakes.
    Refused,
    /// Not listening, or the press rewrites a selection (a dictation of its own).
    Ignored,
}

pub(crate) fn flip_outcome(recording: bool, rewriting: bool, has_job: bool, agent_ready: bool, has_scene: bool) -> Flip {
    if !recording || rewriting {
        Flip::Ignored
    } else if has_job {
        Flip::ToDictation
    } else if agent_ready && has_scene {
        Flip::ToAgent
    } else {
        Flip::Refused
    }
}

/// Ends the pointer capture of a press that no longer goes to the agent.
pub(crate) fn stop_capture() {
    let stopped = CAPTURE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    CAPTURE_STOPPED.store(stopped, Ordering::SeqCst);
    crate::platform::hide_trail();
}

/// Right Shift tapped while listening: the press switches between dictation and the agent.
/// The recording, its audio and the live caption carry on.
pub(crate) fn flip_mode(app: &AppHandle, state: &Arc<SharedState>) {
    let flip = crate::dictation::rehearsal::flip_press(&state.rehearsal_press, state.is_recording.load(Ordering::SeqCst));
    if let Some(next) = flip {
        if let Some(next) = next {
            crate::hotkey::log_hotkey(state, &format!("rehearsal flip → {}", if next.to_agent { "agent" } else { "dictation" }));
            if next.to_agent {
                let _ = start_capture(state);
            } else {
                stop_capture();
            }
            show_overlay(app, state, crate::overlay::listening_payload(state), true);
            let _ = app.emit_to("main", crate::events::REHEARSAL_FLIPPED, next.to_agent);
        }
        return;
    }
    let ready = ready_agent(state);
    let scene = state.press_scene.lock().unwrap().clone();
    let rewriting = state.rewrite.lock().unwrap().is_some();
    // Decided and applied under the job's lock, with `is_recording` read inside it:
    // releasing the hotkey takes the job under the same lock, so a flip lands wholly
    // before the release (and goes with it) or is ignored after it.
    let mut job_slot = state.agent_job.lock().unwrap();
    let outcome = flip_outcome(
        state.is_recording.load(Ordering::SeqCst),
        rewriting,
        job_slot.is_some(),
        ready.is_some(),
        scene.is_some(),
    );
    match outcome {
        Flip::Ignored => return,
        Flip::ToAgent => {
            let ((entry, launch), scene) = (ready.expect("ready"), scene.expect("scene"));
            crate::hotkey::log_hotkey(state, &format!("flip → agent {}", entry.id));
            *job_slot = Some(make_job(app, state, entry, launch, scene));
        }
        Flip::ToDictation => {
            crate::hotkey::log_hotkey(state, "flip → dictation");
            if job_slot.take().is_some_and(|j| j.panel_before) {
                state.agent_panel.store(true, Ordering::SeqCst);
            }
            stop_capture();
        }
        Flip::Refused => {
            crate::hotkey::log_hotkey(state, "flip refused: no agent ready");
            state.flip_refused.fetch_add(1, Ordering::SeqCst);
        }
    }
    drop(job_slot);
    show_overlay(app, state, crate::overlay::listening_payload(state), true);
}

/// The panel is open and nothing else uses the capsule right now.
fn panel_visible(state: &SharedState) -> bool {
    state.agent_panel.load(Ordering::SeqCst)
        && !state.is_recording.load(Ordering::SeqCst)
        && !state.is_processing.load(Ordering::SeqCst)
}

fn panel_payload(v: &AgentView) -> OverlayPayload {
    OverlayPayload {
        state: OverlayState::Agent,
        agent: Some(v.clone()),
        ..Default::default()
    }
}

/// Esc belongs to the app in front, except while the panel is up and is
/// asking for permission or is under the pointer.
pub fn esc_armed(panel_visible: bool, permission_pending: bool, hovered: bool) -> bool {
    panel_visible && (permission_pending || hovered)
}

/// An ask needs an answer: a panel the user closed comes back for it.
pub fn reopens_panel(v: &AgentView) -> bool {
    v.permission.is_some()
}

/// Arms or releases Esc for the panel. Dictation owns Esc while it runs.
pub(crate) fn refresh_esc(state: &SharedState) {
    if state.is_recording.load(Ordering::SeqCst) || state.is_processing.load(Ordering::SeqCst) {
        return;
    }
    let pending = state.agent_view.lock().unwrap().as_ref().is_some_and(|v| v.permission.is_some());
    state.hotkey_ctrl.set_active(esc_armed(panel_visible(state), pending, state.overlay_hover.load(Ordering::SeqCst)));
}

/// The panel is redrawn at most this often while an agent streams.
pub const PUSH_EVERY_MS: u64 = 40;
static LAST_PUSH_MS: AtomicU64 = AtomicU64::new(0);
static PUSH_PENDING: AtomicBool = AtomicBool::new(false);

/// How long to hold an update that arrives at `now` after one drawn at `last`.
pub fn push_wait(now: u64, last: u64) -> u64 {
    if now < last {
        0
    } else {
        PUSH_EVERY_MS.saturating_sub(now - last)
    }
}

pub(crate) fn push_view(app: &AppHandle, state: &Arc<SharedState>, v: &AgentView) {
    *state.agent_view.lock().unwrap() = Some(v.clone());
    if reopens_panel(v) {
        state.agent_panel.store(true, Ordering::SeqCst);
    }
    let wait = push_wait(crate::agents::runtime::now_ms(), LAST_PUSH_MS.load(Ordering::SeqCst));
    // A finished task and a new ask are drawn at once; streaming waits its turn.
    if wait == 0 || v.phase.is_finished() || v.permission.is_some() {
        draw_panel(app, state);
    } else if !PUSH_PENDING.swap(true, Ordering::SeqCst) {
        let (app, state) = (app.clone(), state.clone());
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            draw_panel(&app, &state);
        });
    }
}

/// Draws the latest view (the one stored, which may be newer than the caller's).
fn draw_panel(app: &AppHandle, state: &Arc<SharedState>) {
    PUSH_PENDING.store(false, Ordering::SeqCst);
    LAST_PUSH_MS.store(crate::agents::runtime::now_ms(), Ordering::SeqCst);
    let view = state.agent_view.lock().unwrap().clone();
    if let (true, Some(v)) = (panel_visible(state), view) {
        show_overlay(app, state, panel_payload(&v), true);
    }
    refresh_esc(state);
}

/// When the capsule would hide and the panel is open behind it: the panel.
pub(crate) fn panel_to_restore(state: &SharedState) -> Option<OverlayPayload> {
    if !panel_visible(state) {
        return None;
    }
    state.agent_view.lock().unwrap().as_ref().map(|v| panel_payload(v))
}

/// Sends the polished instruction to the agent; the capsule becomes its panel.
/// `item` is saved to history when the task ends, with the agent's reply.
pub(crate) fn start_task(app: &AppHandle, state: &Arc<SharedState>, job: AgentJob, instruction: String, mut item: HistoryItem) {
    state.agent_panel.store(true, Ordering::SeqCst);
    state.agent.set_auto_approve(state.config.lock().unwrap().agent_auto_approve);
    // Only the newest turn draws the panel: an interrupted one's last frames are dropped.
    let turn = TURN_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if job.interject && state.agent.is_busy() {
        // The panel moves to the new turn at once; the old one, stopping, sits above it.
        let old = state.agent_view.lock().unwrap().clone();
        let mut pending = view::new_view(&job.entry.id, &job.entry.name, &instruction);
        if let Some(old) = old {
            let mut stopped = view::past_turn(&old);
            stopped.phase = AgentPhase::Cancelled;
            pending.earlier = old.earlier.clone();
            view::remember(&mut pending.earlier, stopped);
        }
        push_view(app, state, &pending);
    }
    let (app, state) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move {
        let mut extra = Vec::new();
        // Said while the agent worked, and it still does: that turn stops for these words.
        if job.interject && state.agent.is_busy() {
            extra.push(view::INTERJECTION_NOTE.to_string());
        }
        // What the pointer did: files behind a short note; the agent decides whether to look.
        let written = match job.attention.clone() {
            Some(cap) => tokio::task::spawn_blocking(move || {
                let cap = cap.lock().unwrap();
                let shot = cap.shot.as_ref()?;
                Some(crate::agents::attention::write_files(shot, &cap.samples, crate::agents::runtime::now_ms()))
            })
            .await
            .ok()
            .flatten(),
            None => None,
        };
        let thumb = match written {
            Some(Ok(w)) => {
                extra.push(w.note);
                w.thumb
            }
            Some(Err(e)) => {
                crate::hotkey::log_hotkey(&state, &format!("attention not saved: {e}"));
                None
            }
            None => None,
        };
        let prompt = view::build_prompt(&instruction, &job.scene, item.app_name.as_deref(), &extra);
        let head = crate::agents::runtime::TurnHead { instruction: instruction.clone(), thumb };
        let (app_v, state_v) = (app.clone(), state.clone());
        let v = state
            .agent
            .run(&job.entry, job.launch.clone(), job.cwd.clone(), prompt, head, move |v| {
                if TURN_GEN.load(Ordering::SeqCst) == turn {
                    push_view(&app_v, &state_v, v)
                }
            })
            .await;
        crate::hotkey::log_hotkey(&state, &format!("agent task ended: {:?}", v.phase));
        item.polished_text = v.text.trim().to_string();
        item.agent = Some(record(&job, outcome_of(v.phase)));
        if v.phase == AgentPhase::Failed {
            item.status = RecordStatus::Failed;
            item.error_message = v.error.clone();
        }
        let retention = state.config.lock().unwrap().history_retention_days;
        {
            let mut history = state.history.lock().unwrap();
            if let Err(err) = state.storage.store_item(&mut history, item, false, retention) {
                let _ = app.emit(crate::events::TOAST_WARNING, format!("未保存任务记录: {err}"));
                return;
            }
        }
        let _ = app.emit(crate::events::HISTORY_UPDATED, &*state.history.lock().unwrap());
    });
}

/// Hides the panel. A task still running goes on and lands in history.
/// Closing the panel hides the overlay only when nothing else is in it: a capsule
/// that is listening or working stays up.
pub fn close_hides_overlay(recording: bool, processing: bool) -> bool {
    !recording && !processing
}

pub(crate) fn close_panel(app: &AppHandle, state: &Arc<SharedState>) {
    if state.agent_panel.swap(false, Ordering::SeqCst) {
        *state.agent_view.lock().unwrap() = None;
        state.overlay_hover.store(false, Ordering::SeqCst);
        if close_hides_overlay(state.is_recording.load(Ordering::SeqCst), state.is_processing.load(Ordering::SeqCst)) {
            state.hotkey_ctrl.set_active(false);
            hide_overlay(app, state);
        }
    }
}

/// Esc while the panel is up: stop the task, or close the panel once it ended.
/// `false` when the panel is not up (Esc means what it always meant).
pub(crate) fn on_escape(app: &AppHandle, state: &Arc<SharedState>) -> bool {
    let pending = state.agent_view.lock().unwrap().as_ref().is_some_and(|v| v.permission.is_some());
    if !esc_armed(panel_visible(state), pending, state.overlay_hover.load(Ordering::SeqCst)) {
        return false;
    }
    if state.agent.is_busy() {
        state.agent.cancel();
    } else {
        close_panel(app, state);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_panel_leaves_a_capsule_in_use_alone() {
        assert!(close_hides_overlay(false, false));
        assert!(!close_hides_overlay(true, false));
        assert!(!close_hides_overlay(false, true));
    }

    #[test]
    fn no_real_agent_while_the_unfinished_guide_is_in_front() {
        // (agent_mode, onboarding_completed, guide_in_front)
        assert!(agent_allowed(true, true, true));
        assert!(agent_allowed(true, true, false));
        assert!(!agent_allowed(true, false, true));
        // Replaying the guide doesn't switch the agent off in other apps.
        assert!(agent_allowed(true, false, false));
        assert!(!agent_allowed(false, true, false));
    }

    #[test]
    fn flip_outcome_covers_each_case() {
        assert_eq!(flip_outcome(false, false, false, true, true), Flip::Ignored);
        assert_eq!(flip_outcome(true, true, false, true, true), Flip::Ignored);
        assert_eq!(flip_outcome(true, false, true, true, true), Flip::ToDictation);
        assert_eq!(flip_outcome(true, false, false, true, true), Flip::ToAgent);
        assert_eq!(flip_outcome(true, false, false, false, true), Flip::Refused);
        assert_eq!(flip_outcome(true, false, false, true, false), Flip::Refused);
    }

    #[test]
    fn route_press_table() {
        use FocusKind::*;
        // A selection is always a rewrite, even with the agent panel open.
        assert_eq!(route_press(true, NotEditable, true, false), PressRoute::Rewrite);
        assert_eq!(route_press(true, Unknown, true, true), PressRoute::Rewrite);
        // Outside a text field with a ready agent (also while it works: an interjection).
        assert_eq!(route_press(false, NotEditable, true, false), PressRoute::Agent);
        // In a text field dictation works even while the agent panel is open.
        assert_eq!(route_press(false, Editable, true, false), PressRoute::Dictate);
        assert_eq!(route_press(false, Editable, true, true), PressRoute::Dictate);
        // Not sure where we are: dictate when no panel is open, follow up with the agent when it is.
        assert_eq!(route_press(false, Unknown, true, false), PressRoute::Dictate);
        assert_eq!(route_press(false, Unknown, true, true), PressRoute::Agent);
        // Agent mode off or not ready: dictate everywhere.
        assert_eq!(route_press(false, NotEditable, false, false), PressRoute::Dictate);
        assert_eq!(route_press(false, Unknown, false, true), PressRoute::Dictate);
    }

    #[test]
    fn panel_updates_are_spaced_out() {
        // Streaming sends many small updates; the panel is redrawn at most every PUSH_EVERY_MS.
        assert_eq!(push_wait(1000, 0), 0);
        assert_eq!(push_wait(1000, 990), PUSH_EVERY_MS - 10);
        assert_eq!(push_wait(1000, 1000 - PUSH_EVERY_MS), 0);
        // A clock that went backwards never blocks updates.
        assert_eq!(push_wait(1000, 5000), 0);
    }

    #[test]
    fn selection_and_scene_are_read_at_the_same_time() {
        // Both reads wait on other apps; one after the other they would delay the mic twice.
        let (tx1, rx1) = std::sync::mpsc::channel();
        let (tx2, rx2) = std::sync::mpsc::channel();
        let (a, b) = read_together(
            move || {
                tx1.send(()).unwrap();
                rx2.recv_timeout(Duration::from_secs(2))
                    .expect("second read did not run concurrently");
                1
            },
            move || {
                tx2.send(()).unwrap();
                rx1.recv_timeout(Duration::from_secs(2))
                    .expect("first read did not run concurrently");
                2
            },
        );
        assert_eq!((a, b), (1, 2));
    }

    #[test]
    fn a_press_that_failed_before_the_agent_is_still_an_agent_record() {
        let job = AgentJob {
            entry: crate::agents::catalog::builtin_entries().into_iter().next().unwrap(),
            launch: crate::agents::detect::Launchable { program: "x".into(), args: vec![], env: vec![] },
            scene: Default::default(),
            cwd: PathBuf::from("C:\\w"),
            interject: false,
            attention: None,
            panel_before: false,
        };
        let r = record(&job, "failed");
        assert_eq!(r.agent_id, job.entry.id);
        assert_eq!(r.agent_name, job.entry.name);
        assert_eq!(r.cwd, "C:\\w");
        assert_eq!(r.outcome, "failed");
    }

    #[test]
    fn agent_items_are_not_counted_in_stats() {
        use crate::models::{HistoryItem, PolishStyle, ProviderId, RecordStatus};
        let mut item = HistoryItem {
            id: "1".into(),
            created_at: String::new(),
            duration_ms: 1000,
            provider: ProviderId::Siliconflow,
            style: PolishStyle::Natural,
            raw_text: "整理桌面".into(),
            polished_text: String::new(),
            status: RecordStatus::Success,
            audio_file: None,
            error_message: None,
            app_exe: None,
            app_name: None,
            style_name: None,
            rewrite_source: None,
            agent: None,
        };
        assert!(counts_in_stats(&item));
        item.agent = Some(AgentRecord {
            agent_id: "claude".into(),
            agent_name: "Claude Code".into(),
            cwd: "C:\\".into(),
            outcome: "done".into(),
        });
        assert!(!counts_in_stats(&item));
    }

    #[test]
    fn esc_is_captured_only_for_an_ask_or_under_the_pointer() {
        // Esc belongs to the app in front unless the panel is asking or being pointed at.
        assert!(!esc_armed(true, false, false));
        assert!(esc_armed(true, true, false));
        assert!(esc_armed(true, false, true));
        // A panel covered by a dictation or closed never takes Esc.
        assert!(!esc_armed(false, true, true));
    }

    #[test]
    fn a_permission_ask_reopens_a_closed_panel() {
        let mut v = view::new_view("claude", "Claude Code", "x");
        assert!(!reopens_panel(&v));
        v.permission = Some(crate::models::AgentPermissionView { request_id: 1, title: String::new(), options: vec![] });
        assert!(reopens_panel(&v));
    }

    #[test]
    fn outcome_maps_phase() {
        assert_eq!(outcome_of(AgentPhase::Done), "done");
        assert_eq!(outcome_of(AgentPhase::Cancelled), "cancelled");
        assert_eq!(outcome_of(AgentPhase::Failed), "failed");
        assert_eq!(outcome_of(AgentPhase::Working), "failed");
    }
}
