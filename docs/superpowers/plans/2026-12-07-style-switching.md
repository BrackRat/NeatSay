# Style Switching Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the user change the polish style mid-dictation (capsule click, optional 1–4 keys, tray) and pick it automatically per foreground app.

**Architecture:** A new pure module `style_select.rs` owns the per-dictation style state (initial style from rule/default, manual changes, lock on stop) and rule upserts. `lib.rs` resolves it at recording start from the foreground app (`platform::foreground_app`), locks it on stop, and runs the pipeline on a config clone whose `polish_style` is the locked style — `pipeline.rs` is untouched. The overlay shows/edits the style through new payload fields and two commands; settings, history and tray read the new config/history fields.

**Tech Stack:** Rust (Tauri 2, `windows` 0.62 / `windows-sys` 0.59), React 19 + TypeScript, Node 24 for TS tests (`node file.test.ts`, plain-assert style as in `src/lib/themeSplit.test.ts`).

**Spec:** `docs/superpowers/specs/2026-12-07-style-switching-design.md`

## Global Constraints

- Priority: manual (this dictation) > app rule > `config.polish_style`. Manual change never writes `config.polish_style`.
- Style locks when recording stops; after lock, select requests are ignored.
- `skip_polish == true` → no style chip, no rule offer, no digit handling.
- App identity = lowercase exe file name (e.g. `wechat.exe`); never read window titles; nothing uploaded.
- NeatSay's own window in front → app is `None`.
- Digit keys: setting `style_hotkeys_enabled`, default `false`; only main-row VK `0x31`–`0x34` (1 light, 2 natural, 3 concise, 4 custom); numpad ignored; a digit that is part of the hotkey chord is ignored; handled only while listening.
- Old `config.json` / `history.json` without the new fields must load (serde defaults).
- Copy (verbatim): rule offer `以后在 {app} 里都这样`; digit hint `1–4 切换风格`; settings toggle `聆听时按 1–4 切换润色风格`; tray submenu `润色风格`; rule "none" option `跟随默认`; history label `在 {app} 中`.
- Overlay window size stays 640×100; overlay stays non-focusable.

## Review Focus

- User switches style then releases the hotkey within the same frame → the switched style must be used (lock happens after the select is applied; Task 4 test `select_then_lock_keeps_selection`).
- Retrying a failed/interrupted history item must reuse that item's stored style and app, not today's default (Task 4 step, test `retry_style_uses_item_style`).
- Hotkey chord containing a digit (e.g. Ctrl+1) → that digit still triggers the hotkey, not a style switch (Task 5 test `digit_in_chord_is_not_a_style_key`).
- Digit pressed while NOT listening (idle, or polishing) must reach the app untouched (Task 5 test `digits_pass_through_when_not_listening`).
- Rule pointing to `custom` with empty custom prompt → falls back to Natural via existing `build_polish_instruction`; no new code, but Task 2 test `resolve_uses_rule_even_for_custom` pins that the rule is still applied.

---

### Task 1: Data model fields

**Files:**
- Modify: `src-tauri/src/models.rs` (AppConfig ~173, HistoryItem ~310, OverlayPayload ~337 + its Default)
- Modify: `src/lib/types.ts`
- Test: `src-tauri/src/models.rs` (add `#[cfg(test)] mod style_fields_tests`)

**Interfaces:**
- Produces (Rust, `models.rs`):
  - `pub struct AppStyleRule { pub exe: String, pub display_name: String, pub style: PolishStyle }` (Debug, Clone, PartialEq, Serialize, Deserialize)
  - `#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)] #[serde(rename_all="snake_case")] pub enum StyleSource { #[default] Default, App, Manual }`
  - `AppConfig`: `#[serde(default)] pub app_style_rules: Vec<AppStyleRule>`, `#[serde(default)] pub style_hotkeys_enabled: bool` (Default impl: empty vec, false).
  - `HistoryItem`: `#[serde(default)] pub app_exe: Option<String>`, `#[serde(default)] pub app_name: Option<String>`. Every existing `HistoryItem { .. }` literal in `lib.rs` gets `app_exe: None, app_name: None` for now (Task 4 fills them).
  - `OverlayPayload`: all `#[serde(default)]`: `style: Option<PolishStyle>`, `style_label: Option<String>`, `style_source: StyleSource`, `app_name: Option<String>`, `style_locked: bool`, `offer_rule: bool`.
- Produces (TS, `types.ts`): `AppStyleRule`, `StyleSource = "default" | "app" | "manual"`, matching optional fields on `AppConfig`, `HistoryItem`, `OverlayPayload` (snake_case names identical).

