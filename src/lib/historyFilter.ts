import type { HistoryItem } from "./types.ts";

export type HistoryFilterMode = "all" | "today" | "7d" | "failed";

export interface IndexedHistoryItem {
  item: HistoryItem;
  timestampMs: number;
  dayKey: string;
  dayLabel: string;
  timeText: string;
  durationText: string;
  charCount: number;
  searchText: string;
  rawSearchText: string;
  hasDiff: boolean;
}

export interface HighlightSegment {
  text: string;
  hit: boolean;
}

function formatDuration(ms: number): string {
  const sec = Math.max(0.1, ms / 1000);
  return sec < 60
    ? `${sec.toFixed(1)}s`
    : `${Math.floor(sec / 60)}m${Math.round(sec % 60)}s`;
}

function localDayStartMs(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

function formatDayInfo(date: Date, startOfTodayMs: number): { dayKey: string; dayLabel: string } {
  if (Number.isNaN(date.getTime())) {
    return { dayKey: "earlier", dayLabel: "更早" };
  }
  const y = date.getFullYear();
  const m = date.getMonth() + 1;
  const d = date.getDate();
  const dayKey = `${y}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
  const diffDays = Math.round((startOfTodayMs - localDayStartMs(date)) / 86_400_000);
  if (diffDays === 0) return { dayKey, dayLabel: "今天" };
  if (diffDays === 1) return { dayKey, dayLabel: "昨天" };
  return { dayKey, dayLabel: `${m}月${d}日` };
}

function formatTimeText(date: Date): string {
  if (Number.isNaN(date.getTime())) return "";
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

/** Precompute search strings, timestamps, and formatted labels once per history snapshot. */
export function indexHistoryItems(
  history: readonly HistoryItem[],
  now: Date = new Date()
): IndexedHistoryItem[] {
  const startOfTodayMs = localDayStartMs(now);
  return history.map((item) => {
    const d = new Date(item.created_at);
    const timestampMs = Number.isNaN(d.getTime()) ? 0 : d.getTime();
    const { dayKey, dayLabel } = formatDayInfo(d, startOfTodayMs);
    // A rewrite's "before" is the selected text; its raw_text is the spoken instruction.
    const before = item.rewrite_source ?? item.raw_text ?? "";
    const rawTrimmed = before.trim();
    const polishedTrimmed = item.polished_text?.trim() ?? "";
    const isFailed = item.status === "failed";
    const textForCount = isFailed ? item.raw_text ?? "" : item.polished_text ?? "";

    return {
      item,
      timestampMs,
      dayKey,
      dayLabel,
      timeText: formatTimeText(d),
      durationText: formatDuration(item.duration_ms),
      charCount: Array.from(textForCount).length,
      searchText: `${item.polished_text ?? ""}\n${item.raw_text ?? ""}\n${item.rewrite_source ?? ""}`.toLowerCase(),
      rawSearchText: `${before}\n${item.rewrite_source ? item.raw_text ?? "" : ""}`.toLowerCase(),
      hasDiff: !isFailed && item.agent == null && rawTrimmed.length > 0 && rawTrimmed !== polishedTrimmed,
    };
  });
}

/** Split a search query into deduplicated lowercase tokens. */
export function parseSearchTokens(query: string): string[] {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) return [];
  const parts = trimmed.split(/\s+/);
  return Array.from(new Set(parts.filter(Boolean)));
}

/** Filter pre-indexed history items by quick filter and multi-keyword AND match. */
export function filterIndexedHistory(
  indexed: readonly IndexedHistoryItem[],
  tokens: readonly string[],
  filter: HistoryFilterMode,
  now: Date = new Date()
): IndexedHistoryItem[] {
  const startOfTodayMs = localDayStartMs(now);
  const sevenDaysAgoMs = startOfTodayMs - 6 * 86_400_000;

  return indexed.filter((entry) => {
    if (filter === "failed" && entry.item.status !== "failed") return false;
    if (filter === "today" && entry.timestampMs < startOfTodayMs) return false;
    if (filter === "7d" && entry.timestampMs < sevenDaysAgoMs) return false;
    for (let i = 0; i < tokens.length; i++) {
      if (!entry.searchText.includes(tokens[i])) return false;
    }
    return true;
  });
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Split text into highlighted and non-highlighted spans without mutating original casing. */
export function splitHighlightSegments(
  text: string,
  tokens: readonly string[]
): HighlightSegment[] {
  if (!text || tokens.length === 0) {
    return text ? [{ text, hit: false }] : [];
  }
  const sorted = Array.from(new Set(tokens.filter(Boolean)))
    .sort((a, b) => b.length - a.length)
    .map(escapeRegExp);
  if (sorted.length === 0) {
    return [{ text, hit: false }];
  }
  const re = new RegExp(`(${sorted.join("|")})`, "gi");
  const parts = text.split(re);
  const out: HighlightSegment[] = [];
  for (let i = 0; i < parts.length; i++) {
    const part = parts[i];
    if (!part) continue;
    out.push({ text: part, hit: i % 2 === 1 });
  }
  return out;
}
