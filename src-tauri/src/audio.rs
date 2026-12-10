use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// Wait long enough for OS / security-software microphone permission prompts.
pub const MIC_INIT_TIMEOUT: Duration = Duration::from_secs(30);

pub struct RecordedAudio {
    pub wav_bytes: Vec<u8>,
    pub duration_ms: u64,
    /// False when the recording is silence or background noise. Speech models
    /// tend to invent sentences from silence, so such audio is never sent.
    pub has_speech: bool,
}

#[derive(Clone)]
pub struct AudioSnapshotHandle {
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
}

/// Reads the recording as it grows, as 16 kHz mono s16le bytes. Produces the
/// same samples `resample_to_16khz_mono` gives for the whole recording.
pub struct AudioFeed {
    handle: AudioSnapshotHandle,
    produced: usize,
}

impl AudioFeed {
    pub fn take_new_pcm(&mut self) -> Vec<u8> {
        let Ok(guard) = self.handle.samples.lock() else {
            return Vec::new();
        };
        let rate = self.handle.sample_rate;
        if rate == 0 {
            return Vec::new();
        }
        let ratio = rate as f64 / TARGET_SAMPLE_RATE as f64;
        let mut out = Vec::new();
        loop {
            let src_pos = self.produced as f64 * ratio;
            let idx = src_pos.floor() as usize;
            let sample = if rate == TARGET_SAMPLE_RATE {
                match guard.get(idx) {
                    Some(&s) => s,
                    None => break,
                }
            } else {
                // Needs the next sample to interpolate; wait for it.
                let (Some(&s0), Some(&s1)) = (guard.get(idx), guard.get(idx + 1)) else {
                    break;
                };
                s0 + (s1 - s0) * (src_pos - idx as f64) as f32
            };
            let v = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            out.extend_from_slice(&v.to_le_bytes());
            self.produced += 1;
        }
        out
    }
}

#[allow(dead_code)]
impl AudioSnapshotHandle {
    pub fn feed(&self) -> AudioFeed {
        AudioFeed { handle: self.clone(), produced: 0 }
    }

    pub fn sample_count(&self) -> usize {
        self.samples.lock().map(|g| g.len()).unwrap_or(0)
    }

    pub fn snapshot_wav(&self, max_tail_secs: Option<usize>) -> Option<(Vec<u8>, usize)> {
        let (cloned, total_len) = {
            let guard = self.samples.lock().ok()?;
            let total = guard.len();
            if total == 0 || self.sample_rate == 0 {
                return None;
            }
            let slice = match max_tail_secs {
                Some(secs) => {
                    let cap = secs.saturating_mul(self.sample_rate as usize);
                    if total > cap && cap > 0 {
                        &guard[total - cap..]
                    } else {
                        &guard[..]
                    }
                }
                None => &guard[..],
            };
            (slice.to_vec(), total)
        };
        let resampled = resample_to_16khz_mono(&cloned, self.sample_rate);
        if resampled.is_empty() {
            return None;
        }
        Some((encode_wav_16khz_mono(&resampled), total_len))
    }
}

pub struct AudioRecorder {
    stop_flag: Arc<AtomicBool>,
    result_rx: mpsc::Receiver<Result<RecordedAudio, String>>,
    snapshot: AudioSnapshotHandle,
    join_handle: Option<JoinHandle<()>>,
}

pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    let mut names: Vec<String> = devices.filter_map(|d| d.name().ok()).collect();
    names.sort();
    names.dedup();
    names
}

impl AudioRecorder {
    pub fn snapshot_handle(&self) -> AudioSnapshotHandle {
        self.snapshot.clone()
    }

    pub fn start<F>(
        device_name: Option<String>,
        abort: Arc<AtomicBool>,
        mut on_level: F,
    ) -> Result<Self, String>
    where
        F: FnMut(f32, u64) + Send + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = stop_flag.clone();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<AudioSnapshotHandle, String>>();
        let (result_tx, result_rx) = mpsc::channel::<Result<RecordedAudio, String>>();

