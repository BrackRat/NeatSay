# Agent interject + attention Implementation Plan

> Executed inline (superpowers:executing-plans). Steps are RED → GREEN → commit.

**Goal:** Ctrl while the agent works interjects; the panel shows earlier turns; every agent
press hands the model a screenshot + pointer trail as files behind a short note, with a faint
live tail on screen.

**Spec:** `docs/superpowers/specs/2026-12-12-agent-interject-attention-design.md`

## Global Constraints
- No new crates (`png`, `windows-sys` GDI already present). macOS stubs are no-ops / `None`.
- Temp files under `%TEMP%\NeatSay\attention\<ms>\`; dirs older than 1 h removed on each
  capture; whole folder removed at start.
- UI: no filler text; native cursor.

## Review Focus
1. Interject while a permission ask is open: the ask is refused, the new turn runs.
2. Interject when the old run ignores cancel: the 3 s grace kills it; the new run starts a
   fresh process and must not hang.
3. Pointer never moved: note still names the screenshot, says the pointer stayed put.
4. Multi-monitor / negative coordinates: capture and trail use the monitor under the press.
5. An old run's last `on_view` (cancelled) must not overwrite the new turn's panel.

---

### Task 1: Interject routing and runtime
- `route_press`: busy + not editable → `Agent` (no `Busy` route; `after_busy_press`,
  `show_busy`, `BUSY_MESSAGE` removed if unused).
- `AgentRuntime::current_cwd() -> Option<PathBuf>`; an interjection's job uses it.
- `run_with`: when busy, `cancel()` and await idle (a `Notify` signalled when `busy` drops),
  then run. Prompt for an interjection starts with a text block marking it as one.
- Tests: route table; runtime `interjection_cancels_then_runs_in_same_session` (fake agent:
  first prompt blocks until cancel, second prompt sees the same session id).

### Task 2: Earlier turns
- `PastTurn { instruction, entries, phase, error, attention_thumb }`, `AgentView.earlier`.
- `SessionSlot.turns`, capped at 6 turns × 40 entries; pushed in `end`; copied into a reused
  session's new view. TS types + mock.
- Tests: `a_reused_session_shows_its_earlier_turns`, cap test.

### Task 3: attention.rs + platform capture
- Pure: `Trail`, `summarize`, `downscale_bgra`, `stroke` rasteriser, `note_text`,
  `thumbnail`, `stale_dirs`. Platform: `cursor_pos`, `capture_monitor_at`.
- Wiring: press routed to the agent starts a capture thread (screenshot now, cursor every
  16 ms while recording); `start_task` writes files off-thread, appends the note, sets the
  view's thumbnail.
- Tests per pure function (moved vs still, position words, AA coverage, note contents).

### Task 4: Trail layer
- Platform `trail_layer_update(points with age) / trail_layer_release(bbox) / hide`: a
  layered, click-through, topmost popup on its own thread, sized to what it draws.
- Fed by the capture thread; fades the tail (~450 ms) and glows the area once on release.

### Task 5: Panel
- Earlier turns above the current bubble (static text, collapsed tools, "已打断" mark for a
  cancelled one); thumbnail chip beside the bubble. Dev loop shows both.
- `pnpm build`, TS tests, cargo tests; browser preview check.
