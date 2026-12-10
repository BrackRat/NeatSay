/**
 * Pure pieces of the live caption: how new recognised text relates to what is
 * shown, how fast the glyph line moves, and where its sound sits in time.
 */

/** Characters `prev` and `next` share from the start. */
export function commonPrefix(prev: readonly string[], next: readonly string[]): number {
  let i = 0;
  while (i < prev.length && i < next.length && prev[i] === next[i]) i++;
  return i;
}

/**
 * Speed of the glyph line, px/ms. It flows with the waveform (`v0`), and speeds
 * up smoothly (to 3×) while the line's end runs past 60% of the waveform.
 */
export function lineSpeedTarget(v0: number, ahead: number, width: number): number {
  const over = Math.max(0, Math.min(1, (ahead - width * 0.6) / (width * 0.3)));
  return v0 * (1 + 2 * over * over);
}

/** How long recognised text lags the voice it came from. */
export const RECOGNITION_LAG_MS = 420;

/**
 * When the newest text was spoken, on the page clock: `audioEndMs` (a position
 * in the recording) when the server gives it, else the arrival time less the lag.
 * Never earlier than the previous text's end.
 */
export function spokenAt(
  receivedAt: number,
  recordingStartedAt: number,
  audioEndMs: number | null | undefined,
  cursor: number,
): number {
  const t = audioEndMs != null ? recordingStartedAt + audioEndMs : receivedAt - RECOGNITION_LAG_MS;
  return Math.max(cursor, Math.min(t, receivedAt));
}
