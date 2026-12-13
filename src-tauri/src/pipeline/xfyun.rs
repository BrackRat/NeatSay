//! iFlytek (科大讯飞) RTASR streaming WebSocket (`wss://rtasr.xfyun.cn/v1/ws`).
//!
//! Credentials are stored in `ProviderCredential.api_key` as `APPID:APIKey`.

use super::stream::{LiveUpdate, Rechunk, Session};
use crate::models::ProviderCredential;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const DEFAULT_WS_URL: &str = "wss://rtasr.xfyun.cn/v1/ws";
/// 40 ms of 16 kHz mono s16le PCM (recommended by iFlytek RTASR).
const FRAME_BYTES: usize = 1280;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(12);

pub fn parse_credentials(raw: &str) -> Result<(&str, &str), String> {
    let trimmed = raw.trim();
    let Some((appid, api_key)) = trimmed.split_once(':') else {
        return Err("科大讯飞凭证格式应为 APPID:APIKey".to_string());
    };
    let (appid, api_key) = (appid.trim(), api_key.trim());
    if appid.is_empty() || api_key.is_empty() {
        return Err("科大讯飞凭证格式应为 APPID:APIKey".to_string());
    }
    Ok((appid, api_key))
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

pub(crate) fn compute_signa(appid: &str, ts: &str, api_key: &str) -> String {
    let base = format!("{appid}{ts}");
    let md5_hex = md5_hex(base.as_bytes());
    let mac = hmac_sha1(api_key.as_bytes(), md5_hex.as_bytes());
    BASE64.encode(mac)
}

pub(crate) fn build_ws_url(
    custom_base: Option<&str>,
    appid: &str,
    api_key: &str,
    ts: &str,
) -> String {
    let base = custom_base
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_WS_URL)
        .trim_end_matches('/');
    let signa = compute_signa(appid, ts, api_key);
    format!(
        "{base}?appid={}&ts={}&signa={}",
        percent_encode(appid),
        percent_encode(ts),
        percent_encode(&signa)
    )
}

#[derive(Debug, PartialEq)]
pub(crate) enum RtasrEvent {
    Started,
    Result {
        text: String,
        is_final: bool,
        end_ms: Option<u64>,
    },
    Error {
        code: String,
        desc: String,
    },
    Other,
}

pub(crate) fn parse_event(raw: &str) -> RtasrEvent {
    let Ok(ev) = serde_json::from_str::<Value>(raw) else {
        return RtasrEvent::Other;
    };
    let action = ev.get("action").and_then(|v| v.as_str()).unwrap_or_default();
    match action {
        "started" => RtasrEvent::Started,
        "error" => RtasrEvent::Error {
            code: ev
                .get("code")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            desc: ev
                .get("desc")
                .and_then(|v| v.as_str())
                .unwrap_or("未知错误")
                .to_string(),
        },
        "result" => {
            let Some(data_str) = ev.get("data").and_then(|v| v.as_str()) else {
                return RtasrEvent::Other;
            };
            let Ok(data) = serde_json::from_str::<Value>(data_str) else {
                return RtasrEvent::Other;
            };
            let Some(st) = data.pointer("/cn/st") else {
                return RtasrEvent::Other;
            };
            // `type == "0"` is final sentence; `"1"` is interim.
            let is_final = st.get("type").and_then(|v| v.as_str()) == Some("0");
            let end_ms = st
                .get("ed")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&v| v > 0);
            let mut text = String::new();
            if let Some(rts) = st.get("rt").and_then(|v| v.as_array()) {
                for rt in rts {
                    if let Some(wss) = rt.get("ws").and_then(|v| v.as_array()) {
                        for ws in wss {
                            if let Some(cws) = ws.get("cw").and_then(|v| v.as_array()) {
                                if let Some(w) = cws.first().and_then(|c| c.get("w")).and_then(|v| v.as_str()) {
                                    text.push_str(w);
                                }
                            }
                        }
                    }
                }
            }
            RtasrEvent::Result {
                text,
                is_final,
                end_ms,
            }
        }
        _ => RtasrEvent::Other,
    }
}

