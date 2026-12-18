//! Doubao (Volcengine) speech recognition wire formats.
//!
//! - `sauc` binary frames, used by the offline endpoint `…/api/v3/sauc/bigmodel_nostream`.
//! - Realtime JSON events, used by the streaming endpoint `…/api/v3/speech-to-text/realtime`.
//!
//! Pure functions only; the sockets live in `doubao.rs`.
#![allow(dead_code)] // used by the probe example before the app wires it in

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use std::io::{Read, Write};

// ---------- sauc binary frames ----------

const HEADER_0: u8 = 0x11; // protocol version 1, header size 1 word

const MSG_FULL_CLIENT_REQUEST: u8 = 0b0001;
const MSG_AUDIO_ONLY: u8 = 0b0010;
const MSG_FULL_SERVER_RESPONSE: u8 = 0b1001;
const MSG_SERVER_ERROR: u8 = 0b1111;

const FLAG_POS_SEQUENCE: u8 = 0b0001;
const FLAG_LAST_NEG_SEQUENCE: u8 = 0b0011;

const SER_NONE: u8 = 0b0000;
const SER_JSON: u8 = 0b0001;
const COMP_GZIP: u8 = 0b0001;

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    let _ = enc.write_all(bytes);
    enc.finish().unwrap_or_default()
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|e| format!("解压识别结果失败: {e}"))?;
    Ok(out)
}

