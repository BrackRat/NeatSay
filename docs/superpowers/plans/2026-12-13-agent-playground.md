# Agent Playground Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add two onboarding steps: bind an agent, then a three-beat playground. In the playground the user uses the real hotkey and sees the real capsule and agent panel, but the agent's work is scripted and nothing touches the system.

**Architecture:**
- A backend **rehearsal mode** (`dictation/rehearsal.rs`) overrides press routing for the current beat. ASR runs as usual, and the result goes to the main window as a `rehearsal-heard` event; it is never pasted, saved, counted or sent to an agent runtime.
- The main window owns the script (`src/lib/rehearsal.ts`). It builds `AgentView` frames and pushes them to the real panel through a `rehearsal_show` command. The overlay needs no changes.

**Tech Stack:** Tauri 2 / Rust, React 19 / TS / Tailwind 4, `motion/react`. TS tests are plain-assert scripts run with `node`.

**Spec:** `docs/superpowers/specs/2026-12-13-agent-playground-design.md`. The mockup at `.superpowers/brainstorm/589-1797098709/content/playground-v3.html` is the reference for layout, copy and timing.

## Global Constraints

- No filler hint text. Each beat shows exactly one task line, plus beat 1's three example chips. No subtitles, tips or captions.
- Never set `cursor:` styles.
- Rehearsal never pastes, never writes history, daily stats or `last_audio`/`last_dictation`/`last_raw_text`, never starts or prewarms an agent process, and never changes a file.
- Task lines use the real hotkey label (`config.hotkey.label`) and the trigger verb: 按住 when `config.trigger_mode === "hold"`, 按一下 when it is `"toggle"`.
- Beats are numbered 1–3 in both Rust (`u8`) and TS.
- Copy, verbatim from the spec and mockup:
  - beat 1:
    - task line: 「按住 {key}，让 Agent 做点什么」
    - example chips: 「把截图收进一个文件夹」「周报里写了什么」「写一封明天请假的邮件」
  - beat 2:
    - task line: 「按住 {key}，指着一盆植物问「这是什么」」
  - beat 3a:
    - task line: 「按住 {key} 回复他：你开车，八点去接他们」
  - beat 3b:
    - task line: 「再按住 {key}，轻点 右 Shift，让 Agent 查好帮你回」
  - end screen:
    - heading: 「Agent 准备好了」
    - chips: {key} 不在输入框时 · 边说边指 · 右 Shift 随时切换
    - button: 「开始使用」
- TS modules that tests import use explicit `.ts` import extensions.
- Never edit version numbers.

## Review Focus

1. **Rehearsal left on after onboarding.** For example, the window is hidden mid-playground. Then a real press anywhere would be swallowed into a fake. Expected: rehearsal is honoured only while the main window is visible, and the frontend clears it on unmount and when the page is hidden.
2. **Esc or a new press while the scripted panel plays.** Expected: Esc closes the panel as normal. Frames for a beat the user has left are dropped (each run carries a token; stale pushes are ignored). No frame reopens a panel the user closed.
3. **Beat 3 flip with no agent bound.** Expected: in rehearsal the flip works anyway (`set_flip_enabled(true)`), and the card is titled "Agent".
4. **ASR fails, or the transcript is empty, in a beat.** Expected: the capsule shows its usual error or silent state, no `rehearsal-heard` is sent, and the beat stays as it was.
5. **Tray "retry last" after a rehearsal press.** Expected: there is nothing to retry from rehearsal, because `last_audio` was never set, so no real paste can happen.

---

### Task 1: Rehearsal core in Rust

**Files:**
- Create: `src-tauri/src/dictation/rehearsal.rs`
- Create: `src-tauri/src/commands/rehearsal.rs`
- Modify:
  - `src-tauri/src/dictation/mod.rs` (`pub(crate) mod rehearsal;`)
  - `src-tauri/src/commands/mod.rs`
  - `src-tauri/src/state.rs`
  - `src-tauri/src/lib.rs` (state init, `invoke_handler`)
  - `src-tauri/src/events.rs`
  - `src-tauri/src/dictation/agent.rs` (visibility only)