        let join_handle = std::thread::spawn(move || {
            let host = cpal::default_host();
            let device = if let Some(ref target_name) = device_name {
                host.input_devices()
                    .ok()
                    .and_then(|mut devs| {
                        devs.find(|d| d.name().map(|n| &n == target_name).unwrap_or(false))
                    })
                    .or_else(|| host.default_input_device())
            } else {
                host.default_input_device()
            };

            let Some(device) = device else {
                let _ = ready_tx.send(Err("未检测到可用的麦克风设备".to_string()));
                return;
            };

            let supported = match device.default_input_config() {
                Ok(cfg) => cfg,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("读取麦克风配置失败: {e}")));
                    return;
                }
            };

            let sample_rate = supported.sample_rate().0;
            let channels = supported.channels() as usize;
            let sample_format = supported.sample_format();
            let stream_config: StreamConfig = supported.into();

            let samples: Arc<Mutex<Vec<f32>>> =
                Arc::new(Mutex::new(Vec::with_capacity(sample_rate as usize * 15)));
            let samples_writer = samples.clone();
            let latest_rms = Arc::new(Mutex::new(0.0_f32));
            let latest_rms_writer = latest_rms.clone();

            let err_fn = |err| {
                eprintln!("Audio stream error: {err}");
            };

            if stop_clone.load(Ordering::Relaxed) {
                return;
            }

            let stream_res = match sample_format {
                SampleFormat::F32 => device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _| {
                        push_mono_samples(
                            data.iter().copied(),
                            channels,
                            &samples_writer,
                            &latest_rms_writer,
                        );
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _| {
                        push_mono_samples(
                            data.iter().map(|&s| s as f32 / i16::MAX as f32),
                            channels,
                            &samples_writer,
                            &latest_rms_writer,
                        );
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _| {
                        push_mono_samples(
                            data.iter().map(|&s| {
                                (s as f32 - u16::MAX as f32 / 2.0) / (u16::MAX as f32 / 2.0)
                            }),
                            channels,
                            &samples_writer,
                            &latest_rms_writer,
                        );
                    },
                    err_fn,
                    None,
                ),
                other => {
                    let _ = ready_tx.send(Err(format!("不支持的音频采样格式: {other:?}")));
                    return;
                }
            };

            let stream = match stream_res {
                Ok(s) => s,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("无法开启麦克风采集: {e}")));
                    return;
                }
            };

            if let Err(e) = stream.play() {
                let _ = ready_tx.send(Err(format!("启动音频流失败: {e}")));
                return;
            }

            if stop_clone.load(Ordering::Relaxed) {
                return;
            }

            let snapshot_handle = AudioSnapshotHandle {
                samples: samples.clone(),
                sample_rate,
            };
            let _ = ready_tx.send(Ok(snapshot_handle));
            let started = Instant::now();

            while !stop_clone.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(35));
                let level = *latest_rms.lock().unwrap_or_else(|e| e.into_inner());
                on_level(level, started.elapsed().as_millis() as u64);
            }

            drop(stream);
            let duration_ms = started.elapsed().as_millis() as u64;
            let raw = std::mem::take(&mut *samples.lock().unwrap_or_else(|e| e.into_inner()));
            let resampled = resample_to_16khz_mono(&raw, sample_rate);
            let has_speech = contains_speech(&resampled);
            let wav_bytes = encode_wav_16khz_mono(&resampled);
            let _ = result_tx.send(Ok(RecordedAudio {
                wav_bytes,
                duration_ms,
                has_speech,
            }));
        });

        let wait_start = Instant::now();
        loop {
            if abort.load(Ordering::Relaxed) {
                stop_flag.store(true, Ordering::Relaxed);
                return Err("录音已取消".to_string());
            }
            match ready_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(snapshot)) => {
                    if abort.load(Ordering::Relaxed) {
                        stop_flag.store(true, Ordering::Relaxed);
                        return Err("录音已取消".to_string());
                    }
                    return Ok(Self {
                        stop_flag,
                        result_rx,
                        snapshot,
                        join_handle: Some(join_handle),
                    });
                }
                Ok(Err(err)) => {
                    let _ = join_handle.join();
                    return Err(err);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = join_handle.join();
                    return Err("初始化麦克风失败".to_string());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if wait_start.elapsed() >= MIC_INIT_TIMEOUT {
                        // Do not join here: the OS/antivirus permission prompt may still be
                        // blocking inside the audio backend; let the thread exit when unblocked.
                        stop_flag.store(true, Ordering::Relaxed);
                        return Err("初始化麦克风超时，请检查系统或安全软件的麦克风权限".to_string());
                    }
                }
            }
        }
    }

    pub fn stop(mut self) -> Result<RecordedAudio, String> {
        self.stop_flag.store(true, Ordering::Relaxed);
        let res = self
            .result_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "结束录音超时".to_string())?;
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
        res
    }
}

