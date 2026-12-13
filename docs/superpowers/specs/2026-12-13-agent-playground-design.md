# Agent playground in onboarding — design

Date: 2026-12-13 · Branch: feat/agent-mode · Mockup: `.superpowers/brainstorm/589-1797098709/content/playground-v3.html` (git-ignored; Space stands in for the hotkey)

## Intent

New users need to bind an agent and learn the ways to use it. Onboarding already teaches dictation (the "try" step) and the style keys 1–4 are taught elsewhere, so this work teaches **only the agent**. It has to stay restrained (no filler text) and still be a really good experience.

The user ruled out practising in the real environment, because an agent acting for real could damage the user's own files. Instead there is a **playground**: staged, harmless scenes the user acts in with the real hotkey and the real capsule. The agent's work is scripted.

## Goals

- A **bind** step: pick an installed agent (Claude Code / Codex / Pi) and get it ready. Skippable, and it can be done later in Settings.
- A **playground** step with three beats, each teaching one move by doing it:
  1. **Summon anywhere, for anything.** Press the hotkey where there is no text box, and what you say goes to the agent. Three examples of different kinds of work (organise, read, write) show its range.
  2. **Point while speaking.** Hold the hotkey first, then point while you talk; the agent knows what "this" means from where the pointer went.
  3. **Right Shift flip.** In a text box, dictate what you know; for what you don't know, tap right Shift and the agent finds out and writes the reply.
- The user hears their own words come back. The real hotkey, the real Aluminium agent card and the real agent panel all appear, so what they learn is exactly what they will see later.

## Non-goals

- Ctrl interjection and continued conversations. These are taught in context the first time they apply (separate work).
- Teaching dictation or the style keys again.
- Any real agent call.

## Anti-goals (a failure even if it works)

- Anything in the playground touches the real system: an agent process starts, a file changes, text is pasted outside the onboarding window, or history/stats get rehearsal entries.
- Explanatory captions, tips or subtitles. Each beat has exactly one task line, and that line is the only text.
- The playground can't be finished without a bound agent, or without a working ASR.

## Approaches

- **A. Staged scenes, real hotkey and real capsule (chosen).** The main window draws the scene. A rehearsal flag makes the backend route presses for that beat, run ASR for real, and hand the transcript to a scripted agent instead of a real one. It teaches the real thing and the real look, at the cost of a backend rehearsal path.
- B. Everything simulated inside the page (as in the mockup: a fake capsule drawn in the window, a stand-in key). Cheapest, but the user never presses their own hotkey or sees the real capsule, so the lesson doesn't transfer. Rejected.
- C. Practise on the real desktop with a real agent. Rejected by the user: too risky.

## Flow

`STEPS = ["theme", "asr", "llm", "try", "agent", "playground"]`. The step dots grow to 6.

### Bind step (`agent`)

- Lists the detected agents with the same statuses and actions as `settings/AgentSection.tsx` (可用 / 需要准备 / 需要 Node.js / 未安装, with the 准备 button). Reuse that section's row component and detection calls rather than copying them.
- Selecting a ready agent sets it as the default agent.
- Primary button: 继续 when an agent is ready, otherwise 跳过. Both go to the playground.
- No explanatory copy beyond the step title.

### Playground step

Layout follows the mockup:
- the step dots and 跳过 at the top;
- one task line;
- a stage (the scene) filling the rest of the window.

The capsule and the panel are the real overlay windows, not drawn in the page.

Task lines use the user's real hotkey label and trigger verb (按住 / 按一下 from `config.trigger_mode`). The key chip lights up while listening.

| Beat | Scene | Task line | Press is routed as | Scripted steps → result on stage |
|---|---|---|---|---|
| 1 | Desktop with 5 screenshots and 2 documents (周报.docx, 会议纪要.docx) | 按住 {key}，让 Agent 做点什么 — with three example chips below: 「把截图收进一个文件夹」「周报里写了什么」「写一封明天请假的邮件」 | agent | Each example is a different kind of work. Organise: 找到 5 张截图 → 新建文件夹「截图」 → 移动 5 个文件, and the screenshots fly into a new folder. Read: 打开「周报.docx」 → 读完 3 页, with the file highlighted and a summary as the answer. Write: 起草邮件 → 保存到桌面, and a new 请假邮件.txt appears. |
| 2 | Three potted plants. **First a demo plays the move in its real order:** the key chip goes down, a dimmed agent card drawn in the page (not the real overlay) hears 「这是什么」, a ghost cursor glides to the middle plant and circles it with the same orange trail, then the key comes up and the card closes. Presses are ignored while it plays. | 按住 {key}，指着一盆植物问「这是什么」 | agent, pointer capture on | 看你指的位置 → 识别植物; the plant the pointer dwelt on longest is outlined, and the answer names it |
| 3a | Chat window: a friend asks 「周六爬山还去吗？几点出发？」; reply box focused | 按住 {key} 回复他：你开车，八点去接他们 | dictation | A real reply is spoken loosely (e.g. 「去啊，那个我开车吧，嗯早上八点我去小区门口接你们」) and lands polished in the box, then is sent as a bubble. The friend replies 「太好了！那天会下雨吗？要带外套吗？」, something the user can't answer from memory. |
| 3b | Same chat, with that new question | 再按住 {key}，轻点 右 Shift，让 Agent 查好帮你回 | dictation, flip enabled | While listening, the 右 Shift chip pulses until tapped; the capsule turns into the white agent card. 查询周六天气 → 起草回复; the drafted reply appears in the box |

