//! Commands from the overlay capsule.

use crate::hotkey::log_hotkey;
use crate::models::{OverlayPayload, OverlayState};
use crate::overlay::hide_overlay;
use crate::platform::hide_overlay_window;
use crate::state::{monotonic_ms, SharedState};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn dismiss_overlay(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    log_hotkey(state.inner(), "ui dismiss_overlay");
    hide_overlay(&app, state.inner());
}

#[tauri::command]
pub fn get_overlay_state(app: AppHandle, state: State<'_, Arc<SharedState>>) -> OverlayPayload {
    let payload = state.overlay_payload.lock().unwrap().clone();
    if payload.state == OverlayState::Hidden {
        if let Some(overlay) = app.get_webview_window("overlay") {
            if overlay.is_visible().unwrap_or(false) {
                let overlay_for_main = overlay.clone();
                let state_for_main = state.inner().clone();
                let gen = state.overlay_gen.load(Ordering::SeqCst);
                let _ = overlay.run_on_main_thread(move || {
                    if state_for_main.overlay_gen.load(Ordering::SeqCst) == gen {
                        hide_overlay_window(&overlay_for_main);
                    }
                });
            }
        }
    }
    payload
}

#[tauri::command]
pub fn ack_overlay_state(state: State<'_, Arc<SharedState>>, gen: u64) {
    state.overlay_acked_gen.fetch_max(gen, Ordering::SeqCst);
}

/// The overlay reports the pointer entering/leaving the done capsule.
#[tauri::command]
pub fn set_overlay_hover(state: State<'_, Arc<SharedState>>, hovering: bool) {
    state.overlay_hover.store(hovering, Ordering::SeqCst);
    if !hovering {
        state
            .overlay_hover_left_at
            .store(monotonic_ms(), Ordering::SeqCst);
    }
    // The agent panel takes Esc while the pointer is on it.
    crate::dictation::agent::refresh_esc(&state);
}

/// Where the overlay page shows something, in CSS px of a `vw` x `vh` page.
#[derive(serde::Deserialize)]
pub struct OverlayRegion {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    vw: f64,
    vh: f64,
}

/// The page reports what it shows; the rest of the window lets clicks through to the
/// app below. None (nothing reported) makes the whole window count.
#[tauri::command]
pub fn set_overlay_region(app: AppHandle, region: Option<OverlayRegion>) {
    let Some(window) = app.get_webview_window("overlay") else {
        return;
    };
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Some(r) = region else {
            crate::platform::set_overlay_region(&w, None);
            return;
        };
        let (Ok(size), Ok(scale)) = (w.outer_size(), w.scale_factor()) else {
            return;
        };
        let px = crate::platform::overlay_geometry::region_physical(
            (r.x, r.y, r.w, r.h),
            (r.vw, r.vh),
            (size.width as i32, size.height as i32),
            scale,
        );
        // A region measured for another size waits for the page's next report.
        if px.is_some() {
            crate::platform::set_overlay_region(&w, px);
        }
    });
}
