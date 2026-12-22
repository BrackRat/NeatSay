//! Doubao sockets: a realtime stream session (live text, and the final text by
//! default) and an optional offline session that gives the final text instead.
//!
//! Both take 16 kHz mono s16le PCM pushed from any thread while recording.

use super::asr_hotwords::{channel_for, pick};
use super::doubao_proto::*;
pub use super::stream::{LiveUpdate, Session};
use super::stream::{pcm_from_wav, Rechunk};
use crate::models::{ProviderCredential, ProviderId};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

pub const REALTIME_URL: &str = "wss://openspeech.bytedance.com/api/v3/speech-to-text/realtime";
pub const OFFLINE_URL: &str = "wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_nostream";
pub const FLASH_URL: &str = "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash";
pub const SUBMIT_URL: &str = "https://openspeech.bytedance.com/api/v3/auc/bigmodel/submit";
pub const QUERY_URL: &str = "https://openspeech.bytedance.com/api/v3/auc/bigmodel/query";
pub const DEFAULT_RESOURCE: &str = "volc.seedasr.sauc.duration";
pub const DEFAULT_FILE_RESOURCE: &str = "volc.seedasr.auc";

const CLOSE_TIMEOUT: Duration = Duration::from_secs(15);

/// Defaults the advanced-parameters editor starts from.
pub fn default_params() -> Value {
    serde_json::json!({
        "realtime": {
            "audio": { "input": {
                "transcription": { "delay": "medium" },
                "turn_detection": { "type": "server_vad", "silence_duration_ms": 800 }
            } },
            "extension": { "request": { "enable_itn": true, "enable_punc": true } }
        },
        "offline": { "enable_itn": true, "enable_punc": true }
    })
}

/// Parsed `asr_extra`: (realtime session patch, offline request patch).
/// Bad JSON is ignored (the editor refuses to save it).
fn extra_params(cred: &ProviderCredential) -> (Option<Value>, Option<Value>) {
    let parsed = cred
        .asr_extra
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or(Value::Null);
    let part = |k: &str| parsed.get(k).filter(|v| v.is_object()).cloned();
    (part("realtime"), part("offline"))
}

fn hotwords(dictionary: &[String]) -> Vec<String> {
    pick(dictionary, channel_for(ProviderId::Doubao, "")).words
}

fn resource(cred: &ProviderCredential) -> String {
    cred.custom_asr_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.starts_with("volc."))
        .unwrap_or(DEFAULT_RESOURCE)
        .to_string()
}

fn file_resource(cred: &ProviderCredential) -> String {
    cred.custom_asr_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.starts_with("volc.") && !s.contains(".sauc."))
        .unwrap_or(DEFAULT_FILE_RESOURCE)
        .to_string()
}

fn describe(e: tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(r) => {
            let body = r
                .body()
                .as_ref()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            match r.status().as_u16() {
                401 => "豆包 API Key 无效".to_string(),
                403 if body.contains("not granted") => {
                    "豆包语音识别未开通：请在火山引擎控制台开通「流式语音识别 2.0」".to_string()
                }
                s => format!("豆包连接失败（HTTP {s}）{body}"),
            }
        }
        other => format!("豆包连接失败：{other}"),
    }
}

// ---------- realtime ----------

/// Sentence-by-sentence state of a realtime session.
///
/// Sentences are kept in the order they started. In long speech the server can
/// open the next sentence before it completes the previous one, so a partial
/// result only ever replaces its own sentence, never another one.
#[derive(Default)]
struct Transcript {
    items: Vec<Sentence>,
    end_ms: Option<u64>,
}

struct Sentence {
    id: String,
    text: String,
    done: bool,
}

