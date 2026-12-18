//! Provider HTTP: speech-to-text, LLM polish (streaming), model lists and connection checks.

mod gemini;
pub mod asr_hotwords;
pub mod custom_ws;
pub mod dashscope_ws;
pub mod deepgram;
pub mod doubao;
pub mod doubao_proto;
mod http;
mod models_list;
mod openai;
mod prompts;
pub mod stream;
pub mod text;
pub mod xfyun;

pub(crate) use neatsay_models::{models, styles};

use self::gemini::{
    dictate_gemini_single_step_streaming, normalize_gemini_base, rewrite_gemini_single_step_streaming,
};
use self::http::{ensure_ok_status, http_client, map_reqwest_error};
use self::openai::{
    polish_text_streaming, polish_text_with_provider, resolve_openai_base, rewrite_text_streaming,
    transcribe_audio,
};
use self::text::{finalize_polished_text, normalize_cn_numbers};
pub use models_list::fetch_provider_models;
pub use prompts::default_prompts_map;

use crate::models::{AppConfig, PolishStyle, ProviderId, SpeedTier};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com";
pub const GEMINI_API_REVISION: &str = "2026-05-20";
pub const OPENAI_API_BASE: &str = "https://api.openai.com/v1";
pub const GROQ_API_BASE: &str = "https://api.groq.com/openai/v1";
pub const SILICONFLOW_API_BASE: &str = "https://api.siliconflow.cn/v1";
pub const DASHSCOPE_API_BASE: &str = "https://dashscope.aliyuncs.com/compatible-mode/v1";
pub const DEEPSEEK_API_BASE: &str = "https://api.deepseek.com/v1";
pub const ZHIPU_API_BASE: &str = "https://open.bigmodel.cn/api/paas/v4";

#[derive(Debug, Clone)]
pub struct DictationSuccess {
    pub raw_text: String,
    pub polished_text: String,
}

#[derive(Debug, Clone)]
pub struct PipelineFailure {
    pub message: String,
    pub raw_text: Option<String>,
    pub is_silent: bool,
}

impl PipelineFailure {
    fn err(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            raw_text: None,
            is_silent: false,
        }
    }

    fn silent() -> Self {
        Self {
            message: "未识别到有效语音内容".to_string(),
            raw_text: None,
            is_silent: true,
        }
    }
}

impl std::fmt::Display for PipelineFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub async fn test_connection(
    config: &AppConfig,
    provider_override: Option<ProviderId>,
) -> Result<String, String> {
    let provider = provider_override.unwrap_or(config.active_provider);
    let cred = config.credential_for(provider);
    let api_key = cred.api_key.trim();
    if api_key.is_empty() {
        return Err(format!("请先填写 {} 的 API Key", provider.display_name()));
    }

    let client = http_client().map_err(|e| e.message)?;

    match provider {
        ProviderId::Doubao => {
            doubao::test_connection(&client, &cred).await?;
            Ok("豆包 连接成功，已就绪".to_string())
        }
        ProviderId::Deepgram => {
            deepgram::test_connection(&cred).await?;
            Ok("Deepgram 连接成功，已就绪".to_string())
        }
        ProviderId::Xfyun => {
            xfyun::test_connection(&cred).await?;
            Ok("科大讯飞 连接成功，已就绪".to_string())
        }
        ProviderId::Gemini => {
            let base = normalize_gemini_base(cred.custom_base_url.as_deref());
            let url = format!("{base}/v1beta/models?pageSize=1");
            let resp = client
                .get(&url)
                .header("x-goog-api-key", api_key)
                .send()
                .await
                .map_err(map_reqwest_error)?;
            ensure_ok_status(resp).await?;
            Ok("Google Gemini 连接成功，已就绪".to_string())
        }
        ProviderId::Openai
        | ProviderId::Groq
        | ProviderId::Siliconflow
        | ProviderId::Dashscope
        | ProviderId::Deepseek
        | ProviderId::Zhipu
        | ProviderId::Custom => {
            if provider == ProviderId::Custom {
                custom_ws::clear_unsupported_cache();
            }
            let base = resolve_openai_base(provider, cred.custom_base_url.as_deref())?;
            let url = format!("{base}/models");
            let resp = client
                .get(&url)
                .bearer_auth(api_key)
                .send()
                .await
                .map_err(map_reqwest_error)?;

            if resp.status().as_u16() == 404 {
                if let Some(model) = resolve_llm_model(config, provider) {
                    let ping_url = format!("{base}/chat/completions");
                    let ping_resp = client
                        .post(&ping_url)
                        .bearer_auth(api_key)
                        .json(&json!({
                            "model": model,
                            "messages": [{"role": "user", "content": "ok"}],
                            "max_tokens": 1
                        }))
                        .send()
                        .await
                        .map_err(map_reqwest_error)?;
                    ensure_ok_status(ping_resp).await?;
                    return Ok(format!("{} 连接成功，已就绪", provider.display_name()));
                }
            }

            ensure_ok_status(resp).await?;
            Ok(format!("{} 连接成功，已就绪", provider.display_name()))
        }
    }
}

