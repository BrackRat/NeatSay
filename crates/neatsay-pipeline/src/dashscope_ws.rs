//! Alibaba Bailian (DashScope) realtime WebSocket ASR:
//! - `qwen3-asr-flash-realtime` (OpenAI-Realtime-style WS with `corpus.text` hotwords)
//! - `fun-asr-realtime` / `paraformer-realtime*` (DashScope Inference WS `run-task`/`finish-task`)

use super::asr_hotwords::{channel_for, pick};
use super::stream::{LiveUpdate, Rechunk, Session};
use crate::models::{ProviderCredential, ProviderId};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

const DEFAULT_WS_HOST: &str = "wss://dashscope.aliyuncs.com";
const CLOSE_TIMEOUT: Duration = Duration::from_secs(15);

pub fn is_realtime_model(model: &str) -> bool {
    model.to_ascii_lowercase().contains("realtime")
}

fn is_qwen_realtime(model: &str) -> bool {
    model.to_ascii_lowercase().contains("qwen")
}

/// Derives `wss://<host>` from an optional custom HTTP/WS base URL, falling back to Beijing DashScope.
pub(crate) fn ws_origin(custom_base: Option<&str>) -> String {
    let Some(raw) = custom_base.map(str::trim).filter(|s| !s.is_empty()) else {
        return DEFAULT_WS_HOST.to_string();
    };
    let rest = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .or_else(|| raw.strip_prefix("wss://"))
        .or_else(|| raw.strip_prefix("ws://"))
        .unwrap_or(raw);
    let host = rest.split('/').next().unwrap_or("").trim();
    if host.is_empty() {
        return DEFAULT_WS_HOST.to_string();
    }
    let scheme = if raw.starts_with("http://") || raw.starts_with("ws://") {
        "ws"
    } else {
        "wss"
    };
    format!("{scheme}://{host}")
}

pub(crate) fn build_ws_url(model: &str, custom_base: Option<&str>) -> String {
    let origin = ws_origin(custom_base);
    if is_qwen_realtime(model) {
        format!("{origin}/api-ws/v1/realtime?model={model}")
    } else {
        format!("{origin}/api-ws/v1/inference")
    }
}

pub(crate) fn qwen_session_update(event_id: &str, hotwords: &[String]) -> Value {
    let mut transcription = json!({});
    if !hotwords.is_empty() {
        transcription["corpus"] = json!({ "text": hotwords.join("、") });
    }
    json!({
        "event_id": event_id,
        "type": "session.update",
        "session": {
            "modalities": ["text"],
            "input_audio_format": "pcm",
            "sample_rate": 16000,
            "input_audio_transcription": transcription,
            "turn_detection": {
                "type": "server_vad",
                "threshold": 0.0,
                "silence_duration_ms": 400
            }
        }
    })
}

pub(crate) fn inference_run_task(task_id: &str, model: &str) -> Value {
    json!({
        "header": {
            "action": "run-task",
            "task_id": task_id,
            "streaming": "duplex"
        },
        "payload": {
            "task_group": "audio",
            "task": "asr",
            "function": "recognition",
            "model": model,
            "parameters": {
                "format": "pcm",
                "sample_rate": 16000
            },
            "input": {}
        }
    })
}

pub(crate) fn inference_finish_task(task_id: &str) -> Value {
    json!({
        "header": {
            "action": "finish-task",
            "task_id": task_id,
            "streaming": "duplex"
        },
        "payload": { "input": {} }
    })
}

#[derive(Default)]
struct Transcript {
    settled: String,
    stash: String,
}

impl Transcript {
    fn full_text(&self) -> String {
        format!("{}{}", self.settled, self.stash)
    }

    fn update(&self, end_ms: Option<u64>) -> LiveUpdate {
        LiveUpdate {
            text: self.full_text(),
            definite: self.settled.chars().count(),
            audio_end_ms: end_ms,
        }
    }
}

pub fn start_stream<F>(
    cred: &ProviderCredential,
    model: &str,
    dictionary: &[String],
    on_update: F,
) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    if is_qwen_realtime(model) {
        start_qwen_realtime(cred, model, dictionary, on_update)
    } else {
        start_inference_realtime(cred, model, on_update)
    }
}

