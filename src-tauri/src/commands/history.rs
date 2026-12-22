//! History commands: delete, clear, re-polish, retry.

use crate::dictation::record_stat_and_emit;
use crate::dictation::style::{config_for_style, retry_context, style_label};
use crate::models::{HistoryItem, PolishStyle, RecordStatus};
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
    let next = history.iter().filter(|row| row.id != id).cloned().collect();
    state
        .storage
        .commit_history(&mut history, next, files_to_delete)?;
    Ok(history.clone())
}

#[tauri::command]
pub fn clear_history(state: State<'_, Arc<SharedState>>) -> Result<(), String> {
    let mut history = state.history.lock().unwrap();
    let files_to_delete: Vec<String> = history
        .iter()
        .filter_map(|item| item.audio_file.clone())
        .collect();
    state
        .storage
        .commit_history(&mut history, Vec::new(), files_to_delete)?;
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
        let mut next = history.clone();
        let Some(item) = next.iter_mut().find(|i| i.id == id) else {
            return Err("未找到该记录".to_string());
        };
        if item.raw_text.trim().is_empty() {
            item.raw_text = item.polished_text.clone();
        }
        item.polished_text = new_text;
        item.style = style;
        item.style_name = Some(style_name);
        let cloned = item.clone();
        state
            .storage
            .commit_history(&mut history, next, Vec::new())?;
        cloned
    };

    let _ = app.emit(
        crate::events::HISTORY_UPDATED,
        &*state.history.lock().unwrap(),
    );
    Ok(updated)
}

#[tauri::command]
pub async fn retry_history_item(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    id: String,
) -> Result<HistoryItem, String> {
    // History jobs never own the live microphone, cancellation handle or overlay.
    let _permit = state
        .history_retry
        .try_lock()
        .map_err(|_| "已有记录正在重试")?;
    let mut item = state
        .history
        .lock()
        .unwrap()
        .iter()
        .find(|row| row.id == id)
        .cloned()
        .ok_or("未找到该记录")?;
    if item.status != RecordStatus::Failed || item.agent.is_some() {
        return Err("此记录不支持重试".into());
    }

    let (style, _) = retry_context(&item);
    let config = config_for_style(&state.config.lock().unwrap(), style.clone());
    let dictionary = state.dictionary.lock().unwrap().clone();
    let wav = item
        .audio_file
        .as_deref()
        .map(|file| state.storage.load_recording(file));
    let mut failure = None;
    match wav {
        Some(Ok(bytes)) => {
            let result = pipeline::dictate_streaming_live(
                &config,
                &dictionary,
                &bytes,
                None,
                item.rewrite_source.as_deref(),
                |_, _| {},
            )
            .await;
            match result {
                Ok(result) => {
                    item.provider = config.effective_asr_provider();
                    item.style_name = Some(style_label(&style, &config));
                    item.raw_text = result.raw_text;
                    item.polished_text = result.polished_text;
                }
                Err(err) => {
                    if let Some(raw) = err.raw_text {
                        item.raw_text = raw;
                    }
                    failure = Some(err.message);
                }
            }
        }
        _ if !item.raw_text.trim().is_empty() => {
            item.polished_text = match &item.rewrite_source {
                Some(source) => {
                    pipeline::rewrite_text(&config, &dictionary, source, &item.raw_text).await?
                }
                None => {
                    pipeline::repolish_text(&config, &dictionary, &item.raw_text, style).await?
                }
            };
        }
        Some(Err(err)) => return Err(err),
        None => return Err("本地缓存的失败录音已不存在，无法重试".into()),
    }

    item.error_message = failure.clone();
    if failure.is_none() {
        item.status = RecordStatus::Success;
        item.audio_file = None;
    }
    let updated = {
        let mut history = state.history.lock().unwrap();
        let updated =
            state
                .storage
                .store_item(&mut history, item, true, config.history_retention_days)?;
        let _ = app.emit(crate::events::HISTORY_UPDATED, &*history);
        updated
    };
    if let Some(message) = failure {
        return Err(message);
    }
    record_stat_and_emit(&app, state.inner(), &updated);
    Ok(updated)
}
