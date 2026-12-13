import type { ProviderId } from "./types.ts";

/** Words a speech provider takes as hotwords; null when there is no hard limit. */
export function hotwordLimit(asrProvider: ProviderId): number | null {
  if (asrProvider === "doubao") return 5000;
  if (asrProvider === "deepgram" || asrProvider === "zhipu") return 100;
  return null;
}

/** Words past the limit. The dictionary is stored newest first, so these are the oldest. */
export function overflowCount(wordCount: number, limit: number | null): number {
  return limit == null ? 0 : Math.max(0, wordCount - limit);
}

export const OVERFLOW_SEEN_KEY = "ns-dictionary-overflow-seen";

/** The red dot on 词典: shown until the page is viewed, and again if the overflow grows. */
export function showOverflowDot(overflow: number, seen: number): boolean {
  return overflow > 0 && overflow > seen;
}