**Interfaces:**
- Produces:
  - `pub struct Rehearsal { pub beat: u8, pub to_agent: bool }`, which is `Clone, Copy, Debug, PartialEq`.
  - `SharedState.rehearsal: Mutex<Option<Rehearsal>>`, initialised to `None`.
  - `pub struct Route { pub to_agent: bool, pub flip: bool }`.
  - `pub fn route(beat: u8) -> Option<Route>`:
    - beats 1 and 2 → `{to_agent: true, flip: false}`;
    - beat 3 → `{to_agent: false, flip: true}`;
    - any other value → `None`.
  - `pub(crate) fn active(app: &AppHandle, state: &SharedState) -> Option<Rehearsal>`: the stored rehearsal, but only while the `main` window `is_visible()`.
  - `pub(crate) fn agent_name(state: &SharedState) -> String`: the name of the `config.default_agent` entry in `state.agents` (any status), else `"Agent"`.
  - `events::REHEARSAL_HEARD = "rehearsal-heard"`, with payload `#[derive(Serialize, Clone)] pub struct Heard { pub beat: u8, pub text: String, pub agent: bool, pub agent_name: String }`.
  - Commands:
    - `set_rehearsal(beat: Option<u8>)`: stores `Some(Rehearsal{beat, to_agent: route(beat).to_agent})`, or `None` when the beat is `None` or invalid.
    - `rehearsal_show(view: AgentView)`: sets `agent_panel = true`, then `agent::push_view`.
    - `rehearsal_close()`: calls `agent::close_panel`.
  - In `agent.rs`, make these `pub(crate)`: `start_capture`, `stop_capture`, `push_view`.

- [ ] **Step 1: Write the failing test** in `rehearsal.rs`.

  ```rust
  #[test]
  fn each_beat_has_its_route() {
      assert_eq!(route(1), Some(Route { to_agent: true, flip: false }));
      assert_eq!(route(2), Some(Route { to_agent: true, flip: false }));
      assert_eq!(route(3), Some(Route { to_agent: false, flip: true }));
      assert_eq!(route(0), None);
      assert_eq!(route(4), None);
  }
  ```

- [ ] **Step 2: Run it.**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml each_beat_has_its_route`
  - Expected: FAIL (`route` not defined).

- [ ] **Step 3: Implement the Interfaces above.** Register the three commands in `lib.rs` by full path (`commands::rehearsal::set_rehearsal`, …).

- [ ] **Step 4: Run it again.**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml each_beat_has_its_route`
  - Expected: PASS, and the crate builds with no warnings.

- [ ] **Step 5: Commit.**
  - `git add -A src-tauri && git commit -m "feat(onboarding): rehearsal mode routes a playground beat's press"`

### Task 2: Route, flip and finish rehearsal presses

**Files:**
- Modify:
  - `src-tauri/src/dictation/mod.rs` (`begin_recording`, `finish_recording`)
  - `src-tauri/src/dictation/agent.rs` (`flip_mode`)
  - `src-tauri/src/overlay.rs` (`listening_payload`)
  - `src-tauri/src/dictation/rehearsal.rs`

**Interfaces:**
- Consumes: everything from Task 1.
- Produces:
  - `pub enum Effect { Heard(Heard), Silent, Error(String) }`.
  - `pub fn effect(beat: u8, to_agent: bool, agent_name: &str, result: Result<String, (bool /*is_silent*/, String)>) -> Effect`. A successful but empty or whitespace-only text maps to `Silent`.
  - `pub(crate) async fn process(app, state, wav: Vec<u8>, duration_ms: u64, live: Option<pipeline::LiveAsr>, r: Rehearsal)`.

- [ ] **Step 1: Write the failing tests** in `rehearsal.rs`.
  - `effect_sends_heard_only_on_text`:
    - `Ok("把截图收进文件夹")` with `to_agent: true` → `Heard{beat:1, agent:true, agent_name:"Agent", text:…}`;
    - `Ok("  ")` → `Silent`;
    - `Err((true, …))` → `Silent`;
    - `Err((false, "网络超时"))` → `Error("网络超时")`.
  - `flip_toggles_only_in_a_flip_beat`: make the toggle pure as `pub fn flipped(r: Rehearsal) -> Option<Rehearsal>`:
    - beat 3, `to_agent: false` → `Some(to_agent: true)`, and the reverse;
    - beats 1 and 2 → `None`.