fn frame(msg_type: u8, flags: u8, serialization: u8, seq: i32, payload: &[u8]) -> Vec<u8> {
    let body = gzip(payload);
    let mut out = Vec::with_capacity(12 + body.len());
    out.extend_from_slice(&[HEADER_0, msg_type << 4 | flags, serialization << 4 | COMP_GZIP, 0]);
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// The first frame of a session: the request JSON.
pub fn encode_full_request(json: &Value, seq: i32) -> Vec<u8> {
    let bytes = serde_json::to_vec(json).unwrap_or_default();
    frame(MSG_FULL_CLIENT_REQUEST, FLAG_POS_SEQUENCE, SER_JSON, seq, &bytes)
}

/// One chunk of 16 kHz mono s16le PCM. The last chunk carries the negated sequence.
pub fn encode_audio(pcm: &[u8], seq: i32, last: bool) -> Vec<u8> {
    if last {
        frame(MSG_AUDIO_ONLY, FLAG_LAST_NEG_SEQUENCE, SER_NONE, -seq, pcm)
    } else {
        frame(MSG_AUDIO_ONLY, FLAG_POS_SEQUENCE, SER_NONE, seq, pcm)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ServerFrame {
    Result { seq: i32, last: bool, json: Value },
    Error { code: u32, message: String },
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "识别结果数据不完整".to_string())
}

pub fn decode_server(bytes: &[u8]) -> Result<ServerFrame, String> {
    if bytes.len() < 4 {
        return Err("识别结果数据不完整".to_string());
    }
    let header_len = ((bytes[0] & 0x0f) as usize) * 4;
    let msg_type = bytes[1] >> 4;
    let flags = bytes[1] & 0x0f;
    let serialization = bytes[2] >> 4;
    let compressed = bytes[2] & 0x0f == COMP_GZIP;
    let mut at = header_len;

    let unpack = |raw: &[u8]| -> Result<Vec<u8>, String> {
        if compressed {
            gunzip(raw)
        } else {
            Ok(raw.to_vec())
        }
    };

    match msg_type {
        MSG_FULL_SERVER_RESPONSE => {
            let mut seq = 0;
            if flags & 0b0001 != 0 {
                seq = read_u32(bytes, at)? as i32;
                at += 4;
            }
            if flags & 0b0100 != 0 {
                at += 4; // event number, unused
            }
            let size = read_u32(bytes, at)? as usize;
            at += 4;
            let raw = bytes.get(at..at + size).ok_or("识别结果数据不完整")?;
            let payload = unpack(raw)?;
            let json = if serialization == SER_JSON && !payload.is_empty() {
                serde_json::from_slice(&payload).map_err(|e| format!("解析识别结果失败: {e}"))?
            } else {
                Value::Null
            };
            Ok(ServerFrame::Result { seq, last: flags & 0b0010 != 0, json })
        }
        MSG_SERVER_ERROR => {
            let code = read_u32(bytes, at)?;
            at += 4;
            let size = read_u32(bytes, at)? as usize;
            at += 4;
            let raw = bytes.get(at..at + size).unwrap_or(&[]);
            let payload = unpack(raw).unwrap_or_else(|_| raw.to_vec());
            Ok(ServerFrame::Error { code, message: String::from_utf8_lossy(&payload).into_owned() })
        }
        other => Err(format!("未知的识别结果类型 {other}")),
    }
}

fn build_bigmodel_request(hotwords: &[String], extra: Option<&Value>) -> Value {
    let mut req = json!({
        "model_name": "bigmodel",
        "enable_itn": true,
        "enable_punc": true,
        "show_utterances": true
    });
    if let Some(extra) = extra {
        merge(&mut req, extra);
    }
    // App-owned: the only model these endpoints have.
    req["model_name"] = json!("bigmodel");
    if !hotwords.is_empty() {
        let words: Vec<Value> = hotwords.iter().map(|w| json!({ "word": w })).collect();
        req["corpus"]["context"] = Value::String(json!({ "hotwords": words }).to_string());
    }
    req
}

/// The offline request. `hotwords` go into `corpus.context` as a JSON *string*.
pub fn offline_request_json(hotwords: &[String], extra: Option<&Value>) -> Value {
    json!({
        "audio": { "format": "pcm", "rate": 16000, "bits": 16, "channel": 1 },
        "request": build_bigmodel_request(hotwords, extra)
    })
}

/// The flash file-recognition request (`auc/bigmodel/recognize/flash`).
pub fn flash_request_json(wav_bytes: &[u8], hotwords: &[String], extra: Option<&Value>) -> Value {
    use base64::Engine as _;
    json!({
        "user": { "uid": "neatsay" },
        "audio": {
            "format": "wav",
            "data": base64::engine::general_purpose::STANDARD.encode(wav_bytes)
        },
        "request": build_bigmodel_request(hotwords, extra)
    })
}

/// Final text of an offline / flash response: `result.text`, falling back to joined `utterances`.
pub fn offline_text(json: &Value) -> Option<String> {
    if let Some(t) = json.pointer("/result/text").and_then(|v| v.as_str()) {
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let utterances = json.pointer("/result/utterances")?.as_array()?;
    let joined: String = utterances
        .iter()
        .filter_map(|u| u.get("text").and_then(|v| v.as_str()))
        .collect();
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

// ---------- realtime JSON events ----------

pub const REALTIME_MODEL: &str = "seed-asr-realtime-2.0";

pub fn realtime_session_create(event_id: &str, keywords: &[String], extra: Option<&Value>) -> Value {
    let mut ev = json!({
        "type": "session.create",
        "event_id": event_id,
        "session": {
            "type": "transcription",
            "audio": {
                "input": {
                    "format": { "type": "pcm", "rate": 16000 },
                    "transcription": { "model": REALTIME_MODEL, "delay": "medium" },
                    "turn_detection": { "type": "server_vad", "silence_duration_ms": 800 }
                }
            },
            "extension": { "request": { "show_words_timestamps": true } }
        }
    });
    if let Some(extra) = extra {
        merge(&mut ev["session"], extra);
    }
    // App-owned: the audio we actually send and the realtime model.
    ev["session"]["type"] = json!("transcription");
    ev["session"]["audio"]["input"]["format"] = json!({ "type": "pcm", "rate": 16000 });
    ev["session"]["audio"]["input"]["transcription"]["model"] = json!(REALTIME_MODEL);
    if !keywords.is_empty() {
        ev["session"]["audio"]["input"]["transcription"]["keywords"] = json!(keywords);
    }
    ev
}

pub fn realtime_append(event_id: &str, pcm: &[u8]) -> Value {
    use base64::Engine as _;
    json!({
        "type": "input_audio_buffer.append",
        "event_id": event_id,
        "audio": base64::engine::general_purpose::STANDARD.encode(pcm)
    })
}

pub fn realtime_close(event_id: &str) -> Value {
    json!({ "type": "session.close", "event_id": event_id })
}

#[derive(Debug, Clone, PartialEq)]
pub enum RealtimeEvent {
    Created,
    Partial { item: String, text: String, end_ms: Option<u64> },
    Completed { item: String, text: String, end_ms: Option<u64> },
    SpeechStopped { item: String, end_ms: u64 },
    Closed,
    /// `error` keeps the session alive; `session.failed` ends it.
    Error { fatal: bool, code: String, message: String },
    Other,
}

fn last_word_end(ev: &Value) -> Option<u64> {
    ev.get("words")?.as_array()?.iter().filter_map(|w| w.get("end_ms")?.as_f64()).fold(None, |m, v| {
        Some(m.map_or(v, |m: f64| m.max(v)))
    }).map(|v| v as u64)
}

pub fn parse_realtime(text: &str) -> RealtimeEvent {
    let Ok(ev) = serde_json::from_str::<Value>(text) else {
        return RealtimeEvent::Other;
    };
    let s = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    match ev.get("type").and_then(|v| v.as_str()).unwrap_or_default() {
        "session.created" => RealtimeEvent::Created,
        "conversation.item.input_audio_transcription.partial" => RealtimeEvent::Partial {
            item: s("item_id"),
            text: s("partial_transcript"),
            end_ms: last_word_end(&ev),
        },
        "conversation.item.input_audio_transcription.completed" => RealtimeEvent::Completed {
            item: s("item_id"),
            text: s("transcript"),
            end_ms: last_word_end(&ev),
        },
        "input_audio_buffer.speech_stopped" => RealtimeEvent::SpeechStopped {
            item: s("item_id"),
            end_ms: ev.get("audio_end_ms").and_then(|v| v.as_u64()).unwrap_or(0),
        },
        "session.closed" => RealtimeEvent::Closed,
        kind @ ("error" | "session.failed") => {
            let err = ev.get("error").cloned().unwrap_or(Value::Null);
            let f = |k: &str| err.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
            RealtimeEvent::Error { fatal: kind == "session.failed", code: f("code"), message: f("message") }
        }
        _ => RealtimeEvent::Other,
    }
}

/// Recursively merges `patch` into `base` (objects merge, everything else replaces).
pub fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                merge(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, p) => *b = p.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_frame(byte1: u8, seq: i32, json: &Value) -> Vec<u8> {
        let body = gzip(&serde_json::to_vec(json).unwrap());
        let mut out = vec![0x11, byte1, 0x11, 0x00];
        out.extend_from_slice(&seq.to_be_bytes());
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn full_request_header_and_roundtrip() {
        let f = encode_full_request(&json!({"a": 1}), 1);
        assert_eq!(&f[..4], &[0x11, 0x11, 0x11, 0x00]);
        assert_eq!(&f[4..8], &1i32.to_be_bytes());
        let size = u32::from_be_bytes([f[8], f[9], f[10], f[11]]) as usize;
        assert_eq!(size, f.len() - 12);
        let v: Value = serde_json::from_slice(&gunzip(&f[12..]).unwrap()).unwrap();
        assert_eq!(v, json!({"a": 1}));
    }

    #[test]
    fn last_audio_uses_negative_sequence() {
        let f = encode_audio(&[0; 4], 7, true);
        assert_eq!(f[1], 0x23);
        assert_eq!(f[2], 0x01);
        assert_eq!(&f[4..8], &(-7i32).to_be_bytes());
        assert_eq!(encode_audio(&[0; 4], 7, false)[1], 0x21);
    }

    #[test]
    fn decodes_server_result_and_error() {
        let f = server_frame(0x91, 3, &json!({"result": {"text": "你好"}}));
        assert_eq!(
            decode_server(&f).unwrap(),
            ServerFrame::Result { seq: 3, last: false, json: json!({"result": {"text": "你好"}}) }
        );
        let last = server_frame(0x93, -4, &json!({}));
        assert!(matches!(decode_server(&last).unwrap(), ServerFrame::Result { last: true, .. }));

        let mut e = vec![0x11, 0xF0, 0x10, 0x00];
        e.extend_from_slice(&45000001u32.to_be_bytes());
        e.extend_from_slice(&3u32.to_be_bytes());
        e.extend_from_slice(b"bad");
        assert_eq!(
            decode_server(&e).unwrap(),
            ServerFrame::Error { code: 45000001, message: "bad".into() }
        );
    }

    #[test]
    fn offline_hotwords_are_a_json_string() {
        let req = offline_request_json(&["NeatSay".into()], None);
        let ctx = req["request"]["corpus"]["context"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(ctx).unwrap();
        assert_eq!(parsed, json!({"hotwords": [{"word": "NeatSay"}]}));
        assert!(offline_request_json(&[], None)["request"].get("corpus").is_none());
    }

    #[test]
    fn extra_params_merge_but_hotwords_win() {
        let extra = json!({"enable_ddc": true, "corpus": {"context": "x"}});
        let req = offline_request_json(&["词".into()], Some(&extra));
        assert_eq!(req["request"]["enable_ddc"], json!(true));
        assert!(req["request"]["corpus"]["context"].as_str().unwrap().contains("词"));
        assert_eq!(req["request"]["model_name"], json!("bigmodel"));
    }

    #[test]
    fn parses_realtime_events() {
        let p = r#"{"type":"conversation.item.input_audio_transcription.partial","item_id":"i1","partial_transcript":"明天","words":[{"text":"明","end_ms":300},{"text":"天","end_ms":520}]}"#;
        assert_eq!(
            parse_realtime(p),
            RealtimeEvent::Partial { item: "i1".into(), text: "明天".into(), end_ms: Some(520) }
        );
        let c = r#"{"type":"conversation.item.input_audio_transcription.completed","item_id":"i1","transcript":"明天。"}"#;
        assert_eq!(
            parse_realtime(c),
            RealtimeEvent::Completed { item: "i1".into(), text: "明天。".into(), end_ms: None }
        );
        let f = r#"{"type":"session.failed","error":{"code":"quota","message":"no"}}"#;
        assert_eq!(
            parse_realtime(f),
            RealtimeEvent::Error { fatal: true, code: "quota".into(), message: "no".into() }
        );
    }

    #[test]
    fn realtime_extra_cannot_change_audio_or_model() {
        let extra = json!({"audio": {"input": {
            "format": {"type": "mp3", "rate": 8000},
            "transcription": {"model": "x", "delay": "low"}
        }}});
        let ev = realtime_session_create("e", &[], Some(&extra));
        let input = &ev["session"]["audio"]["input"];
        assert_eq!(input["format"], json!({"type": "pcm", "rate": 16000}));
        assert_eq!(input["transcription"]["model"], json!(REALTIME_MODEL));
        assert_eq!(input["transcription"]["delay"], json!("low"));
    }

    #[test]
    fn realtime_keywords_in_transcription() {
        let ev = realtime_session_create("e1", &["豆包".into()], None);
        assert_eq!(ev["session"]["audio"]["input"]["transcription"]["keywords"], json!(["豆包"]));
        assert_eq!(ev["session"]["audio"]["input"]["transcription"]["model"], json!(REALTIME_MODEL));
    }
}
