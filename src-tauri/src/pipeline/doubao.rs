//! Doubao sockets: a realtime stream session (live text, and the final text by
//! default) and an optional offline session that gives the final text instead.
//!
//! Both take 16 kHz mono s16le PCM pushed from any thread while recording.

use super::asr_hotwords::{channel_for, pick};
use super::doubao_proto::*;
use crate::models::{ProviderCredential, ProviderId};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

pub const REALTIME_URL: &str = "wss://openspeech.bytedance.com/api/v3/speech-to-text/realtime";
pub const OFFLINE_URL: &str = "wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_nostream";
pub const DEFAULT_RESOURCE: &str = "volc.seedasr.sauc.duration";

/// 100 ms of 16 kHz s16le mono.
const CHUNK: usize = 3200;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(15);

/// What the capsule shows while listening.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveUpdate {
    /// Everything recognised so far.
    pub text: String,
    /// Leading chars of `text` that will not change any more.
    pub definite: usize,
    /// Where in the recording the newest text ends, when the server says.
    pub audio_end_ms: Option<u64>,
}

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

/// Splits incoming audio into ~100 ms chunks.
#[derive(Default)]
struct Rechunk(Vec<u8>);

impl Rechunk {
    fn push(&mut self, pcm: &[u8]) -> Vec<Vec<u8>> {
        self.0.extend_from_slice(pcm);
        let mut out = Vec::new();
        while self.0.len() >= CHUNK {
            out.push(self.0.drain(..CHUNK).collect());
        }
        out
    }
    fn rest(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }
}

/// An open recognition session. Push audio while recording, then `finish`.
pub struct Session {
    audio: mpsc::UnboundedSender<Vec<u8>>,
    task: JoinHandle<Result<String, String>>,
}

/// Another handle for pushing audio. The session's audio ends only when every
/// pusher is dropped and `finish` is called.
pub struct Pusher(mpsc::UnboundedSender<Vec<u8>>);

impl Pusher {
    pub fn push(&self, pcm: &[u8]) {
        let _ = self.0.send(pcm.to_vec());
    }
}

impl Session {
    pub fn push(&self, pcm: &[u8]) {
        let _ = self.audio.send(pcm.to_vec());
    }

    pub fn pusher(&self) -> Pusher {
        Pusher(self.audio.clone())
    }

    /// Ends the audio and waits for the final text.
    pub async fn finish(self) -> Result<String, String> {
        drop(self.audio);
        self.task.await.unwrap_or_else(|e| Err(format!("豆包识别中断：{e}")))
    }

    /// Drops the session without waiting.
    pub fn abort(&self) {
        self.task.abort();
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

// ---------- whole-file use ----------

/// Recognises a finished recording (retry from history, or no live session).
pub async fn recognize_pcm(cred: &ProviderCredential, dictionary: &[String], pcm: &[u8]) -> Result<String, String> {
    let session = if cred.asr_offline_final {
        start_offline(OFFLINE_URL, cred, dictionary)
    } else {
        start_stream(REALTIME_URL, cred, dictionary, |_| {})
    };
    session.push(pcm);
    session.finish().await
}

/// Opens a realtime session and waits for it to be created.
pub async fn test_connection(cred: &ProviderCredential) -> Result<(), String> {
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

/// 16 kHz mono s16le PCM out of a WAV file.
pub fn pcm_from_wav(bytes: &[u8]) -> &[u8] {
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
        if &bytes[at..at + 4] == b"data" {
            return &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        }
        at += 8 + size + (size & 1);
    }
    &bytes[44.min(bytes.len())..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::net::TcpListener;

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
        test_connection(&c).await.unwrap();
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
}
