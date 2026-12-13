//! Shared primitives for live streaming ASR sessions (16 kHz mono s16le PCM).

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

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

/// An open recognition session. Push audio while recording, then `finish`.
pub struct Session {
    pub(crate) audio: mpsc::UnboundedSender<Vec<u8>>,
    pub(crate) task: JoinHandle<Result<String, String>>,
}

/// Another handle for pushing audio. The session's audio ends only when every
/// pusher is dropped and `finish` is called.
pub struct Pusher(pub(crate) mpsc::UnboundedSender<Vec<u8>>);

impl Pusher {
    pub fn push(&self, pcm: &[u8]) {
        let _ = self.0.send(pcm.to_vec());
    }
}

impl Session {
    pub(crate) fn new(
        audio: mpsc::UnboundedSender<Vec<u8>>,
        task: JoinHandle<Result<String, String>>,
    ) -> Self {
        Self { audio, task }
    }

    pub fn push(&self, pcm: &[u8]) {
        let _ = self.audio.send(pcm.to_vec());
    }

    pub fn pusher(&self) -> Pusher {
        Pusher(self.audio.clone())
    }

    /// Ends the audio and waits for the final text.
    pub async fn finish(self) -> Result<String, String> {
        drop(self.audio);
        self.task
            .await
            .unwrap_or_else(|e| Err(format!("语音识别中断：{e}")))
    }

    /// Drops the session without waiting.
    pub fn abort(&self) {
        self.task.abort();
    }
}

/// Splits incoming PCM audio into fixed-size chunks.
pub(crate) struct Rechunk {
    buf: Vec<u8>,
    size: usize,
}

impl Rechunk {
    pub(crate) fn new(size: usize) -> Self {
        Self {
            buf: Vec::new(),
            size,
        }
    }

    pub(crate) fn push(&mut self, pcm: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend_from_slice(pcm);
        let mut out = Vec::new();
        while self.buf.len() >= self.size {
            out.push(self.buf.drain(..self.size).collect());
        }
        out
    }

    pub(crate) fn rest(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buf)
    }
}

impl Default for Rechunk {
    /// 100 ms of 16 kHz s16le mono PCM (3200 bytes).
    fn default() -> Self {
        Self::new(3200)
    }
}

/// 16 kHz mono s16le PCM out of a WAV file.
pub fn pcm_from_wav(bytes: &[u8]) -> &[u8] {
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = u32::from_le_bytes([
            bytes[at + 4],
            bytes[at + 5],
            bytes[at + 6],
            bytes[at + 7],
        ]) as usize;
        if &bytes[at..at + 4] == b"data" {
            return &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        }
        at += 8 + size + (size & 1);
    }
    &bytes[44.min(bytes.len())..]
}
