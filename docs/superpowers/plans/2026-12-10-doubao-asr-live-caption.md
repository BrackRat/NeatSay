# 豆包语音识别、按模型传词典、胶囊实时文字 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add Doubao (Volcengine) ASR as a provider with live streaming text in the capsule and an offline final result by default. Pass the dictionary to each ASR model in that model's own way. Warn on the dictionary page when the hotwords don't fit.

**Architecture:** Rust owns both Doubao WebSockets. These are a streaming one for display and an offline one for the final text; in "仅用流式" mode the stream alone is used. Audio is fed to them every 100 ms from the recorder's sample buffer. Streaming results reach the overlay through a new `overlay-live` event. There a port of prototype v5 gathers waveform dots into glyphs on one continuous line, and each glyph fades into a caption bar as it leaves the capsule. Per-model hotword selection is one pure function. The capsule and the settings/dictionary UI read its result.

**Tech Stack:** Tauri 2, Rust (tokio, reqwest, new: `tokio-tungstenite` with `rustls-tls-native-roots`, `futures-util`, `flate2`), React 19 + TypeScript, Tailwind 4.

**Spec:** `docs/superpowers/specs/2026-12-10-doubao-asr-live-caption-design.md` (read it with this plan; section numbers below refer to it). Motion reference: `.superpowers/brainstorm/1537-1796875035/content/capsule-glyph-v5.html` + `capsule-motion.js` (git-ignored; copy them into `design/live-caption-prototype/` in Task 8 so they survive).

## Global Constraints

- Every new UI string is Chinese, one short line, no helper/subtitle text, no icons on notices (CLAUDE.md, spec §7).
- Never set a custom `cursor:` style.
- `src/lib/types.ts` ↔ `src-tauri/src/models.rs` stay in sync (snake_case); `src/lib/tauri/mock.ts` gets every new `bridge.ts` export.
- `src/lib/capsuleMotion.ts` and `design/capsule-motion.js` change together.
- No `cfg(windows)` outside `platform/`; `macos.rs` stubs return `Err(UNSUPPORTED)`/no-op.
- Do not edit version numbers.
- Doubao is ASR-only; it never appears as a polish provider.
- Default `asr_stream_only = false`; default Doubao resource `volc.bigasr.sauc.duration`.
- Constants from the prototype: glyph font `400 14px "NS Latin","NS Sans"`, sub-grid 1.1 px, 15 rows, glyph dot 0.9 px, line base speed one column (2.2 px) per 42 ms, speed-up from 60 % of wave width to max 3× (τ 220 ms), min formation 420 ms, left fade 12 % of wave width, portal at half the fade, latency fallback 420 ms, caption max width 392 px, line height 22 px, 2 lines.

## Review Focus

1. **Doubao never answers / socket hangs mid-dictation** → user still gets text via the WAV fallback within the 15 s budget. Test: Task 6 `finish_falls_back_when_offline_times_out`.
2. **Hotkey pressed again (or cancel) while live sessions are open** → old sockets closed, old `overlay-live` events ignored by `session` id. Tests: Task 6 `new_recording_closes_previous_live_session`; Task 9 `stale_session_events_are_ignored`.
3. **Revision changes a glyph's width (Latin ↔ CJK, or text shrinks)** → no overlap and no orphan dots. Test: Task 9 `revision_keeps_following_glyphs_non_overlapping` and `shrinking_text_removes_glyphs`.
4. **Dictionary empty, or a single word longer than the 100-token budget** → nothing breaks; the word is skipped and counted as overflow. Test: Task 2 `oversized_single_word_is_skipped`.
5. **Short / silent recording with Doubao selected** → no paste, sockets closed, the caption never opens. Test: Task 6 `silent_recording_closes_sessions_without_result`.

## Amendments after the live probe (override the tasks below)

**Default flipped (user decision):** Doubao defaults to stream-only. The credential field is `asr_offline_final: bool` (default false), replacing `asr_stream_only` everywhere below; Task 6 opens the Offline session only when it is true. Task 12 options: `流式识别` → false (default), `离线识别` → true.

See the spec section "实测后的修订". Concretely:

- **Task 1 is done** (commit `6fb2896`). `doubao_proto.rs` already has the offline binary codec, `offline_request_json`, `offline_text`, the realtime JSON helpers (`realtime_session_create`, `realtime_append`, `realtime_close`, `parse_realtime` → `RealtimeEvent`) and `merge`. The `AsrUpdate`/`parse_update`/`request_json` items in Task 1 are superseded.
- **Task 2:** `HotwordLimit` keeps only `Words(5000)`; Doubao is `DoubaoContext { limit: Words(5000) }` in both modes, and `stream_only` drops out of `channel_for`. Replace `stream_budget_keeps_newest_first` / `oversized_single_word_is_skipped` with `words_budget_keeps_newest_first` (5003 words → 5000 kept, overflow 3, kept words are the first 5000) and `empty_dictionary`. Drop `estimate_tokens` and `stream_limit`.
- **Task 3:** add `ProviderCredential.asr_extra: Option<String>` (JSON text, `#[serde(default)]`); default resource `volc.seedasr.sauc.duration`, and `DOUBAO_RESOURCES` lists the 2.0 IDs first.
- **Task 4:** the Stream session speaks the realtime JSON protocol over text frames (wait for `Created` before sending audio; buffer until then). Updates are `LiveUpdate { text: String, definite: usize, audio_end_ms: Option<u64> }`, built as completed-sentences text + current partial; `definite` = chars of completed sentences. Stream-only final = completed sentences joined, after `Closed`. A fatal `RealtimeEvent::Error` ends the session; a non-fatal one is logged. The Offline session uses the binary codec. Both sessions apply the parsed `asr_extra` (`realtime` / `offline` parts) through `merge`, before the app-owned fields. Mock-server tests: realtime partial → completed → closed; offline as written.
- **Task 6:** unchanged except `stream_second_pass` goes away.
- **Task 11:** `DictionaryBudget { fits, total }` (no `stream_limit`), `None` unless overflow over 5000 words; notice has no button; test `budget_only_over_5000`.
- **Task 12:** also add the "高级参数" row (Collapsible from `src/components/ui/collapsible.tsx`, a mono `Textarea`, a "恢复默认" ghost button; invalid JSON keeps the field red-bordered and unsaved). Default text = `{"realtime": {...}, "offline": {...}}` from a backend-exported default so both sides agree: add command `doubao_default_params() -> String`.