- [ ] **Step 2: Run them.**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml rehearsal`
  - Expected: FAIL (not defined).

- [ ] **Step 3: Implement.**
  - **`begin_recording`**
    - Right after the provider-ready check, read `rehearsal::active(app, state)`. When it is `Some(r)`, skip `read_together`, `rewrite` and `route_agent_press` entirely:
      - set `agent_job`, `rewrite` and `press_scene` to `None`;
      - set `state.rehearsal` to `r` with `to_agent = route(r.beat).to_agent`;
      - call `set_flip_enabled(route.flip)`;
      - if `to_agent`, call `agent::start_capture(state)` and drop the handle (the capture ends when recording stops).
    - The style and foreground setup and everything after it stay the same.
  - **`listening_payload`**
    - When rehearsal is active with `to_agent`: `agent_target = Some(agent_name(state))`, `agent_earlier = None`, `agent_continuing = false`.
  - **`flip_mode`**
    - At the top, when rehearsal is active and `is_recording`, apply `flipped`:
      - `Some(next)`: store it; `start_capture` when going to the agent, `stop_capture` when going back; `show_overlay(listening_payload)`; return.
      - `None`: return.
  - **`finish_recording`**
    - Take `rehearsal::active` at the top, before the gen checks.
    - When it is `Some`, skip the writes to `last_dictation`, `last_rewrite`, `last_agent_job`, `last_audio` and `last_failed_item_id`.
    - At the final call, run `rehearsal::process(...)` instead of `process_recorded_audio`.
    - The too-short and no-speech returns are unchanged.
  - **`process`**
    - Show `Polishing` with `agent_target` (when `to_agent`) and `caption: live.is_some()`, the way `process_recorded_audio` does.
    - Run `pipeline::dictate_streaming_live` with `config_for_style(config, config.polish_style)`, under the same `pipeline_gen` / `active_pipeline` / `is_processing` bookkeeping.
    - If superseded, return without saving.
    - Set `is_processing = false` and `set_active(false)` before acting on the `Effect`:
      - `Heard`, agent: emit to `main`, then `hide_overlay`. The first `rehearsal_show` opens the panel.
      - `Heard`, dictation: show `Done` with `preview: Some(text)`, emit, then hide after 1100 ms (if the gen is unchanged).
      - `Silent` / `Error`: the same overlay payloads and auto-hide that `process_recorded_audio` uses.
    - Never call history, stats, paste or `agent::start_task`.

- [ ] **Step 4: Run the tests and the full suite.**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml`
  - Expected: all tests pass, including the 3 new ones, with no warnings.

- [ ] **Step 5: Commit.**
  - `git commit -am "feat(onboarding): rehearsal presses are heard, never pasted or saved"`

### Task 3: Frontend bridge and browser mock

**Files:**
- Modify:
  - `src/lib/types.ts`
  - `src/lib/tauri/bridge.ts`
  - `src/lib/tauri/mock.ts`

**Interfaces:**
- Produces:
  - `export interface RehearsalHeard { beat: number; text: string; agent: boolean; agent_name: string }`.
  - `setRehearsal(beat: number | null): Promise<void>`.
  - `rehearsalShow(view: AgentView): Promise<void>`.
  - `rehearsalClose(): Promise<void>`.
- Mock behaviour:
  - While a rehearsal beat is set, holding Space in the page emits `recording-state` true, then false on release.
  - Tapping right Shift while held toggles a mock `toAgent`.
  - About 400 ms after release, the mock emits `rehearsal-heard` with the beat's sample phrase.
  - `listenEvent` routes `"recording-state"` and `"rehearsal-heard"` to these mock emitters.
  - `?playground` makes `onboarding_completed` false, the same as `?onboarding`.
- Sample phrases for the mock:
  - beat 1: the selected example's phrase; `rehearsal.ts` exports `MOCK_PICK` for this, defaulting to example 0;
  - beat 2: 「这是什么植物，好养吗」;
  - beat 3: 「去啊，那个我开车吧，嗯早上八点我去小区门口接你们」 when not flipped, 「查一下周六天气，帮我回他要不要带外套」 when flipped.

- [ ] **Step 1: Implement.** The mock must keep the same exports as the bridge.
- [ ] **Step 2: Type-check.**
  - Run: `pnpm build`
  - Expected: PASS. A mock missing an export fails here.
- [ ] **Step 3: Commit.**
  - `git commit -am "feat(onboarding): rehearsal bridge and a browser mock that hears Space"`

### Task 4: The script (`src/lib/rehearsal.ts`)

**Files:**
- Create: `src/lib/rehearsal.ts`, `src/lib/rehearsal.test.ts`