- [ ] **Step 1: Write failing tests** in `models.rs`:
  - `old_config_without_style_fields_loads`: `serde_json::from_str::<AppConfig>("{}")` → `app_style_rules.is_empty()` and `!style_hotkeys_enabled`.
  - `old_history_item_without_app_loads`: deserialize a HistoryItem JSON lacking `app_exe`/`app_name` → both `None`.
  - `overlay_payload_default_has_no_style`: `OverlayPayload::default().style == None && !style_locked && !offer_rule`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml style_fields_tests` → FAIL (fields missing).
- [ ] **Step 3: Add the fields/types above**; update all struct literals so it compiles.
- [ ] **Step 4: Run** the same command → PASS; `pnpm build` (tsc) → no errors.
- [ ] **Step 5: Commit** `feat: add style-switching fields to config, history and overlay payload`

---

### Task 2: Pure style selection logic

**Files:**
- Create: `src-tauri/src/style_select.rs` (+ `mod style_select;` in `lib.rs`)
- Test: same file, `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: Task 1 types.
- Produces:
  - `#[derive(Clone, Debug, PartialEq)] pub struct AppIdentity { pub exe: String, pub display_name: String }`
  - `pub fn resolve_style(rules: &[AppStyleRule], app: Option<&AppIdentity>, default: PolishStyle) -> (PolishStyle, StyleSource)` — rule match on `exe` equality (both already lowercase) → `(rule.style, App)`; else `(default, Default)`.
  - `#[derive(Clone, Debug, Default)] pub struct DictationStyle { pub style: PolishStyle /* Default impl: Natural */, pub source: StyleSource, pub app: Option<AppIdentity>, pub locked: bool, pub manually_changed: bool }`
  - `impl DictationStyle { pub fn begin(rules, app: Option<AppIdentity>, default) -> Self; pub fn select(&mut self, style) -> bool /* false if locked; sets source=Manual, manually_changed=true */; pub fn lock(&mut self); pub fn offer_rule(&self) -> bool /* manually_changed && app.is_some() */ }`
  - `pub fn upsert_rule(rules: &mut Vec<AppStyleRule>, app: &AppIdentity, style: PolishStyle)` — replace by exe or push.
  - `pub fn digit_vk_to_style(vk: u32) -> Option<PolishStyle>` — 0x31→Light, 0x32→Natural, 0x33→Concise, 0x34→Custom, else None.
  - `pub fn recent_apps(history: &[HistoryItem], limit: usize) -> Vec<AppIdentity>` — newest first (history is newest-first), unique by exe, skips None.

- [ ] **Step 1: Write failing tests:**
  - `resolve_prefers_rule_over_default`: rules `[wechat.exe→Concise]`, app wechat.exe, default Natural → `(Concise, App)`.
  - `resolve_falls_back_to_default`: app `None` → `(Natural, Default)`; app `code.exe` with no rule → `(Natural, Default)`.
  - `resolve_uses_rule_even_for_custom`: rule → Custom → `(Custom, App)`.
  - `select_then_lock_keeps_selection`: begin(default Natural) → `select(Concise)` true → `lock()` → `style == Concise`, `source == Manual`.
  - `select_after_lock_is_ignored`: lock → `select(Light)` false, style unchanged.
  - `offer_rule_requires_manual_change_and_app`: no manual → false; manual but app None → false; manual + app → true.
  - `upsert_rule_replaces_existing_exe`: two upserts on same exe → len 1, last style wins.
  - `digit_mapping`: 0x31..0x34 mapped as above; 0x30, 0x35, 0x61 (numpad 1) → None.
  - `recent_apps_dedupes_and_keeps_order`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml style_select` → FAIL.
- [ ] **Step 3: Implement** the module.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `feat: style_select module for per-dictation style and app rules`

---

### Task 3: Foreground app identity (Windows)

**Files:**
- Modify: `src-tauri/src/platform/windows.rs`, `src-tauri/src/platform/mod.rs` (non-Windows stub returns `None`)
- Modify: `src-tauri/Cargo.toml` — add `"Win32_Storage_FileSystem"` to the `windows` crate features (for `GetFileVersionInfoW` / `VerQueryValueW`).

**Interfaces:**
- Consumes: `style_select::AppIdentity`.
- Produces: `pub fn foreground_app() -> Option<AppIdentity>`; pure helper `pub fn exe_name_from_path(path: &str) -> Option<String>` (last path segment, lowercased, must end with `.exe`).

- [ ] **Step 1: Write failing test** `exe_name_from_path_lowercases_and_strips_dir`: `r"C:\Program Files\Tencent\WeChat\WeChat.exe"` → `Some("wechat.exe")`; `""` → `None`; `r"C:\x\notes"` → `None`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml exe_name_from_path` → FAIL.
- [ ] **Step 3: Implement.** `GetForegroundWindow` → pid; pid == own process → `None` (reuse logic of `foreground_is_own_process`). If exe is `applicationframehost.exe`, `EnumChildWindows` and take the first child whose pid differs. Path via `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`; failure → `None`. `display_name` = version-info `FileDescription` (first translation), else exe without `.exe`.
- [ ] **Step 4: Run** test → PASS. Manual: temporary `log_hotkey` of `foreground_app()` on hotkey start shows `wechat.exe`/`微信`, `code.exe`, and for Calculator (UWP) `calculatorapp.exe`; remove the temp log.
- [ ] **Step 5: Commit** `feat: identify foreground app by exe name`

