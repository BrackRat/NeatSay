//! HTTP client, status/error mapping, and SSE-or-JSON response reading.

use super::gemini::{parse_gemini_interaction_text, parse_gemini_sse_delta};
use super::openai::{extract_chat_completion_text, parse_openai_sse_delta};
use super::PipelineFailure;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

pub(super) fn http_client() -> Result<Client, PipelineFailure> {
    static CLIENT: std::sync::OnceLock<Result<Client, String>> = std::sync::OnceLock::new();
    let res = CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent(concat!("NeatSay/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("网络客户端初始化失败: {e}"))
    });
    res.clone().map_err(PipelineFailure::err)
}

pub(super) async fn consume_sse_or_json<F>(
    mut resp: reqwest::Response,
    is_gemini: bool,
    on_delta: &mut F,
) -> Result<String, String>
where
    F: FnMut(&str) + Send,
{
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format_http_error(status.as_u16(), &body));
    }

    let is_sse = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase().contains("text/event-stream"))
        .unwrap_or(false);

    if !is_sse {
        let text = resp.text().await.map_err(map_reqwest_error)?;
        let val: Value =
            serde_json::from_str(&text).map_err(|e| format!("解析响应 JSON 失败: {e}"))?;
        let extracted = if is_gemini {
            parse_gemini_interaction_text(&val)
        } else {
            extract_chat_completion_text(&val)
        }
        .unwrap_or_default();
        if !extracted.is_empty() {
            on_delta(&extracted);
        }
        return Ok(extracted);
    }

    let mut raw_buf: Vec<u8> = Vec::new();
    let mut accumulated = String::new();

    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(18), resp.chunk())
        .await
        .map_err(|_| "服务响应超时，已自动中断".to_string())?
        .map_err(map_reqwest_error)?
    {
        raw_buf.extend_from_slice(&chunk);
        while let Some(pos) = raw_buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = raw_buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let delta = if is_gemini {
                parse_gemini_sse_delta(trimmed)
            } else {
                parse_openai_sse_delta(trimmed)
            };
            if let Some(piece) = delta {
                accumulated.push_str(&piece);
                on_delta(&accumulated);
            }
        }
    }

    if !raw_buf.is_empty() {
        let line = String::from_utf8_lossy(&raw_buf);
        let trimmed = line.trim();
        let delta = if is_gemini {
            parse_gemini_sse_delta(trimmed)
        } else {
            parse_openai_sse_delta(trimmed)
        };
        if let Some(piece) = delta {
            accumulated.push_str(&piece);
            on_delta(&accumulated);
        }
    }

    Ok(accumulated)
}

pub(super) async fn ensure_ok_status(resp: reqwest::Response) -> Result<(), String> {
    let status = resp.status();
    if status.is_success() {
        return Ok(());
    }
    let body = resp.text().await.unwrap_or_default();
    Err(format_http_error(status.as_u16(), &body))
}

pub(super) async fn parse_ok_json(resp: reqwest::Response) -> Result<Value, String> {
    let status = resp.status();
    let body = resp.text().await.map_err(map_reqwest_error)?;
    if !status.is_success() {
        return Err(format_http_error(status.as_u16(), &body));
    }
    serde_json::from_str(&body).map_err(|e| format!("解析响应 JSON 失败: {e}"))
}

pub(super) fn map_reqwest_error(err: reqwest::Error) -> String {
    if err.is_timeout() {
        "网络连接超时，请检查网络或代理设置".to_string()
    } else if err.is_connect() {
        "无法连接服务器，请检查网络或代理设置".to_string()
    } else {
        format!("网络请求失败: {err}")
    }
}

pub(super) fn format_http_error(status: u16, body: &str) -> String {
    let api_msg = serde_json::from_str::<Value>(body).ok().and_then(|v| {
        v.pointer("/error/message")
            .or_else(|| v.get("message"))
            .and_then(|m| m.as_str())
            .map(|s| s.to_string())
    });

    match status {
        401 | 403 => "API Key 无效、已过期或权限不足".to_string(),
        429 => "请求过于频繁或账户额度不足".to_string(),
        404 => api_msg
            .map(|m| format!("接口或模型不存在: {m}"))
            .unwrap_or_else(|| "请求的接口地址或模型不存在 (404)".to_string()),
        500..=599 => "服务商服务器暂时异常，请稍后重试".to_string(),
        _ => api_msg
            .map(|m| format!("请求失败 ({status}): {m}"))
            .unwrap_or_else(|| format!("请求失败，状态码 {status}")),
    }
}