impl Drop for AudioRecorder {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

fn push_mono_samples<I>(
    iter: I,
    channels: usize,
    samples: &Arc<Mutex<Vec<f32>>>,
    latest_rms: &Arc<Mutex<f32>>,
) where
    I: Iterator<Item = f32>,
{
    let ch = channels.max(1);
    let mut sum_sq = 0.0_f32;
    let mut count = 0usize;
    let mut mono_buf = Vec::new();

    if ch == 1 {
        for s in iter {
            mono_buf.push(s);
            sum_sq += s * s;
            count += 1;
        }
    } else {
        let mut acc = 0.0_f32;
        let mut idx = 0usize;
        for s in iter {
            acc += s;
            idx += 1;
            if idx == ch {
                let m = acc / ch as f32;
                mono_buf.push(m);
                sum_sq += m * m;
                count += 1;
                acc = 0.0;
                idx = 0;
            }
        }
    }

    if count > 0 {
        let rms = (sum_sq / count as f32).sqrt();
        // Map typical speech RMS (0.0015..0.10) smoothly into 0..1 so quiet speech also animates.
        let normalized = ((rms - 0.0015) / 0.10).clamp(0.0, 1.0);
        if let Ok(mut guard) = latest_rms.lock() {
            *guard = *guard * 0.35 + normalized * 0.65;
        }
        if let Ok(mut buf) = samples.lock() {
            buf.extend_from_slice(&mono_buf);
        }
    }
}

/// Voice-activity check on 16 kHz mono audio: filters out DC offset and sub-100 Hz
/// rumble, ignores startup silence/fade-in when estimating the noise floor, and
/// requires a sustained voiced run above both the adaptive floor and an absolute
/// speech peak so clicks, hum, and ambient noise don't trigger ASR hallucinations.
pub fn contains_speech(pcm: &[i16]) -> bool {
    const FRAME: usize = 320; // 20 ms at 16 kHz
    const MIN_VOICED_FRAMES: usize = 5; // 100 ms total voiced audio
    const MIN_RUN_FRAMES: usize = 4; // 80 ms contiguous voiced run
    const ABS_FLOOR: f32 = 0.003; // ~ -50.5 dBFS after high-pass
    const MIN_PEAK_RMS: f32 = 0.0038; // ~ -48.4 dBFS syllable peak
    const NOISE_MULT: f32 = 1.7;
    const HP_ALPHA: f32 = 0.962; // ~100 Hz 1st-order high-pass at 16 kHz

    if pcm.len() < FRAME * MIN_VOICED_FRAMES {
        return false;
    }

    let mut prev_x = pcm[0] as f32 / 32768.0;
    let mut prev_y = 0.0_f32;
    let mut frames: Vec<f32> = Vec::with_capacity(pcm.len() / FRAME);

    for chunk in pcm.chunks_exact(FRAME) {
        let mut sum = 0.0_f32;
        for &s in chunk {
            let x = s as f32 / 32768.0;
            let y = HP_ALPHA * (prev_y + x - prev_x);
            prev_x = x;
            prev_y = y;
            sum += y * y;
        }
        frames.push((sum / FRAME as f32).sqrt());
    }

    let mut active: Vec<f32> = frames.iter().copied().filter(|&r| r > 1e-4).collect();
    if active.len() < MIN_VOICED_FRAMES {
        return false;
    }
    active.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let noise_floor = active[(active.len() * 10) / 100]; // 10th percentile of non-silent frames
    let voiced_threshold = (noise_floor * NOISE_MULT).max(ABS_FLOOR);

    let mut voiced_count = 0usize;
    let mut cur_run = 0usize;
    let mut max_run = 0usize;
    let mut peak_rms = 0.0_f32;

    for rms in frames {
        if rms > voiced_threshold {
            voiced_count += 1;
            cur_run += 1;
            max_run = max_run.max(cur_run);
            peak_rms = peak_rms.max(rms);
        } else {
            cur_run = 0;
        }
    }

    voiced_count >= MIN_VOICED_FRAMES && max_run >= MIN_RUN_FRAMES && peak_rms >= MIN_PEAK_RMS
}

pub fn resample_to_16khz_mono(samples: &[f32], src_rate: u32) -> Vec<i16> {
    if samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == TARGET_SAMPLE_RATE {
        return samples
            .iter()
            .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
            .collect();
    }

    let ratio = src_rate as f64 / TARGET_SAMPLE_RATE as f64;
    let out_len = ((samples.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = samples[idx];
        let s1 = samples.get(idx + 1).copied().unwrap_or(s0);
        let interp = s0 + (s1 - s0) * frac;
        out.push((interp.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
    }
    out
}

pub fn encode_wav_16khz_mono(pcm: &[i16]) -> Vec<u8> {
    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);

    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes()); // PCM fmt chunk size
    wav.extend_from_slice(&1_u16.to_le_bytes()); // AudioFormat = 1 (PCM)
    wav.extend_from_slice(&1_u16.to_le_bytes()); // NumChannels = 1
    wav.extend_from_slice(&TARGET_SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(TARGET_SAMPLE_RATE * 2).to_le_bytes()); // ByteRate
    wav.extend_from_slice(&2_u16.to_le_bytes()); // BlockAlign
    wav.extend_from_slice(&16_u16.to_le_bytes()); // BitsPerSample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    for &sample in pcm {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, amp: f32) -> Vec<i16> {
        (0..(16_000.0 * secs) as usize)
            .map(|i| ((i as f32 * 0.07).sin() * amp * 32767.0) as i16)
            .collect()
    }

    #[test]
    fn silence_and_noise_are_not_speech() {
        assert!(!contains_speech(&vec![0; 32_000]));
        assert!(!contains_speech(&vec![500; 32_000])); // DC bias
        assert!(!contains_speech(&tone(2.0, 0.002))); // faint hum
        assert!(!contains_speech(&tone(2.0, 0.012))); // steady low room hiss

        // Startup driver silence followed by steady ambient noise must still be rejected
        let mut startup_fade = vec![0i16; 8_000];
        startup_fade.extend(tone(1.5, 0.012));
        assert!(!contains_speech(&startup_fade));

        // 50 Hz mains hum / desk rumble
        let hum_50hz: Vec<i16> = (0..32_000)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                ((t * 2.0 * std::f32::consts::PI * 50.0).sin() * 0.025 * 32767.0) as i16
            })
            .collect();
        assert!(!contains_speech(&hum_50hz));

