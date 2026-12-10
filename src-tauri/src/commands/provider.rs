//! ASR/LLM provider checks.

use crate::models::{AppConfig, ProviderId};
use crate::pipeline::ConnectionCheckResult;

#[tauri::command]
pub async fn test_provider_connection(
    config: AppConfig,
    provider: Option<ProviderId>,
) -> ConnectionCheckResult {
    match crate::pipeline::test_connection(&config, provider).await {
        Ok(message) => ConnectionCheckResult { ok: true, message },
        Err(message) => ConnectionCheckResult { ok: false, message },
    }
}

#[tauri::command]
pub async fn fetch_provider_models(
    config: AppConfig,
    provider: ProviderId,
    role: String,
) -> Result<Vec<String>, String> {
    crate::pipeline::fetch_provider_models(&config, provider, &role).await
}

/// Doubao's default advanced parameters, pretty-printed JSON (the editor's starting text).
#[tauri::command]
pub fn doubao_default_params() -> String {
    serde_json::to_string_pretty(&crate::pipeline::doubao::default_params()).unwrap_or_default()
}
