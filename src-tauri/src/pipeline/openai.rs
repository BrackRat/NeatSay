//! OpenAI-compatible providers: transcription and chat-completions polish.

use super::asr_hotwords::{channel_for, pick, HotwordChannel};
use super::gemini::{normalize_gemini_base, parse_gemini_interaction_text};
use super::http::{consume_sse_or_json, format_http_error, map_reqwest_error, parse_ok_json};
use super::prompts::{
    apply_thinking_param, build_polish_instruction, build_rewrite_instruction, rewrite_user_text,
};
use super::stream::pcm_from_wav;
use super::text::{clean_asr_text, has_meaningful_speech_text};
use super::{
    resolve_asr_model, resolve_llm_model, PipelineFailure, DASHSCOPE_API_BASE, DEEPSEEK_API_BASE,
    GEMINI_API_BASE, GEMINI_API_REVISION, GROQ_API_BASE, OPENAI_API_BASE, SILICONFLOW_API_BASE,
    ZHIPU_API_BASE,
};
use crate::models::{AppConfig, PolishStyle, ProviderCredential, ProviderId, ThinkingMode};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde_json::{json, Value};

pub(super) async fn transcribe_audio(
    client: &Client,
    config: &AppConfig,
    provider: ProviderId,
    cred: &ProviderCredential,
    dictionary: &[String],
    wav_bytes: &[u8],
) -> Result<String, PipelineFailure> {
    let api_key = cred.api_key.trim();

    match provider {
        ProviderId::Deepseek => Err(PipelineFailure::err(
            "DeepSeek 仅支持文本润色，请在语音识别中选择硅基流动、百炼或其他服务商",
        )),
        ProviderId::Doubao => {
            let pcm = pcm_from_wav(wav_bytes);
            let text = super::doubao::recognize_pcm(cred, dictionary, pcm)
                .await
                .map_err(PipelineFailure::err)?;
            let text = clean_asr_text(&text);
            if has_meaningful_speech_text(&text) {
                Ok(text)
            } else {
                Err(PipelineFailure::silent())
            }
        }
        ProviderId::Deepgram => {
            let pcm = pcm_from_wav(wav_bytes);
            let text = super::deepgram::recognize_pcm(cred, dictionary, pcm)
                .await
                .map_err(PipelineFailure::err)?;
            let text = clean_asr_text(&text);
            if has_meaningful_speech_text(&text) {
                Ok(text)
            } else {
                Err(PipelineFailure::silent())
            }
        }
        ProviderId::Xfyun => {
            let pcm = pcm_from_wav(wav_bytes);
            let text = super::xfyun::recognize_pcm(cred, pcm)
                .await
                .map_err(PipelineFailure::err)?;
            let text = clean_asr_text(&text);
            if has_meaningful_speech_text(&text) {
                Ok(text)
            } else {
                Err(PipelineFailure::silent())
            }
        }
        ProviderId::Gemini => {
            let base = normalize_gemini_base(cred.custom_base_url.as_deref());
            let url = format!("{base}/v1beta/interactions");
            let audio_b64 = BASE64.encode(wav_bytes);
            let model =
                resolve_asr_model(config, ProviderId::Gemini).map_err(PipelineFailure::err)?;
            let vocab: Vec<&str> = dictionary
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();

            let body = if model.contains("transcribe") {
                let mut req = json!({
                    "model": model,
                    "store": false,
                    "input": [{ "type": "audio", "data": audio_b64, "mime_type": "audio/wav" }]
                });
                if !vocab.is_empty() {
                    req["generation_config"] = json!({
                        "transcription_config": { "custom_vocabulary": vocab }
                    });
                }
                req
            } else {
                let vocab_hint = if vocab.is_empty() {
                    String::new()
                } else {
                    format!("优先使用以下专有名词拼写：{}。", vocab.join("、"))
                };
                json!({
                    "model": model,
                    "store": false,
                    "system_instruction": format!("请逐字准确转写用户语音，保留原本语种并添加基本标点；金额、数量、日期、时间、百分比、编号等数值使用阿拉伯数字（如“3800 日元”“15%”），成语与惯用语保留汉字；仅输出转写文本本身。{vocab_hint}"),
                    "input": [
                        { "type": "text", "text": "请转写这段语音。" },
                        { "type": "audio", "data": audio_b64, "mime_type": "audio/wav" }
                    ]
                })
            };

            let resp = client
                .post(&url)
                .header("x-goog-api-key", api_key)
                .header("Api-Revision", GEMINI_API_REVISION)
                .json(&body)
                .send()
                .await
                .map_err(|e| PipelineFailure::err(map_reqwest_error(e)))?;

            let val: Value = parse_ok_json(resp).await.map_err(PipelineFailure::err)?;

            parse_gemini_interaction_text(&val)
                .map(|s| clean_asr_text(&s))
                .filter(|s| has_meaningful_speech_text(s))
                .ok_or_else(PipelineFailure::silent)
        }
        ProviderId::Dashscope => {
            let model =
                resolve_asr_model(config, ProviderId::Dashscope).map_err(PipelineFailure::err)?;
            if super::dashscope_ws::is_realtime_model(&model) {
                let pcm = pcm_from_wav(wav_bytes);
                let text = super::dashscope_ws::recognize_pcm(cred, &model, dictionary, pcm)
                    .await
                    .map_err(PipelineFailure::err)?;
                let text = clean_asr_text(&text);
                return if has_meaningful_speech_text(&text) {
                    Ok(text)
                } else {
                    Err(PipelineFailure::silent())
                };
            }
            let base = resolve_openai_base(ProviderId::Dashscope, cred.custom_base_url.as_deref())
                .map_err(PipelineFailure::err)?;
            let data_uri = format!("data:audio/wav;base64,{}", BASE64.encode(wav_bytes));
            let asr_url = format!("{base}/chat/completions");
            let mut messages = Vec::new();
            let channel = channel_for(ProviderId::Dashscope, &model);
            if channel == HotwordChannel::SystemMessage {
                let picked = pick(dictionary, channel);
                if !picked.words.is_empty() {
                    messages.push(json!({
                        "role": "system",
                        "content": picked.words.join("、")
                    }));
                }
            }
            messages.push(json!({
                "role": "user",
                "content": [
                    {
                        "type": "input_audio",
                        "input_audio": { "data": data_uri }
                    }
                ]
            }));
            let asr_body = json!({
                "model": model,
                "messages": messages,
                "stream": false
            });

            let asr_resp = client
                .post(&asr_url)
                .bearer_auth(api_key)
                .json(&asr_body)
                .send()
                .await
                .map_err(|e| PipelineFailure::err(map_reqwest_error(e)))?;

            let asr_json: Value = parse_ok_json(asr_resp)
                .await
                .map_err(PipelineFailure::err)?;

            extract_chat_completion_text(&asr_json)
                .map(|s| clean_asr_text(&s))
                .filter(|s| has_meaningful_speech_text(s))
                .ok_or_else(PipelineFailure::silent)
        }
        ProviderId::Openai
        | ProviderId::Groq
        | ProviderId::Siliconflow
        | ProviderId::Zhipu
        | ProviderId::Custom => {
            let base = resolve_openai_base(provider, cred.custom_base_url.as_deref())
                .map_err(PipelineFailure::err)?;
            let asr_model = resolve_asr_model(config, provider).map_err(PipelineFailure::err)?;

            let part = Part::bytes(wav_bytes.to_vec())
                .file_name("speech.wav")
                .mime_str("audio/wav")
                .map_err(|e| PipelineFailure::err(format!("构造音频请求失败: {e}")))?;

            let channel = channel_for(provider, &asr_model);
            let picked = pick(dictionary, channel);
            let mut form = Form::new().text("model", asr_model).part("file", part);

            if !picked.words.is_empty() {
                match channel {
                    HotwordChannel::ZhipuHotwords { .. } => {
                        if let Ok(json_words) = serde_json::to_string(&picked.words) {
                            form = form.text("hotwords", json_words);
                        }
                    }
                    HotwordChannel::Prompt => {
                        form = form.text("prompt", picked.words.join(", "));
                    }
                    _ => {}
                }
            }

            let asr_url = format!("{base}/audio/transcriptions");
            let asr_resp = client
                .post(&asr_url)
                .bearer_auth(api_key)
                .multipart(form)
                .send()
                .await
                .map_err(|e| PipelineFailure::err(map_reqwest_error(e)))?;

            let status = asr_resp.status();
            let text_body = asr_resp
                .text()
                .await
                .map_err(|e| PipelineFailure::err(map_reqwest_error(e)))?;

            if !status.is_success() {
                return Err(PipelineFailure::err(format_http_error(
                    status.as_u16(),
                    &text_body,
                )));
            }

            let raw_text = if let Ok(v) = serde_json::from_str::<Value>(&text_body) {
                v.get("text")
                    .and_then(|t| t.as_str())
                    .map(clean_asr_text)
                    .unwrap_or_default()
            } else {
                clean_asr_text(&text_body)
            };

            if !has_meaningful_speech_text(&raw_text) {
                return Err(PipelineFailure::silent());
            }
            Ok(raw_text)
        }
    }
}