---

### Task 1: Doubao frame codec and a live probe

**Files:**
- Create: `src-tauri/src/pipeline/doubao_proto.rs` (pure; `mod doubao_proto;` in `pipeline/mod.rs`)
- Create: `src-tauri/examples/doubao_probe.rs`
- Modify: `src-tauri/Cargo.toml` (deps: `tokio-tungstenite = { version = "0.26", features = ["rustls-tls-native-roots"] }`, `futures-util = "0.3"`, `flate2 = "1"`)

**Interfaces:**
- Produces:
  - `pub(crate) fn encode_full_request(json: &serde_json::Value, seq: i32) -> Vec<u8>`
  - `pub(crate) fn encode_audio(pcm: &[u8], seq: i32, last: bool) -> Vec<u8>` (`last` ⇒ negative sequence `-seq`, flags `0b0011`)
  - `pub(crate) enum ServerFrame { Result { seq: i32, last: bool, json: serde_json::Value }, Error { code: u32, message: String } }`
  - `pub(crate) fn decode_server(bytes: &[u8]) -> Result<ServerFrame, String>`
  - `pub(crate) struct AsrUpdate { pub text: String, pub definite_chars: usize, pub audio_end_ms: Option<u64> }`
  - `pub(crate) fn parse_update(json: &serde_json::Value) -> AsrUpdate`: `text` = `result.text`; `definite_chars` = char count of the concatenated `utterances` with `definite == true` (from the start); `audio_end_ms` = max `end_time` over utterances.
  - `pub(crate) fn request_json(rate: u32, stream_second_pass: bool, hotwords: &[String]) -> serde_json::Value`: spec §2 fields. `corpus.context` = **string** `{"hotwords":[{"word":"…"}]}`. Omit `corpus` when `hotwords` is empty.

Frame layout (Doubao v3 "sauc" binary protocol):
- byte0 = `0x11` (version 1, header size 1 word);
- byte1 = `type << 4 | flags`: types `0b0001` full client request, `0b0010` audio-only, `0b1001` full server response, `0b1111` error; flags `0b0001` positive sequence present, `0b0011` last packet with negative sequence;
- byte2 = `serialization << 4 | compression`: JSON `0b0001`, none `0b0000`, gzip `0b0001`; audio frames are serialization none + gzip;
- byte3 = `0`.

Then the i32 BE sequence (when the flag says so), the u32 BE payload size, and the payload (gzip). An error frame is the header, then u32 code, u32 size, UTF-8 message.

- [ ] **Step 1: Write failing tests** in `doubao_proto.rs` `#[cfg(test)]`:
  - `full_request_header_and_roundtrip`: `encode_full_request(&json!({"a":1}), 1)` starts with `[0x11, 0x11, 0x11, 0x00]`, then `1i32.to_be_bytes()`, then a size that equals the gzip payload length, and the payload gunzips to `{"a":1}`.
  - `last_audio_uses_negative_sequence`: `encode_audio(&[0;4], 7, true)[1] == 0x23` and bytes 4..8 == `(-7i32).to_be_bytes()`.
  - `decodes_server_result_and_error`: build a server frame by hand (`0x11, 0x91, 0x11, 0x00`, seq 3, gzipped `{"result":{"text":"你好"}}`) → `Result{seq:3,last:false,..}`. Build `0x11, 0xF0, 0x10, 0x00`, code 45000001, "bad" → `Error{code:45000001,message:"bad"}`.
  - `parse_update_counts_definite_prefix`: utterances `[{"text":"明天","definite":true,"end_time":900},{"text":"下午","definite":false,"end_time":1300}]`, text `"明天下午"` → `definite_chars == 2`, `audio_end_ms == Some(1300)`.
  - `request_json_hotwords_are_a_json_string`: `request_json(16000, true, &["NeatSay".into()])["request"]["corpus"]["context"]` is a string that parses to `{"hotwords":[{"word":"NeatSay"}]}`, and `["request"]["enable_nonstream"] == true`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml doubao_proto`. Expected: compile errors / FAIL.
- [ ] **Step 3: Implement** the functions above (`flate2::write::GzEncoder`, `read::GzDecoder`).
- [ ] **Step 4: Run** the same command. Expected: 5 passed.
- [ ] **Step 5: Write `examples/doubao_probe.rs`.** It reads `DOUBAO_API_KEY` and an optional `DOUBAO_RESOURCE` from the environment, plus a WAV path argument. It opens `bigmodel_async` and `bigmodel_nostream` at the same time and streams the WAV to both in 100 ms chunks at real time. For each response it prints the elapsed ms and the text. For the nostream socket it prints "ms after last packet". Headers follow spec §2. It reuses the `doubao_proto` functions through `#[path = "../src/pipeline/doubao_proto.rs"] mod doubao_proto;`.
- [ ] **Step 6: Ask the user to run the probe** with their key (never put a key in the repo or chat):

  ```powershell
  $env:DOUBAO_API_KEY = "<key>"; cargo run --manifest-path src-tauri/Cargo.toml --example doubao_probe -- path\to\speech.wav
  ```

  Record in the spec's §2 "需要真实账号验证的点":
  - whether string `context` works;
  - nostream latency after the last packet;
  - whether `utterances.end_time` is present.

  If something differs from the codec, fix `doubao_proto.rs` and its tests before Task 4.