---

### Task 4: Wire dictation style through recording, pipeline and history

**Files:**
- Modify: `src-tauri/src/lib.rs` — `SharedState` (~33), recording start (~773–810), `finish_recording` (~896), `process_recorded_audio` (~990), `retry_history_item` (~451), `retry_last_dictation` (~642), `repolish_history_item` (unchanged), interrupted-save, `invoke_handler` list.
- Test: `lib.rs` `mod tests` (~1909)

**Interfaces:**
- Consumes: Task 2 `DictationStyle`, `resolve_style`, `upsert_rule`; Task 3 `foreground_app`.
- Produces:
  - `SharedState.dictation: Mutex<DictationStyle>`; `SharedState.last_dictation: Mutex<Option<(PolishStyle, Option<AppIdentity>)>>` (for `retry_last_dictation`).
  - `fn config_for_style(config: &AppConfig, style: PolishStyle) -> AppConfig` (clone with `polish_style = style`).
  - `fn style_label(style: PolishStyle, config: &AppConfig) -> String` (custom → `custom_style_name` or `自定义`; others: 轻度清理 / 自然书面 / 精炼要点, identical to `POLISH_STYLE_OPTIONS` titles and `styleTitle` in `src/lib/providers.ts`).
  - `fn overlay_style_fields(d: &DictationStyle, config: &AppConfig, payload: &mut OverlayPayload)` — fills the Task 1 payload fields; leaves them empty when `config.skip_polish`.
  - `process_recorded_audio(app, state, wav, duration_ms, existing_item_id, auto_paste, style: PolishStyle, app_id: Option<AppIdentity>)`.
  - Commands: `#[tauri::command] fn select_dictation_style(app, state, style: PolishStyle) -> bool` (applies only while recording; re-emits overlay with updated fields); `#[tauri::command] fn remember_app_style(app, state) -> Result<AppConfig, String>` (uses last locked dictation; `upsert_rule`, save config, emit `config-updated`).