pub(super) async fn polish_text_with_provider(
    client: &Client,
    config: &AppConfig,
    provider: ProviderId,
    cred: &ProviderCredential,
    dictionary: &[String],
    source_text: &str,
    style: PolishStyle,
) -> Result<String, String> {
    polish_text_streaming(
        client,
        config,
        provider,
        cred,
        dictionary,
        source_text,
        style,
        |_| {},
    )
    .await
}

pub(super) async fn polish_text_streaming<F>(
    client: &Client,
    config: &AppConfig,
    provider: ProviderId,
    cred: &ProviderCredential,
    dictionary: &[String],
    source_text: &str,
    style: PolishStyle,
    on_delta: F,
) -> Result<String, String>
where
    F: FnMut(&str) + Send,
{
    let instruction = build_polish_instruction(
        &style,
        &config.styles,
        dictionary,
        &config.custom_style_note,
        false,
    );
    let wrapped_user_text = format!("<transcript>\n{source_text}\n</transcript>");
    llm_streaming(client, config, provider, cred, &instruction, &wrapped_user_text, on_delta).await
}

/// Rewrites `source` (the user's selection) as the spoken `request` asks.
pub(super) async fn rewrite_text_streaming<F>(
    client: &Client,
    config: &AppConfig,
    provider: ProviderId,
    cred: &ProviderCredential,
    dictionary: &[String],
    source: &str,
    request: &str,
    on_delta: F,
) -> Result<String, String>
where
    F: FnMut(&str) + Send,
{
    let instruction = build_rewrite_instruction(dictionary, false);
    let user_text = rewrite_user_text(source, Some(request));
    llm_streaming(client, config, provider, cred, &instruction, &user_text, on_delta).await
}

