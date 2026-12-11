//! Gemini: single-step audio → polished text, SSE and interaction parsing.

use super::http::{consume_sse_or_json, map_reqwest_error, parse_ok_json};
use super::prompts::{
    apply_thinking_param, build_polish_instruction, build_rewrite_instruction, rewrite_user_text,
};
use super::text::{
    clean_asr_text, finalize_polished_text, has_meaningful_speech_text, normalize_cn_numbers,
};
use super::{
    resolve_llm_model, DictationSuccess, PipelineFailure, GEMINI_API_BASE, GEMINI_API_REVISION,
};
use crate::models::{AppConfig, ProviderCredential, ProviderId};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use reqwest::Client;
use serde_json::{json, Value};

pub(super) async fn dictate_gemini_single_step_streaming<F>(
    client: &Client,
    config: &AppConfig,
    cred: &ProviderCredential,
    dictionary: &[String],
    wav_bytes: &[u8],
    on_stage_text: &mut F,
) -> Result<DictationSuccess, PipelineFailure>
where
    F: FnMut(&str, &str) + Send,
{
    let api_key = cred.api_key.trim();
    let base = normalize_gemini_base(cred.custom_base_url.as_deref());
    let url = format!("{base}/v1beta/interactions");
    let audio_b64 = BASE64.encode(wav_bytes);

    let mut body = if config.skip_polish {
        let model = cred
            .custom_asr_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("gemini-3.5-transcribe");

        if model.contains("transcribe") {
            let vocab: Vec<&str> = dictionary
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            let mut req = json!({
                "model": model,
                "store": false,
                "input": [
                    { "type": "audio", "data": audio_b64, "mime_type": "audio/wav" }
                ]
            });
            if !vocab.is_empty() {
                req["generation_config"] = json!({
                    "transcription_config": { "custom_vocabulary": vocab }
                });
            }
            req
        } else {
            json!({
                "model": model,
                "store": false,
                "stream": true,
                "system_instruction": "请逐字准确转写用户语音，保留原本语种并添加基本标点；金额、数量、日期、时间、百分比、编号等数值使用阿拉伯数字（如“3800 日元”“15%”），成语与惯用语保留汉字；仅输出转写文本本身。",
                "input": [
                    { "type": "text", "text": "请转写这段语音。" },
                    { "type": "audio", "data": audio_b64, "mime_type": "audio/wav" }
                ]
            })
        }
    } else {
        let model = resolve_llm_model(config, ProviderId::Gemini)
            .unwrap_or_else(|| "gemini-4-hydrogen".to_string());
        let instruction = build_polish_instruction(
            &config.polish_style,
            &config.styles,
            dictionary,
            &config.custom_style_note,
            true,
        );
        let mut req = json!({
            "model": model,
            "store": false,
            "stream": true,
            "system_instruction": instruction,
            "input": [
                { "type": "text", "text": "请听取语音并输出整理后的文本。" },
                { "type": "audio", "data": audio_b64, "mime_type": "audio/wav" }
            ]
        });
        apply_thinking_param(ProviderId::Gemini, config.thinking_mode, &mut req);
        req
    };

    if config.skip_polish && body.get("generation_config").is_none() {
        apply_thinking_param(ProviderId::Gemini, config.thinking_mode, &mut body);
    }

    let is_stream = body
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let resp = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .header("Api-Revision", GEMINI_API_REVISION)
        .json(&body)
        .send()
        .await
        .map_err(|e| PipelineFailure::err(map_reqwest_error(e)))?;

    let text = if is_stream {
        let stage = if config.skip_polish { "asr" } else { "llm" };
        consume_sse_or_json(resp, true, &mut |acc| on_stage_text(stage, acc))
            .await
            .map_err(PipelineFailure::err)?
    } else {
        let val: Value = parse_ok_json(resp).await.map_err(PipelineFailure::err)?;
        parse_gemini_interaction_text(&val).unwrap_or_default()
    };

    let clean = clean_asr_text(&text);
    if !has_meaningful_speech_text(&clean) {
        return Err(PipelineFailure::silent());
    }

    if config.skip_polish {
        let normalized = normalize_cn_numbers(&clean);
        Ok(DictationSuccess {
            raw_text: normalized.clone(),
            polished_text: normalized,
        })
    } else {
        Ok(DictationSuccess {
            raw_text: String::new(),
            polished_text: finalize_polished_text(&clean, &config.polish_style, &config.styles),
        })
    }
}