**Within a beat**
- The panel shows the user's **actual transcript** as the instruction.
- The scripted steps run with the real panel's step and shimmer styles, then a fixed answer for that beat.
- A green check shows on the stage, the panel folds away, and after about 3.8 s the next beat starts.
- Beats 2 and 3: whatever the user said, the beat's scripted outcome plays. The task line tells them what to say, so off-script words still make sense as an instruction.
- Beat 1: the transcript is matched to one of the three examples by keywords (截图/文件夹 · 周报 · 请假/邮件; the first match wins). If nothing matches, the agent gives one in-world scripted reply naming what it can do here (e.g. 「在这里我能整理截图、读周报，或者写一封邮件。」) and the beat stays. After each example its chip turns green and 跳过 becomes 下一步; the beat ends on 下一步 or when all three are done.

**Beat 3 is two phases, so the flip has a reason**
- 3a is a real reply worth dictating: the user knows the answer. 3b is a question they can't answer, so they hand the same box to the agent with one tap of right Shift.
- Dictated text goes into the scene's reply box. It is delivered to the main window, not pasted.
- In 3b, releasing without flipping just adds the words to the box, and the phase stays so the user can try again.
- Flipping back and forth works as it does in the real app.

**End screen**
- "Agent 准备好了", three move chips ({key} 不在输入框时 · 边说边指 · 右 Shift 随时切换), and 开始使用 to finish onboarding.

**Without a bound agent**
- The card and panel show the name "Agent".
- Everything else is the same.

**ASR failure or empty transcript**
- The capsule shows its normal error state.
- The beat stays, so the user can press again.
- 跳过 is always available.

## Mechanism (decided)

**Rehearsal mode on the backend**
- Command `set_rehearsal(beat: Option<u8>)`. It is set while the playground step is showing and cleared when the user leaves it, finishes onboarding, or the main window hides.
- While it is set, `begin_recording` skips the normal scene detection and uses the beat's route:
  - beats 1–2: agent card, pointer capture on;
  - beat 3: dictation, with `set_flip_enabled(true)` even if no agent is ready.
- On finish, ASR runs as usual; agent-bound transcripts are not polished.
- The result is sent to the frontend as a `rehearsal-heard { beat, text, agent: bool }` event. It is never sent to an `AgentRuntime`, never pasted, and never written to history or daily stats.

**The scripted agent**
- Lives in one TS module, `src/lib/rehearsal.ts`, in the main window: beat definitions, step labels, answers, and the pure functions for advancing beats, matching examples and picking the pointed item.
- The main window plays it: it builds `AgentView` frames and pushes them to the real panel through a `rehearsal_show` command (and `rehearsal_close`), while animating the stage in step. The overlay needs no rehearsal awareness.

**Pointer**
- The real pointer capture and trail run as in a real agent press. This is harmless and shows the real visual.
- The main window decides which plant was meant from pointer dwell over the stage during listening. That choice must reach the panel before the answer step.

**Browser preview**
- The browser preview gets a `?playground` entry, like `?onboarding`.
- The mock in `src/lib/tauri/mock.ts` simulates the hotkey there, so the step renders and plays without the backend.

## Left to the builder

- Exact names beyond `rehearsal-heard`, `set_rehearsal`, `rehearsal_show` and `rehearsal_close`.
- Stage art. Keep it in the app's visual language (Aluminium surfaces, the app's fonts); the mockup is the reference for layout and timing, not for art.
- Animation timing, within the mockup's rhythm (step every ~0.9 s, about 3.8 s before the next beat).

## Testing

- Rust: the beat→route decision is a pure function with a unit test per beat. Add a test that a rehearsal finish never reaches the agent runtime, the paste path or history.
- TS: `rehearsal.test.ts` (plain-assert script) covering beat advance and skip, beat 1 keyword matching (each example, and no match), plant pick from dwell (ties → first), beat 3a→3b on a dictation release, and a 3b dictation release keeping the phase.
- Browser pane: `?playground` plays all three beats and the end screen.
- Real app (the user does this): the hotkey in beats 1–2 shows the Aluminium card; beat 3 flips; nothing is pasted outside onboarding; no history entries appear.