/// One streamed answer from the text model of `provider`.
async fn llm_streaming<F>(
    client: &Client,
    config: &AppConfig,
    provider: ProviderId,
    cred: &ProviderCredential,
    instruction: &str,
    wrapped_user_text: &str,
    mut on_delta: F,
) -> Result<String, String>
where
    F: FnMut(&str) + Send,
{
    let api_key = cred.api_key.trim();
    match provider {
        ProviderId::Gemini => {
            let base = normalize_gemini_base(cred.custom_base_url.as_deref());
            let model = resolve_llm_model(config, ProviderId::Gemini)
                .unwrap_or_else(|| "gemini-4-hydrogen".to_string());
            let url = format!("{base}/v1beta/interactions");
            let mut body = json!({
                "model": model,
                "store": false,
                "stream": true,
                "system_instruction": instruction,
                "input": wrapped_user_text
            });
            apply_thinking_param(ProviderId::Gemini, config.thinking_mode, &mut body);
            let resp = client
                .post(&url)
                .header("x-goog-api-key", api_key)
                .header("Api-Revision", GEMINI_API_REVISION)
                .json(&body)
                .send()
                .await
                .map_err(map_reqwest_error)?;
            consume_sse_or_json(resp, true, &mut on_delta)
                .await
                .and_then(|s| {
                    let t = s.trim().to_string();
                    if t.is_empty() {
                        Err("Gemini 返回结果为空".to_string())
                    } else {
                        Ok(t)
                    }
                })
        }
        _ => {
            let base = resolve_openai_base(provider, cred.custom_base_url.as_deref())?;
            let model = resolve_llm_model(config, provider)
                .ok_or_else(|| "当前自定义配置未填写润色模型".to_string())?;
            call_chat_completions_streaming(
                client,
                provider,
                config.thinking_mode,
                &base,
                api_key,
                &model,
                &instruction,
                &wrapped_user_text,
                on_delta,
            )
            .await
        }
    }
}