/// Rewrite in one request: the selection as text, the spoken instruction as audio.
/// There is no separate transcript, so `raw_text` comes back empty.
pub(super) async fn rewrite_gemini_single_step_streaming<F>(
    client: &Client,
    config: &AppConfig,
    cred: &ProviderCredential,
    dictionary: &[String],
    wav_bytes: &[u8],
    source: &str,
    on_stage_text: &mut F,
) -> Result<DictationSuccess, PipelineFailure>
where
    F: FnMut(&str, &str) + Send,
{
    let base = normalize_gemini_base(cred.custom_base_url.as_deref());
    let url = format!("{base}/v1beta/interactions");
    let model = resolve_llm_model(config, ProviderId::Gemini)
        .unwrap_or_else(|| "gemini-4-hydrogen".to_string());
    let mut body = json!({
        "model": model,
        "store": false,
        "stream": true,
        "system_instruction": build_rewrite_instruction(dictionary, true),
        "input": [
            { "type": "text", "text": rewrite_user_text(source, None) },
            { "type": "audio", "data": BASE64.encode(wav_bytes), "mime_type": "audio/wav" }
        ]
    });
    apply_thinking_param(ProviderId::Gemini, config.thinking_mode, &mut body);
    let resp = client
        .post(&url)
        .header("x-goog-api-key", cred.api_key.trim())
        .header("Api-Revision", GEMINI_API_REVISION)
        .json(&body)
        .send()
        .await
        .map_err(|e| PipelineFailure::err(map_reqwest_error(e)))?;
    let text = consume_sse_or_json(resp, true, &mut |acc| on_stage_text("llm", acc))
        .await
        .map_err(PipelineFailure::err)?;
    if text.trim().is_empty() {
        return Err(PipelineFailure::err("Gemini 返回结果为空"));
    }
    Ok(DictationSuccess {
        raw_text: String::new(),
        polished_text: crate::rewrite::finish(source, &text),
    })
}

pub fn parse_gemini_sse_delta(line: &str) -> Option<String> {
    let data = line.strip_prefix("data:")?.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let val: Value = serde_json::from_str(data).ok()?;
    if val.get("event_type").and_then(|v| v.as_str()) != Some("step.delta") {
        return None;
    }
    let delta = val.get("delta")?;
    if delta.get("type").and_then(|v| v.as_str()) != Some("text") {
        return None;
    }
    let text = delta.get("text")?.as_str()?;
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

pub(super) fn normalize_gemini_base(custom: Option<&str>) -> String {
    let raw = custom
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(GEMINI_API_BASE);
    let trimmed = raw.trim_end_matches('/');
    trimmed
        .strip_suffix("/v1beta")
        .unwrap_or(trimmed)
        .to_string()
}

pub fn parse_gemini_interaction_text(val: &Value) -> Option<String> {
    let steps = val.get("steps")?.as_array()?;
    let mut chunks: Vec<&str> = Vec::new();
    let mut started_trailing_output = false;

    for step in steps.iter().rev() {
        let step_type = step.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if step_type == "model_output" {
            started_trailing_output = true;
            if let Some(content) = step.get("content").and_then(|v| v.as_array()) {
                let mut step_texts: Vec<&str> = Vec::new();
                for item in content {
                    if item.get("type").and_then(|v| v.as_str()) == Some("text") {
                        if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                            step_texts.push(t);
                        }
                    }
                }
                for t in step_texts.into_iter().rev() {
                    chunks.push(t);
                }
            }
        } else if started_trailing_output {
            break;
        }
    }

    if chunks.is_empty() {
        return None;
    }
    chunks.reverse();
    Some(chunks.concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::pipeline::{gemini::*, http::*, models_list::*, openai::*, prompts::*, text::*, *};

    #[test]
    fn parses_gemini_interactions_steps_ignoring_thought() {
        let payload = json!({
            "id": "v1_abc",
            "status": "completed",
            "steps": [
                {
                    "type": "user_input",
                    "content": [{ "type": "text", "text": "hello" }]
                },
                {
                    "type": "thought",
                    "signature": "sig",
                    "summary": "thinking..."
                },
                {
                    "type": "model_output",
                    "content": [
                        { "type": "text", "text": "今天下午三点，" },
                        { "type": "text", "text": "我们同步一下进度。" }
                    ]
                }
            ]
        });
        assert_eq!(
            parse_gemini_interaction_text(&payload).as_deref(),
            Some("今天下午三点，我们同步一下进度。")
        );
    }
}