pub async fn recognize_pcm(
    cred: &ProviderCredential,
    model: &str,
    dictionary: &[String],
    pcm: &[u8],
) -> Result<String, String> {
    let session = start_stream(cred, model, dictionary, |_| {});
    session.push(pcm);
    session.finish().await
}

fn describe_ws(e: tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(r) => match r.status().as_u16() {
            401 | 403 => "阿里云百炼 API Key 无效或无流式语音权限".to_string(),
            s => format!("阿里云百炼流式连接失败（HTTP {s}）"),
        },
        other => format!("阿里云百炼流式连接失败：{other}"),
    }
}

fn start_qwen_realtime<F>(
    cred: &ProviderCredential,
    model: &str,
    dictionary: &[String],
    on_update: F,
) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let url = build_ws_url(model, cred.custom_base_url.as_deref());
    let key = cred.api_key.trim().to_string();
    let hotwords = pick(dictionary, channel_for(ProviderId::Dashscope, model)).words;

    let task = tokio::spawn(async move {
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        let auth = format!("Bearer {key}");
        req.headers_mut().insert(
            "Authorization",
            auth.parse().map_err(|_| "百炼 API Key 格式不对".to_string())?,
        );
        req.headers_mut()
            .insert("OpenAI-Beta", "realtime=v1".parse().unwrap());

        let (ws, _) = tokio_tungstenite::connect_async(req)
            .await
            .map_err(describe_ws)?;
        let (mut sink, mut stream) = ws.split();

        let update_msg = qwen_session_update("evt_update", &hotwords);
        sink.send(Message::Text(update_msg.to_string().into()))
            .await
            .map_err(|e| e.to_string())?;

        let mut transcript = Transcript::default();
        let mut audio_open = true;
        let mut chunks = Rechunk::default();
        let mut seq = 0u64;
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
                    let text = transcript.full_text();
                    return if !text.trim().is_empty() {
                        Ok(text)
                    } else {
                        Err("阿里云百炼流式识别超时".to_string())
                    };
                }
                maybe = rx.recv(), if audio_open => {
                    match maybe {
                        Some(pcm) => {
                            for c in chunks.push(&pcm) {
                                seq += 1;
                                let ev = json!({
                                    "event_id": format!("a{seq}"),
                                    "type": "input_audio_buffer.append",
                                    "audio": BASE64.encode(&c)
                                });
                                sink.send(Message::Text(ev.to_string().into()))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        None => {
                            audio_open = false;
                            let rest = chunks.rest();
                            if !rest.is_empty() {
                                seq += 1;
                                let ev = json!({
                                    "event_id": format!("a{seq}"),
                                    "type": "input_audio_buffer.append",
                                    "audio": BASE64.encode(&rest)
                                });
                                sink.send(Message::Text(ev.to_string().into()))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                            let finish = json!({
                                "event_id": "evt_finish",
                                "type": "session.finish"
                            });
                            let _ = sink.send(Message::Text(finish.to_string().into())).await;
                            closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                        }
                    }
                }
                msg = stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(t))) => {
                            match parse_qwen_event(&t) {
                                QwenEvent::Partial { text, stash } => {
                                    // `text` is confirmed within the current turn; `stash` is provisional.
                                    let combined = format!("{text}{stash}");
                                    if !combined.is_empty() && transcript.stash != combined {
                                        transcript.stash = combined;
                                        on_update(transcript.update(None));
                                    }
                                }
                                QwenEvent::Completed { text } => {
                                    if !text.is_empty() {
                                        transcript.settled.push_str(&text);
                                        transcript.stash.clear();
                                        on_update(transcript.update(None));
                                    }
                                }
                                QwenEvent::Finished => {
                                    let _ = sink.close().await;
                                    return Ok(transcript.full_text());
                                }
                                QwenEvent::Error(msg) => {
                                    let _ = sink.close().await;
                                    return Err(format!("阿里云百炼识别失败：{msg}"));
                                }
                                QwenEvent::Other => {}
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            let text = transcript.full_text();
                            return if !text.trim().is_empty() || !audio_open {
                                Ok(text)
                            } else {
                                Err("阿里云百炼连接已关闭".to_string())
                            };
                        }
                        Some(Err(e)) => return Err(format!("阿里云百炼流式错误：{e}")),
                        _ => {}
                    }
                }
            }
        }
    });

    Session::new(tx, task)
}