- [ ] **Step 1: Write failing tests:**
  - `config_for_style_overrides_only_style`: result `polish_style == Concise`, other fields equal (compare `custom_style_name`, `skip_polish`).
  - `style_label_uses_custom_name`: Custom with name "邮件" → "邮件"; blank → "自定义".
  - `overlay_fields_hidden_when_skip_polish`: `skip_polish = true` → `payload.style == None`.
  - `retry_style_uses_item_style`: build a `HistoryItem` with `style: Light, app_exe: Some("wechat.exe")` and config default Concise → the helper `fn retry_context(item: &HistoryItem) -> (PolishStyle, Option<AppIdentity>)` returns `(Light, Some(wechat.exe…))`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml --lib tests` → FAIL.
- [ ] **Step 3: Implement:**
  - Recording start: `*state.dictation = DictationStyle::begin(&config.app_style_rules, platform::foreground_app(), config.polish_style)`; call `overlay_style_fields` on every Listening payload.
  - `finish_recording` after `rec.stop()`: `dictation.lock()`; copy `(style, app)` into `last_dictation`; pass them to `process_recorded_audio`.
  - `process_recorded_audio`: run pipeline with `config_for_style(&config, style)`; write `style`, `app_exe`, `app_name` into new/updated history items (replace the `config.polish_style` uses at ~1075/1089/1113/1250/1313); Polishing payload gets `style_locked = true`; Done payload gets `offer_rule = dictation.offer_rule()`.
  - `save_interrupted_dictation` (~1296) also stores `style`/`app_exe`/`app_name` from the locked dictation (it currently writes `config.polish_style` at ~1313).
  - `retry_history_item` uses `retry_context(&item)`; `retry_last_dictation` uses `last_dictation` (fallback `(config.polish_style, None)`).
  - Register both commands.
- [ ] **Step 4: Run** tests → PASS; `cargo build` clean.
- [ ] **Step 5: Commit** `feat: per-dictation style resolved from app rules and locked on stop`

---

### Task 5: Digit keys in the keyboard hook

**Files:**
- Modify: `src-tauri/src/platform/mod.rs` (`HotkeyEvent`), `src-tauri/src/platform/windows.rs` (`HookRuntime`, `HotkeyController`, `handle_key_event`, `test_runtime`), `src-tauri/src/lib.rs` (event handling ~542–570, `save_config` ~183, recording start/stop)

**Interfaces:**
- Consumes: `style_select::digit_vk_to_style`; Task 4 `select_dictation_style` logic (call the same inner fn).
- Produces:
  - `HotkeyEvent::SelectStyle(PolishStyle)`.
  - `HookRuntime` gains `style_keys_enabled: AtomicBool`, `listening: AtomicBool`.
  - `HotkeyController::set_style_keys_enabled(&self, bool)`, `HotkeyController::set_listening(&self, bool)`.
  - lib: `set_listening(true)` at recording start, `false` when recording stops/cancels; `set_style_keys_enabled(config.style_hotkeys_enabled && !config.skip_polish)` at startup and in `save_config`.

- [ ] **Step 1: Write failing tests** (windows.rs `mod tests`, extend `test_runtime` init with the two new atomics = false):
  - `digit_selects_style_while_listening`: enabled + listening, keys `[0xA5]`; down 0x33 → returns true, event `SelectStyle(Concise)`; up 0x33 → returns true (swallowed release).
  - `digits_pass_through_when_not_listening`: enabled, listening false → down/up 0x31 return false, no events.
  - `digits_pass_through_when_disabled`: listening true, enabled false → false.
  - `digit_in_chord_is_not_a_style_key`: keys `[0xA2, 0x31]` (LCtrl+1), enabled + listening → 0x31 down does not emit `SelectStyle`.
  - `held_digit_autorepeat_selects_once`: repeated downs within `SWALLOWED_REPEAT_WINDOW_MS` → one event.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml digit` → FAIL.
- [ ] **Step 3: Implement** in `handle_key_event`, right after the Esc branch: if `is_down && enabled && listening && !key_belongs_to_chord(&keys, vk)` and `digit_vk_to_style(vk)` is `Some(s)` → send only when the key is not already in `swallowed_keys` (repeat guard as for Esc), mark swallowed, return true. Release path already swallows keys in `swallowed_keys`. lib handles `SelectStyle(s)` by the same inner function as `select_dictation_style`.
- [ ] **Step 4: Run** tests → PASS (and all existing hotkey tests).
- [ ] **Step 5: Commit** `feat: optional 1-4 keys switch style while listening`

---

### Task 6: Capsule style chip and rule offer

**Files:**
- Create: `src/lib/styleChip.ts`, `src/lib/styleChip.test.ts`
- Modify: `src/OverlayApp.tsx`

**Interfaces:**
- Consumes: Task 1 payload fields; commands `select_dictation_style`, `remember_app_style`.
- Produces: `export function chipText(label: string, source: StyleSource, appName: string | null): string` → `"精炼要点 · 微信"` when source `"app"` and appName; else `label`. (`label` is `payload.style_label`.) `export function shouldShowDigitHint(count: number, enabled: boolean): boolean` → `enabled && count < 3`.

- [ ] **Step 1: Write failing tests** in `styleChip.test.ts` (plain asserts like `themeSplit.test.ts`): `chipText("精炼要点","app","微信") === "精炼要点 · 微信"`; `chipText("精炼要点","manual","微信") === "精炼要点"`; `chipText("自然书面","default",null) === "自然书面"`; `shouldShowDigitHint(2,true)` true, `(3,true)` false, `(0,false)` false.
- [ ] **Step 2: Run** `node src/lib/styleChip.test.ts` → FAIL.
- [ ] **Step 3: Implement** helpers, then in `OverlayApp.tsx`: when `payload.style` is set and state is listening/polishing, render a chip beside the waveform; hover (unlocked only) expands a row of the 4 styles (labels from `POLISH_STYLE_OPTIONS` + `custom_style_name` via existing `styleTitle`), current highlighted, click → `invoke("select_dictation_style", { style })`, mouse-leave collapses. Locked → muted, no hover. Done state with `offer_rule` → button `以后在 {app_name} 里都这样` → `invoke("remember_app_style")`, then show `✓`. Digit hint `1–4 切换风格` while listening if `shouldShowDigitHint(localStorage["ns.styleHintCount"], config.style_hotkeys_enabled)`; increment the counter once per listening session. Keep within the existing 640×100 window; chip must not cover the waveform. Overlay config comes from the existing bootstrap/`config-updated` path (add the listener if the overlay lacks it).
- [ ] **Step 4: Run** `node src/lib/styleChip.test.ts` → PASS; `pnpm build` clean. Manual: `pnpm tauri dev`, dictate into Notepad, hover chip, pick 简洁, release → history item shows 简洁 and caret stayed in Notepad.
- [ ] **Step 5: Commit** `feat: style chip on capsule with rule offer`

