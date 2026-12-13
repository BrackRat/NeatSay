//! Listing a provider's available models.

use super::gemini::normalize_gemini_base;
use super::http::{http_client, map_reqwest_error, parse_ok_json};
use super::openai::resolve_openai_base;
use crate::models::{AppConfig, ProviderId};
use reqwest::Client;
use serde_json::Value;

pub async fn fetch_provider_models(
    config: &AppConfig,
    provider: ProviderId,
    role: &str,
) -> Result<Vec<String>, String> {
    let cred = config.credential_for(provider);
    let api_key = cred.api_key.trim();
    if api_key.is_empty() {
        return Err(format!(
            "请先填写 {} 的 API Key 再拉取列表",
            provider.display_name()
        ));
    }

    // Providers without a standard /models endpoint (or ASR-only static catalogs).
    match provider {
        ProviderId::Doubao => {
            return Ok(if role == "asr" {
                [
                    "volc.seedasr.sauc.duration",
                    "volc.seedasr.sauc.concurrent",
                    "volc.bigasr.sauc.duration",
                    "volc.bigasr.sauc.concurrent",
                ]
                .map(str::to_string)
                .to_vec()
            } else {
                Vec::new()
            });
        }
        ProviderId::Deepgram => {
            return Ok(if role == "asr" {
                ["nova-3", "nova-2", "nova-2-general", "enhanced", "base"]
                    .map(str::to_string)
                    .to_vec()
            } else {
                Vec::new()
            });
        }
        ProviderId::Xfyun => {
            return Ok(if role == "asr" {
                vec!["rtasr".to_string()]
            } else {
                Vec::new()
            });
        }
        _ => {}
    }

    let client = http_client().map_err(|e| e.message)?;
    let base = match provider {
        ProviderId::Gemini => normalize_gemini_base(cred.custom_base_url.as_deref()),
        _ => resolve_openai_base(provider, cred.custom_base_url.as_deref())?,
    };

    let url = build_models_url(provider, &base, role);
    let mut models = request_models_json(&client, provider, api_key, &url)
        .await
        .map(|val| parse_models_response(provider, role, &val))?;

    if provider == ProviderId::Siliconflow && role == "asr" && models.is_empty() {
        let fallback_url = format!("{base}/models?type=audio");
        if let Ok(val) = request_models_json(&client, provider, api_key, &fallback_url).await {
            models = parse_models_response(provider, role, &val);
        }
    }

    // Ensure DashScope realtime WebSocket ASR models and Zhipu GLM-ASR appear even if `/models` omits them.
    if role == "asr" {
        let builtins: &[&str] = match provider {
            ProviderId::Dashscope => &[
                "qwen3-asr-flash-realtime",
                "qwen3-asr-flash",
                "fun-asr-realtime",
                "paraformer-realtime-v2",
            ],
            ProviderId::Zhipu => &["glm-asr-2512"],
            _ => &[],
        };
        for &m in builtins.iter().rev() {
            if !models.iter().any(|x| x == m) {
                models.insert(0, m.to_string());
            }
        }
    }

    if models.is_empty() {
        return Err("未从该服务商拉取到可用模型列表".to_string());
    }
    Ok(models)
}

pub(super) async fn request_models_json(
    client: &Client,
    provider: ProviderId,
    api_key: &str,
    url: &str,
) -> Result<Value, String> {
    let req = match provider {
        ProviderId::Gemini => client.get(url).header("x-goog-api-key", api_key),
        _ => client.get(url).bearer_auth(api_key),
    };
    let resp = req.send().await.map_err(map_reqwest_error)?;
    parse_ok_json(resp).await
}

pub fn build_models_url(provider: ProviderId, base: &str, role: &str) -> String {
    let base = base.trim_end_matches('/');
    match provider {
        ProviderId::Gemini => format!("{base}/v1beta/models?pageSize=200"),
        ProviderId::Siliconflow => match role {
            "asr" => format!("{base}/models?sub_type=speech-to-text"),
            "llm" => format!("{base}/models?sub_type=chat"),
            _ => format!("{base}/models"),
        },
        _ => format!("{base}/models"),
    }
}