/// Recognition already running alongside the recording (Doubao), resolving to the final text.
pub type LiveAsr = futures_util::future::BoxFuture<'static, Result<String, String>>;

/// Record → text → polish. Takes the text from `live` when given; if that
/// fails, the recording is sent again the normal way.
pub async fn dictate_streaming_live<F>(
    config: &AppConfig,
    dictionary: &[String],
    wav_bytes: &[u8],
    live: Option<LiveAsr>,
    rewrite: Option<&str>,
    mut on_stage_text: F,
) -> Result<DictationSuccess, PipelineFailure>
where
    F: FnMut(&str, &str) + Send,
{
    let client = http_client()?;

    // Gemini hears audio natively: when it does both jobs, do them in one request.
    if config.effective_asr_provider() == ProviderId::Gemini
        && config.effective_llm_provider() == ProviderId::Gemini
    {
        let cred = config.credential_for(ProviderId::Gemini);
        if cred.api_key.trim().is_empty() {
            return Err(PipelineFailure::err("尚未配置 Google Gemini API Key"));
        }
        if let Some(source) = rewrite {
            return rewrite_gemini_single_step_streaming(
                &client,
                config,
                &cred,
                dictionary,
                wav_bytes,
                source,
                &mut on_stage_text,
            )
            .await;
        }
        return dictate_gemini_single_step_streaming(
            &client,
            config,
            &cred,
            dictionary,
            wav_bytes,
            &mut on_stage_text,
        )
        .await;
    }

    let asr_provider = config.effective_asr_provider();
    let llm_provider = config.effective_llm_provider();

    let asr_cred = config.credential_for(asr_provider);
    if asr_cred.api_key.trim().is_empty() {
        return Err(PipelineFailure::err(format!(
            "尚未配置 {} 的 API Key",
            asr_provider.display_name()
        )));
    }

    let live_text = match live {
        Some(fut) => match fut.await {
            Ok(t) => Some(text::clean_asr_text(&t)),
            Err(e) => {
                eprintln!("[asr] live recognition failed, retrying with the recording: {e}");
                None
            }
        },
        None => None,
    };
    let raw_text = match live_text {
        Some(t) if text::has_meaningful_speech_text(&t) => t,
        Some(_) => return Err(PipelineFailure::silent()),
        None => {
            transcribe_audio(&client, config, asr_provider, &asr_cred, dictionary, wav_bytes)
                .await?
        }
    };

    on_stage_text("asr", &raw_text);

    // A rewrite always needs the model, whatever the style says.
    if let Some(source) = rewrite {
        return rewrite_selection(&client, config, llm_provider, dictionary, source, raw_text, on_stage_text)
            .await;
    }

    if config.skip_polish {
        let normalized = normalize_cn_numbers(&raw_text);
        return Ok(DictationSuccess {
            raw_text,
            polished_text: normalized,
        });
    }

    let llm_cred = config.credential_for(llm_provider);
    if llm_cred.api_key.trim().is_empty() {
        return Err(PipelineFailure {
            message: format!(
                "已识别原文，但尚未配置润色服务 {} 的 API Key",
                llm_provider.display_name()
            ),
            raw_text: Some(raw_text),
            is_silent: false,
        });
    }

    match polish_text_streaming(
        &client,
        config,
        llm_provider,
        &llm_cred,
        dictionary,
        &raw_text,
        config.polish_style.clone(),
        |accumulated| on_stage_text("llm", accumulated),
    )
    .await
    {
        Ok(polished) => {
            let final_text = if polished.trim().is_empty() {
                normalize_cn_numbers(&raw_text)
            } else {
                finalize_polished_text(&polished, &config.polish_style, &config.styles)
            };
            Ok(DictationSuccess {
                raw_text,
                polished_text: final_text,
            })
        }
        Err(msg) => Err(PipelineFailure {
            message: msg,
            raw_text: Some(raw_text),
            is_silent: false,
        }),
    }
}

