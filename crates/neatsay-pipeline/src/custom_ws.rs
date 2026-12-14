//! Live streaming WebSocket ASR for Custom OpenAI-compatible gateways.
//!
//! Protocol:
//! - Endpoint: `{ws_base}/audio/transcriptions/stream?model=<asr_model>`
//!   (`http://` -> `ws://`, `https://` -> `wss://`, preserving plaintext local `ws://`)
//! - Auth: `Authorization: Bearer <api_key>` when non-empty
//! - Client -> Server: 16 kHz mono s16le PCM binary frames, then `{"type":"end"}` text frame
//! - Server -> Client: JSON text frames
//!   - `{"type":"partial","text":"...","definite":0,"audio_end_ms":1234}`
//!   - `{"type":"final","text":"..."}`
//!   - `{"type":"error","message":"..."}`

use super::stream::{LiveUpdate, Rechunk, Session};
use crate::models::ProviderCredential;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

const STREAM_SUFFIX: &str = "/audio/transcriptions/stream";
const CLOSE_TIMEOUT: Duration = Duration::from_secs(12);

/// Endpoints that explicitly rejected the streaming WebSocket handshake (e.g. HTTP 404/405/501).
fn unsupported_cache() -> &'static Mutex<HashSet<String>> {
    static CACHE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Returns `true` if this `(base_url, model)` endpoint already told us it does not support streaming.
pub fn is_unsupported(custom_base: Option<&str>, model: &str) -> bool {
    let Ok(url) = build_ws_url(custom_base, model) else {
        return true;
    };
    unsupported_cache()
        .lock()
        .map(|set| set.contains(&url))
        .unwrap_or(false)
}

/// Clears the unsupported-endpoint cache (e.g. when the user tests/saves a connection).
pub fn clear_unsupported_cache() {
    if let Ok(mut set) = unsupported_cache().lock() {
        set.clear();
    }
}

fn mark_if_unsupported(url: &str, err: &tokio_tungstenite::tungstenite::Error) {
    if let tokio_tungstenite::tungstenite::Error::Http(resp) = err {
        if matches!(resp.status().as_u16(), 400 | 404 | 405 | 426 | 501) {
            if let Ok(mut set) = unsupported_cache().lock() {
                set.insert(url.to_string());
            }
        }
    }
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

/// Derives the WebSocket URL from `custom_base_url` without forcing TLS on `http://` or `ws://`.
pub(crate) fn build_ws_url(custom_base: Option<&str>, model: &str) -> Result<String, String> {
    let raw = custom_base
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "自定义接口需要填写 Base URL".to_string())?;
    let trimmed = raw.trim_end_matches('/');

    let ws_base = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if trimmed.starts_with("wss://") || trimmed.starts_with("ws://") {
        trimmed.to_string()
    } else {
        return Err("自定义流式地址仅支持 http(s):// 或 ws(s)://".to_string());
    };

    let (path_part, query_part) = match ws_base.split_once('?') {
        Some((p, q)) => (p.trim_end_matches('/'), Some(q)),
        None => (ws_base.as_str(), None),
    };

    let mut url = if path_part.ends_with(STREAM_SUFFIX) {
        path_part.to_string()
    } else {
        format!("{path_part}{STREAM_SUFFIX}")
    };

    if let Some(q) = query_part {
        url.push('?');
        url.push_str(q);
    }

    let model = model.trim();
    if !model.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str("model=");
        url.push_str(&percent_encode(model));
    }

    Ok(url)
}