pub fn parse_models_response(provider: ProviderId, role: &str, val: &Value) -> Vec<String> {
    let raw_ids: Vec<String> = match provider {
        ProviderId::Gemini => val
            .get("models")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let name = item.get("name")?.as_str()?;
                        Some(name.strip_prefix("models/").unwrap_or(name).to_string())
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => val
            .get("data")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item.get("id")
                            .and_then(|s| s.as_str())
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };

    let mut deduped = Vec::new();
    for id in raw_ids {
        if !id.trim().is_empty() && !deduped.contains(&id) {
            deduped.push(id);
        }
    }

    match provider {
        ProviderId::Gemini => {
            let mut filtered: Vec<String> = deduped
                .into_iter()
                .filter(|id| {
                    let lower = id.to_ascii_lowercase();
                    let excluded = lower.contains("embedding")
                        || lower.contains("imagen")
                        || lower.contains("veo")
                        || lower.contains("lyria")
                        || lower.contains("tts")
                        || lower.contains("decision")
                        || lower.contains("aqa")
                        || lower.contains("omni");
                    if excluded {
                        return false;
                    }
                    match role {
                        "asr" => {
                            lower.contains("transcribe")
                                || (lower.starts_with("gemini-") && !lower.contains("live"))
                        }
                        "llm" => {
                            (lower.starts_with("gemini-") || lower.starts_with("gemma-"))
                                && !lower.contains("transcribe")
                                && !lower.contains("live")
                        }
                        _ => true,
                    }
                })
                .collect();
            filtered.sort_by(|a, b| gemini_rank(a).cmp(&gemini_rank(b)).then_with(|| a.cmp(b)));
            filtered
        }
        ProviderId::Siliconflow | ProviderId::Custom => {
            deduped.sort();
            deduped
        }
        _ => {
            if role == "asr" {
                let mut asr_first: Vec<String> = Vec::new();
                let mut others: Vec<String> = Vec::new();
                for id in deduped {
                    let lower = id.to_ascii_lowercase();
                    if lower.contains("asr")
                        || lower.contains("whisper")
                        || lower.contains("transcribe")
                        || lower.contains("sensevoice")
                        || lower.contains("paraformer")
                        || lower.contains("audio")
                    {
                        asr_first.push(id);
                    } else {
                        others.push(id);
                    }
                }
                asr_first.sort();
                if !asr_first.is_empty() {
                    return asr_first;
                }
                others.sort();
                others
            } else if role == "llm" {
                let filtered: Vec<String> = deduped
                    .iter()
                    .filter(|id| {
                        let lower = id.to_ascii_lowercase();
                        !(lower.contains("whisper")
                            || lower.contains("transcribe")
                            || lower.contains("tts")
                            || lower.contains("dall-e")
                            || lower.contains("embedding")
                            || lower.contains("moderation")
                            || lower.contains("rerank")
                            || lower.contains("paraformer")
                            || lower.contains("sensevoice")
                            || lower.contains("-asr"))
                    })
                    .cloned()
                    .collect();
                let mut out = if filtered.is_empty() {
                    deduped
                } else {
                    filtered
                };
                out.sort();
                out
            } else {
                deduped.sort();
                deduped
            }
        }
    }
}

pub(super) fn gemini_rank(id: &str) -> u8 {
    let lower = id.to_ascii_lowercase();
    if lower.contains("transcribe") {
        0
    } else if lower.starts_with("gemini-4-") {
        1
    } else if lower.starts_with("gemini-3.8-") || lower.starts_with("gemini-3.5-") {
        2
    } else if lower.starts_with("gemini-3") {
        3
    } else {
        4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::pipeline::{gemini::*, http::*, models_list::*, openai::*, prompts::*, text::*, *};

    #[test]
    fn builds_and_parses_provider_model_lists() {
        assert_eq!(
            build_models_url(
                ProviderId::Siliconflow,
                "https://api.siliconflow.cn/v1",
                "asr"
            ),
            "https://api.siliconflow.cn/v1/models?sub_type=speech-to-text"
        );
        assert_eq!(
            build_models_url(
                ProviderId::Siliconflow,
                "https://api.siliconflow.cn/v1",
                "llm"
            ),
            "https://api.siliconflow.cn/v1/models?sub_type=chat"
        );
        assert_eq!(
            build_models_url(ProviderId::Deepseek, "https://api.deepseek.com/v1", "llm"),
            "https://api.deepseek.com/v1/models"
        );

        let ds_json = json!({
            "object": "list",
            "data": [
                { "id": "deepseek-flash" },
                { "id": "deepseek-v4-pro" }
            ]
        });
        assert_eq!(
            parse_models_response(ProviderId::Deepseek, "llm", &ds_json),
            vec!["deepseek-flash", "deepseek-v4-pro"]
        );
    }
}