**Interfaces:**
- Produces:
  - `export const EXAMPLES: { say: string; keywords: string[] }[]`, three entries:
    - keywords `["截图","文件夹"]`;
    - keywords `["周报"]`;
    - keywords `["请假","邮件"]`.
  - `export function matchExample(text: string): number`: the index of the first example any of whose keywords appears in the text, else `-1`.
  - `export function pickPlant(dwellMs: number[]): number`: the index of the largest value; ties go to the first.
  - `export const PLANTS`: names and answers, verbatim from the mockup (龟背竹, 琴叶榕, 虎尾兰).
  - `export type Script = { steps: { title: string; kind: string }[]; answer: string }`.
  - `export function scriptFor(beat: 1|2|3, opts: { example?: number; plant?: number }): Script`:
    - beat 1 with `example` −1 → no steps, and the answer 「在这里我能整理截图、读周报，或者写一封邮件。」;
    - other step titles and answers come verbatim from the mockup's `steps`/`answer`;
    - the kinds are `search`, `edit`, `move` for the folder example, `read` for the 周报 example, `edit` for the email example, `think` for the plant beat, and `fetch`, `edit` for beat 3.
  - `export function frames(script: Script, instruction: string, agentName: string): { at: number; view: AgentView; stageStep: number }[]`:
    - frame times: step `i` goes `in_progress` at `300 + i*900` and `completed` at `1000 + i*900`; the answer is added as a `text` entry with phase `"done"` at `1000 + n*900`;
    - `stageStep` is the index of the step just completed, `-1` before any;
    - tool ids are `rehearsal-<i>`, and `agent_id` is `"rehearsal"`.
  - `export type Beat = { beat: 1|2|3; phase: 0|1; done: number[] }`.
  - `export function afterHeard(b: Beat, heard: RehearsalHeard, example: number): { next: Beat; run: boolean; advance: boolean }`:
    - beat 1, matched: `done` gains the example, `run: true`, and `advance` when all three are done;
    - beat 1, `-1`: `run: true` (the fallback answer), `done` unchanged;
    - beat 2: `run`, then `advance`;
    - beat 3, phase 0 (dictation): phase becomes 1, `run: false`;
    - beat 3, phase 1: run and advance when `heard.agent`, otherwise unchanged with `run: false`.
  - `export const NEXT_BEAT_MS = 3800`, `export const PANEL_CLOSE_MS = 3200`.

- [ ] **Step 1: Write the failing test**, using the repo's `assertEq` helper pattern (copy it from `agentCard.test.ts`).
  - `matchExample`: `"把桌面截图收一下"` → 0, `"周报说了啥"` → 1, `"帮我写封邮件"` → 2, `"今天天气"` → −1.
  - `pickPlant([0,0,0])` → 0, `[10,40,40]` → 1, `[5,2,9]` → 2.
  - `frames(scriptFor(1,{example:0}), "x", "Agent")`:
    - the last frame's `view.phase` is `"done"`;
    - its last entry is a `text` entry with the folder answer;
    - the first frame has one `in_progress` tool;
    - `at` values are strictly increasing.
  - `afterHeard` covers each case above. In particular:
    - beat 3 phase 0 → phase 1 with `run: false`;
    - beat 3 phase 1 dictation → unchanged.

- [ ] **Step 2: Run it.**
  - Run: `node src/lib/rehearsal.test.ts`
  - Expected: FAIL (module missing).

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run it again.**
  - Run: `node src/lib/rehearsal.test.ts && pnpm build`
  - Expected: PASS.

- [ ] **Step 5: Commit.**
  - `git add src/lib/rehearsal* && git commit -m "feat(onboarding): the playground's scripted agent"`

### Task 5: Bind step

**Files:**
- Create:
  - `src/components/agents/AgentList.tsx`, which takes the list, prepare and default-radio logic out of `AgentSection`;
  - `src/components/onboarding/AgentBindStep.tsx`.
- Modify:
  - `src/components/settings/AgentSection.tsx`, which now uses `AgentList`;
  - `src/components/OnboardingView.tsx`.

**Interfaces:**
- Produces:
  - `AgentList({ config, onSaveConfig, compact }: { config: AppConfig; onSaveConfig(c): Promise<void>; compact?: boolean })`. `compact` hides the disable/delete/remove-adapter buttons and the custom-agent row.
  - Choosing a ready agent, or finishing a successful 准备, saves `default_agent: id, agent_mode: true`.
- `OnboardingView`:
  - `STEPS = ["theme","asr","llm","try","agent","playground"]`;
  - the try step's finish button continues to `agent` instead of calling `onFinish`;
  - `AgentBindStep` shows the title 「Agent」 and `AgentList compact`, with a primary button 继续 when an agent is ready and 跳过 otherwise; both go to `playground`;
  - the initial step is `"playground"` when the URL has `?playground`.

- [ ] **Step 1: Implement.** The settings page must look and behave exactly as before.
- [ ] **Step 2: Check.**
  - Run: `pnpm build`
  - Expected: PASS.
