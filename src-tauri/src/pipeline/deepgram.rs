//! Deepgram streaming WebSocket ASR (`/v1/listen`) with `keyterm` (Nova-3) and
//! `keywords` (Nova-2) hotword boosting.

use super::asr_hotwords::{channel_for, pick};
use super::http::{ensure_ok_status, http_client, map_reqwest_error};
use super::stream::{LiveUpdate, Rechunk, Session};
use crate::models::{ProviderCredential, ProviderId};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

pub const DEFAULT_MODEL: &str = "nova-3";
const DEFAULT_WS_BASE: &str = "wss://api.deepgram.com";
const DEFAULT_HTTP_BASE: &str = "https://api.deepgram.com";
const CLOSE_TIMEOUT: Duration = Duration::from_secs(12);

pub fn resolve_model(cred: &ProviderCredential) -> String {
    cred.custom_asr_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_MODEL)
        .to_string()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

pub(crate) fn build_ws_url(
    custom_base: Option<&str>,
    model: &str,
    hotwords: &[String],
) -> String {
    let base = match custom_base.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let trimmed = raw.trim_end_matches('/');
            if let Some(rest) = trimmed.strip_prefix("https://") {
                format!("wss://{rest}")
            } else if let Some(rest) = trimmed.strip_prefix("http://") {
                format!("ws://{rest}")
            } else {
                trimmed.to_string()
            }
        }
        None => DEFAULT_WS_BASE.to_string(),
    };
    let mut url = format!(
        "{base}/v1/listen?model={}&language=multi&encoding=linear16&sample_rate=16000&channels=1&smart_format=true&interim_results=true",
        percent_encode(model)
    );
    let is_nova3 = model.to_ascii_lowercase().contains("nova-3");
    for w in hotwords {
        if is_nova3 {
            url.push_str("&keyterm=");
            url.push_str(&percent_encode(w));
        } else {
            url.push_str("&keywords=");
            url.push_str(&percent_encode(&format!("{w}:2")));
        }
    }
    url
}

fn describe_ws(e: tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(r) => match r.status().as_u16() {
            401 | 403 => "Deepgram API Key 无效或无权限".to_string(),
            s => format!("Deepgram 连接失败（HTTP {s}）"),
        },
        other => format!("Deepgram 连接失败：{other}"),
    }
}

