# Agent capsule: Aluminium card and right-Shift flip

## Why

One hotkey press is routed by the scene: to dictation (words typed into the focused field) or to the agent. When the guess is wrong (focus landed in a text field by accident, or the user meant to ask the agent), the user had no way to correct it, and the capsule looked the same in both modes, so they often couldn't tell which one they were in. The agent capsule should read as the start of a conversation, the seed of the agent panel: in the same family as dictation, but different in structure and colour.

## Goals

- A tap of **right Shift** while listening switches dictation ↔ agent. It works any number of times before release.
- The agent capsule looks different at a glance and becomes the agent panel without a jump.
- The agent's whole surface (card and panel) uses the app's **Aluminium** light palette (`--bg #F3F4F6`, `--mod #FFFFFF`, `--ink #141517`, `--ink-3 #6E737D`, `--acc #FF5A1F`). Dictation stays Obsidian.

Non-goals: no new setting for the flip key; no theme choice for the agent; the dictation capsule doesn't change.

Anti-goals (a failure even if it works):
- Right Shift leaks to the focused app, or toggles the IME between 中/英.
- Flipping restarts the caption or loses the words already said.
- The card flashes the desktop through while it changes shape.

## Approaches considered

1. **声色 (tone):** same shape, the dots and ring turn warm. Smallest change; colour alone was too subtle.
2. **合卡 (merged card), picked:** in agent mode the caption drops into one card with the capsule row, under a title row. It reads as a message being written to the agent and grows straight into the panel.
3. **抬头 (header):** the capsule takes the panel header's layout (wider, name first, "新对话/继续对话"). Clear, but it changes what the dictation row means.

The user picked 合卡 and asked for a difference in design as well as colour, then chose Aluminium as the agent's look.

## Design

### The flip (right Shift)

- Acts only while listening (recording, before release), and only on a clean tap: down then up with no other key in between. It's ignored if right Shift was already down when the hotkey was pressed.
- The low-level hook (`platform/windows/hotkey.rs`) swallows both the down and the up of that tap. Outside listening, right Shift passes through untouched.
- On a flip, `route_agent_press` is overridden. To agent: build the `AgentJob` as a press routed to the agent would (cwd, prewarm, interjection when the agent is busy) and start the attention capture from the flip time. To dictation: drop the job and stop that capture. The recording, its audio and the live caption carry on.
- If no agent is ready, the flip does nothing. The capsule shakes once (the existing error nudge), with no text.
- The style chip belongs to dictation. It hides in agent mode and comes back on flipping back.

### The agent card (overlay)

From the lab (`src/overlay/lab/`, the look `join`, colour `light`):
- **Shape:** the caption and the capsule merge into one card. The gap closes to 0, the card's corners go 12 → 16 px (the panel's), and a hairline sits above the capsule row.
- **Title row (34 px):** chat glyph in accent, agent name (medium weight), then muted 新对话 or 继续对话 (continuing the same session).
- **Earlier turn:** when continuing, the last question shows in faint text under the title, one line, truncated.
- **Before any words:** a blinking accent caret holds the caption's place.
- The capsule row keeps its dictation meaning (聆听中 / 整理中, timer, ×). Its dots use Aluminium ink.
- **Motion:** the caption and the capsule keep their fill throughout and only their rings fade (no see-through frames). Colours tween over 0.24 s, height and radius over 0.3–0.34 s on the app's easing.

### The panel in Aluminium

`AgentPanel` takes its colours from CSS tokens (`--ap-*` on `[data-ns-panel]`, `globals.css`). Obsidian is the default set; `.ns-alu` is Aluminium. In the real build the agent panel always uses `.ns-alu`. The handoff starts from the merged card's rect, so the card turns into the panel white to white.

### Backend payload

`OverlayPayload` gains `agent_continuing: bool` (true when the job will go to an existing session) and `agent_earlier: Option<String>` (that session's last instruction). A flip pushes a new payload with `agent_target` set or cleared.

## Left to the builder

- Whether the flip arrives as its own hotkey event or as a branch in the existing dispatch.
- Window sizing for the taller card (the overlay already sizes for the caption plus the capsule).
- Moving the lab-only paths in `OverlayApp.tsx` into the real component once the card ships, then deleting `src/overlay/lab/` and the tone/header looks.