        // Two separated 80ms key clicks (total 160ms, not contiguous)
        let mut clicks = vec![0i16; 32_000];
        for s in clicks[320..1_600].iter_mut() {
            *s = 12_000;
        }
        for s in clicks[28_000..29_280].iter_mut() {
            *s = 12_000;
        }
        assert!(!contains_speech(&clicks));

        let mut click = vec![0i16; 32_000];
        for s in click.iter_mut().take(1_600) {
            *s = 20_000;
        } // 100 ms click
        assert!(!contains_speech(&click));

        // Steady broadband room hiss (~0.010 amp) must still be rejected
        let mut seed: u32 = 0x1234_5678;
        let hiss: Vec<i16> = (0..32_000)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let unit = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                (unit * 0.010 * 32767.0) as i16
            })
            .collect();
        assert!(!contains_speech(&hiss));
    }

    #[test]
    fn quiet_speech_is_detected() {
        // Soft speech (amp = 0.007) in a quiet room (amp = 0.001)
        let mut soft = tone(0.4, 0.001);
        soft.extend(tone(0.35, 0.007));
        soft.extend(tone(0.4, 0.001));
        assert!(contains_speech(&soft));

        // Short quiet utterance (amp = 0.010, 0.16s) over modest room noise (amp = 0.004)
        let mut short_quiet = tone(0.5, 0.004);
        short_quiet.extend(tone(0.16, 0.010));
        short_quiet.extend(tone(0.5, 0.004));
        assert!(contains_speech(&short_quiet));

        // Continuous soft speech with brief inter-syllable dips
        let mut whispered = tone(0.3, 0.001);
        whispered.extend(tone(0.2, 0.0065));
        whispered.extend(tone(0.08, 0.0015));
        whispered.extend(tone(0.25, 0.007));
        whispered.extend(tone(0.3, 0.001));
        assert!(contains_speech(&whispered));
    }

    #[test]
    fn loud_segment_is_speech() {
        let mut pcm = tone(0.5, 0.002);
        pcm.extend(tone(0.6, 0.1));
        pcm.extend(tone(0.5, 0.002));
        assert!(contains_speech(&pcm));
    }

    #[test]
    fn wav_header_and_resampler_are_valid() {
        // 1 second at 48kHz -> 16000 samples at 16kHz
        let src: Vec<f32> = (0..48_000)
            .map(|i| ((i as f32) * 0.05).sin() * 0.5)
            .collect();
        let resampled = resample_to_16khz_mono(&src, 48_000);
        assert_eq!(resampled.len(), 16_000);

        let wav = encode_wav_16khz_mono(&resampled);
        assert_eq!(wav.len(), 44 + 16_000 * 2);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 32_000);
    }

    #[test]
    fn snapshot_handle_caps_tail_seconds_and_encodes_wav() {
        let samples = Arc::new(Mutex::new(vec![0.1_f32; 48_000 * 6]));
        let handle = AudioSnapshotHandle {
            samples,
            sample_rate: 48_000,
        };
        assert_eq!(handle.sample_count(), 48_000 * 6);
        let (wav, total) = handle.snapshot_wav(Some(2)).expect("snapshot wav");
        assert_eq!(total, 48_000 * 6);
        // 2 seconds at 16kHz * 2 bytes + 44 header
        assert_eq!(wav.len(), 44 + 16_000 * 2 * 2);
    }

    #[test]
    fn feed_matches_whole_file_resampling_across_polls() {
        for rate in [16_000u32, 44_100, 48_000] {
            let all: Vec<f32> = (0..rate as usize).map(|i| ((i as f32) * 0.013).sin() * 0.5).collect();
            let samples = Arc::new(Mutex::new(Vec::new()));
            let handle = AudioSnapshotHandle { samples: samples.clone(), sample_rate: rate };
            let mut feed = handle.feed();
            let mut got = Vec::new();
            for piece in all.chunks(997) {
                samples.lock().unwrap().extend_from_slice(piece);
                got.extend(feed.take_new_pcm());
            }
            let whole: Vec<u8> = resample_to_16khz_mono(&all, rate)
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect();
            // The feed may hold back the very last sample (it waits for a neighbour).
            assert!(whole.len() - got.len() <= 2, "rate {rate}");
            assert_eq!(&whole[..got.len()], &got[..], "rate {rate}");
        }
    }
}
