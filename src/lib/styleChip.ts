import type { StyleSource } from "./types.ts";

/** Text of the capsule's style chip: "精炼要点 · 微信" when an app rule chose it. */
export function chipText(label: string, source: StyleSource, appName: string | null): string {
  return source === "app" && appName ? `${label} · ${appName}` : label;
}

/** The "1–4 切换风格" hint shows for the first three dictations with digit keys on. */
export function shouldShowDigitHint(count: number, enabled: boolean): boolean {
  return enabled && count < 3;
}

export const DIGIT_HINT_KEY = "ns.styleHintCount";
