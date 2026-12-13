//! One dictation: record → transcribe → polish → paste, plus cancel and interrupted saves.

pub(crate) mod agent;
pub(crate) mod live;
pub(crate) mod rehearsal;
pub(crate) mod style;

use crate::audio::AudioRecorder;
use crate::dictation::style::{config_for_style, style_label};
use crate::hotkey::log_hotkey;
use crate::models::{
    AppConfig, HistoryItem, OverlayPayload, OverlayState, PolishStyle, RecordStatus,
};
use crate::overlay::{
    attach_app_icon, done_hide_due, hide_overlay, listening_payload, overlay_style_fields,
    show_overlay,
};
use crate::platform::{paste_text_preserving_clipboard, HotkeyControl};
use crate::rewrite::RewriteJob;
use crate::state::{monotonic_ms, SharedState};
use crate::storage::{prune_history_by_retention, record_daily_stat};
use crate::style_select::{AppIdentity, DictationStyle};
use chrono::{Local, Timelike, Utc};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::{pipeline, platform};

pub(crate) fn cancel_pending_mic_init(state: &SharedState) -> u64 {
    let next_gen = state.recording_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(flag) = state.init_abort.lock().unwrap().take() {
        flag.store(true, Ordering::SeqCst);
    }
    next_gen
}

pub(crate) fn cancel_active_dictation(app: &AppHandle, state: &Arc<SharedState>) {
    state.pipeline_gen.fetch_add(1, Ordering::SeqCst);
    cancel_pending_mic_init(state);
    if state.is_recording.swap(false, Ordering::SeqCst) {
        state.hotkey_ctrl.set_listening(false);
        let _ = state.recorder.lock().unwrap().take();
        let _ = app.emit_to("main", crate::events::RECORDING_STATE, false);
    }
    if let Some(live) = state.live.lock().unwrap().take() {
        live.abort();
    }
    if let Some(handle) = state.active_pipeline.lock().unwrap().take() {
        handle.abort();
    }
    *state.rewrite.lock().unwrap() = None;
    state.is_processing.store(false, Ordering::SeqCst);
    state.hotkey_ctrl.set_active(false);
    hide_overlay(app, state);
}