- [ ] **Step 7: Commit** `feat(asr): Doubao binary frame codec and live probe`.

### Task 2: Per-model hotword selection

**Files:**
- Create: `src-tauri/src/pipeline/asr_hotwords.rs`
- Modify: `src-tauri/src/pipeline/openai.rs:17-180` (Dashscope + OpenAI-compatible branches)

**Interfaces:**
- Produces:
  - `pub enum HotwordChannel { None, Prompt, SystemMessage, GeminiVocabulary, DoubaoContext { limit: HotwordLimit } }`
  - `pub enum HotwordLimit { StreamTokens(usize), Words(usize) }`, with stream `StreamTokens(100)` and offline `Words(5000)`
  - `pub fn channel_for(provider: ProviderId, model: &str, stream_only: bool) -> HotwordChannel`
  - `pub struct HotwordPick { pub words: Vec<String>, pub overflow: usize, pub stream_limit: bool }`
  - `pub fn pick(dictionary: &[String], channel: &HotwordChannel) -> HotwordPick`
  - `pub fn estimate_tokens(word: &str) -> usize`: CJK char = 1, each run of ASCII alphanumerics = 1, else 0.

Matching is on the lower-cased model name, and the provider only matters for Gemini and Doubao:
- contains `qwen3-asr`: Dashscope → `SystemMessage`, others → `Prompt`;
- contains `whisper` or `gpt-4o` → `Prompt`;
- provider Gemini → `GeminiVocabulary`;
- provider Doubao → `DoubaoContext` (stream_only ⇒ `StreamTokens(100)` else `Words(5000)`);
- else `None`.

`pick` walks the dictionary in stored order (newest first, spec §3), trims, skips empties, and keeps a word if it fits the remaining budget. For `StreamTokens`, each word after the first costs `estimate_tokens + 1` for the separator. A word that doesn't fit is counted in `overflow`, and the walk continues: a shorter later word may still fit. `stream_limit = matches!(limit, StreamTokens(_)) && overflow > 0`.

- [ ] **Step 1: Failing tests** in `asr_hotwords.rs`:
  - `routes_by_model_not_provider`:
    - `(Siliconflow,"Qwen/Qwen3-ASR-1.7B")` → `Prompt`;
    - `(Dashscope,"qwen3-asr-flash")` → `SystemMessage`;
    - `(Custom,"whisper-1")` → `Prompt`;
    - `(Siliconflow,"FunAudioLLM/SenseVoiceSmall")` → `None`;
    - `(Dashscope,"paraformer-realtime-v2")` → `None`.
  - `doubao_limit_depends_on_mode`: stream_only true → `StreamTokens(100)`, false → `Words(5000)`.
  - `estimate_mixed_text`: `estimate_tokens("NeatSay 豆包")` == 3, `estimate_tokens("Qwen3-ASR")` == 2.
  - `stream_budget_keeps_newest_first`: 60 words of `"词语"` (2 tokens + 1 separator) → `words.len() == 33` (cost 3n−1 ≤ 100), `overflow == 27`, `stream_limit == true`, and `words[0]` is the dictionary's first entry.
  - `oversized_single_word_is_skipped`: dictionary `["短", <a 120-char CJK word>, "词"]` with `StreamTokens(100)` → words `["短","词"]`, overflow 1.
  - `empty_dictionary`: `pick(&[], ..)` → empty, overflow 0, `stream_limit` false.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml asr_hotwords`. Expected: FAIL.
- [ ] **Step 3: Implement** `asr_hotwords.rs`.
- [ ] **Step 4: Wire `openai.rs`.**
  - Dashscope: when `channel_for` gives `SystemMessage` and the words are non-empty, prepend `{"role":"system","content":[{"type":"text","text": words.join("、")}]}` to `messages`.
  - OpenAI-compatible branch: replace the `provider != ProviderId::Siliconflow` check with `channel == HotwordChannel::Prompt`, joining with `", "` as today.
  - Gemini code is unchanged.
- [ ] **Step 5: Run** `cargo test --manifest-path src-tauri/Cargo.toml`. Expected: all pass.
- [ ] **Step 6: Live check (manual, user's keys).** Dictate a dictionary word with SiliconFlow + `Qwen/Qwen3-ASR-1.7B`, once with the word in the dictionary and once without. If `prompt` makes no difference, add the rule `Siliconflow + qwen3-asr → None` with a test `siliconflow_qwen3_gets_none`, and note it in the spec.
- [ ] **Step 7: Commit** `feat(asr): pass the dictionary per model, not per provider`.

### Task 3: Doubao provider and the stream-only setting in config

**Files:**
- Modify: `src-tauri/src/models.rs` (`ProviderId`, `display_name`, `ProviderCredential`, `is_provider_ready`), `src-tauri/src/pipeline/mod.rs` (`resolve_asr_model`, `resolve_llm_model`, `test_connection` match arms), `src-tauri/src/pipeline/openai.rs` (`resolve_openai_base` / polish arms → error "豆包仅支持语音识别"), `src/lib/types.ts`, `src/lib/providers.ts`, `src/components/settings/AiServiceSection.tsx:488-560` (LLM list excludes doubao), `src/lib/tauri/mock.ts`

**Interfaces:**
- Produces:
  - `ProviderId::Doubao`, serde `"doubao"`, display `"豆包"`;
  - `ProviderCredential.asr_stream_only: bool` (`#[serde(default)]`);
  - TS `ProviderCredential.asr_stream_only?: boolean`;
  - `DOUBAO_RESOURCES: string[]` in `providers.ts` = the 4 resource IDs of spec §1, with `DEFAULT_ASR_MODELS.doubao = "volc.bigasr.sauc.duration"` and `DEFAULT_LLM_MODELS.doubao = ""`;
  - `resolve_asr_model(.., Doubao)` → custom or `"volc.bigasr.sauc.duration"`.