/// Joins two transcript fragments with a space when both boundary chars are ASCII alphanumeric.
fn join_parts(a: &str, b: &str) -> String {
    if a.is_empty() {
        return b.to_string();
    }
    if b.is_empty() {
        return a.to_string();
    }
    let need_space = a.chars().last().is_some_and(|c| c.is_ascii_alphanumeric())
        && b.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    if need_space {
        format!("{a} {b}")
    } else {
        format!("{a}{b}")
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum DeepgramEvent {
    Result {
        transcript: String,
        is_final: bool,
        end_ms: Option<u64>,
    },
    Error(String),
    Other,
}

pub(crate) fn parse_event(raw: &str) -> DeepgramEvent {
    let Ok(ev) = serde_json::from_str::<Value>(raw) else {
        return DeepgramEvent::Other;
    };
    match ev.get("type").and_then(|v| v.as_str()).unwrap_or_default() {
        "Results" => {
            let transcript = ev
                .pointer("/channel/alternatives/0/transcript")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
            let is_final = ev
                .get("is_final")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let end_ms = match (
                ev.get("start").and_then(|v| v.as_f64()),
                ev.get("duration").and_then(|v| v.as_f64()),
            ) {
                (Some(s), Some(d)) => Some(((s + d) * 1000.0) as u64),
                _ => None,
            };
            DeepgramEvent::Result {
                transcript,
                is_final,
                end_ms,
            }
        }
        "Error" => {
            let msg = ev
                .get("description")
                .or_else(|| ev.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误")
                .to_string();
            DeepgramEvent::Error(msg)
        }
        _ => DeepgramEvent::Other,
    }
}

pub fn start_stream<F>(
    cred: &ProviderCredential,
    dictionary: &[String],
    on_update: F,
) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let model = resolve_model(cred);
    let hotwords = pick(dictionary, channel_for(ProviderId::Deepgram, &model)).words;
    let url = build_ws_url(cred.custom_base_url.as_deref(), &model, &hotwords);
    let key = cred.api_key.trim().to_string();

    let task = tokio::spawn(async move {
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        let auth = format!("Token {key}");
        req.headers_mut().insert(
            "Authorization",
            auth.parse()
                .map_err(|_| "Deepgram API Key 格式不对".to_string())?,
        );

        let (ws, _) = tokio_tungstenite::connect_async(req)
            .await
            .map_err(describe_ws)?;
        let (mut sink, mut stream) = ws.split();

        let mut settled = String::new();
        let mut interim = String::new();
        let mut audio_open = true;
        let mut chunks = Rechunk::default();
        let mut closing_deadline: Option<tokio::time::Instant> = None;

        loop {
            let deadline = closing_deadline;
            tokio::select! {
                _ = async {
                    match deadline {
                        Some(d) => tokio::time::sleep_until(d).await,
                        None => std::future::pending().await,
                    }
                } => {
                    let full = join_parts(&settled, &interim);
                    return if !full.trim().is_empty() {
                        Ok(full)
                    } else {
                        Err("Deepgram 识别超时".to_string())
                    };
                }
                maybe = rx.recv(), if audio_open => {
                    match maybe {
                        Some(pcm) => {
                            for c in chunks.push(&pcm) {
                                sink.send(Message::Binary(c.into()))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        None => {
                            audio_open = false;
                            let rest = chunks.rest();
                            if !rest.is_empty() {
                                sink.send(Message::Binary(rest.into()))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                            let _ = sink
                                .send(Message::Text(r#"{"type":"CloseStream"}"#.into()))
                                .await;
                            closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                        }
                    }
                }
                msg = stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(t))) => {
                            match parse_event(&t) {
                                DeepgramEvent::Result { transcript, is_final, end_ms } => {
                                    if is_final {
                                        if !transcript.is_empty() {
                                            settled = join_parts(&settled, &transcript);
                                        }
                                        interim.clear();
                                    } else {
                                        interim = transcript;
                                    }
                                    let text = join_parts(&settled, &interim);
                                    if !text.is_empty() {
                                        on_update(LiveUpdate {
                                            text,
                                            definite: settled.chars().count(),
                                            audio_end_ms: end_ms,
                                        });
                                    }
                                }
                                DeepgramEvent::Error(msg) => {
                                    let _ = sink.close().await;
                                    return Err(format!("Deepgram 识别失败：{msg}"));
                                }
                                DeepgramEvent::Other => {}
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            let full = join_parts(&settled, &interim);
                            return if !full.trim().is_empty() || !audio_open {
                                Ok(full)
                            } else {
                                Err("Deepgram 连接已关闭".to_string())
                            };
                        }
                        Some(Err(e)) => return Err(format!("Deepgram 流式错误：{e}")),
                        _ => {}
                    }
                }
            }
        }
    });

    Session::new(tx, task)
}

pub async fn recognize_pcm(
    cred: &ProviderCredential,
    dictionary: &[String],
    pcm: &[u8],
) -> Result<String, String> {
    let session = start_stream(cred, dictionary, |_| {});
    session.push(pcm);
    session.finish().await
}

pub async fn test_connection(cred: &ProviderCredential) -> Result<(), String> {
    let client = http_client().map_err(|e| e.message)?;
    let base = cred
        .custom_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/'))
        .unwrap_or(DEFAULT_HTTP_BASE);
    let url = format!("{base}/v1/projects");
    let resp = client
        .get(&url)
        .header("Authorization", format!("Token {}", cred.api_key.trim()))
        .send()
        .await
        .map_err(map_reqwest_error)?;
    ensure_ok_status(resp).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_keyterm_for_nova3_and_keywords_for_nova2() {
        let u3 = build_ws_url(None, "nova-3", &["NeatSay".into(), "百炼".into()]);
        assert!(u3.starts_with("wss://api.deepgram.com/v1/listen?model=nova-3"));
        assert!(u3.contains("&keyterm=NeatSay&keyterm=%E7%99%BE%E7%82%BC"));

        let u2 = build_ws_url(None, "nova-2", &["Kubernetes".into()]);
        assert!(u2.contains("&keywords=Kubernetes%3A2"));
    }

    #[test]
    fn parses_deepgram_results_and_joins_english() {
        let raw = r#"{"type":"Results","is_final":true,"start":0.0,"duration":1.25,"channel":{"alternatives":[{"transcript":"hello world"}]}}"#;
        assert_eq!(
            parse_event(raw),
            DeepgramEvent::Result {
                transcript: "hello world".into(),
                is_final: true,
                end_ms: Some(1250),
            }
        );
        assert_eq!(join_parts("hello", "world"), "hello world");
        assert_eq!(join_parts("你好", "世界"), "你好世界");
    }
}