pub(crate) fn begin_recording(app: &AppHandle, state: &Arc<SharedState>) -> Result<(), String> {
    if state.is_recording.swap(true, Ordering::SeqCst) {
        // Re-surface the capsule in case an AV/OS prompt covered it or an earlier key-up was missed.
        show_overlay(app, state, listening_payload(state), true);
        return Ok(());
    }

    if state.is_processing.swap(false, Ordering::SeqCst) {
        log_hotkey(state, "start interrupts in-flight transcription");
        state.pipeline_gen.fetch_add(1, Ordering::SeqCst);
        if let Some(handle) = state.active_pipeline.lock().unwrap().take() {
            handle.abort();
        }
    }

    let config = state.config.lock().unwrap().clone();
    if !config.is_active_provider_ready() {
        state.is_recording.store(false, Ordering::SeqCst);
        state.hotkey_ctrl.set_listening(false);
        state.hotkey_ctrl.set_active(false);
        let _ = app.emit_to("main", crate::events::RECORDING_STATE, false);
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
        let _ = app.emit(crate::events::TOAST_WARNING, "请先选择服务商并配置 API Key");
        return Err("请先配置 API Key".to_string());
    }

    let rec_gen = state.recording_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let abort_flag = Arc::new(AtomicBool::new(false));
    if let Some(prev) = state.init_abort.lock().unwrap().replace(abort_flag.clone()) {
        prev.store(true, Ordering::SeqCst);
    }

    // In the onboarding playground the beat decides where the press goes; nothing real is read.
    state.press_in_guide.store(rehearsal::guide_in_front(app), Ordering::SeqCst);
    let rehearsing = rehearsal::active(app, state).and_then(|r| rehearsal::start(r.beat));
    *state.rehearsal_press.lock().unwrap() = rehearsing;
    if let Some(r) = rehearsing {
        let flip = rehearsal::route(r.beat).is_some_and(|route| route.flip);
        state.hotkey_ctrl.set_flip_enabled(flip);
        state.press_can_flip.store(flip, Ordering::SeqCst);
        *state.press_scene.lock().unwrap() = None;
        *state.agent_job.lock().unwrap() = None;
        let source = state.rehearsal_source.lock().unwrap().clone();
        *state.rewrite.lock().unwrap() = rehearsal::rewrite_source(r.beat, source.as_deref())
            .map(|source| RewriteJob { source, target: None });
        rehearsal::forget_retry(
            &mut state.last_audio.lock().unwrap(),
            &mut state.last_failed_item_id.lock().unwrap(),
        );
        if r.to_agent {
            // The real pointer trail: harmless, and what the user will see later.
            let _ = agent::start_capture(state);
        }
    } else {
        // Text selected in the app in front turns this dictation into a rewrite of it.
        // Read alongside it: where the press happened, in case it goes to the agent.
        let want_scene = agent::ready_agent(state).is_some();
        // Right Shift flips the press to the agent only when there is one to go to.
        state.hotkey_ctrl.set_flip_enabled(want_scene);
        state.press_can_flip.store(want_scene, Ordering::SeqCst);
        let (selection, scene) = agent::read_together(
            || config.rewrite_selection.then(platform::read_selection).flatten(),
            move || want_scene.then(platform::read_scene),
        );
        let rewrite = match selection.map(crate::rewrite::job_for) {
            Some(Err(refusal)) => {
                // Said in passing, like "no speech": nothing was recorded, nothing to retry.
                log_hotkey(state, &format!("selection not rewritten: {refusal:?}"));
                state.is_recording.store(false, Ordering::SeqCst);
                state.hotkey_ctrl.set_listening(false);
                state.hotkey_ctrl.set_active(false);
                *state.rewrite.lock().unwrap() = None;
                let gen = show_overlay(
                    app,
                    state,
                    OverlayPayload {
                        state: OverlayState::Silent,
                        error: Some(refusal.message().to_string()),
                        ..Default::default()
                    },
                    false,
                );
                let (app_hide, state_hide) = (app.clone(), state.clone());
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(2200)).await;
                    if state_hide.overlay_gen.load(Ordering::SeqCst) == gen {
                        hide_overlay(&app_hide, &state_hide);
                    }
                });
                return Err(refusal.message().to_string());
            }
            Some(Ok(job)) => {
                log_hotkey(
                    state,
                    &format!("rewriting selection ({} chars)", job.source.chars().count()),
                );
                Some(job)
            }
            None => None,
        };
        // Kept for a right-Shift flip, which may hand this press to the agent later.
        *state.press_scene.lock().unwrap() = scene.clone();
        // No selection: outside a text field the spoken task may go to the agent.
        if rewrite.is_none() {
            agent::route_agent_press(app, state, scene);
        } else {
            *state.agent_job.lock().unwrap() = None;
        }
        *state.rewrite.lock().unwrap() = rewrite;
    }

    let foreground = platform::foreground_app();
    if let Some((fg_app, fg_path)) = &foreground {
        state.icons.get_or_extract(&fg_app.exe, fg_path);
    }
    *state.dictation.lock().unwrap() = DictationStyle::begin(
        &config.app_style_rules,
        foreground.map(|(fg_app, _)| fg_app),
        config.polish_style,
    );
    state.hotkey_ctrl.set_active(true);
    state.hotkey_ctrl.set_listening(true);
    let _ = app.emit_to("main", crate::events::RECORDING_STATE, true);

    show_overlay(app, state, listening_payload(state), true);

    let app_async = app.clone();
    let state_async = state.clone();
    let mic = config.microphone.clone();
    tauri::async_runtime::spawn(async move {
        let app_for_level = app_async.clone();
        let state_for_level = state_async.clone();
        let abort_for_start = abort_flag.clone();
        let started = tokio::task::spawn_blocking(move || {
            AudioRecorder::start(mic, abort_for_start, move |level, duration_ms| {
                if state_for_level.recording_gen.load(Ordering::SeqCst) != rec_gen
                    || !state_for_level.is_recording.load(Ordering::SeqCst)
                {
                    return;
                }
                let _ = app_for_level.emit_to(
                    "overlay",
                    "overlay-level",
                    serde_json::json!({ "level": level, "duration_ms": duration_ms }),
                );
            })
        })
        .await;

        match started {
            Ok(Ok(recorder)) => {
                let active = {
                    let mut guard = state_async.recorder.lock().unwrap();
                    if state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                        && state_async.is_recording.load(Ordering::SeqCst)
                    {
                        // Start recognising while the user speaks, when the provider can.
                        let config = state_async.config.lock().unwrap().clone();
                        let started = live::wants_live(&config).then(|| {
                            let dictionary = state_async.dictionary.lock().unwrap().clone();
                            live::start(
                                &app_async,
                                &config,
                                &dictionary,
                                recorder.snapshot_handle(),
                                rec_gen,
                            )
                        });
                        if let Some(old) = std::mem::replace(&mut *state_async.live.lock().unwrap(), started) {
                            old.abort();
                        }
                        *guard = Some(recorder);
                        true
                    } else {
                        drop(recorder);
                        false
                    }
                };
                if active
                    && state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                    && state_async.is_recording.load(Ordering::SeqCst)
                {
                    // Re-raise the overlay after mic initialization (e.g. once an AV/OS prompt closes).
                    show_overlay(
                        &app_async,
                        &state_async,
                        listening_payload(&state_async),
                        true,
                    );
                }
            }
            Ok(Err(err)) => {
                if state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                    && state_async.is_recording.swap(false, Ordering::SeqCst)
                {
                    state_async.hotkey_ctrl.set_listening(false);
                    log_hotkey(&state_async, &format!("start failed: {err}"));
                    state_async.hotkey_ctrl.set_active(false);
                    let _ = app_async.emit_to("main", crate::events::RECORDING_STATE, false);
                    show_overlay(
                        &app_async,
                        &state_async,
                        OverlayPayload {
                            state: OverlayState::Error,
                            error: Some(err),
                            ..Default::default()
                        },
                        true,
                    );
                }
            }
            Err(_) => {
                log_hotkey(&state_async, "start failed: mic init task crashed");
                if state_async.recording_gen.load(Ordering::SeqCst) == rec_gen
                    && state_async.is_recording.swap(false, Ordering::SeqCst)
                {
                    state_async.hotkey_ctrl.set_listening(false);
                    state_async.hotkey_ctrl.set_active(false);
                    let _ = app_async.emit_to("main", crate::events::RECORDING_STATE, false);
                    hide_overlay(&app_async, &state_async);
                }
            }
        }
    });

    Ok(())
}