#[derive(Debug, PartialEq)]
pub(crate) enum QwenEvent {
    Partial { text: String, stash: String },
    Completed { text: String },
    Finished,
    Error(String),
    Other,
}

pub(crate) fn parse_qwen_event(raw: &str) -> QwenEvent {
    let Ok(ev) = serde_json::from_str::<Value>(raw) else {
        return QwenEvent::Other;
    };
    let s = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    match ev.get("type").and_then(|v| v.as_str()).unwrap_or_default() {
        "conversation.item.input_audio_transcription.text" => QwenEvent::Partial {
            text: s("text"),
            stash: s("stash"),
        },
        "conversation.item.input_audio_transcription.completed" => QwenEvent::Completed {
            text: s("transcript"),
        },
        "session.finished" => QwenEvent::Finished,
        "error" => {
            let msg = ev
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误")
                .to_string();
            QwenEvent::Error(msg)
        }
        _ => QwenEvent::Other,
    }
}

fn start_inference_realtime<F>(
    cred: &ProviderCredential,
    model: &str,
    on_update: F,
) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let url = build_ws_url(model, cred.custom_base_url.as_deref());
    let key = cred.api_key.trim().to_string();
    let model = model.to_string();

    let task = tokio::spawn(async move {
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        let auth = format!("Bearer {key}");
        req.headers_mut().insert(
            "Authorization",
            auth.parse().map_err(|_| "百炼 API Key 格式不对".to_string())?,
        );

        let (ws, _) = tokio_tungstenite::connect_async(req)
            .await
            .map_err(describe_ws)?;
        let (mut sink, mut stream) = ws.split();

        let task_id = uuid::Uuid::new_v4().to_string();
        sink.send(Message::Text(
            inference_run_task(&task_id, &model).to_string().into(),
        ))
        .await
        .map_err(|e| e.to_string())?;

        let mut started = false;
        let mut pending: Vec<Vec<u8>> = Vec::new();
        let mut transcript = Transcript::default();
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
                    let text = transcript.full_text();
                    return if !text.trim().is_empty() {
                        Ok(text)
                    } else {
                        Err("阿里云百炼流式识别超时".to_string())
                    };
                }
                maybe = rx.recv(), if audio_open => {
                    match maybe {
                        Some(pcm) => {
                            for c in chunks.push(&pcm) {
                                if started {
                                    sink.send(Message::Binary(c.into()))
                                        .await
                                        .map_err(|e| e.to_string())?;
                                } else {
                                    pending.push(c);
                                }
                            }
                        }
                        None => {
                            audio_open = false;
                            let rest = chunks.rest();
                            if !rest.is_empty() {
                                if started {
                                    sink.send(Message::Binary(rest.into()))
                                        .await
                                        .map_err(|e| e.to_string())?;
                                } else {
                                    pending.push(rest);
                                }
                            }
                            if started {
                                let _ = sink
                                    .send(Message::Text(inference_finish_task(&task_id).to_string().into()))
                                    .await;
                                closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                            }
                        }
                    }
                }
                msg = stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(t))) => {
                            match parse_inference_event(&t) {
                                InferenceEvent::Started => {
                                    started = true;
                                    for c in pending.drain(..) {
                                        sink.send(Message::Binary(c.into()))
                                            .await
                                            .map_err(|e| e.to_string())?;
                                    }
                                    if !audio_open {
                                        let _ = sink
                                            .send(Message::Text(inference_finish_task(&task_id).to_string().into()))
                                            .await;
                                        closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                                    }
                                }
                                InferenceEvent::Result { text, sentence_end, end_ms } => {
                                    if sentence_end {
                                        transcript.settled.push_str(&text);
                                        transcript.stash.clear();
                                    } else {
                                        transcript.stash = text;
                                    }
                                    on_update(transcript.update(end_ms));
                                }
                                InferenceEvent::Finished => {
                                    let _ = sink.close().await;
                                    return Ok(transcript.full_text());
                                }
                                InferenceEvent::Failed(msg) => {
                                    let _ = sink.close().await;
                                    return Err(format!("阿里云百炼识别失败：{msg}"));
                                }
                                InferenceEvent::Other => {}
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            let text = transcript.full_text();
                            return if !text.trim().is_empty() || !audio_open {
                                Ok(text)
                            } else {
                                Err("阿里云百炼连接已关闭".to_string())
                            };
                        }
                        Some(Err(e)) => return Err(format!("阿里云百炼流式错误：{e}")),
                        _ => {}
                    }
                }
            }
        }
    });

    Session::new(tx, task)
}

