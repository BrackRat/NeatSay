//! History commands: delete, clear, re-polish, retry.

use crate::dictation::style::retry_context;
use crate::dictation::{process_recorded_audio, record_stat_and_emit};
use crate::models::{HistoryItem, PolishStyle, RecordStatus};
use crate::rewrite::RewriteJob;
use crate::state::SharedState;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

use crate::{pipeline, styles};

#[tauri::command]
pub fn delete_history_item(
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<Vec<HistoryItem>, String> {
    let mut history = state.history.lock().unwrap();
    let files_to_delete: Vec<String> = history
        .iter()
        .filter(|item| item.id == id)
        .filter_map(|item| item.audio_file.clone())
        .collect();
    history.retain(|item| item.id != id);
    state.storage.save_history(&history)?;
    for f in files_to_delete {
        state.storage.delete_recording(&f);
    }
    Ok(history.clone())
}

#[tauri::command]
pub fn clear_history(state: State<'_, Arc<SharedState>>) -> Result<(), String> {
    let mut history = state.history.lock().unwrap();
    let files_to_delete: Vec<String> = history
        .iter()
        .filter_map(|item| item.audio_file.clone())
        .collect();
    history.clear();
    state.storage.save_history(&history)?;
    for f in files_to_delete {
        state.storage.delete_recording(&f);
    }
    Ok(())
}

#[tauri::command]
pub async fn repolish_history_item(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
    style: PolishStyle,
) -> Result<HistoryItem, String> {
    let (config, dictionary, target_item) = {
        let cfg = state.config.lock().unwrap().clone();
        let dict = state.dictionary.lock().unwrap().clone();
        let history = state.history.lock().unwrap();
        let item = history
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| "未找到该记录".to_string())?;
        (cfg, dict, item)
    };
    if target_item.rewrite_source.is_some() {
        return Err("修改记录不能换风格重新生成".to_string());
    }

    let source = if !target_item.raw_text.trim().is_empty() {
        target_item.raw_text.clone()
    } else {
        target_item.polished_text.clone()
    };

    let new_text = pipeline::repolish_text(&config, &dictionary, &source, style.clone()).await?;
    let style_name = styles::display_name(&config.styles, &style);

    let updated = {
        let mut history = state.history.lock().unwrap();
        let Some(item) = history.iter_mut().find(|i| i.id == id) else {
            return Err("未找到该记录".to_string());
        };
        if item.raw_text.trim().is_empty() {
            item.raw_text = item.polished_text.clone();
        }
        item.polished_text = new_text;
        item.style = style;
        item.style_name = Some(style_name);
        let cloned = item.clone();
        state.storage.save_history(&history)?;
        cloned
    };

    let _ = app.emit(crate::events::HISTORY_UPDATED, &*state.history.lock().unwrap());
    Ok(updated)
}

#[tauri::command]
pub async fn retry_history_item(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<HistoryItem, String> {
    let (item, config, dictionary) = {
        let history = state.history.lock().unwrap();
        let found = history
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| "未找到该记录".to_string())?;
        let cfg = state.config.lock().unwrap().clone();
        let dict = state.dictionary.lock().unwrap().clone();
        (found, cfg, dict)
    };

    let (retry_style, retry_app) = retry_context(&item);
    // Redone from history, a rewrite is copied, never pasted: the selection is long gone.
    let rewrite = item.rewrite_source.clone().map(|source| RewriteJob { source, target: None });
    if let Some(ref audio_file) = item.audio_file {
        if let Ok(wav_bytes) = state.storage.load_recording(audio_file) {
            return process_recorded_audio(
                app,
                state.inner().clone(),
                wav_bytes,
                item.duration_ms,
                Some(id),
                false,
                retry_style,
                retry_app,
                None,
                rewrite,
                None,
            )
            .await;
        }
    }

    // Fallback when WAV file was pruned/missing but ASR raw_text exists
    if !item.raw_text.trim().is_empty() {
        let new_text = match &item.rewrite_source {
            Some(source) => {
                pipeline::rewrite_text(&config, &dictionary, source, &item.raw_text).await?
            }
            None => {
                pipeline::repolish_text(&config, &dictionary, &item.raw_text, retry_style).await?
            }
        };
        let updated = {
            let mut history = state.history.lock().unwrap();
            let Some(entry) = history.iter_mut().find(|i| i.id == id) else {
                return Err("未找到该记录".to_string());
            };
            entry.polished_text = new_text.clone();
            entry.status = RecordStatus::Success;
            entry.error_message = None;
            entry.audio_file = None;
            let cloned = entry.clone();
            state.storage.save_history(&history)?;
            cloned
        };
        record_stat_and_emit(&app, state.inner(), &updated);
        let _ = crate::commands::misc::copy_text(updated.polished_text.clone());
        let _ = app.emit(crate::events::HISTORY_UPDATED, &*state.history.lock().unwrap());
        return Ok(updated);
    }

    Err("本地缓存的失败录音已不存在，无法重试".to_string())
}