- [ ] **Step 1: Failing tests** in `models.rs` tests:
  - `doubao_is_asr_only`: `is_provider_ready(Doubao, true)` with a key → true; `is_provider_ready(Doubao, false)` → false;
  - `stream_only_defaults_false`: a credential deserialised from `{"api_key":"k"}` has `asr_stream_only == false`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml models`. Expected: FAIL.
- [ ] **Step 3: Implement** the Rust side. Then add the TS side:
  - provider entry `{ id: "doubao", name: "豆包", hint: "volc.bigasr.sauc.duration", keyPlaceholder: "", keyUrl: "https://console.volcengine.com/speech/new/setting/apikeys", defaultModel: "" }`;
  - ASR-only filtering mirrors how `deepseek` is excluded from ASR (`AiServiceSection.tsx:490`).
  - The model picker for doubao offers `DOUBAO_RESOURCES` and hides "拉取模型".
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` and `pnpm build`. Expected: pass.
- [ ] **Step 5: Commit** `feat(asr): add Doubao as an ASR-only provider`.

### Task 4: Doubao sessions, one-shot recognition and the connection test

**Files:**
- Create: `src-tauri/src/pipeline/doubao.rs`
- Modify: `src-tauri/src/pipeline/mod.rs` (export; `test_connection` Doubao arm), `src-tauri/src/pipeline/openai.rs` (`transcribe_audio` Doubao arm → `recognize_wav`)

**Interfaces:**
- Consumes: Task 1 codec, Task 2 `pick`.
- Produces:
  - `pub enum DoubaoMode { Stream, Offline }`. Stream URL `…/sauc/bigmodel_async`; Offline URL `…/sauc/bigmodel_nostream`.
  - `pub struct DoubaoSession { tx: mpsc::Sender<Vec<u8>> /* PCM */, pub updates: mpsc::Receiver<AsrUpdate>, done: oneshot::Receiver<Result<String, PipelineFailure>>, pub connect_id: String }`
  - `pub async fn open(mode: DoubaoMode, api_key: &str, resource: &str, hotwords: &[String], stream_second_pass: bool) -> Result<DoubaoSession, PipelineFailure>`
  - `impl DoubaoSession { pub fn send(&self, pcm: Vec<u8>); pub fn finish(self) -> (oneshot::Receiver<Result<String, PipelineFailure>>, mpsc::Receiver<AsrUpdate>) }`. `send` never blocks; it uses an unbounded channel, because the writer task frames and sends. `finish` sends the last packet; `done` resolves to the final `text` after the server's last frame, and an empty or meaningless final text resolves to `PipelineFailure::silent()` (reuse `has_meaningful_speech_text`).
  - `pub async fn recognize_wav(api_key, resource, hotwords, wav: &[u8]) -> Result<String, PipelineFailure>`: Offline session, feeds the PCM (WAV minus its 44-byte header) in 3200-byte chunks without real-time pacing, then finishes.
  - Headers: `X-Api-Key`, `X-Api-Resource-Id`, `X-Api-Connect-Id` (uuid v4), `X-Api-Request-Id` (same uuid).
  - Error mapping:
    - HTTP 401/403 on upgrade → "豆包 API Key 无效";
    - quota/concurrency error codes → "豆包并发额度不足";
    - anything else → `format!("豆包识别失败（{code}）")`.
  - `log_hotkey`-style logging of `connect_id`, the end reason, and the ms to the first and last frame.