pub(crate) async fn finish_recording(app: AppHandle, state: Arc<SharedState>) {
    let finish_gen = cancel_pending_mic_init(&state);
    if !state.is_recording.swap(false, Ordering::SeqCst) {
        return;
    }
    state.hotkey_ctrl.set_listening(false);
    let (locked_style, locked_app) = {
        let mut d = state.dictation.lock().unwrap();
        d.lock();
        (d.style.clone(), d.app.clone())
    };
    let rehearsing = state.rehearsal_press.lock().unwrap().take();
    if rehearsing.is_none() {
        *state.last_dictation.lock().unwrap() = Some((locked_style.clone(), locked_app.clone()));
    }
    let rewrite = state.rewrite.lock().unwrap().take();
    if rehearsing.is_none() {
        *state.last_rewrite.lock().unwrap() = rewrite.clone();
    }
    let agent_job = state.agent_job.lock().unwrap().take();
    if rehearsing.is_none() {
        *state.last_agent_job.lock().unwrap() = agent_job.clone();
    }
    let _ = app.emit_to("main", crate::events::RECORDING_STATE, false);

    let recorder = state.recorder.lock().unwrap().take();
    // Aborted on every early return below; taken for the final text at the end.
    let mut live = live::LiveGuard(state.live.lock().unwrap().take());
    let Some(rec) = recorder else {
        if state.recording_gen.load(Ordering::SeqCst) == finish_gen {
            state.hotkey_ctrl.set_active(false);
            hide_overlay(&app, &state);
        }
        return;
    };

    if let Some(l) = live.0.as_mut() {
        l.stop_feeding().await;
    }
    let recorded = match tokio::task::spawn_blocking(move || rec.stop()).await {
        Ok(Ok(data)) => data,
        Ok(Err(err)) => {
            if state.recording_gen.load(Ordering::SeqCst) != finish_gen {
                return;
            }
            state.hotkey_ctrl.set_active(false);
            show_overlay(
                &app,
                &state,
                OverlayPayload {
                    state: OverlayState::Error,
                    error: Some(err),
                    ..Default::default()
                },
                true,
            );
            return;
        }
        Err(_) => {
            if state.recording_gen.load(Ordering::SeqCst) != finish_gen {
                return;
            }
            state.hotkey_ctrl.set_active(false);
            hide_overlay(&app, &state);
            return;
        }
    };

    if state.recording_gen.load(Ordering::SeqCst) != finish_gen {
        return;
    }

    if recorded.duration_ms < 350 || recorded.wav_bytes.len() <= 44 {
        log_hotkey(
            &state,
            &format!("recording too short ({} ms), dropped", recorded.duration_ms),
        );
        state.hotkey_ctrl.set_active(false);
        hide_overlay(&app, &state);
        return;
    }

    if !recorded.has_speech {
        log_hotkey(
            &state,
            &format!("no speech detected ({} ms), dropped", recorded.duration_ms),
        );
        state.hotkey_ctrl.set_active(false);
        let gen = show_overlay(
            &app,
            &state,
            OverlayPayload {
                state: OverlayState::Silent,
                duration_ms: recorded.duration_ms,
                ..Default::default()
            },
            false,
        );
        let app_hide = app.clone();
        let state_hide = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1100)).await;
            if state_hide.overlay_gen.load(Ordering::SeqCst) == gen {
                hide_overlay(&app_hide, &state_hide);
            }
        });
        return;
    }

    if let Some(r) = rehearsing {
        let live_final = live.0.take().map(live::LiveDictation::into_final);
        let source = rewrite.map(|j| j.source);
        rehearsal::process(app, state, recorded.wav_bytes, recorded.duration_ms, live_final, r, source).await;
        return;
    }

    *state.last_audio.lock().unwrap() = Some((recorded.wav_bytes.clone(), recorded.duration_ms));
    *state.last_failed_item_id.lock().unwrap() = None;

    let live_final = live.0.take().map(live::LiveDictation::into_final);
    let _ = process_recorded_audio(
        app,
        state,
        recorded.wav_bytes,
        recorded.duration_ms,
        None,
        true,
        locked_style,
        locked_app,
        live_final,
        rewrite,
        agent_job,
    )
    .await;
}

