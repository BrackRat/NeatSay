//! The onboarding playground: while a beat shows, a press is routed the way that beat
//! teaches, heard as usual, and handed back to the main window. Nothing is pasted,
//! saved, counted or sent to an agent.

use crate::state::SharedState;
use serde::Serialize;
use tauri::{AppHandle, Manager};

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

/// Beats 1 and 2 hand the press to the agent; beat 3 starts as dictation and teaches the flip.
pub fn route(beat: u8) -> Option<Route> {
    match beat {
        1 | 2 => Some(Route { to_agent: true, flip: false }),
        3 => Some(Route { to_agent: false, flip: true }),
        _ => None,
    }
}

/// A beat as it starts, with its press routed as the beat says.
pub fn start(beat: u8) -> Option<Rehearsal> {
    route(beat).map(|r| Rehearsal { beat, to_agent: r.to_agent })
}

/// The rehearsal in force: only while the main window shows, so one left behind
/// (window hidden mid-playground) never swallows a real press.
pub(crate) fn active(app: &AppHandle, state: &SharedState) -> Option<Rehearsal> {
    let r = (*state.rehearsal.lock().unwrap())?;
    let shown = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    shown.then_some(r)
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
    fn each_beat_has_its_route() {
        assert_eq!(route(1), Some(Route { to_agent: true, flip: false }));
        assert_eq!(route(2), Some(Route { to_agent: true, flip: false }));
        assert_eq!(route(3), Some(Route { to_agent: false, flip: true }));
        assert_eq!(route(0), None);
        assert_eq!(route(4), None);
    }
}