- [ ] **Step 1: Failing test** with a local mock server. Spawn a `tokio_tungstenite::accept_async` server on `127.0.0.1:0` that:
  - reads the full request and audio frames;
  - replies with one partial `{"result":{"text":"明天"}}` and then a last frame (negative seq) `{"result":{"text":"明天下午"}}`.

  Add `#[cfg(test)] pub(crate) fn open_at(url: &str, ..)` so tests can target it.
  - `session_streams_updates_and_final`: `updates` yields `"明天"`; `done` → `Ok("明天下午")`.
  - `server_error_frame_maps_to_failure`: the server replies with an error frame code 45000001 → `done` is `Err` with a message containing `45000001`.
  - `silent_final_is_silent_failure`: final text `""` → `Err(f)` with `f.is_silent`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml doubao::`. Expected: FAIL.
- [ ] **Step 3: Implement** `doubao.rs`: a reader task and a writer task over the split socket. The writer drains the PCM channel and emits `encode_audio` frames; on `finish` it sends `last = true`.
- [ ] **Step 4: Wire the other callers.**
  - `transcribe_audio`'s Doubao arm calls `recognize_wav` with the `pick` result for `channel_for(Doubao, resource, false)`. Retry from history and the fallback both use the offline mode and its 5000-word limit.
  - The `test_connection` Doubao arm opens a Stream session, sends 0.5 s of zero PCM, finishes, and treats `Ok` or `Err(silent)` as success.
- [ ] **Step 5: Run** `cargo test --manifest-path src-tauri/Cargo.toml`. Expected: pass.
- [ ] **Step 6: Commit** `feat(asr): Doubao streaming and offline sessions`.

### Task 5: Feeding audio while recording

**Files:**
- Modify: `src-tauri/src/audio.rs` (remove `dead_code` allows on the snapshot handle; add `samples_since`)
- Create: `src-tauri/src/audio_feed.rs` (`mod audio_feed;` in `lib.rs`)

**Interfaces:**
- Produces:
  - `AudioSnapshotHandle::samples_since(&self, idx: usize) -> (Vec<f32>, usize)` and `AudioSnapshotHandle::sample_rate(&self) -> u32`
  - `pub struct StreamResampler { .. }` with `new(src_rate: u32)` and `push(&mut self, samples: &[f32]) -> Vec<i16>`: linear interpolation that carries its fractional position and the last source sample across calls.
  - `pub fn spawn_feed(handle: AudioSnapshotHandle, sinks: Vec<tokio::sync::mpsc::UnboundedSender<Vec<u8>>>, stop: Arc<AtomicBool>) -> tokio::task::JoinHandle<()>`: every 100 ms it reads the new samples, resamples, and sends little-endian PCM bytes to every sink. On `stop` it does one final drain, then returns. Samples recorded before the sinks were ready are not lost, because the feed starts from index 0.

- [ ] **Step 1: Failing tests** in `audio_feed.rs`:
  - `chunked_resample_matches_one_shot`: a 1 s 440 Hz sine at 48 000 Hz, fed to `StreamResampler` in chunks of 4 801 samples. The output length is within ±1 of `resample_to_16khz_mono(&all, 48000).len()`, and the max abs sample difference over the common length is ≤ 2.
  - `passthrough_at_16k`: `StreamResampler::new(16000)` returns the input converted to i16 unchanged.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml audio_feed`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: pass.
- [ ] **Step 5: Commit** `feat(audio): feed PCM to live consumers while recording`.

### Task 6: Live dictation flow

**Files:**
- Create: `src-tauri/src/dictation/live.rs`
- Modify: `src-tauri/src/dictation/mod.rs` (`begin_recording` ~L127 after the recorder is stored; `finish_recording` ~L213-298; `cancel_active_dictation`), `src-tauri/src/state.rs` (field `live: Mutex<Option<live::LiveDictation>>`, `live_session: AtomicU64`), `src-tauri/src/pipeline/mod.rs` (new entry), `src-tauri/src/events.rs` (`OVERLAY_LIVE = "overlay-live"`), `src/lib/types.ts` (`OverlayLive`)

**Interfaces:**
- Consumes: Tasks 2, 4 and 5.
- Produces:
  - `pub struct OverlayLive { pub session: u64, pub text: String, pub definite: usize, pub audio_end_ms: u64 }` (serde), in `models.rs`
  - `pub(crate) struct LiveDictation { session: u64, stream: Option<DoubaoSession>, offline: Option<DoubaoSession>, feed_stop: Arc<AtomicBool>, feed: JoinHandle<()>, started: Instant }`
  - `pub(crate) async fn start_live(app: &AppHandle, state: &Arc<SharedState>, cfg: &AppConfig, dictionary: &[String], handle: AudioSnapshotHandle) -> Option<LiveDictation>`: `None` unless the ASR provider is Doubao. It opens Stream always, and Offline only when `!asr_stream_only`. The two opens run concurrently and their failures are independent; a failed open is logged and that side is `None`. Stream updates are forwarded as `OVERLAY_LIVE` to the `overlay` window. `audio_end_ms` = the update's value, or `started.elapsed() - 420` (saturating).
  - `pub(crate) async fn finish_live(live: LiveDictation, has_speech: bool) -> Option<Result<String, PipelineFailure>>`:
    - stops the feed and waits for its final drain;
    - `!has_speech` → drop both sessions, return `None`;
    - default mode → finish both, drop the stream's result, await the offline `done` with a 15 s timeout;
    - stream-only → await the stream's `done` (second pass) with a 15 s timeout;
    - an `Err` that is not silent, or a timeout → `Some(Err(..))`; the caller then falls back.
  - `pipeline::dictate_from_text(config: &AppConfig, dictionary: &[String], raw_text: String, on_stage_text) -> Result<DictationSuccess, PipelineFailure>`: the post-ASR half of `dictate_streaming`, which is refactored to call it after `transcribe_audio`.
  - `process_recorded_audio` gains `recognized: Option<String>`. When `Some`, its task calls `dictate_from_text`; otherwise it keeps today's path, which for Doubao means `recognize_wav`, i.e. the fallback. All existing callers pass `None`.

Flow:
- `begin_recording`: after the recorder is stored, call `start_live` and keep the result in `state.live`.
- `finish_recording`: take `state.live` before `rec.stop()`. After `stop`, apply the existing short/silent checks. A silent recording calls `finish_live(live, false)`. Otherwise `finish_live(live, true)`:
  - `Some(Ok(text))` → `process_recorded_audio(.., recognized: Some(text))`;
  - `Some(Err(_))` or `None` with speech → `recognized: None`, so the WAV goes to `recognize_wav`.
- `cancel_active_dictation` and a new `begin_recording` drop `state.live`, which closes the sockets, and bump `live_session`.