fn describe_ws(e: tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(r) => match r.status().as_u16() {
            401 | 403 => "自定义流式接口鉴权失败".to_string(),
            s => format!("自定义流式接口连接失败（HTTP {s}）"),
        },
        other => format!("自定义流式接口连接失败：{other}"),
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum CustomWsEvent {
    Partial {
        text: String,
        definite: usize,
        audio_end_ms: Option<u64>,
    },
    Final {
        text: String,
        audio_end_ms: Option<u64>,
    },
    Error(String),
    Other,
}

pub(crate) fn parse_event(raw: &str) -> CustomWsEvent {
    let Ok(ev) = serde_json::from_str::<Value>(raw) else {
        return CustomWsEvent::Other;
    };
    let audio_end_ms = ev.get("audio_end_ms").and_then(|v| v.as_u64());
    match ev.get("type").and_then(|v| v.as_str()).unwrap_or_default() {
        "partial" => {
            let text = ev
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let definite = ev
                .get("definite")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(0);
            CustomWsEvent::Partial {
                text,
                definite,
                audio_end_ms,
            }
        }
        "final" => {
            let text = ev
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            CustomWsEvent::Final { text, audio_end_ms }
        }
        "error" => {
            let msg = ev
                .get("message")
                .or_else(|| ev.get("error"))
                .or_else(|| ev.get("description"))
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误")
                .to_string();
            CustomWsEvent::Error(msg)
        }
        _ => CustomWsEvent::Other,
    }
}

pub fn start_stream<F>(cred: &ProviderCredential, model: &str, on_update: F) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let url_res = build_ws_url(cred.custom_base_url.as_deref(), model);
    let key = cred.api_key.trim().to_string();

    let task = tokio::spawn(async move {
        let url = url_res?;
        let mut req = url.as_str().into_client_request().map_err(|e| e.to_string())?;
        if !key.is_empty() {
            let auth = format!("Bearer {key}");
            req.headers_mut().insert(
                "Authorization",
                auth.parse()
                    .map_err(|_| "自定义接口 API Key 格式不对".to_string())?,
            );
        }

        let (ws, _) = tokio_tungstenite::connect_async(req).await.map_err(|e| {
            mark_if_unsupported(&url, &e);
            describe_ws(e)
        })?;
        let (mut sink, mut stream) = ws.split();

        let mut last_partial = String::new();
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
                    return if !last_partial.trim().is_empty() {
                        Ok(last_partial)
                    } else {
                        Err("自定义流式识别超时".to_string())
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
                            let _ = sink.send(Message::Text(r#"{"type":"end"}"#.into())).await;
                            closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                        }
                    }
                }
                msg = stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(t))) => {
                            match parse_event(&t) {
                                CustomWsEvent::Partial { text, definite, audio_end_ms } => {
                                    if !text.is_empty() {
                                        last_partial = text.clone();
                                        on_update(LiveUpdate {
                                            text,
                                            definite,
                                            audio_end_ms,
                                        });
                                    }
                                }
                                CustomWsEvent::Final { text, audio_end_ms } => {
                                    if !text.is_empty() {
                                        on_update(LiveUpdate {
                                            definite: text.chars().count(),
                                            text: text.clone(),
                                            audio_end_ms,
                                        });
                                    }
                                    let _ = sink.close().await;
                                    return Ok(text);
                                }
                                CustomWsEvent::Error(msg) => {
                                    let _ = sink.close().await;
                                    return Err(format!("自定义流式识别失败：{msg}"));
                                }
                                CustomWsEvent::Other => {}
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            return if !audio_open && !last_partial.trim().is_empty() {
                                Ok(last_partial)
                            } else {
                                Err("自定义流式连接已关闭".to_string())
                            };
                        }
                        Some(Err(e)) => return Err(format!("自定义流式错误：{e}")),
                        _ => {}
                    }
                }
            }
        }
    });

    Session::new(tx, task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::net::TcpListener;

    #[test]
    fn builds_ws_url_preserving_plaintext_local_and_https() {
        assert_eq!(
            build_ws_url(Some("http://127.0.0.1:8787/v1"), "doubao").unwrap(),
            "ws://127.0.0.1:8787/v1/audio/transcriptions/stream?model=doubao"
        );
        assert_eq!(
            build_ws_url(Some("https://api.example.com/v1/"), "whisper-1").unwrap(),
            "wss://api.example.com/v1/audio/transcriptions/stream?model=whisper-1"
        );
        assert_eq!(
            build_ws_url(
                Some("ws://127.0.0.1:8787/v1/audio/transcriptions/stream"),
                "qwen"
            )
            .unwrap(),
            "ws://127.0.0.1:8787/v1/audio/transcriptions/stream?model=qwen"
        );
        assert!(build_ws_url(None, "doubao").is_err());
    }

    #[test]
    fn parses_partial_final_and_error_events() {
        assert_eq!(
            parse_event(r#"{"type":"partial","text":"你好","definite":1,"audio_end_ms":420}"#),
            CustomWsEvent::Partial {
                text: "你好".into(),
                definite: 1,
                audio_end_ms: Some(420),
            }
        );
        assert_eq!(
            parse_event(r#"{"type":"final","text":"你好世界"}"#),
            CustomWsEvent::Final {
                text: "你好世界".into(),
                audio_end_ms: None,
            }
        );
        assert_eq!(
            parse_event(r#"{"type":"error","message":"bad audio"}"#),
            CustomWsEvent::Error("bad audio".into())
        );
    }

    #[tokio::test]
    async fn streams_pcm_over_local_ws_and_emits_partial_and_final() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut seen_uri = String::new();
            let mut seen_auth = String::new();
            let ws = tokio_tungstenite::accept_hdr_async(
                tcp,
                |req: &tokio_tungstenite::tungstenite::handshake::server::Request, resp| {
                    seen_uri = req.uri().to_string();
                    seen_auth = req
                        .headers()
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default()
                        .to_string();
                    Ok(resp)
                },
            )
            .await
            .unwrap();

            assert_eq!(seen_uri, "/v1/audio/transcriptions/stream?model=doubao");
            assert_eq!(seen_auth, "Bearer sk-local");

            let (mut sink, mut stream) = ws.split();
            let mut total_pcm = 0usize;
            while let Some(Ok(msg)) = stream.next().await {
                match msg {
                    Message::Binary(b) => {
                        total_pcm += b.len();
                        sink.send(Message::Text(r#"{"type":"partial","text":"你好"}"#.into()))
                            .await
                            .unwrap();
                    }
                    Message::Text(t) if t.contains("\"end\"") => {
                        sink.send(Message::Text(r#"{"type":"final","text":"你好世界"}"#.into()))
                            .await
                            .unwrap();
                        break;
                    }
                    _ => {}
                }
            }
            assert_eq!(total_pcm, 4000);
        });

        let cred = ProviderCredential {
            api_key: "sk-local".into(),
            custom_base_url: Some(format!("http://{addr}/v1")),
            ..Default::default()
        };
        let updates = Arc::new(Mutex::new(Vec::<LiveUpdate>::new()));
        let updates_cb = updates.clone();
        let session = start_stream(&cred, "doubao", move |u| {
            updates_cb.lock().unwrap().push(u);
        });
        session.push(&vec![1u8; 4000]);
        let final_text = session.finish().await.unwrap();
        server.await.unwrap();

        assert_eq!(final_text, "你好世界");
        let list = updates.lock().unwrap();
        assert!(list.iter().any(|u| u.text == "你好"));
        assert_eq!(list.last().unwrap().text, "你好世界");
    }

    #[tokio::test]
    async fn caches_http_404_as_unsupported_and_resets_on_clear() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tcp.read(&mut buf).await;
            let _ = tcp
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = tcp.shutdown().await;
        });

        let base = format!("http://{addr}/v1");
        assert!(!is_unsupported(Some(&base), "whisper-1"));

        let cred = ProviderCredential {
            api_key: "sk-local".into(),
            custom_base_url: Some(base.clone()),
            ..Default::default()
        };
        let session = start_stream(&cred, "whisper-1", |_| {});
        assert!(session.finish().await.is_err());
        server.await.unwrap();

        assert!(is_unsupported(Some(&base), "whisper-1"));
        clear_unsupported_cache();
        assert!(!is_unsupported(Some(&base), "whisper-1"));
    }
}
