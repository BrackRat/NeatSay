//! Live check of the two Doubao endpoints NeatSay uses, fed from a 16 kHz mono WAV
//! at real-time pace, both at once (as a dictation would).
//!
//!   $env:DOUBAO_API_KEY = "<key>"
//!   cargo run --manifest-path src-tauri/Cargo.toml --example doubao_probe -- speech.wav
//!
//! Optional: DOUBAO_RESOURCE (offline resource id), DOUBAO_HOTWORDS (comma list),
//! DOUBAO_KEYWORDS_N (pad the realtime keywords to N entries, to probe its limit),
//! DOUBAO_FAST=1 (send without real-time pacing).

#[path = "../src/pipeline/doubao_proto.rs"]
mod doubao_proto;

use doubao_proto::*;
use futures_util::{SinkExt, StreamExt};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

const REALTIME_URL: &str = "wss://openspeech.bytedance.com/api/v3/speech-to-text/realtime";
const OFFLINE_URL: &str = "wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_nostream";

fn pcm_from_wav(bytes: &[u8]) -> Vec<u8> {
    // Find the "data" chunk rather than assuming a 44-byte header.
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
        if id == b"data" {
            return bytes[at + 8..(at + 8 + size).min(bytes.len())].to_vec();
        }
        at += 8 + size + (size & 1);
    }
    bytes[44.min(bytes.len())..].to_vec()
}

fn describe(e: &tokio_tungstenite::tungstenite::Error) -> String {
    if let tokio_tungstenite::tungstenite::Error::Http(r) = e {
        let body = r.body().as_ref().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        return format!("{} {:?} {}", r.status(), r.headers().get("X-Tt-Logid"), body);
    }
    e.to_string()
}

fn ms(t0: Instant) -> u128 {
    t0.elapsed().as_millis()
}