- [ ] **Step 1: Failing tests** in `live.rs`, using the Task 4 mock server via `open_at` and a `LiveDictation` built from test sessions:
  - `finish_uses_offline_result_by_default`: stream final "流式", offline final "离线" → `Some(Ok("离线"))`.
  - `stream_only_uses_stream_result`: offline `None`, stream final "流式" → `Some(Ok("流式"))`.
  - `finish_falls_back_when_offline_times_out`: the offline server never replies; with the timeout injected as 200 ms → `Some(Err(_))` within 1 s.
  - `silent_recording_closes_sessions_without_result`: `finish_live(live, false)` → `None`, and the mock server sees the socket close.
  - `new_recording_closes_previous_live_session`: replacing `state.live` drops the old sessions; the mock server sees the close.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml live::`. Expected: FAIL.
- [ ] **Step 3: Implement** `live.rs`, the `dictate_from_text` refactor and the `dictation/mod.rs` wiring. Use a `pub(crate) const FINAL_TIMEOUT: Duration = Duration::from_secs(15)`, overridable in tests.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml`. Expected: all pass, including the existing dictation/style tests.
- [ ] **Step 5: Commit** `feat(dictation): live Doubao sessions with offline final and WAV fallback`.

### Task 7: Overlay window grows for the caption

**Files:**
- Modify: `src-tauri/src/platform/mod.rs:85,164` (signature), `platform/windows/overlay.rs:56-100`, `platform/windows/mod.rs:58`, `platform/macos.rs:66`, `src-tauri/src/overlay.rs` (height state), `src-tauri/src/state.rs` (`overlay_caption: AtomicBool`), `src-tauri/src/commands/overlay.rs` (new command), `src-tauri/src/lib.rs` (register), `src/lib/tauri/bridge.ts`, `src/lib/tauri/mock.ts`

**Interfaces:**
- Produces:
  - `apply_overlay_style_and_position(window, width_logical: f64, height_logical: f64, clickable: bool)`
  - `pub(crate) fn overlay_height_logical(caption: bool) -> f64`: `100.0`, or `174.0` with the caption.
  - Command `set_overlay_caption(open: bool)`: stores the flag and re-applies the position with the current width and new height. The window's bottom edge stays put, because `compute_overlay_rect` anchors at `work_bottom`.
  - TS `setOverlayCaption(open: boolean): Promise<void>` (mock: no-op).
  - `hide_overlay` resets the flag to `false`.

- [ ] **Step 1: Failing tests** in `overlay.rs`:
  - `caption_height`: `overlay_height_logical(false) == 100.0` and `overlay_height_logical(true) == 174.0`.
  - In `overlay_geometry.rs`, `taller_window_keeps_bottom_edge`: `compute_overlay_rect(0,0,1920,1040,640,174)` → `(640, 866, 640, 174)`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml overlay`. Expected: FAIL.
- [ ] **Step 3: Implement.** The Windows impl replaces its fixed height with `height_logical * scale`. Every caller passes `overlay_height_logical(state.overlay_caption.load(..))`.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` and `pnpm build`. Expected: pass.
- [ ] **Step 5: Commit** `feat(overlay): let the overlay window grow upward for the live caption`.

### Task 8: Engine hooks

**Files:**
- Modify: `src/lib/capsuleMotion.ts`, `design/capsule-motion.js`
- Create: `design/live-caption-prototype/` (copy `capsule-glyph-v5.html`, `capsule-motion.js` and the fonts from `.superpowers/brainstorm/1537-1796875035/content/`; fix the import path to `./capsule-motion.js`)

**Interfaces:**
- Produces, on the object returned by `createCapsuleMotion`:
  - `snapshot(c0: number, c1: number): { x: number; y: number; a: number }[]`: drawn dots in screen columns `[c0, c1)`, canvas-px, `a ≥ 0.05`;
  - `setHold(ranges: [number, number][]): void`: columns covered by any range target 1, the rest 0; `holdV` eases toward the target with the fade constant (τ 55 ms), shifts with the columns in `shiftColumns`, and multiplies each dot's alpha by `1 - holdV[col]`;
  - `get pitch(): number`, `get dot(): number`, `get cols(): number`, `get stepMs(): number` (42).

Port the exact prototype code. Do not port `takeDots`, `hold`, `releaseAll` or `__nsClock`.

- [ ] **Step 1: Failing test** `src/lib/capsuleMotion.test.ts`. Run `createCapsuleMotion` against a minimal fake canvas object: a `getContext` that returns a stub recording `fillRect`/`globalAlpha`, and a stubbed `requestAnimationFrame` driven manually.
  - `hold_hides_columns`: after `setLevel(1)`, step frames for 500 ms; `snapshot(40, 52).length > 0`. Call `setHold([[40, 52]])` and step 300 ms. No `fillRect` with x ≥ `40*pitch` has `globalAlpha > 0.05` in the last frame.
  - `hold_rides_with_columns`: hold `[[40,41]]` for one frame, then `setHold([])`. After one column shift, column 39's yield is still < 1 in that frame (read through the alpha recording).
