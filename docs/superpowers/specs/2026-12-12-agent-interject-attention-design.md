# Agent mode: interject, visible continuation, pointer attention

## Why
While an agent works, the user notices it misheard ("Data" vs "Date") and wants to steer it by
voice, the same way they started it. And "this one" while pointing should mean something:
what the user's mouse did while speaking is context the model can use.

## Decided with the user
- **Interject.** A Ctrl press-and-release while the agent is still working sends the new words
  as an interjection to the same session. The running turn is stopped first (ACP has no way to
  add a message mid-turn), then the new prompt goes out with the full conversation behind it.
  Which presses go to the agent is the same rule as starting a task: not in a text field.
- **Continuation is visible.** Follow-up tasks in the same folder already reuse the session;
  the panel now shows the earlier turns above the current one, so the user can scroll up.
- **Attention is behaviour, not gestures.** No circle detection. Every agent press captures the
  screen and the pointer's path while speaking. The model gets a short text note with file
  paths and decides itself whether to look (files + note, approach A below).
- **Restrained display.** While holding Ctrl, a faint, short tail follows the pointer and fades
  within about half a second; on release the area it covered glows softly once and fades. The
  instruction bubble in the panel gets a small thumbnail of that area.

## Approaches (attention delivery)
- **A, chosen: files + a note.** `screen.png`, `trail.png` (path drawn on), `trail.json` in a
  temp folder; one text block in the prompt names them and describes where the pointer was.
  Works with every agent that reads files; no new dependency.
- B: a built-in MCP tool served by NeatSay. Cleanest semantics, but an MCP server inside the
  app (exe size) and uneven ACP support for it.
- C: image blocks in every prompt. Against "let the model decide"; tokens every time.

## Constraints
No exe growth beyond code (the `png` crate and GDI are already in); temp files on C: are
cleaned (older than an hour on each capture, all at start); macOS stubs do nothing; no filler
text in the UI; native cursor.

## Shape
- `attention.rs` (OS-independent, tested): trail samples, summary (bounding box, where it
  dwelt, a coarse position word), downscale, anti-aliased stroke rasteriser, PNG files, note
  text, thumbnail, cleanup selection.
- Platform: cursor position, monitor capture under a point, and a native click-through layered
  window for the tail (sized to what it draws, so each frame is small).
- Runtime: a run that finds the agent busy cancels it and waits for it to end, then runs in the
  same session. The session slot keeps finished turns (capped), handed to the next view as
  `earlier`.
- Panel: earlier turns render statically above the current bubble; a cancelled one is marked;
  the bubble carries the thumbnail.

## Left to the builder
Exact stroke colours and timings within "faint, under half a second"; how many earlier turns
are kept (a handful) and how long their timelines are.