impl Transcript {
    /// Everything recognised so far, finished or not.
    fn final_text(&self) -> String {
        self.items.iter().map(|s| s.text.as_str()).collect()
    }
    fn update(&self) -> LiveUpdate {
        // Settled: the run of completed sentences from the start.
        let definite = self.items.iter().take_while(|s| s.done).map(|s| s.text.chars().count()).sum();
        LiveUpdate { text: self.final_text(), definite, audio_end_ms: self.end_ms }
    }
    fn sentence(&mut self, id: &str) -> &mut Sentence {
        match self.items.iter().position(|s| s.id == id) {
            Some(i) => &mut self.items[i],
            None => {
                self.items.push(Sentence { id: id.to_string(), text: String::new(), done: false });
                self.items.last_mut().unwrap()
            }
        }
    }
    /// Applies an event; true when the visible text changed.
    fn apply(&mut self, ev: &RealtimeEvent) -> bool {
        match ev {
            RealtimeEvent::Partial { item, text, end_ms } => {
                self.end_ms = end_ms.or(self.end_ms);
                let s = self.sentence(item);
                if s.done || s.text == *text {
                    return false; // a late partial for a completed sentence
                }
                s.text = text.clone();
                true
            }
            RealtimeEvent::Completed { item, text, end_ms } => {
                self.end_ms = end_ms.or(self.end_ms);
                let s = self.sentence(item);
                let changed = !s.done || s.text != *text;
                s.text = text.clone();
                s.done = true;
                changed
            }
            RealtimeEvent::SpeechStopped { end_ms, .. } => {
                self.end_ms = Some(*end_ms);
                false
            }
            _ => false,
        }
    }
}

pub fn start_stream<F>(
    url: &str,
    cred: &ProviderCredential,
    dictionary: &[String],
    on_update: F,
) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let url = url.to_string();
    let key = cred.api_key.trim().to_string();
    let keywords = hotwords(dictionary);
    let (extra, _) = extra_params(cred);

    let task = tokio::spawn(async move {
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        req.headers_mut()
            .insert("X-Api-Key", key.parse().map_err(|_| "豆包 API Key 格式不对".to_string())?);
        let (ws, _) = tokio_tungstenite::connect_async(req).await.map_err(describe)?;
        let (mut sink, mut stream) = ws.split();
        let create = realtime_session_create("create", &keywords, extra.as_ref());
        sink.send(Message::Text(create.to_string().into())).await.map_err(|e| e.to_string())?;

        let mut transcript = Transcript::default();
        let mut created = false;
        let mut audio_open = true;
        let mut chunks = Rechunk::default();
        let mut n = 0u64;
        let mut closing_deadline: Option<tokio::time::Instant> = None;

        loop {
            let deadline = closing_deadline;
            tokio::select! {
                // Audio is only read once the session exists; until then it queues in `rx`.
                pcm = rx.recv(), if created && audio_open => {
                    let mut out = Vec::new();
                    match pcm {
                        Some(pcm) => out.extend(chunks.push(&pcm)),
                        None => {
                            let rest = chunks.rest();
                            if !rest.is_empty() { out.push(rest); }
                            audio_open = false;
                        }
                    }
                    for c in out {
                        n += 1;
                        let ev = realtime_append(&format!("a{n}"), &c);
                        sink.send(Message::Text(ev.to_string().into())).await.map_err(|e| e.to_string())?;
                    }
                    if !audio_open {
                        sink.send(Message::Text(realtime_close("close").to_string().into()))
                            .await
                            .map_err(|e| e.to_string())?;
                        closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                    }
                }
                msg = stream.next() => {
                    let text = match msg {
                        Some(Ok(Message::Text(t))) => t.to_string(),
                        Some(Ok(Message::Close(_))) | None => break,
                        Some(Ok(_)) => continue,
                        Some(Err(e)) => return Err(format!("豆包连接中断：{e}")),
                    };
                    let ev = parse_realtime(&text);
                    match &ev {
                        RealtimeEvent::Created => created = true,
                        RealtimeEvent::Closed => break,
                        RealtimeEvent::Error { fatal: true, message, .. } => {
                            return Err(format!("豆包识别失败：{message}"));
                        }
                        RealtimeEvent::Error { message, .. } => {
                            eprintln!("[doubao] realtime error: {message}");
                        }
                        _ => {}
                    }
                    if transcript.apply(&ev) {
                        on_update(transcript.update());
                    }
                }
                _ = async { tokio::time::sleep_until(deadline.unwrap()).await }, if deadline.is_some() => {
                    break;
                }
            }
        }
        let _ = sink.close().await;
        // A sentence the server never completed still counts.
        Ok(transcript.final_text())
    });
    Session { audio: tx, task }
}

// ---------- offline ----------