pub(super) async fn call_chat_completions_streaming<F>(
    client: &Client,
    provider: ProviderId,
    thinking_mode: ThinkingMode,
    base: &str,
    api_key: &str,
    model: &str,
    system_instruction: &str,
    user_text: &str,
    mut on_delta: F,
) -> Result<String, String>
where
    F: FnMut(&str) + Send,
{
    let url = format!("{base}/chat/completions");
    let mut body = json!({
        "model": model,
        "stream": true,
        "messages": [
            { "role": "system", "content": system_instruction },
            { "role": "user", "content": user_text }
        ],
        "temperature": 0.2
    });
    apply_thinking_param(provider, thinking_mode, &mut body);

    let resp = client
        .post(&url)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(map_reqwest_error)?;

    consume_sse_or_json(resp, false, &mut on_delta)
        .await
        .and_then(|s| {
            let t = s.trim().to_string();
            if t.is_empty() {
                Err("润色模型返回内容为空".to_string())
            } else {
                Ok(t)
            }
        })
}

pub fn parse_openai_sse_delta(line: &str) -> Option<String> {
    let data = line.strip_prefix("data:")?.trim();
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let val: Value = serde_json::from_str(data).ok()?;
    let delta = val.get("choices")?.as_array()?.first()?.get("delta")?;
    let content = delta.get("content")?.as_str()?;
    if content.is_empty() {
        None
    } else {
        Some(content.to_string())
    }
}

pub(super) fn resolve_openai_base(
    provider: ProviderId,
    custom: Option<&str>,
) -> Result<String, String> {
    if let Some(url) = custom.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return Ok(url.trim_end_matches('/').to_string());
    }
    match provider {
        ProviderId::Openai => Ok(OPENAI_API_BASE.to_string()),
        ProviderId::Groq => Ok(GROQ_API_BASE.to_string()),
        ProviderId::Siliconflow => Ok(SILICONFLOW_API_BASE.to_string()),
        ProviderId::Dashscope => Ok(DASHSCOPE_API_BASE.to_string()),
        ProviderId::Deepseek => Ok(DEEPSEEK_API_BASE.to_string()),
        ProviderId::Zhipu => Ok(ZHIPU_API_BASE.to_string()),
        ProviderId::Custom => Err("自定义接口需要填写 Base URL".to_string()),
        ProviderId::Gemini => Ok(GEMINI_API_BASE.to_string()),
        ProviderId::Doubao | ProviderId::Deepgram | ProviderId::Xfyun => {
            Err(format!("{}只提供语音识别", provider.display_name()))
        }
    }
}

pub(super) fn extract_chat_completion_text(val: &Value) -> Option<String> {
    let content = val
        .get("choices")?
        .as_array()?
        .first()?
        .get("message")?
        .get("content")?;

    if let Some(s) = content.as_str() {
        return Some(s.to_string());
    }
    if let Some(arr) = content.as_array() {
        let joined: String = arr
            .iter()
            .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
            .collect();
        if !joined.is_empty() {
            return Some(joined);
        }
    }
    None
}
