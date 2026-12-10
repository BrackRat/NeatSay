//! Custom dictionary commands.

use crate::state::SharedState;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn add_dictionary_word(
    state: State<'_, Arc<SharedState>>,
    words: Vec<String>,
) -> Result<Vec<String>, String> {
    let mut dict = state.dictionary.lock().unwrap();
    for raw in words {
        let word = raw.trim().to_string();
        if !word.is_empty() && !dict.iter().any(|existing| existing == &word) {
            dict.insert(0, word);
        }
    }
    state.storage.save_dictionary(&dict)?;
    Ok(dict.clone())
}

#[tauri::command]
pub fn remove_dictionary_word(
    state: State<'_, Arc<SharedState>>,
    word: String,
) -> Result<Vec<String>, String> {
    let mut dict = state.dictionary.lock().unwrap();
    dict.retain(|w| w != &word);
    state.storage.save_dictionary(&dict)?;
    Ok(dict.clone())
}
