//! Commands from the onboarding playground.

use crate::dictation::{agent, rehearsal};
use crate::models::AgentView;
use crate::state::SharedState;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, State};

/// The beat showing (1–5), or none once the playground is left; `source` is the text
/// selected in the playground's chat box (rewritten by a press in beat 2).
#[tauri::command]
pub fn set_rehearsal(beat: Option<u8>, source: Option<String>, state: State<'_, Arc<SharedState>>) {
    *state.rehearsal.lock().unwrap() = beat.and_then(rehearsal::start);
    *state.rehearsal_source.lock().unwrap() = source;
}

/// A frame of the scripted agent, drawn in the real panel. `opens` marks a run's
/// first frame; later frames are dropped once the user closed the panel.
#[tauri::command]
pub async fn rehearsal_show(
    view: AgentView,
    opens: bool,
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
) -> Result<(), String> {
    if !rehearsal::frame_shows(opens, state.agent_panel.load(Ordering::SeqCst)) {
        return Ok(());
    }
    state.agent_panel.store(true, Ordering::SeqCst);
    agent::push_view(&app, state.inner(), &view);
    Ok(())
}

#[tauri::command]
pub fn rehearsal_close(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    agent::close_panel(&app, state.inner());
}