#[derive(Debug, PartialEq)]
pub(crate) enum InferenceEvent {
    Started,
    Result {
        text: String,
        sentence_end: bool,
        end_ms: Option<u64>,
    },
    Finished,
    Failed(String),
    Other,
}

pub(crate) fn parse_inference_event(raw: &str) -> InferenceEvent {
    let Ok(ev) = serde_json::from_str::<Value>(raw) else {
        return InferenceEvent::Other;
    };
    let event = ev
        .pointer("/header/event")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    match event {
        "task-started" => InferenceEvent::Started,
        "result-generated" => {
            let Some(sent) = ev.pointer("/payload/output/sentence") else {
                return InferenceEvent::Other;
            };
            let text = sent
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let sentence_end = sent
                .get("sentence_end")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let end_ms = sent.get("end_time").and_then(|v| v.as_u64());
            InferenceEvent::Result {
                text,
                sentence_end,
                end_ms,
            }
        }
        "task-finished" => InferenceEvent::Finished,
        "task-failed" => {
            let msg = ev
                .pointer("/header/error_message")
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误")
                .to_string();
            InferenceEvent::Failed(msg)
        }
        _ => InferenceEvent::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_ws_urls_for_qwen_and_fun_asr() {
        assert_eq!(
            build_ws_url("qwen3-asr-flash-realtime", None),
            "wss://dashscope.aliyuncs.com/api-ws/v1/realtime?model=qwen3-asr-flash-realtime"
        );
        assert_eq!(
            build_ws_url("fun-asr-realtime", None),
            "wss://dashscope.aliyuncs.com/api-ws/v1/inference"
        );
        assert_eq!(
            build_ws_url(
                "qwen3-asr-flash-realtime",
                Some("https://dashscope-intl.aliyuncs.com/compatible-mode/v1")
            ),
            "wss://dashscope-intl.aliyuncs.com/api-ws/v1/realtime?model=qwen3-asr-flash-realtime"
        );
    }

    #[test]
    fn qwen_session_update_embeds_corpus_hotwords() {
        let ev = qwen_session_update("e1", &["NeatSay".into(), "百炼".into()]);
        assert_eq!(
            ev["session"]["input_audio_transcription"]["corpus"]["text"],
            json!("NeatSay、百炼")
        );
        let empty = qwen_session_update("e2", &[]);
        assert!(empty["session"]["input_audio_transcription"]
            .get("corpus")
            .is_none());
    }

    #[test]
    fn parses_qwen_and_inference_events() {
        assert_eq!(
            parse_qwen_event(r#"{"type":"conversation.item.input_audio_transcription.text","text":"你好","stash":"世界"}"#),
            QwenEvent::Partial { text: "你好".into(), stash: "世界".into() }
        );
        assert_eq!(
            parse_qwen_event(r#"{"type":"conversation.item.input_audio_transcription.completed","transcript":"你好世界。"}"#),
            QwenEvent::Completed { text: "你好世界。".into() }
        );
        assert_eq!(
            parse_qwen_event(r#"{"type":"session.finished"}"#),
            QwenEvent::Finished
        );
        assert_eq!(
            parse_inference_event(r#"{"header":{"event":"result-generated"},"payload":{"output":{"sentence":{"text":"测试","sentence_end":true,"end_time":1200}}}}"#),
            InferenceEvent::Result { text: "测试".into(), sentence_end: true, end_ms: Some(1200) }
        );
    }
}