/// The text model's half of a rewrite: `request` is what the user said.
async fn rewrite_selection<F>(
    client: &reqwest::Client,
    config: &AppConfig,
    llm_provider: ProviderId,
    dictionary: &[String],
    source: &str,
    request: String,
    mut on_stage_text: F,
) -> Result<DictationSuccess, PipelineFailure>
where
    F: FnMut(&str, &str) + Send,
{
    let fail = |message: String, request: String| PipelineFailure {
        message,
        raw_text: Some(request),
        is_silent: false,
    };
    let cred = config.credential_for(llm_provider);
    if cred.api_key.trim().is_empty() {
        return Err(fail(
            format!("修改需要大模型，但尚未配置 {} 的 API Key", llm_provider.display_name()),
            request,
        ));
    }
    match rewrite_text_streaming(client, config, llm_provider, &cred, dictionary, source, &request, |acc| {
        on_stage_text("llm", acc)
    })
    .await
    {
        Ok(answer) if answer.trim().is_empty() => Err(fail("模型没有返回修改结果".into(), request)),
        Ok(answer) => Ok(DictationSuccess {
            raw_text: request,
            polished_text: crate::text::finish(source, &answer),
        }),
        Err(msg) => Err(fail(msg, request)),
    }
}

/// Rewrites `source` as `request` asks, without audio (retry from history).
pub async fn rewrite_text(
    config: &AppConfig,
    dictionary: &[String],
    source: &str,
    request: &str,
) -> Result<String, String> {
    let client = http_client().map_err(|e| e.message)?;
    rewrite_selection(
        &client,
        config,
        config.effective_llm_provider(),
        dictionary,
        source,
        request.to_string(),
        |_, _| {},
    )
    .await
    .map(|done| done.polished_text)
    .map_err(|f| f.message)
}

pub async fn repolish_text(
    config: &AppConfig,
    dictionary: &[String],
    source_text: &str,
    style: PolishStyle,
) -> Result<String, String> {
    let llm_provider = config.effective_llm_provider();
    let cred = config.credential_for(llm_provider);
    if cred.api_key.trim().is_empty() {
        return Err(format!(
            "尚未配置 {} 的 API Key",
            llm_provider.display_name()
        ));
    }
    let client = http_client().map_err(|e| e.message)?;
    polish_text_with_provider(
        &client,
        config,
        llm_provider,
        &cred,
        dictionary,
        source_text,
        style.clone(),
    )
    .await
    .map(|text| finalize_polished_text(&text, &style, &config.styles))
}

