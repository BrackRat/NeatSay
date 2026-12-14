//! Recognition that runs while the user speaks (Doubao, DashScope realtime,
//! Deepgram, iFlytek RTASR): feeds the growing recording to the streaming
//! session, pushes live text to the capsule, and hands the final text to the
//! pipeline when the recording stops.

use crate::audio::AudioSnapshotHandle;
use crate::models::{AppConfig, ProviderId};
use crate::pipeline::stream::{LiveUpdate, Session};
use crate::pipeline::{
    custom_ws, dashscope_ws, deepgram, doubao, resolve_asr_model, xfyun, LiveAsr,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::task::JoinHandle;

pub const LIVE_EVENT: &str = "overlay-live";
const FEED_EVERY: Duration = Duration::from_millis(80);

pub(crate) struct LiveDictation {
    stream: Session,
    offline: Option<Session>,
    stop: Arc<AtomicBool>,
    feeder: JoinHandle<()>,
}

/// Whether this configuration recognises while recording.
pub(crate) fn wants_live(config: &AppConfig) -> bool {
    let provider = config.effective_asr_provider();
    let key = config.credential_for(provider).api_key;
    if key.trim().is_empty() {
        return false;
    }
    match provider {
        ProviderId::Doubao | ProviderId::Deepgram => true,
        ProviderId::Xfyun => xfyun::parse_credentials(&key).is_ok(),
        ProviderId::Dashscope => resolve_asr_model(config, ProviderId::Dashscope)
            .map(|m| dashscope_ws::is_realtime_model(&m))
            .unwrap_or(false),
        ProviderId::Custom => {
            let cred = config.credential_for(ProviderId::Custom);
            resolve_asr_model(config, ProviderId::Custom)
                .map(|m| !custom_ws::is_unsupported(cred.custom_base_url.as_deref(), &m))
                .unwrap_or(false)
        }
        _ => false,
    }
}

#[derive(serde::Serialize, Clone)]
struct LivePayload {
    text: String,
    definite: usize,
    audio_end_ms: Option<u64>,
    /// Recording time when this text arrived.
    at_ms: u64,
    rec_gen: u64,
}

pub(crate) fn start(
    app: &AppHandle,
    config: &AppConfig,
    dictionary: &[String],
    audio: AudioSnapshotHandle,
    rec_gen: u64,
) -> LiveDictation {
    let provider = config.effective_asr_provider();
    let cred = config.credential_for(provider);
    let started = Instant::now();
    let app_for_updates = app.clone();
    let emit_update = move |u: LiveUpdate| {
        let _ = app_for_updates.emit_to(
            "overlay",
            LIVE_EVENT,
            LivePayload {
                text: u.text,
                definite: u.definite,
                audio_end_ms: u.audio_end_ms,
                at_ms: started.elapsed().as_millis() as u64,
                rec_gen,
            },
        );
    };

    let (stream, offline) = match provider {
        ProviderId::Doubao => {
            let s = doubao::start_stream(doubao::REALTIME_URL, &cred, dictionary, emit_update);
            let o = cred
                .asr_offline_final
                .then(|| doubao::start_offline(doubao::OFFLINE_URL, &cred, dictionary));
            (s, o)
        }
        ProviderId::Dashscope => {
            let model = resolve_asr_model(config, ProviderId::Dashscope)
                .unwrap_or_else(|_| "qwen3-asr-flash-realtime".to_string());
            (
                dashscope_ws::start_stream(&cred, &model, dictionary, emit_update),
                None,
            )
        }
        ProviderId::Deepgram => (deepgram::start_stream(&cred, dictionary, emit_update), None),
        ProviderId::Xfyun => (xfyun::start_stream(&cred, emit_update), None),
        ProviderId::Custom => {
            let model = resolve_asr_model(config, ProviderId::Custom).unwrap_or_default();
            (custom_ws::start_stream(&cred, &model, emit_update), None)
        }
        _ => unreachable!("wants_live() gated non-streaming provider"),
    };

    // The feeder holds the only extra senders; when it ends, the sessions see the end of audio.
    let mut pushers = vec![stream.pusher()];
    pushers.extend(offline.as_ref().map(Session::pusher));
    let stop = Arc::new(AtomicBool::new(false));
    let stop_feeder = stop.clone();
    let mut feed = audio.feed();
    let feeder = tokio::spawn(async move {
        loop {
            let last = stop_feeder.load(Ordering::SeqCst);
            let pcm = feed.take_new_pcm();
            if !pcm.is_empty() {
                for p in &pushers {
                    p.push(&pcm);
                }
            }
            if last {
                return;
            }
            tokio::time::sleep(FEED_EVERY).await;
        }
    });
    LiveDictation { stream, offline, stop, feeder }
}

impl LiveDictation {
    /// Sends the last of the audio. Call before the recorder stops (it takes the samples).
    pub(crate) async fn stop_feeding(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if tokio::time::timeout(Duration::from_secs(1), &mut self.feeder).await.is_err() {
            // Dropping its pushers is what ends the audio; don't wait any longer.
            self.feeder.abort();
        }
    }

    /// The final text: the offline result when it runs (stream as fallback), else the stream's.
    pub(crate) fn into_final(self) -> LiveAsr {
        let LiveDictation { stream, offline, .. } = self;
        Box::pin(async move {
            match offline {
                Some(offline) => {
                    let (s, o) = tokio::join!(stream.finish(), offline.finish());
                    match o {
                        Ok(t) if !t.trim().is_empty() => Ok(t),
                        Ok(_) | Err(_) => s,
                    }
                }
                None => stream.finish().await,
            }
        })
    }

    pub(crate) fn abort(mut self) {
        self.abort_mut();
    }

    fn abort_mut(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.feeder.abort();
        self.stream.abort();
        if let Some(o) = &self.offline {
            o.abort();
        }
    }
}

/// Aborts the live sessions when dropped, unless taken for the final text.
pub(crate) struct LiveGuard(pub(crate) Option<LiveDictation>);

impl Drop for LiveGuard {
    fn drop(&mut self) {
        if let Some(live) = self.0.as_mut() {
            live.abort_mut();
        }
    }
}