async fn run_realtime(key: String, pcm: Vec<u8>, keywords: Vec<String>, pace: bool, t0: Instant) {
    let mut req = REALTIME_URL.into_client_request().unwrap();
    req.headers_mut().insert("X-Api-Key", key.parse().unwrap());
    let (ws, resp) = match tokio_tungstenite::connect_async(req).await {
        Ok(x) => x,
        Err(e) => {
            println!("[realtime {:>5}] connect failed: {}", ms(t0), describe(&e));
            return;
        }
    };
    println!("[realtime {:>5}] connected ({})", ms(t0), resp.status());
    let (mut tx, mut rx) = ws.split();
    let create = realtime_session_create("c0", &keywords, None);
    tx.send(Message::Text(create.to_string().into())).await.unwrap();

    let reader = tokio::spawn(async move {
        let mut last_audio_sent = None::<Instant>;
        while let Some(msg) = rx.next().await {
            match msg {
                Ok(Message::Text(t)) => {
                    let ev = parse_realtime(&t);
                    match &ev {
                        RealtimeEvent::Other => {
                            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                            println!("[realtime {:>5}] {}", ms(t0), v["type"]);
                        }
                        _ => println!("[realtime {:>5}] {:?}", ms(t0), ev),
                    }
                    if matches!(ev, RealtimeEvent::Closed) {
                        break;
                    }
                }
                Ok(Message::Close(c)) => {
                    println!("[realtime {:>5}] close {:?}", ms(t0), c);
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    println!("[realtime {:>5}] error {e}", ms(t0));
                    break;
                }
            }
            let _ = &mut last_audio_sent;
        }
    });

    // The docs ask to wait for session.created; a short pause is enough for a probe.
    tokio::time::sleep(Duration::from_millis(300)).await;
    for (i, chunk) in pcm.chunks(3200).enumerate() {
        tx.send(Message::Text(realtime_append(&format!("a{i}"), chunk).to_string().into()))
            .await
            .unwrap();
        if pace {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    println!("[realtime {:>5}] -- audio done, session.close", ms(t0));
    tx.send(Message::Text(realtime_close("z").to_string().into())).await.unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(20), reader).await;
}

async fn run_offline(key: String, resource: String, pcm: Vec<u8>, hotwords: Vec<String>, pace: bool, t0: Instant) {
    let mut req = OFFLINE_URL.into_client_request().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let h = req.headers_mut();
    h.insert("X-Api-Key", key.parse().unwrap());
    h.insert("X-Api-Resource-Id", resource.parse().unwrap());
    h.insert("X-Api-Request-Id", id.parse().unwrap());
    h.insert("X-Api-Connect-Id", id.parse().unwrap());
    let (ws, resp) = match tokio_tungstenite::connect_async(req).await {
        Ok(x) => x,
        Err(e) => {
            println!("[offline  {:>5}] connect failed: {}", ms(t0), describe(&e));
            return;
        }
    };
    println!(
        "[offline  {:>5}] connected ({}) logid={:?}",
        ms(t0),
        resp.status(),
        resp.headers().get("X-Tt-Logid")
    );
    let (mut tx, mut rx) = ws.split();
    tx.send(Message::Binary(encode_full_request(&offline_request_json(&hotwords, None), 1).into()))
        .await
        .unwrap();

    let last_sent = std::sync::Arc::new(std::sync::Mutex::new(None::<Instant>));
    let last_sent_r = last_sent.clone();
    let reader = tokio::spawn(async move {
        while let Some(msg) = rx.next().await {
            match msg {
                Ok(Message::Binary(b)) => match decode_server(&b) {
                    Ok(ServerFrame::Result { seq, last, json }) => {
                        let after = last_sent_r.lock().unwrap().map(|t| t.elapsed().as_millis());
                        println!(
                            "[offline  {:>5}] seq={seq} last={last} text={:?} (ms after last packet: {:?})",
                            ms(t0),
                            offline_text(&json),
                            after
                        );
                        if last {
                            break;
                        }
                    }
                    Ok(ServerFrame::Error { code, message }) => {
                        println!("[offline  {:>5}] ERROR {code} {message}", ms(t0));
                        break;
                    }
                    Err(e) => println!("[offline  {:>5}] decode error {e}", ms(t0)),
                },
                Ok(Message::Close(c)) => {
                    println!("[offline  {:>5}] close {:?}", ms(t0), c);
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    println!("[offline  {:>5}] error {e}", ms(t0));
                    break;
                }
            }
        }
    });

    let chunks: Vec<&[u8]> = pcm.chunks(3200).collect();
    let n = chunks.len();
    for (i, chunk) in chunks.into_iter().enumerate() {
        let last = i + 1 == n;
        tx.send(Message::Binary(encode_audio(chunk, i as i32 + 2, last).into())).await.unwrap();
        if last {
            *last_sent.lock().unwrap() = Some(Instant::now());
            println!("[offline  {:>5}] -- last packet sent", ms(t0));
        } else if pace {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(20), reader).await;
}

#[tokio::main]
async fn main() {
    let key = std::env::var("DOUBAO_API_KEY").expect("set DOUBAO_API_KEY");
    let resource = std::env::var("DOUBAO_RESOURCE").unwrap_or_else(|_| "volc.seedasr.sauc.duration".into());
    let path = std::env::args().nth(1).expect("usage: doubao_probe <wav>");
    let pcm = pcm_from_wav(&std::fs::read(path).unwrap());
    let mut hotwords: Vec<String> = std::env::var("DOUBAO_HOTWORDS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut keywords = hotwords.clone();
    if let Ok(n) = std::env::var("DOUBAO_KEYWORDS_N") {
        let n: usize = n.parse().unwrap();
        while keywords.len() < n {
            keywords.push(format!("填充词{}", keywords.len()));
        }
    }
    hotwords.truncate(5000);
    let pace = std::env::var("DOUBAO_FAST").is_err();
    println!("audio: {} ms, keywords: {}, hotwords: {}", pcm.len() / 32, keywords.len(), hotwords.len());
    let t0 = Instant::now();
    tokio::join!(
        run_realtime(key.clone(), pcm.clone(), keywords, pace, t0),
        run_offline(key, resource, pcm, hotwords, pace, t0)
    );
}