- [ ] **Step 2: Run** `node src/lib/capsuleMotion.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement** in both files.
- [ ] **Step 4: Run** `node src/lib/capsuleMotion.test.ts` and `pnpm build`. Expected: pass. Open `design/live-caption-prototype/capsule-glyph-v5.html` in the preview and confirm it still runs.
- [ ] **Step 5: Commit** `feat(capsule): snapshot and hold hooks for live captions`.

### Task 9: Live caption layout (pure)

**Files:**
- Create: `src/overlay/liveCaption.ts`, `src/overlay/liveCaption.test.ts`

**Interfaces:**
- Consumes: Task 6 `OverlayLive` type.
- Produces a pure model with no DOM or canvas. Glyph sampling is injected:

```ts
export interface GlyphSample { adv: number; cols: number; dots: { c: number; r: number; a: number }[] }
export interface LineGlyph { ch: string; sx: number; word: number; shown: boolean; final: boolean }
export interface LineState { session: number; off: number; tail: number; v: number; glyphs: LineGlyph[]; words: LineWord[] }
export interface LineWord { t0: number; sc0: number; sc1: number; startX: number; first: number; count: number }
export function createLine(session: number): LineState;
export function applyLive(s: LineState, ev: OverlayLive, now: number, waveW: number, sample: (ch: string) => GlyphSample, startMs: number): { added: number[]; changed: number[]; removed: number[] };
export function advance(s: LineState, dtMs: number, waveW: number): void;   // speed rule + off += v*dt
export function formation(s: LineState, word: LineWord, waveW: number): number; // eased 0..1 by distance
export function holdRanges(s: LineState, now: number, pitch: number): [number, number][];
export function crossed(s: LineState, waveW: number, sample: (ch: string) => GlyphSample): number[]; // newly past the portal; marks shown
```

`applyLive` ports `applyText` and `claimWord` from prototype v5:
- common-prefix diff;
- revisions keep `sx`. If the new advance is wider, the following glyphs that are not yet shown shift right by the difference, and so does `tail`;
- new glyphs start at `max(c0 * pitch + off, tail)`;
- an event whose `session` is lower than `s.session` is ignored; a higher one means a new dictation, so the caller makes a fresh `createLine(ev.session)` first (the renderer does this);
- `audio_end_ms` maps to a column with the prototype's `colFor`.

The seed-floor rule (only sound right of the previous word) lives in the renderer (Task 10), because it needs the waveform snapshot.

- [ ] **Step 1: Failing tests** (`node src/overlay/liveCaption.test.ts`), using a fake `sample` with `adv` 14 for CJK and 7 for ASCII:
  - `glyphs_never_overlap`: feed prototype STREAM entries at tempo 0.6, 1 and 1.6. After every `applyLive` + `advance(16 ms)` step, `glyphs[i+1].sx >= glyphs[i].sx + adv(glyphs[i])`.
  - `speeds_up_only_past_60_percent`: with `tail - off` = 0.5 × waveW, `advance` keeps `v` at base. At 0.95 × waveW, after 1 s of 16 ms steps, `v` is within (2.0, 3.0] × base.
  - `revision_keeps_following_glyphs_non_overlapping`: "产品主" then "产品组" (same width), then "a" → "啊" (7 → 14). Overlap stays false, and `changed` contains the revised index.
  - `shrinking_text_removes_glyphs`: "明天下午" then "明天" → `removed` = [2, 3], `glyphs.length` 2.
  - `stale_session_events_are_ignored`: after events of session 5, an event with session 4 makes no change.
  - `formation_is_complete_before_left_fade`: a word that starts at 0.8 × waveW has `formation == 1` once its x ≤ 0.12 × waveW + 6.
- [ ] **Step 2: Run** it. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** it. Expected: pass. Also run `pnpm build`.
- [ ] **Step 5: Commit** `feat(overlay): live caption line model`.

### Task 10: Overlay rendering of live text and the caption bar

**Files:**
- Create: `src/overlay/LiveCaption.tsx` (fx canvas renderer + caption bar)
- Modify: `src/overlay/OverlayApp.tsx` (listen `overlay-live`, mount `LiveCaption` above the capsule, pass the engine and the wave canvas rect), `src/styles/globals.css` (`.ns-cap-glyph` reusing `ns-incoming-in`), `src/lib/tauri/mock.ts` + `src/overlay/useDevCapsuleLoop.ts` (the dev loop emits prototype STREAM events so `pnpm dev` / the `web` preview shows it)

**Interfaces:**
- Consumes: Task 7 `setOverlayCaption`, Task 8 engine hooks, Task 9 model.
- Produces: `<LiveCaption engine={engineRef} wave={canvasRef} state={shownState} />`.

Renderer behaviour is ported from prototype v5's `sample`, `buildCells`, `stepWords`, `frame` and `layoutCaption`:
- `sample(ch)` uses the 8× supersampled coverage, threshold 0.1, `a = min(1, 0.15 + cov·1.05)`, and is cached;
- cells grow from seeds taken by `engine.snapshot(sc0, sc1)`, filtered to x ≥ the max of the previous glyph's end and the previous word's sound end;
- dots track their targets with τ 30 ms on real frame time (capped 250 ms);
- each frame calls `engine.setHold(holdRanges(..))`;
- glyphs in `crossed()` get `.show` on their caption span;
- colours: `--ink` for `final`, `--ink-3` otherwise.

Caption bar:
- same surface as the capsule (`bg-[#111113] rounded-xl` plus the capsule's ring/shadow classes from `capsuleParts.tsx`);
- 14 px, `leading-[22px]`, max-w 392 px, 2 lines, translateY scroll;
- the enter/exit transitions copy the capsule's;
- `setOverlayCaption(true)` right before the first glyph shows; `setOverlayCaption(false)` after the exit transition ends (`transitionend`) or on hide.

On `polishing`: `engine.setHold([])`, all remaining glyphs show at once, and the dots fade. On `done`, `error` or `hidden`: the caption exits and the model resets.

Reduced motion (`matchMedia("(prefers-reduced-motion: reduce)")`): no dots and no hold; glyphs show in the caption as they arrive, without animation.

- [ ] **Step 1: Run** `pnpm build`. Expected: pass after implementation (there is no DOM test runner).
- [ ] **Step 2: Verify in the browser preview** (`.claude/launch.json` → `web`, overlay page `overlay.html`). With the dev loop at each tempo, check that:
  - glyphs gather from the waveform and never overlap;
  - they leave left and appear in the caption;
  - the caption fades on polishing → done.

  Take a screenshot for the user.
- [ ] **Step 3: Verify in `pnpm tauri dev`** with a Doubao key:
  - the window grows only once text appears, and the area above the capsule is not clickable before that;
  - the capsule does not jump.
- [ ] **Step 4: Commit** `feat(overlay): live text gathers from the waveform into a caption`.

### Task 11: Dictionary red dot and notice

**Files:**
- Modify: `src-tauri/src/models.rs` (`BootstrapState.dictionary_budget`), `src-tauri/src/commands/config.rs` (`get_bootstrap_state`, `save_config` result), `src-tauri/src/commands/dictionary.rs` (return the budget with the words: `DictionaryUpdate { words, budget }`), `src/lib/types.ts`, `src/lib/tauri/bridge.ts` + `mock.ts`, `src/App.tsx` (state, nav dot, seen-count in `localStorage` key `ns.dict.seenOverflow`), `src/components/DictionaryView.tsx`
- Create: `src/lib/dictionaryBudget.ts` + `.test.ts`

**Interfaces:**
- Consumes: Task 2 `channel_for`, `pick`.
- Produces:
  - Rust `pub struct DictionaryBudget { pub fits: usize, pub total: usize, pub stream_limit: bool }`, and `pub fn dictionary_budget(cfg: &AppConfig, dict: &[String]) -> Option<DictionaryBudget>`, which is `None` unless the ASR provider is Doubao and `overflow > 0`.
  - TS `DictionaryBudget` with the same fields.
  - `export function showDictDot(budget: DictionaryBudget | null, seenOverflow: number): boolean`: true iff the budget exists and `budget.total - budget.fits > seenOverflow`.
  - `addDictionaryWord` / `removeDictionaryWord` return `{ words: string[]; budget: DictionaryBudget | null }`.

UI, copy exact:
- nav dot: `<span className="ml-auto size-1.5 rounded-full bg-err" aria-hidden />` in the 词典 row. It is still; opening the tab stores `total - fits` as seen.
- notice:
  ```tsx
  <div className="flex items-center justify-between gap-3 rounded-lg border border-err/30 bg-err/5 px-3 py-2 text-xs">
    <span className="text-ink-2">{`${total - fits} 个词超出热词上限，仅用于润色`}</span>
    {stream_limit && <Button variant="outline" size="sm">改用非流式</Button>}
  </div>
  ```
  The button sets `asr_stream_only = false` on the Doubao credential via `saveConfig`.
- chips: the first `fits` words render as today. After them comes `<div className="h-px w-full bg-line" />`, then the rest with `bg-transparent text-ink-3`.

- [ ] **Step 1: Failing tests:**
  - Rust `budget_only_for_doubao_overflow`: SiliconFlow → `None`; Doubao stream-only with 60 × "词语" → `Some{fits:33,total:60,stream_limit:true}`; Doubao default with 10 words → `None`.
  - TS `showDictDot`: `(null,0)` false; `({fits:33,total:60},0)` true; `(…,27)` false; `({fits:33,total:61},27)` true.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml budget` and `node src/lib/dictionaryBudget.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** both, plus `pnpm build`. Expected: pass. In the `web` preview, set mock state to Doubao stream-only with 60 words. Screenshot the dot, the notice and the chips, and compare with `dictionary-alert.html`.
- [ ] **Step 5: Commit** `feat(dictionary): flag words that exceed the streaming hotword limit`.

### Task 12: 识别方式 selector

**Files:**
- Modify: `src/components/settings/AiServiceSection.tsx` (ASR `ProviderCard`, below the model picker)

**Interfaces:**
- Consumes: Task 3 `asr_stream_only`.
- Produces: when `role === "asr" && provider === "doubao"`, a row labelled `识别方式` with the existing `Select`. Options: `离线识别` → `false` and `仅用流式` → `true`. Saving goes through the same credential-update path as the model field. No helper text.

- [ ] **Step 1: Implement**, then run `pnpm build`. Expected: pass.
- [ ] **Step 2: Verify in the `web` preview**: choosing doubao shows the row; other providers don't; the value persists in mock state; the dictionary notice appears and disappears as the value toggles. Screenshot.
- [ ] **Step 3: Commit** `feat(settings): choose offline or stream-only recognition for Doubao`.

### Task 13: End-to-end check

- [ ] **Step 1: Run the automated checks:**
  - `cargo test --manifest-path src-tauri/Cargo.toml`;
  - `pnpm build`;
  - each `src/lib/*.test.ts`, `src/overlay/liveCaption.test.ts` and `src/lib/capsuleMotion.test.ts` with `node`.

  Expected: all pass.
- [ ] **Step 2: Manual run with the user's Doubao key in `pnpm tauri dev`.** Speak fast, normal and slow in each mode. Then pull the network mid-dictation: the text still arrives via the fallback, or the existing error appears with the recording kept. Then do a silent hold. Report what was and wasn't verified.
- [ ] **Step 3: Update `CLAUDE.md`'s Architecture section:**
  - `pipeline/doubao*.rs` and `asr_hotwords.rs`;
  - `dictation/live.rs`, `audio_feed.rs`;
  - the `overlay-live` event;
  - `src/overlay/liveCaption.ts` / `LiveCaption.tsx`;
  - `design/live-caption-prototype/`.

  Commit `docs: describe Doubao live captions`.