pub fn resolve_asr_model(config: &AppConfig, provider: ProviderId) -> Result<String, String> {
    let cred = config.credential_for(provider);
    if let Some(custom) = cred
        .custom_asr_model
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return Ok(custom.to_string());
    }
    match provider {
        ProviderId::Openai => Ok("gpt-4o-mini-transcribe".to_string()),
        ProviderId::Groq => Ok("whisper-large-v3-turbo".to_string()),
        ProviderId::Siliconflow => Ok("Qwen/Qwen3-ASR-1.7B".to_string()),
        ProviderId::Dashscope => Ok("qwen3-asr-flash-realtime".to_string()),
        ProviderId::Gemini => Ok("gemini-3.5-transcribe".to_string()),
        ProviderId::Deepseek => Err("DeepSeek 不支持语音识别".to_string()),
        ProviderId::Custom => Err("自定义接口需要填写语音识别模型名".to_string()),
        ProviderId::Doubao => Ok(doubao::DEFAULT_FILE_RESOURCE.to_string()),
        ProviderId::Deepgram => Ok(deepgram::DEFAULT_MODEL.to_string()),
        ProviderId::Zhipu => Ok("glm-asr-2512".to_string()),
        ProviderId::Xfyun => Ok("rtasr".to_string()),
    }
}

pub fn resolve_llm_model(config: &AppConfig, provider: ProviderId) -> Option<String> {
    let cred = config.credential_for(provider);
    if let Some(custom) = cred
        .custom_llm_model
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return Some(custom.to_string());
    }
    match (provider, config.speed_tier) {
        (ProviderId::Openai, _) => Some("gpt-4o-mini".to_string()),
        (ProviderId::Groq, SpeedTier::Balanced) => Some("llama-3.3-70b-versatile".to_string()),
        (ProviderId::Groq, SpeedTier::Fast) => Some("llama-3.1-8b-instant".to_string()),
        (ProviderId::Siliconflow, _) => Some("Qwen/Qwen2.5-7B-Instruct".to_string()),
        (ProviderId::Dashscope, SpeedTier::Balanced) => Some("qwen-plus".to_string()),
        (ProviderId::Dashscope, SpeedTier::Fast) => Some("qwen-turbo".to_string()),
        (ProviderId::Deepseek, _) => Some("deepseek-flash".to_string()),
        (ProviderId::Gemini, SpeedTier::Balanced) => Some("gemini-4-hydrogen".to_string()),
        (ProviderId::Gemini, SpeedTier::Fast) => Some("gemini-3.5-flash-lite".to_string()),
        (ProviderId::Custom, _) => None,
        (ProviderId::Doubao, _) | (ProviderId::Deepgram, _) | (ProviderId::Xfyun, _) => None,
        (ProviderId::Zhipu, SpeedTier::Balanced) => Some("glm-4-plus".to_string()),
        (ProviderId::Zhipu, SpeedTier::Fast) => Some("glm-4-flash".to_string()),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionCheckResult {
    pub ok: bool,
    pub message: String,
}

#[cfg(test)]
mod tests {

    #[allow(unused_imports)]
    use crate::{gemini::*, http::*, models_list::*, openai::*, prompts::*, text::*, *};

    #[test]
    fn parses_openai_and_gemini_sse_deltas() {
        assert_eq!(parse_openai_sse_delta("data: [DONE]"), None);
        assert_eq!(
            parse_openai_sse_delta(
                r#"data: {"choices":[{"delta":{"reasoning_content":"think"}}]}"#
            ),
            None
        );
        assert_eq!(
            parse_openai_sse_delta(r#"data: {"choices":[{"delta":{"content":"你好"}}]}"#)
                .as_deref(),
            Some("你好")
        );

        assert_eq!(
            parse_gemini_sse_delta(
                r#"data: {"event_type":"step.delta","delta":{"type":"thought_summary","thought_summary":"..."}}"#
            ),
            None
        );
        assert_eq!(
            parse_gemini_sse_delta(
                r#"data: {"event_type":"step.delta","delta":{"type":"text","text":"世界"}}"#
            )
            .as_deref(),
            Some("世界")
        );
    }
}