---

### Task 7: Settings (app rules, digit toggle) and history label

**Files:**
- Modify: `src/components/SettingsView.tsx` (below the polish style cards ~677; toggle near `TriggerModeSwitch` usage), `src/components/HistoryView.tsx` (~176), `src/lib/providers.ts`
- Modify: `src-tauri/src/lib.rs` — command `#[tauri::command] fn list_recent_apps(state) -> Vec<AppIdentity>` (wraps `style_select::recent_apps(history, 20)`); `AppIdentity` derives Serialize.
- Test: `src/lib/providers.test.ts` (create)

**Interfaces:**
- Consumes: Task 1 config fields; Task 2 `recent_apps`.
- Produces: `export function setAppRule(rules: AppStyleRule[], app: {exe: string; display_name: string}, style: PolishStyle | null): AppStyleRule[]` in `providers.ts` — `null` removes (跟随默认), otherwise upsert by exe; returns a new array.

- [ ] **Step 1: Write failing tests** `providers.test.ts`: add to empty → 1 rule; set same exe to other style → still 1, new style; set `null` → removed; input array not mutated.
- [ ] **Step 2: Run** `node src/lib/providers.test.ts` → FAIL.
- [ ] **Step 3: Implement** `setAppRule`; settings section "按应用": list rules (display name + style select with `跟随默认` + the 4 styles), "添加应用" menu fed by `invoke("list_recent_apps")` excluding apps already ruled; saves via the existing config save path. Toggle `聆听时按 1–4 切换润色风格` bound to `style_hotkeys_enabled`. History item shows `在 {app_name} 中` when `app_name` is set. Hide the "按应用" section and the toggle when `skip_polish`.
- [ ] **Step 4: Run** test → PASS; `pnpm build` clean.
- [ ] **Step 5: Commit** `feat: per-app style rules in settings and app label in history`

---

### Task 8: Tray style submenu

**Files:**
- Modify: `src-tauri/src/lib.rs` (tray setup ~1562; `save_config` and `import_backup` emit sites ~202/319)

**Interfaces:**
- Produces: `fn tray_style_ids() -> [(&'static str, PolishStyle); 4]` = `("style:light",Light)`, `("style:natural",Natural)`, `("style:concise",Concise)`, `("style:custom",Custom)`; `fn sync_tray_styles(app: &AppHandle, config: &AppConfig)` updates check state and the custom item's text (`style_label`).

- [ ] **Step 1: Write failing test** `tray_style_ids_round_trip`: each id maps to a distinct style and all four styles are present.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml tray_style` → FAIL.
- [ ] **Step 3: Implement:** submenu `润色风格` between 打开/退出 using `CheckMenuItem`s; keep handles in managed state for syncing. Menu click → set `config.polish_style`, save, emit `config-updated`, `sync_tray_styles`. Call `sync_tray_styles` after every config save/import.
- [ ] **Step 4: Run** test → PASS. Manual: pick 简洁 in tray → settings page shows 简洁; change in settings → tray check moves.
- [ ] **Step 5: Commit** `feat: polish style submenu in tray`

---

### Task 9: Manual verification matrix

**Files:** none (record results in the PR description)

- [ ] **Step 1:** Enable digit keys. For hotkeys {RAlt, Ctrl+Win} × modes {hold, toggle} × apps {Word, Chrome, VS Code, 微信}: during listening press 1–4 → no digit typed, no app shortcut (Chrome tab switch, Word KeyTips/QAT), no Win+N taskbar launch; chip updates.
- [ ] **Step 2:** German keyboard layout, RAlt hotkey: digits produce no characters while listening.
- [ ] **Step 3:** Admin-elevated Notepad in front: app shows as unknown (default style); note whether digits are swallowed and put the result in the settings toggle's help text if they are not.
- [ ] **Step 4:** Gemini single-step provider: switch during listening → result uses switched style.
- [ ] **Step 5:** Rule flow: in 微信 switch to 简洁 → click `以后在 微信 里都这样` → next dictation in 微信 shows `简洁 · 微信`; settings lists the rule.