pub(crate) async fn process_recorded_audio(
    app: AppHandle,
    state: Arc<SharedState>,
    wav_bytes: Vec<u8>,
    duration_ms: u64,
    existing_item_id: Option<String>,
    auto_paste: bool,
    style: PolishStyle,
    app_id: Option<AppIdentity>,
    live_asr: Option<pipeline::LiveAsr>,
    rewrite: Option<RewriteJob>,
    agent_job: Option<agent::AgentJob>,
) -> Result<HistoryItem, String> {
    let rewrite_info = rewrite.as_ref().map(|j| crate::rewrite::overlay_info(&j.source));
    let rewrite_source = rewrite.as_ref().map(|j| j.source.clone());
    let app_exe = app_id.as_ref().map(|a| a.exe.clone());
    let app_name = app_id.as_ref().map(|a| a.display_name.clone());
    // The live dictation's style state, when this run is that dictation.
    let live = {
        let d = state.dictation.lock().unwrap();
        (d.locked && d.style == style && d.app == app_id).then(|| d.clone())
    };
    let shown = live.clone().unwrap_or_else(|| DictationStyle {
        style: style.clone(),
        app: app_id.clone(),
        locked: true,
        ..Default::default()
    });
    let my_gen = state.pipeline_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(prev) = state.active_pipeline.lock().unwrap().take() {
        prev.abort();
    }
    state.is_processing.store(true, Ordering::SeqCst);

    if auto_paste {
        state.hotkey_ctrl.set_active(true);
        show_overlay(
            &app,
            &state,
            {
                let mut p = OverlayPayload {
                    state: OverlayState::Polishing,
                    duration_ms,
                    caption: live_asr.is_some(),
                    ..Default::default()
                };
                overlay_style_fields(&shown, &state.config.lock().unwrap(), &mut p);
                attach_app_icon(&state, shown.app.as_ref(), &mut p);
                p.rewrite = rewrite_info.clone();
                // Keeps the agent window, so the capsule can morph into the panel.
                p.agent_target = agent_job.as_ref().map(|j| j.entry.name.clone());
                p.agent_window = state.press_can_flip.load(Ordering::SeqCst);
                p
            },
            true,
        );
    }

    let (config, dictionary) = {
        let c = config_for_style(&state.config.lock().unwrap(), style);
        let d = state.dictionary.lock().unwrap().clone();
        (c, d)
    };

    let wav_for_task = wav_bytes.clone();
    let cfg_for_task = config.clone();
    let dict_for_task = dictionary.clone();
    let source_for_task = rewrite_source.clone();
    let task = tokio::spawn(async move {
        pipeline::dictate_streaming_live(
            &cfg_for_task,
            &dict_for_task,
            &wav_for_task,
            live_asr,
            source_for_task.as_deref(),
            |_, _| {},
        )
        .await
    });
    *state.active_pipeline.lock().unwrap() = Some(task.abort_handle());

    let join_res = task.await;
    if state.pipeline_gen.load(Ordering::SeqCst) == my_gen {
        let _ = state.active_pipeline.lock().unwrap().take();
        state.is_processing.store(false, Ordering::SeqCst);
        if auto_paste {
            state.hotkey_ctrl.set_active(false);
        }
    } else {
        // Superseded by a cancel or a new recording. Don't let the dictation
        // vanish: keep a retryable record (with its audio) in history.
        log_hotkey(
            &state,
            &format!("transcription interrupted ({duration_ms} ms audio), kept in history"),
        );
        if existing_item_id.is_none() {
            save_interrupted_dictation(
                &app,
                &state,
                &config,
                app_id.as_ref(),
                &wav_bytes,
                duration_ms,
                rewrite_source.clone(),
                join_res,
            );
        }
        return Err("已取消".to_string());
    }

    let stream_res = match join_res {
        Ok(res) => res,
        Err(_) => return Err("已取消".to_string()),
    };

    match stream_res {
        Ok(result) => {
            log_hotkey(
                &state,
                &format!(
                    "transcription ok ({} ms audio, {} chars)",
                    duration_ms,
                    result.polished_text.chars().count()
                ),
            );
            *state.last_raw_text.lock().unwrap() = Some(result.raw_text.clone());
            *state.last_failed_item_id.lock().unwrap() = None;

            // A task for the agent: it is sent, not pasted, and saved when it ends.
            if let Some(job) = agent_job {
                let item = HistoryItem {
                    id: Uuid::new_v4().to_string(),
                    created_at: Utc::now().to_rfc3339(),
                    duration_ms,
                    provider: config.effective_asr_provider(),
                    style: config.polish_style.clone(),
                    raw_text: result.raw_text,
                    polished_text: String::new(),
                    status: RecordStatus::Success,
                    audio_file: None,
                    error_message: None,
                    app_exe: app_exe.clone(),
                    app_name: app_name.clone(),
                    style_name: Some(style_label(&config.polish_style, &config)),
                    rewrite_source: None,
                    agent: None,
                };
                agent::start_task(&app, &state, job, result.polished_text, item.clone());
                return Ok(item);
            }

            let updated_item = {
                let mut history = state.history.lock().unwrap();
                if let Some(ref target_id) = existing_item_id {
                    if let Some(existing) = history.iter_mut().find(|i| &i.id == target_id) {
                        if let Some(old_file) = existing.audio_file.take() {
                            state.storage.delete_recording(&old_file);
                        }
                        existing.provider = config.effective_asr_provider();
                        existing.style = config.polish_style.clone();
                        existing.style_name = Some(style_label(&config.polish_style, &config));
                        existing.app_exe = app_exe.clone();
                        existing.app_name = app_name.clone();
                        existing.raw_text = result.raw_text;
                        existing.polished_text = result.polished_text.clone();
                        existing.rewrite_source = rewrite_source.clone();
                        existing.status = RecordStatus::Success;
                        existing.error_message = None;
                        let cloned = existing.clone();
                        let _ = state.storage.save_history(&history);
                        cloned
                    } else {
                        let new_item = HistoryItem {
                            id: Uuid::new_v4().to_string(),
                            created_at: Utc::now().to_rfc3339(),
                            duration_ms,
                            provider: config.effective_asr_provider(),
                            style: config.polish_style.clone(),
                            raw_text: result.raw_text,
                            polished_text: result.polished_text.clone(),
                            status: RecordStatus::Success,
                            audio_file: None,
                            error_message: None,
                            app_exe: app_exe.clone(),
                            app_name: app_name.clone(),
                            style_name: Some(style_label(&config.polish_style, &config)),
                            rewrite_source: rewrite_source.clone(),
                            agent: None,
                        };
                        history.insert(0, new_item.clone());
                        for audio in prune_history_by_retention(
                            &mut history,
                            config.history_retention_days,
                            Utc::now(),
                        ) {
                            state.storage.delete_recording(&audio);
                        }
                        let _ = state.storage.save_history(&history);
                        new_item
                    }
                } else {
                    let new_item = HistoryItem {
                        id: Uuid::new_v4().to_string(),
                        created_at: Utc::now().to_rfc3339(),
                        duration_ms,
                        provider: config.effective_asr_provider(),
                        style: config.polish_style.clone(),
                        raw_text: result.raw_text,
                        polished_text: result.polished_text.clone(),
                        status: RecordStatus::Success,
                        audio_file: None,
                        error_message: None,
                        app_exe: app_exe.clone(),
                        app_name: app_name.clone(),
                        style_name: Some(style_label(&config.polish_style, &config)),
                        rewrite_source: rewrite_source.clone(),
                        agent: None,
                    };
                    history.insert(0, new_item.clone());
                    for audio in prune_history_by_retention(
                        &mut history,
                        config.history_retention_days,
                        Utc::now(),
                    ) {
                        state.storage.delete_recording(&audio);
                    }
                    let _ = state.storage.save_history(&history);
                    new_item
                }
            };

            record_stat_and_emit(&app, &state, &updated_item);
            let _ = app.emit(crate::events::HISTORY_UPDATED, &*state.history.lock().unwrap());

            // A rewrite replaces the selection only if it is still there, unchanged:
            // pasting over whatever is selected now could destroy other text.
            let target = rewrite.as_ref().and_then(|j| j.target.clone().map(|t| (t, j.source.clone())));
            let still_there = match target {
                Some((target, source)) if auto_paste => tokio::task::spawn_blocking(move || {
                    platform::selection_still_there(&target, &source)
                })
                .await
                .unwrap_or(false),
                _ => true,
            };
            if auto_paste && !still_there {
                log_hotkey(&state, "selection changed, rewrite not pasted");
                show_overlay(
                    &app,
                    &state,
                    OverlayPayload {
                        state: OverlayState::Error,
                        raw_text: Some(updated_item.polished_text.clone()),
                        error: Some("选区已变化，没有替换".to_string()),
                        rewrite: rewrite_info.clone(),
                        ..Default::default()
                    },
                    true,
                );
                return Ok(updated_item);
            }

            if auto_paste {
                let text_to_paste = updated_item.polished_text.clone();
                let paste_res = tokio::task::spawn_blocking(move || {
                    paste_text_preserving_clipboard(&text_to_paste)
                })
                .await;

                match &paste_res {
                    Ok(Ok(report)) => log_hotkey(&state, report),
                    Ok(Err(err)) => log_hotkey(&state, &format!("paste failed: {err}")),
                    Err(_) => log_hotkey(&state, "paste failed: task crashed"),
                }
                if let Ok(Err(err)) = paste_res {
                    show_overlay(
                        &app,
                        &state,
                        OverlayPayload {
                            state: OverlayState::Error,
                            raw_text: Some(updated_item.polished_text.clone()),
                            error: Some(format!("文字已生成但自动粘贴失败: {err}")),
                            ..Default::default()
                        },
                        true,
                    );
                    return Ok(updated_item);
                }

                let preview = updated_item.polished_text.clone();
                let offered_rule = rewrite.is_none()
                    && !config.skip_polish
                    && live.as_ref().is_some_and(|d| d.offer_rule());
                let done_gen = show_overlay(
                    &app,
                    &state,
                    {
                        let mut p = OverlayPayload {
                            state: OverlayState::Done,
                            duration_ms,
                            preview: Some(preview),
                            ..Default::default()
                        };
                        overlay_style_fields(&shown, &config, &mut p);
                        attach_app_icon(&state, shown.app.as_ref(), &mut p);
                        p.offer_rule = offered_rule;
                        p.rewrite = rewrite_info.clone();
                        p
                    },
                    false,
                );

                // Leave time to click "以后在 X 里都这样" when it is offered, and
                // don't hide while the pointer rests on the capsule.
                let hide_ms = if offered_rule { 2600 } else { 780 };
                if offered_rule {
                    state.overlay_hover.store(false, Ordering::SeqCst);
                    state.overlay_hover_left_at.store(0, Ordering::SeqCst);
                }
                let app_hide = app.clone();
                let state_hide = state.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(hide_ms)).await;
                    let mut waited = hide_ms;
                    while offered_rule && state_hide.overlay_gen.load(Ordering::SeqCst) == done_gen
                    {
                        let left_at = state_hide.overlay_hover_left_at.load(Ordering::SeqCst);
                        let since_leave = if left_at == 0 {
                            u64::MAX
                        } else {
                            monotonic_ms().saturating_sub(left_at)
                        };
                        let hovering = state_hide.overlay_hover.load(Ordering::SeqCst);
                        if done_hide_due(hovering, since_leave, waited) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        waited += 150;
                    }
                    if state_hide.overlay_gen.load(Ordering::SeqCst) == done_gen {
                        hide_overlay(&app_hide, &state_hide);
                    }
                });
            } else {
                let _ = crate::commands::misc::copy_text(updated_item.polished_text.clone());
            }

            Ok(updated_item)
        }
        Err(failure) => {
            log_hotkey(
                &state,
                &format!(
                    "transcription {} ({} ms audio): {}",
                    if failure.is_silent {
                        "silent"
                    } else {
                        "failed"
                    },
                    duration_ms,
                    failure.message.chars().take(160).collect::<String>()
                ),
            );
            if failure.is_silent {
                if auto_paste {
                    let silent_gen = show_overlay(
                        &app,
                        &state,
                        OverlayPayload {
                            state: OverlayState::Silent,
                            duration_ms,
                            ..Default::default()
                        },
                        false,
                    );
                    let app_hide = app.clone();
                    let state_hide = state.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(1100)).await;
                        if state_hide.overlay_gen.load(Ordering::SeqCst) == silent_gen {
                            hide_overlay(&app_hide, &state_hide);
                        }
                    });
                }
                return Err(failure.message);
            }

            if let Some(ref raw) = failure.raw_text {
                *state.last_raw_text.lock().unwrap() = Some(raw.clone());
            }

            let item_id = existing_item_id.unwrap_or_else(|| Uuid::new_v4().to_string());
            let saved_audio = state.storage.save_recording(&item_id, &wav_bytes).ok();

            {
                let mut history = state.history.lock().unwrap();
                if let Some(existing) = history.iter_mut().find(|i| i.id == item_id) {
                    existing.status = RecordStatus::Failed;
                    existing.error_message = Some(failure.message.clone());
                    if let Some(ref raw) = failure.raw_text {
                        existing.raw_text = raw.clone();
                    }
                    existing.rewrite_source = rewrite_source.clone();
                    if let Some(job) = agent_job.as_ref() {
                        existing.agent = Some(agent::record(job, "failed"));
                    }
                    if existing.audio_file.is_none() {
                        existing.audio_file = saved_audio;
                    }
                } else {
                    history.insert(
                        0,
                        HistoryItem {
                            id: item_id.clone(),
                            created_at: Utc::now().to_rfc3339(),
                            duration_ms,
                            provider: config.effective_asr_provider(),
                            style: config.polish_style.clone(),
                            raw_text: failure.raw_text.clone().unwrap_or_default(),
                            polished_text: String::new(),
                            status: RecordStatus::Failed,
                            audio_file: saved_audio,
                            error_message: Some(failure.message.clone()),
                            app_exe: app_exe.clone(),
                            app_name: app_name.clone(),
                            style_name: Some(style_label(&config.polish_style, &config)),
                            rewrite_source: rewrite_source.clone(),
                            // Still the agent's: retrying must not paste the instruction.
                            agent: agent_job.as_ref().map(|job| agent::record(job, "failed")),
                        },
                    );
                }
                for audio in prune_history_by_retention(
                    &mut history,
                    config.history_retention_days,
                    Utc::now(),
                ) {
                    state.storage.delete_recording(&audio);
                }
                let _ = state.storage.save_history(&history);
                let _ = app.emit(crate::events::HISTORY_UPDATED, &*history);
            }

            *state.last_failed_item_id.lock().unwrap() = Some(item_id);

            if auto_paste {
                show_overlay(
                    &app,
                    &state,
                    OverlayPayload {
                        state: OverlayState::Error,
                        duration_ms,
                        // In a rewrite this would be the spoken instruction: nothing worth copying.
                        raw_text: if rewrite.is_some() { None } else { failure.raw_text },
                        error: Some(failure.message.clone()),
                        rewrite: rewrite_info,
                        ..Default::default()
                    },
                    true,
                );
            }

            Err(failure.message)
        }
    }
}

