# Agent capsule (Aluminium card, right-Shift flip) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** While listening, a right-Shift tap switches the press between dictation and the agent. The agent press shows as an Aluminium card that grows into an Aluminium agent panel.

**Architecture:** The Windows keyboard hook turns a clean right-Shift tap into a new `HotkeyEvent::FlipMode`. The app re-routes the live recording: it builds or drops the `AgentJob` from the scene it read at the press, then pushes a new listening payload. The overlay renders the merged card whenever `agent_target` is set (the lab's `join` look, colour `light`, made real). `AgentPanel` always carries `.ns-alu`.

**Tech Stack:** Rust (Tauri 2, windows-sys hook), React 19 / TS / Tailwind 4.

**Spec:** `docs/superpowers/specs/2026-12-13-agent-capsule-design.md`

## Global Constraints

- Flip key: right Shift, `VK_RSHIFT = 0xA1`. It acts only while listening, and only as a clean tap: down then up with no other key between. It's ignored if it's part of the user's chord.
- The tap's down and up are both swallowed; outside listening, right Shift is never swallowed. The hook never swallows a key-up whose key-down the system saw (existing rule, `clear_and_was_set && !async_is_down`).
- Aluminium palette: `#FFFFFF` card and panel, ink `#141517`, muted `#6E737D`, faint `#A1A6B0`, accent `#FF5A1F`, line `rgba(20,21,23,.07)`, ring `0 0 0 1px rgba(15,17,20,.08), 0 18px 40px -16px rgba(0,0,0,.32)`.
- Card copy: title row `{agent name}` + `新对话` | `继续对话`. No other new UI text (no filler hints; a refused flip shows no text).
- Native cursor only; no `cursor:` styles.
- Payload fields are snake_case and kept in sync between `models.rs` and `src/lib/types.ts`; `mock.ts` must keep type-checking.
- Never alter or cut model output in the display.

## Review Focus

1. Shift+letter typed while listening (the user types a capital mid-dictation): right Shift's down was swallowed, so no flip. The letter goes through unshifted. Expected: no flip, and nothing stuck down.
2. Right Shift held from before the hotkey press, then released while listening: its down was not swallowed. Expected: the up passes through and there is no flip.
3. A flip while a selection rewrite is active. Expected: ignored, because a rewrite is a dictation of its own (ruling, below).
4. Flip to agent, then back to dictation, then release. Expected: the text is pasted as dictation, no agent task starts, and the pointer trail is gone.
5. A flip to agent when no agent is ready (none configured, or none detected). Expected: the capsule shakes once and stays dictation.

Rulings made while planning (cost if wrong in brackets):
- A flip during a selection rewrite is ignored. [A user who wanted the agent has to release and press again.]
- A refused flip is signalled by a counter `flip_refused: u32` on the payload. The overlay shakes when the counter changes. [None; it's an internal field.]
- Flip-to-agent skips `route_press`: the user overrode the scene guess. [None.]
- `src/overlay/lab/` is deleted. Its scripted demo moves into the `?agent` dev loop as a flip step. [The look switcher is gone; the decision is made.]

---

### Task 1: Right-Shift tap in the hook

**Files:**
- Modify: `src-tauri/src/platform/mod.rs` (the `HotkeyEvent` enum)
- Modify: `src-tauri/src/platform/windows/hotkey.rs` (`handle_key_event`, tests)

**Interfaces:**
- Produces: `HotkeyEvent::FlipMode`, sent once on the release of a clean right-Shift tap while listening.

- [ ] **Step 1: Write the failing tests** in `hotkey.rs` `mod tests`. Use `test_runtime(vec![0xA5], TriggerMode::Hold)` and `ctrl.set_listening(true)` unless stated. `flips(rx)` counts `FlipMode` events.

```rust
#[test] fn right_shift_tap_flips_while_listening() {
    // down swallowed, up swallowed, one FlipMode
    assert!(handle_key_event(rt, 0xA1, true, false, 1000, |_| false));
    assert!(handle_key_event(rt, 0xA1, false, true, 1080, |_| false));
    assert_eq!(flips(&rx), 1);
}
#[test] fn right_shift_passes_through_when_not_listening() { /* listening false: both false, 0 flips */ }
#[test] fn right_shift_with_another_key_between_is_not_a_flip() {
    // down(0xA1) swallowed; down(0x41) not swallowed; up(0x41); up(0xA1) swallowed; 0 flips
}
#[test] fn right_shift_held_before_listening_is_left_alone() {
    // listening false: down(0xA1) -> false; set_listening(true); up(0xA1) with async_is_down=true -> false; 0 flips
}
#[test] fn right_shift_autorepeat_flips_once() { /* downs at 1000,1500,1530 all true; up 1600 true; 1 flip */ }
#[test] fn right_shift_in_chord_is_not_a_flip_key() { /* keys vec![0xA1, 0x41]: down 0xA1 -> 0 flips */ }
```

- [ ] **Step 2: Run them and watch them fail.**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml right_shift`
  - Expected: compile error, because `HotkeyEvent::FlipMode` is not defined.

- [ ] **Step 3: Implement.**
  - Add `FlipMode` to `HotkeyEvent`, with a doc line: "Right Shift tapped while listening: switch dictation ↔ agent".
  - In `handle_key_event`, follow the digit-key block:
    - **On down**, when listening, `vk == 0xA1` and `!key_belongs_to_chord`: swallow it, record it in `swallowed_keys`/`swallowed_down_ms`, and set a new `rt.flip_armed: AtomicBool` unless it is an auto-repeat.
    - **Any other key's down** clears `flip_armed`.
    - **On up of `0xA1`:** send `FlipMode` if `flip_armed.swap(false)`. Swallowing stays under the existing release rule.
  - Add the field to `HookRuntime` and to `test_runtime`.

- [ ] **Step 4: Run them and watch them pass.** Run the same command, then the whole `hotkey` filter. Expected: all pass.

- [ ] **Step 5: Commit.** `feat(agents): a right-Shift tap while listening flips dictation and agent`

---

### Task 2: The app re-routes on a flip

**Files:**
- Modify: `src-tauri/src/state.rs` (new `press_scene: Mutex<Option<SceneInfo>>`, `flip_refused: AtomicU32`)
- Modify: `src-tauri/src/dictation/mod.rs` (`begin_recording` stores the scene)
- Modify: `src-tauri/src/dictation/agent.rs` (split `route_agent_press`; add `flip_mode`, `stop_capture`, `flip_outcome`)
- Modify: `src-tauri/src/hotkey.rs` (dispatch `FlipMode`)

**Interfaces:**
- Consumes: `HotkeyEvent::FlipMode` (Task 1).
- Produces:
  - `pub(crate) enum Flip { ToAgent, ToDictation, Refused, Ignored }`
  - `pub(crate) fn flip_outcome(recording: bool, rewriting: bool, has_job: bool, agent_ready: bool, has_scene: bool) -> Flip`
  - `pub(crate) fn flip_mode(app: &AppHandle, state: &Arc<SharedState>)`

- [ ] **Step 1: Write the failing test** `flip_outcome_covers_each_case` in `agent.rs` tests. Assert these cases:
  - not recording → `Ignored`
  - rewriting → `Ignored`
  - has_job → `ToDictation`
  - no job, agent ready, scene present → `ToAgent`
  - no job, agent not ready → `Refused`
  - no job, ready, no scene → `Refused`

- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml flip_outcome`. Expected: FAIL, because `flip_outcome` does not exist.

- [ ] **Step 3: Implement.**
  - **`flip_outcome`:** the pure decision above.
  - **Split `route_agent_press`:**
    - `fn make_job(app, state, entry, launch, scene) -> AgentJob` keeps today's cwd, interjection, prewarm, `agent_panel=false` and `start_capture` steps.
    - `route_agent_press` keeps its `route_press` check and calls `make_job`.
  - **`begin_recording`** stores `scene.clone()` in `state.press_scene` before routing. Clear it wherever recording ends (cancel and finish).
  - **`flip_mode`:**
    - `ToAgent`: `make_job` from `press_scene` and `ready_agent`. Write it to `agent_job` and log `"flip → agent {id}"`.
    - `ToDictation`: take the job, call `stop_capture()` and log `"flip → dictation"`.
    - `Refused`: `flip_refused.fetch_add(1)`.
    - Then, unless `Ignored`, `show_overlay(app, state, listening_payload(state), true)`.
  - **`stop_capture()`:** `CAPTURE_GEN.fetch_add(1)` plus `platform::hide_trail()`.
  - **`hotkey.rs`:** dispatch `HotkeyEvent::FlipMode => agent::flip_mode(app, state)`.

- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml`. Expected: all pass, no warnings.

- [ ] **Step 5: Commit.** `feat(agents): a flip re-routes the press it was made in`

---

### Task 3: Payload says whether the card continues a conversation

**Files:**
- Modify: `src-tauri/src/models.rs` (`OverlayPayload`: `agent_continuing: bool`, `agent_earlier: Option<String>`, `flip_refused: u32`, all `#[serde(default)]`)
- Modify: `src-tauri/src/agents/runtime.rs` (`AgentRuntime::continuation`)
- Modify: `src-tauri/src/overlay.rs` (`listening_payload` fills the three fields)
- Modify: `src/lib/types.ts` (the same three fields on `OverlayPayload`)

**Interfaces:**
- Produces: `pub fn continuation(&self, agent_id: &str, cwd: &Path) -> Option<String>`. It returns the instruction of the turn the next task would follow, or `None` when the next task opens a new session.
  - **Busy:** the running task's instruction.
  - **Idle, reusable session:** the last entry of its turns.
  - **Session lock held:** `None`, because it reads with `try_lock`.

- [ ] **Step 1: Write the failing test** `continuation_names_the_turn_a_reused_session_follows`, next to `a_reused_session_shows_its_earlier_turns`, using the same fake agent:
  - before any task → `None`;
  - after task "a" ends, same cwd → `Some("a")`;
  - another cwd → `None`.

- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml continuation`. Expected: FAIL, because the method does not exist.

- [ ] **Step 3: Implement** `continuation`, and fill the payload in `listening_payload` when there is an `agent_job`:
  - `agent_earlier = state.agent.continuation(&job.entry.id, &job.cwd)`;
  - `agent_continuing = job.interject || agent_earlier.is_some()`;
  - `flip_refused` is read from state.

  Add the three fields to `types.ts`. Update `mock.ts` only if it builds payloads with an exhaustive literal.

- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` and `pnpm build`. Expected: all pass; the type check is clean.

- [ ] **Step 5: Commit.** `feat(agents): the capsule knows when a press continues a conversation`

---

### Task 4: The Aluminium card in the real overlay, the panel always Aluminium

**Files:**
- Create: `src/lib/agentCard.ts`, `src/lib/agentCard.test.ts`
- Modify: `src/overlay/OverlayApp.tsx` (lab paths become the real agent card)
- Modify: `src/overlay/AgentPanel.tsx` (drop the `aluminium` prop; always `ns-alu`)
- Modify: `src/overlay/useDevCapsuleLoop.ts` (the `?agent` loop gains dictation → flip → agent card steps and a refused flip)
- Modify: `src/overlay-main.tsx` (drop the lab mount)
- Delete: `src/overlay/lab/`

**Interfaces:**
- Consumes: `agent_target`, `agent_continuing`, `agent_earlier`, `flip_refused` (Task 3).
- Produces:
  - `export const ALU_CARD`: `{ bg, ring, line, text, muted, faint, wave, accent }`, with the Global Constraints values;
  - `export function cardTitle(continuing: boolean): "新对话" | "继续对话"`.

- [ ] **Step 1: Write the failing test** `src/lib/agentCard.test.ts` (plain asserts):
  - `cardTitle(false) === "新对话"` and `cardTitle(true) === "继续对话"`;
  - `ALU_CARD.bg === "#FFFFFF"` and `ALU_CARD.accent === "#FF5A1F"`.

- [ ] **Step 2: Run** `node src/lib/agentCard.test.ts`. Expected: FAIL, because the module was not found.

- [ ] **Step 3: Implement `agentCard.ts`, then convert `OverlayApp.tsx`.**
  - The card shows when `agentListening` (agent_target set, state Listening or Polishing). It is built exactly as the lab's `join` look with colour `light`:
    - merged surface, 16 px radius, hairline at `ROW_H`;
    - title row 34 px with `ChatCircleDots` in accent;
    - earlier line from `agent_earlier`, 24 px;
    - caret placeholder while the caption is empty;
    - caption and capsule keep their fill and fade only their rings;
    - dots tween to `ALU_CARD.wave`;
    - row label stays 聆听中 / 整理中;
    - the style chip is hidden;
    - the `.ns-lab-light` overrides become real classes on the row's muted text and close button.
  - Delete the tone and header looks, `TONE_*`, `HEADER_MIN_W`, the `CARD` record, `useLab`/`labActive`, and the 交给 X label path.
  - A change in `flip_refused` (not its first value) plays a 260 ms horizontal shake on the capsule: `translateX` 0 → -4 → 4 → -2 → 0 px.
  - `AgentPanel` always renders `ns-alu`.
  - The `?agent` dev loop shows: dictation listening → flip → agent card (new conversation) → send → panel; then a second round continuing with `agent_earlier`; then a refused flip.

- [ ] **Step 4: Verify.**
  - Run `node src/lib/agentCard.test.ts` and `pnpm build`. Expected: pass.
  - Then in the browser pane at `/overlay.html?agent=N` (800×520, crops of the pane only, never the desktop), check:
    - the flip frames don't let the desktop show through;
    - the card → panel handoff is white to white;
    - the continued round shows the earlier line;
    - the refused flip shakes.

- [ ] **Step 5: Commit.** `feat(agents): an agent press is an Aluminium card that becomes the panel`

---

### Task 5: Check it in the real app

- [ ] Run `pnpm tauri dev` (the user's running instance on :15420 counts) and try four things:
  - dictation press in a text field → tap right Shift → card appears; release → panel opens and the task runs;
  - press outside a text field (agent) → tap right Shift → dictation; release → text pasted;
  - type Shift+A while listening → no flip;
  - IME stays on its mode through a flip.
- [ ] Run `cargo test --manifest-path src-tauri/Cargo.toml`, every `node src/lib/*.test.ts`, and `pnpm build`. Expected: all green.
- [ ] Commit any fix found, each with its test first.