- [ ] **Step 3: Check in the browser pane** (`web` config). On `/?onboarding`, step through to 「Agent」: the mock agents list renders, 跳过 goes on, and Settings → Agent is unchanged.
- [ ] **Step 4: Commit.**
  - `git commit -am "feat(onboarding): bind an agent during first run"`

### Task 6: Playground step

**Files:**
- Create:
  - `src/components/onboarding/PlaygroundStep.tsx` (beat state, task line, heard handling, frame player, end screen);
  - `src/components/onboarding/playground/DesktopStage.tsx`;
  - `PlantStage.tsx` (with the pointer demo and the in-page demo card);
  - `ChatStage.tsx`.
- Modify: `src/components/OnboardingView.tsx`, which renders it for `playground`; finishing it calls `onFinish`.

**Interfaces:**
- Consumes:
  - from Task 3: `setRehearsal`, `rehearsalShow`, `rehearsalClose`, `listenEvent("rehearsal-heard")`, `listenEvent("recording-state")`;
  - from Task 4: everything;
  - `ALU_CARD` from `src/lib/agentCard.ts`, for the demo card.
- Behaviour:
  - **Rehearsal lifecycle:** on beat change, call `setRehearsal(beat)`. On the end screen, on unmount, and on `visibilitychange` to hidden, call `setRehearsal(null)` and `rehearsalClose()`.
  - **Heard events:** run `afterHeard`. When `run`, play `frames` with timers: call `rehearsalShow(view)` at each `at`, and pass `stageStep` to the stage.
    - Every run gets a token; when the beat changes, clear the timers so a stale push never happens.
    - `PANEL_CLOSE_MS` after the last frame, call `rehearsalClose()`.
    - When `advance`, show the green check, then move on `NEXT_BEAT_MS` after the last frame.
  - **Beat 1:**
    - the chips show done examples in green;
    - after the first done example, the top-right 跳过 reads 下一步.
  - **Beat 2:**
    - `recording-state` true starts dwell tracking: `mousemove` over the plants adds the elapsed ms, capped at 80 ms per event, to that plant;
    - the plant used is `pickPlant(dwell)` at the moment the heard event arrives;
    - the outline goes on the picked plant when the answer frame lands.
  - **Beat 2 demo**, on entering the beat; presses are ignored while it plays (heard events for beat 2 are dropped until the demo ends). Sequence and timings, from the mockup:
    - the key chip goes live at 500 ms;
    - the in-page dimmed Aluminium demo card types 「这是什么」;
    - the ghost cursor glides 900→1700 ms, then circles the middle plant with an orange fading trail until 3300 ms;
    - the key chip releases and the card and cursor fade.
  - **Beat 3:**
    - in phase 0, the heard text lands in the reply box, moves into a sent bubble after 500 ms, and the friend's 「太好了！那天会下雨吗？要带外套吗？」 arrives at 1300 ms; then the task line changes to the 3b line;
    - in phase 1, a dictation heard event appends to the box;
    - the agent run's `stageStep` 1 fills the box with 「周六晴，6–14°，不会下雨。早晚凉，带件薄外套就行。」.
  - **Key chips:**
    - the hotkey chip is lit while `recording-state` is true;
    - the 右 Shift chip pulses while recording in beat 3 phase 1.
  - **Stage art** follows the mockup's layout and timing, in the app's Aluminium language and fonts.

- [ ] **Step 1: Implement.**
- [ ] **Step 2: Check.**
  - Run: `pnpm build && node src/lib/rehearsal.test.ts`
  - Expected: PASS.
- [ ] **Step 3: Check in the browser pane** on `/?playground`, with the pane visible:
  - beat 1: hold Space and release → the stage animates and the chip turns green → 下一步 shows;
  - beat 2: the demo plays in order, Space is ignored during it, then Space + moving over a plant outlines that plant;
  - beat 3: Space once → bubble and question → task line changes; Space + right Shift → the box fills;
  - the end screen shows, and 开始使用 finishes.
  - Take one screenshot per beat.
- [ ] **Step 4: Commit.**
  - `git commit -am "feat(onboarding): the agent playground"`

### Task 7: Real-app check (done by the user)

Not run by the implementer. After Task 6, hand the user this list:
1. `pnpm tauri dev`, with onboarding reset. In beats 1–2 the hotkey shows the white agent card, the panel plays the script, and the pointer trail shows in beat 2.
2. In beat 3, the first press dictates without pasting anywhere; the second press with right Shift flips to the agent card.
3. History and the dashboard stats are unchanged after the playground.
4. Hide the window mid-playground, then press the hotkey in Notepad: it dictates normally.