/// Records a dictation whose pipeline was cancelled or superseded, without
/// touching the overlay or pasting. A finished result is kept as a success; an
/// unfinished or failed one is kept as a failure with its audio, so it can be
/// retried from history. Silent results are dropped as usual.
pub(crate) fn save_interrupted_dictation(
    app: &AppHandle,
    state: &Arc<SharedState>,
    config: &AppConfig,
    app_id: Option<&AppIdentity>,
    wav_bytes: &[u8],
    duration_ms: u64,
    rewrite_source: Option<String>,
    join_res: Result<
        Result<pipeline::DictationSuccess, pipeline::PipelineFailure>,
        tokio::task::JoinError,
    >,
) {
    let id = Uuid::new_v4().to_string();
    let mut item = HistoryItem {
        id: id.clone(),
        created_at: Utc::now().to_rfc3339(),
        duration_ms,
        provider: config.effective_asr_provider(),
        style: config.polish_style.clone(),
        raw_text: String::new(),
        polished_text: String::new(),
        status: RecordStatus::Failed,
        audio_file: None,
        error_message: Some("转写被中断，可点击重试".to_string()),
        app_exe: app_id.map(|a| a.exe.clone()),
        app_name: app_id.map(|a| a.display_name.clone()),
        style_name: Some(style_label(&config.polish_style, &config)),
        rewrite_source,
        agent: None,
    };
    match join_res {
        Ok(Ok(result)) => {
            item.raw_text = result.raw_text;
            item.polished_text = result.polished_text;
            item.status = RecordStatus::Success;
            item.error_message = None;
        }
        Ok(Err(failure)) if failure.is_silent => return,
        Ok(Err(failure)) => {
            item.raw_text = failure.raw_text.unwrap_or_default();
            item.error_message = Some(failure.message);
        }
        Err(_) => {}
    }
    if item.status == RecordStatus::Failed {
        item.audio_file = state.storage.save_recording(&id, wav_bytes).ok();
    }
    {
        let mut history = state.history.lock().unwrap();
        history.insert(0, item.clone());
        for audio in
            prune_history_by_retention(&mut history, config.history_retention_days, Utc::now())
        {
            state.storage.delete_recording(&audio);
        }
        let _ = state.storage.save_history(&history);
        let _ = app.emit(crate::events::HISTORY_UPDATED, &*history);
    }
    if item.status == RecordStatus::Success {
        record_stat_and_emit(app, state, &item);
    } else {
        *state.last_failed_item_id.lock().unwrap() = Some(id);
    }
}

pub(crate) fn record_stat_and_emit(app: &AppHandle, state: &Arc<SharedState>, item: &HistoryItem) {
    if !agent::counts_in_stats(item) {
        return;
    }
    let now = Local::now();
    let today_key = now.format("%Y-%m-%d").to_string();
    let chars = item.polished_text.chars().count() as u64;
    let snapshot = {
        let mut stats = state.daily_stats.lock().unwrap();
        record_daily_stat(&mut stats, &today_key, now.hour(), chars, item.duration_ms);
        let _ = state.storage.save_daily_stats(&stats);
        stats.clone()
    };
    let _ = app.emit(crate::events::STATS_UPDATED, &snapshot);
}