pub fn start_stream<F>(cred: &ProviderCredential, on_update: F) -> Session
where
    F: Fn(LiveUpdate) + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let raw_key = cred.api_key.clone();
    let custom_base = cred.custom_base_url.clone();

    let task = tokio::spawn(async move {
        let (appid, api_key) = parse_credentials(&raw_key)?;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string();
        let url = build_ws_url(custom_base.as_deref(), appid, api_key, &ts);

        let (ws, _) = tokio_tungstenite::connect_async(&url)
            .await
            .map_err(|e| format!("科大讯飞连接失败：{e}"))?;
        let (mut sink, mut stream) = ws.split();

        let mut settled = String::new();
        let mut interim = String::new();
        let mut audio_open = true;
        let mut chunks = Rechunk::new(FRAME_BYTES);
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
                    let full = format!("{settled}{interim}");
                    return if !full.trim().is_empty() {
                        Ok(full)
                    } else {
                        Err("科大讯飞识别超时".to_string())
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
                                .send(Message::Text(r#"{"end": true}"#.into()))
                                .await;
                            closing_deadline = Some(tokio::time::Instant::now() + CLOSE_TIMEOUT);
                        }
                    }
                }
                msg = stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(t))) => {
                            match parse_event(&t) {
                                RtasrEvent::Result { text, is_final, end_ms } => {
                                    if is_final {
                                        settled.push_str(&text);
                                        interim.clear();
                                    } else {
                                        interim = text;
                                    }
                                    let full = format!("{settled}{interim}");
                                    if !full.is_empty() {
                                        on_update(LiveUpdate {
                                            text: full,
                                            definite: settled.chars().count(),
                                            audio_end_ms: end_ms,
                                        });
                                    }
                                }
                                RtasrEvent::Error { code, desc } => {
                                    let _ = sink.close().await;
                                    return Err(format!("科大讯飞识别失败（{code}）：{desc}"));
                                }
                                RtasrEvent::Started | RtasrEvent::Other => {}
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            let full = format!("{settled}{interim}");
                            return if !full.trim().is_empty() || !audio_open {
                                Ok(full)
                            } else {
                                Err("科大讯飞连接已关闭".to_string())
                            };
                        }
                        Some(Err(e)) => return Err(format!("科大讯飞流式错误：{e}")),
                        _ => {}
                    }
                }
            }
        }
    });

    Session::new(tx, task)
}

pub async fn recognize_pcm(cred: &ProviderCredential, pcm: &[u8]) -> Result<String, String> {
    let session = start_stream(cred, |_| {});
    session.push(pcm);
    session.finish().await
}

pub async fn test_connection(cred: &ProviderCredential) -> Result<(), String> {
    let (appid, api_key) = parse_credentials(&cred.api_key)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string();
    let url = build_ws_url(cred.custom_base_url.as_deref(), appid, api_key, &ts);
    let (ws, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|e| format!("科大讯飞连接失败：{e}"))?;
    let (mut sink, mut stream) = ws.split();
    let wait = async {
        while let Some(Ok(msg)) = stream.next().await {
            if let Message::Text(t) = msg {
                match parse_event(&t) {
                    RtasrEvent::Started => return Ok(()),
                    RtasrEvent::Error { code, desc } => {
                        return Err(format!("科大讯飞鉴权失败（{code}）：{desc}"));
                    }
                    _ => {}
                }
            }
        }
        Err("科大讯飞连接已关闭".to_string())
    };
    let result = tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .map_err(|_| "科大讯飞连接超时".to_string())?;
    let _ = sink.send(Message::Text(r#"{"end": true}"#.into())).await;
    let _ = sink.close().await;
    result
}

// ---------- Minimal RFC 1321 MD5 + RFC 3174 SHA-1 + RFC 2104 HMAC-SHA1 ----------
// Avoids adding three legacy crypto crates just for iFlytek's query-string signature.

fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in chunk.chunks_exact(4).enumerate() {
            m[i] = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut h = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, b) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a827999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdcu32),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..20].copy_from_slice(&sha1(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    for b in k {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let inner_hash = sha1(&inner);

    let mut outer = Vec::with_capacity(64 + 20);
    for b in k {
        outer.push(b ^ 0x5c);
    }
    outer.extend_from_slice(&inner_hash);
    sha1(&outer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypto_matches_rfc_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        let hmac = hmac_sha1(b"key", b"The quick brown fox jumps over the lazy dog");
        let hex: String = hmac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "de7c9b85b8b78aa6bc8a7a36f70a90701c9db4d9");
    }

    #[test]
    fn parses_credentials_and_rtasr_result() {
        assert_eq!(parse_credentials("123456:secret").unwrap(), ("123456", "secret"));
        assert!(parse_credentials("no_colon").is_err());

        let raw = r#"{"action":"result","code":"0","data":"{\"cn\":{\"st\":{\"ed\":\"1520\",\"type\":\"0\",\"rt\":[{\"ws\":[{\"cw\":[{\"w\":\"你好\"}]},{\"cw\":[{\"w\":\"世界\"}]}]}]}}}"}"#;
        assert_eq!(
            parse_event(raw),
            RtasrEvent::Result {
                text: "你好世界".into(),
                is_final: true,
                end_ms: Some(1520),
            }
        );
    }
}