pub fn start_offline(url: &str, cred: &ProviderCredential, dictionary: &[String]) -> Session {
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let url = url.to_string();
    let key = cred.api_key.trim().to_string();
    let resource = resource(cred);
    let words = hotwords(dictionary);
    let (_, extra) = extra_params(cred);

    let task = tokio::spawn(async move {
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        let id = uuid::Uuid::new_v4().to_string();
        let h = req.headers_mut();
        let bad = |_| "豆包 API Key 格式不对".to_string();
        h.insert("X-Api-Key", key.parse().map_err(bad)?);
        h.insert("X-Api-Resource-Id", resource.parse().map_err(bad)?);
        h.insert("X-Api-Request-Id", id.parse().map_err(bad)?);
        h.insert("X-Api-Connect-Id", id.parse().map_err(bad)?);
        let (ws, _) = tokio_tungstenite::connect_async(req).await.map_err(describe)?;
        let (mut sink, mut stream) = ws.split();
        let body = offline_request_json(&words, extra.as_ref());
        sink.send(Message::Binary(encode_full_request(&body, 1).into()))
            .await
            .map_err(|e| e.to_string())?;

        // The last audio frame must carry the "last" flag, so hold one chunk back.
        let reader = tokio::spawn(async move {
            let mut text = None::<String>;
            while let Some(msg) = stream.next().await {
                let bytes = match msg {
                    Ok(Message::Binary(b)) => b,
                    Ok(Message::Close(_)) => break,
                    Ok(_) => continue,
                    Err(e) => return Err(format!("豆包连接中断：{e}")),
                };
                match decode_server(&bytes)? {
                    ServerFrame::Result { last, json, .. } => {
                        if let Some(t) = offline_text(&json) {
                            text = Some(t);
                        }
                        if last {
                            break;
                        }
                    }
                    ServerFrame::Error { code, message } => {
                        return Err(format!("豆包识别失败（{code}）：{message}"));
                    }
                }
            }
            text.ok_or_else(|| "豆包没有返回识别结果".to_string())
        });

        let mut chunks = Rechunk::default();
        let mut held: Option<Vec<u8>> = None;
        let mut seq = 1;
        while let Some(pcm) = rx.recv().await {
            for c in chunks.push(&pcm) {
                if let Some(prev) = held.replace(c) {
                    seq += 1;
                    sink.send(Message::Binary(encode_audio(&prev, seq, false).into()))
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        let rest = chunks.rest();
        let last = match held {
            Some(mut prev) => {
                prev.extend_from_slice(&rest);
                prev
            }
            None => rest,
        };
        seq += 1;
        sink.send(Message::Binary(encode_audio(&last, seq, true).into()))
            .await
            .map_err(|e| e.to_string())?;

        let result = tokio::time::timeout(CLOSE_TIMEOUT, reader)
            .await
            .map_err(|_| "豆包识别超时".to_string())?
            .unwrap_or_else(|e| Err(e.to_string()));
        let _ = sink.close().await;
        result
    });
    Session { audio: tx, task }
}

// ---------- file recognition (flash & async submit/query) ----------

async fn post_auc(
    url: &str,
    client: &reqwest::Client,
    cred: &ProviderCredential,
    resource_id: &str,
    request_id: &str,
    body: &Value,
) -> Result<(String, String, String), String> {
    let resp = client
        .post(url)
        .header("X-Api-Key", cred.api_key.trim())
        .header("X-Api-Resource-Id", resource_id)
        .header("X-Api-Request-Id", request_id)
        .header("X-Api-Sequence", "-1")
        .json(body)
        .send()
        .await
        .map_err(|e| format!("豆包连接失败：{e}"))?;

    let status = resp.status();
    let api_code = resp
        .headers()
        .get("X-Api-Status-Code")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let api_msg = resp
        .headers()
        .get("X-Api-Message")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let text = resp.text().await.map_err(|e| format!("读取豆包响应失败：{e}"))?;

    if !status.is_success() {
        return Err(match status.as_u16() {
            401 => "豆包 API Key 无效".to_string(),
            403 if text.contains("not granted") || api_msg.contains("not granted") => {
                format!("豆包录音文件识别未开通（{resource_id}）：请在火山引擎控制台开通对应服务")
            }
            s => format!("豆包识别失败（HTTP {s}）{text}"),
        });
    }

    if api_code.is_empty() {
        return Err("豆包响应缺少 X-Api-Status-Code".into());
    }
    Ok((api_code, api_msg, text))
}

// Only the explicit no-speech status or a well-formed empty transcript
// can be discarded. A protocol error must keep the recording retryable.
fn file_transcript(code: &str, msg: &str, body: &str) -> Result<String, String> {
    match code {
        "20000003" => Ok(String::new()),
        "20000000" => {
            let json: Value = serde_json::from_str(body)
                .map_err(|e| format!("解析豆包识别结果失败：{e}"))?;
            if let Some(text) = offline_text(&json) {
                return Ok(text);
            }
            if json.pointer("/result/text").and_then(Value::as_str) == Some("")
                && json.pointer("/result/utterances").is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
            {
                return Ok(String::new());
            }
            Err("豆包识别响应缺少有效的转写结果".into())
        }
        other => Err(format!("豆包识别失败（{other}）：{msg}")),
    }
}

pub async fn recognize_flash(
    url: &str,
    client: &reqwest::Client,
    cred: &ProviderCredential,
    dictionary: &[String],
    wav_bytes: &[u8],
) -> Result<String, String> {
    let (_, extra) = extra_params(cred);
    let body = flash_request_json(wav_bytes, &hotwords(dictionary), extra.as_ref());
    let resource_id = file_resource(cred);
    let req_id = uuid::Uuid::new_v4().to_string();
    let (code, msg, text) = post_auc(url, client, cred, &resource_id, &req_id, &body).await?;
    file_transcript(&code, &msg, &text)
}

pub async fn recognize_auc(
    submit_url: &str,
    query_url: &str,
    client: &reqwest::Client,
    cred: &ProviderCredential,
    dictionary: &[String],
    wav_bytes: &[u8],
) -> Result<String, String> {
    let (_, extra) = extra_params(cred);
    let body = flash_request_json(wav_bytes, &hotwords(dictionary), extra.as_ref());
    let resource_id = file_resource(cred);
    let task_id = uuid::Uuid::new_v4().to_string();

    let (code, msg, _) =
        post_auc(submit_url, client, cred, &resource_id, &task_id, &body).await?;
    if code != "20000000" {
        return Err(format!("豆包提交任务失败（{code}）：{msg}"));
    }

    let empty = serde_json::json!({});
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let (qcode, qmsg, qtext) =
            post_auc(query_url, client, cred, &resource_id, &task_id, &empty).await?;
        match qcode.as_str() {
            "20000001" | "20000002" => {
                if tokio::time::Instant::now() >= deadline {
                    return Err("豆包录音文件识别超时".to_string());
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            _ => return file_transcript(&qcode, &qmsg, &qtext),
        }
    }
}

// ---------- whole-file use ----------

/// Recognises a finished recording (file recognition mode, or retry from history).
pub async fn recognize_wav(
    client: &reqwest::Client,
    cred: &ProviderCredential,
    dictionary: &[String],
    wav_bytes: &[u8],
) -> Result<String, String> {
    if cred.asr_offline_final {
        if file_resource(cred).contains("turbo") {
            return recognize_flash(FLASH_URL, client, cred, dictionary, wav_bytes).await;
        }
        return recognize_auc(SUBMIT_URL, QUERY_URL, client, cred, dictionary, wav_bytes).await;
    }
    let session = start_stream(REALTIME_URL, cred, dictionary, |_| {});
    session.push(pcm_from_wav(wav_bytes));
    session.finish().await
}

fn silent_probe_wav() -> Vec<u8> {
    let pcm_len: u32 = 3200; // 0.1s at 16 kHz mono 16-bit
    let mut wav = Vec::with_capacity(44 + pcm_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&32000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&pcm_len.to_le_bytes());
    wav.resize(44 + pcm_len as usize, 0);
    wav
}

/// Tests Doubao connectivity using the currently selected recognition mode.
pub async fn test_connection(
    client: &reqwest::Client,
    cred: &ProviderCredential,
) -> Result<(), String> {
    if cred.asr_offline_final {
        let probe = silent_probe_wav();
        if file_resource(cred).contains("turbo") {
            recognize_flash(FLASH_URL, client, cred, &[], &probe).await?;
        } else {
            recognize_auc(SUBMIT_URL, QUERY_URL, client, cred, &[], &probe).await?;
        }
        return Ok(());
    }
    let mut req = REALTIME_URL.into_client_request().map_err(|e| e.to_string())?;
    req.headers_mut()
        .insert("X-Api-Key", cred.api_key.trim().parse().map_err(|_| "豆包 API Key 格式不对".to_string())?);
    let (ws, _) = tokio_tungstenite::connect_async(req).await.map_err(describe)?;
    let (mut sink, mut stream) = ws.split();
    let create = realtime_session_create("create", &[], None);
    sink.send(Message::Text(create.to_string().into())).await.map_err(|e| e.to_string())?;
    let wait = async {
        while let Some(Ok(msg)) = stream.next().await {
            if let Message::Text(t) = msg {
                match parse_realtime(&t) {
                    RealtimeEvent::Created => return Ok(()),
                    RealtimeEvent::Error { message, .. } => return Err(format!("豆包识别失败：{message}")),
                    _ => {}
                }
            }
        }
        Err("豆包连接已关闭".to_string())
    };
    let result = tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .map_err(|_| "豆包连接超时".to_string())?;
    let _ = sink.send(Message::Text(realtime_close("close").to_string().into())).await;
    let _ = sink.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::pcm_from_wav;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::net::TcpListener;

    #[test]
    fn file_errors_do_not_become_silence() {
        for body in [r#"{"error":"upstream"}"#, "{}", "invalid", r#"{"result":{"text":12}}"#] {
            assert!(file_transcript("20000000", "", body).is_err());
        }
        assert!(file_transcript("", "", "{}").is_err());
        assert_eq!(file_transcript("20000003", "", "").unwrap(), "");
        assert_eq!(file_transcript("20000000", "", r#"{"result":{"text":""}}"#).unwrap(), "");
    }

    fn partial(item: &str, text: &str) -> RealtimeEvent {
        RealtimeEvent::Partial { item: item.into(), text: text.into(), end_ms: None }
    }
    fn completed(item: &str, text: &str) -> RealtimeEvent {
        RealtimeEvent::Completed { item: item.into(), text: text.into(), end_ms: None }
    }

    #[test]
    fn overlapping_sentences_never_drop_text() {
        let mut t = Transcript::default();
        t.apply(&partial("a", "整体的流程"));
        t.apply(&partial("a", "整体的流程会非常快，"));
        // The next sentence starts before the first one is completed.
        t.apply(&partial("b", "就是"));
        let u = t.update();
        assert_eq!(u.text, "整体的流程会非常快，就是");
        assert_eq!(u.definite, 0);
        t.apply(&completed("a", "整体的流程会非常快，"));
        let u = t.update();
        assert_eq!(u.text, "整体的流程会非常快，就是");
        assert_eq!(u.definite, 10);
        // A late partial for a completed sentence changes nothing.
        t.apply(&partial("a", "整体"));
        assert_eq!(t.update().text, "整体的流程会非常快，就是");
        // A sentence completed out of order counts only once the ones before it are.
        t.apply(&partial("c", "这个字"));
        t.apply(&completed("c", "这个字。"));
        let u = t.update();
        assert_eq!(u.text, "整体的流程会非常快，就是这个字。");
        assert_eq!(u.definite, 10);
        // An unfinished sentence still reaches the final text.
        assert_eq!(t.final_text(), "整体的流程会非常快，就是这个字。");
    }

    fn cred() -> ProviderCredential {
        ProviderCredential { api_key: "k".into(), ..Default::default() }
    }

    async fn serve<F, Fut>(handler: F) -> String
    where
        F: FnOnce(tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            handler(ws).await;
        });
        format!("ws://{addr}")
    }

    fn text(v: Value) -> Message {
        Message::Text(v.to_string().into())
    }

    #[tokio::test]
    async fn realtime_streams_partials_then_joins_completed() {
        let url = serve(|mut ws| async move {
            let create: Value = match ws.next().await.unwrap().unwrap() {
                Message::Text(t) => serde_json::from_str(&t).unwrap(),
                _ => panic!(),
            };
            assert_eq!(create["session"]["audio"]["input"]["transcription"]["keywords"], json!(["豆包"]));
            ws.send(text(json!({"type": "session.created"}))).await.unwrap();
            let mut bytes = 0;
            loop {
                let Message::Text(t) = ws.next().await.unwrap().unwrap() else { continue };
                let v: Value = serde_json::from_str(&t).unwrap();
                match v["type"].as_str().unwrap() {
                    "input_audio_buffer.append" => {
                        use base64::Engine as _;
                        bytes += base64::engine::general_purpose::STANDARD
                            .decode(v["audio"].as_str().unwrap())
                            .unwrap()
                            .len();
                    }
                    "session.close" => break,
                    _ => {}
                }
            }
            assert_eq!(bytes, 7000);
            let p = "conversation.item.input_audio_transcription.partial";
            let c = "conversation.item.input_audio_transcription.completed";
            for ev in [
                json!({"type": p, "item_id": "a", "partial_transcript": "明天"}),
                json!({"type": c, "item_id": "a", "transcript": "明天开会。"}),
                json!({"type": p, "item_id": "b", "partial_transcript": "好"}),
                json!({"type": c, "item_id": "b", "transcript": "好的。"}),
                json!({"type": "session.closed"}),
            ] {
                ws.send(text(ev)).await.unwrap();
            }
        })
        .await;

        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let session = start_stream(&url, &cred(), &["豆包".into()], move |u| s2.lock().unwrap().push(u));
        session.push(&vec![0u8; 4000]);
        session.push(&vec![0u8; 3000]);
        assert_eq!(session.finish().await.unwrap(), "明天开会。好的。");
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0], LiveUpdate { text: "明天".into(), definite: 0, audio_end_ms: None });
        assert_eq!(seen[2], LiveUpdate { text: "明天开会。好".into(), definite: 5, audio_end_ms: None });
    }

    #[tokio::test]
    async fn realtime_fatal_error_ends_session() {
        let url = serve(|mut ws| async move {
            let _ = ws.next().await;
            ws.send(text(json!({"type": "session.failed", "error": {"code": "x", "message": "额度不足"}})))
                .await
                .unwrap();
        })
        .await;
        let session = start_stream(&url, &cred(), &[], |_| {});
        let err = session.finish().await.unwrap_err();
        assert!(err.contains("额度不足"), "{err}");
    }

    #[tokio::test]
    async fn offline_marks_last_frame_and_returns_text() {
        let url = serve(|mut ws| async move {
            let mut total = 0;
            let mut frames = 0;
            loop {
                let Message::Binary(b) = ws.next().await.unwrap().unwrap() else { continue };
                frames += 1;
                let kind = b[1] >> 4;
                let flags = b[1] & 0x0f;
                let size = u32::from_be_bytes([b[8], b[9], b[10], b[11]]) as usize;
                let mut raw = Vec::new();
                use std::io::Read;
                flate2::read::GzDecoder::new(&b[12..12 + size]).read_to_end(&mut raw).unwrap();
                if kind == 1 {
                    let v: Value = serde_json::from_slice(&raw).unwrap();
                    assert!(v["request"]["corpus"]["context"].as_str().unwrap().contains("NeatSay"));
                    continue;
                }
                total += raw.len();
                if flags == 0b0011 {
                    break;
                }
            }
            assert_eq!(total, 7000);
            assert_eq!(frames, 1 + 2); // request + two chunks (3200, 3800)
            let body = {
                use std::io::Write;
                let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                e.write_all(json!({"result": {"text": "你好。"}}).to_string().as_bytes()).unwrap();
                e.finish().unwrap()
            };
            let mut f = vec![0x11, 0x93, 0x11, 0x00];
            f.extend_from_slice(&(-3i32).to_be_bytes());
            f.extend_from_slice(&(body.len() as u32).to_be_bytes());
            f.extend_from_slice(&body);
            ws.send(Message::Binary(f.into())).await.unwrap();
        })
        .await;
        let session = start_offline(&url, &cred(), &["NeatSay".into()]);
        session.push(&vec![0u8; 7000]);
        assert_eq!(session.finish().await.unwrap(), "你好。");
    }

    /// Live: `DOUBAO_API_KEY` and `DOUBAO_TEST_WAV` set, run with `--ignored`.
    #[tokio::test]
    #[ignore]
    async fn live_both_sessions() {
        let key = std::env::var("DOUBAO_API_KEY").unwrap();
        let wav = std::fs::read(std::env::var("DOUBAO_TEST_WAV").unwrap()).unwrap();
        let pcm = pcm_from_wav(&wav);
        let mut c = cred();
        c.api_key = key;
        let client = reqwest::Client::new();
        test_connection(&client, &c).await.unwrap();
        let updates = Arc::new(Mutex::new(0));
        let u2 = updates.clone();
        let stream = start_stream(REALTIME_URL, &c, &["NeatSay".into()], move |_| *u2.lock().unwrap() += 1);
        let offline = start_offline(OFFLINE_URL, &c, &["NeatSay".into()]);
        for chunk in pcm.chunks(640) {
            stream.push(chunk);
            offline.push(chunk);
        }
        let (a, b) = tokio::join!(stream.finish(), offline.finish());
        println!("stream: {a:?}\noffline: {b:?}\nupdates: {}", updates.lock().unwrap());
        assert!(a.unwrap().contains("豆包"));
        assert!(b.unwrap().contains("豆包"));
    }

    #[test]
    fn extra_params_split_and_ignore_bad_json() {
        let mut c = cred();
        c.asr_extra = Some(r#"{"realtime": {"a": 1}, "offline": {"b": 2}}"#.into());
        assert_eq!(extra_params(&c), (Some(json!({"a": 1})), Some(json!({"b": 2}))));
        c.asr_extra = Some("{oops".into());
        assert_eq!(extra_params(&c), (None, None));
    }

    #[test]
    fn file_resource_ignores_legacy_sauc_and_defaults_to_seedasr_auc() {
        let mut c = cred();
        assert_eq!(file_resource(&c), DEFAULT_FILE_RESOURCE);
        c.custom_asr_model = Some("volc.seedasr.sauc.duration".into());
        assert_eq!(file_resource(&c), DEFAULT_FILE_RESOURCE);
        c.custom_asr_model = Some("volc.bigasr.auc_turbo".into());
        assert_eq!(file_resource(&c), "volc.bigasr.auc_turbo");
    }

    #[tokio::test]
    async fn flash_sends_headers_and_parses_result() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(String::new()));
        let cap2 = captured.clone();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.unwrap();
            *cap2.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = json!({"result": {"text": "文件识别成功。"}}).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Api-Status-Code: 20000000\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        });

        let client = reqwest::Client::new();
        let mut c = cred();
        c.custom_asr_model = Some("volc.bigasr.auc_turbo".into());
        let url = format!("http://{addr}/api/v3/auc/bigmodel/recognize/flash");
        let text = recognize_flash(&url, &client, &c, &["NeatSay".into()], &silent_probe_wav())
            .await
            .unwrap();
        assert_eq!(text, "文件识别成功。");
        let req = captured.lock().unwrap();
        assert!(req.contains("x-api-key: k") || req.contains("X-Api-Key: k"));
        assert!(req.contains("volc.bigasr.auc_turbo"));
        assert!(req.contains("NeatSay"));
    }

    #[tokio::test]
    async fn auc_submit_then_polls_query() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            // 1. submit -> 20000000
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let _ = s1.read(&mut buf).await.unwrap();
            s1.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nX-Api-Status-Code: 20000000\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
            drop(s1);
            // 2. query #1 -> 20000001 (processing)
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut buf).await.unwrap();
            s2.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nX-Api-Status-Code: 20000001\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
            drop(s2);
            // 3. query #2 -> 20000000 (done)
            let (mut s3, _) = listener.accept().await.unwrap();
            let _ = s3.read(&mut buf).await.unwrap();
            let body = json!({"result": {"text": "异步2.0成功。"}}).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nX-Api-Status-Code: 20000000\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            );
            s3.write_all(resp.as_bytes()).await.unwrap();
        });

        let client = reqwest::Client::new();
        let submit_url = format!("http://{addr}/submit");
        let query_url = format!("http://{addr}/query");
        let text = recognize_auc(&submit_url, &query_url, &client, &cred(), &[], &silent_probe_wav())
            .await
            .unwrap();
        assert_eq!(text, "异步2.0成功。");
    }
}
