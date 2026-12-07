import { chipText, shouldShowDigitHint } from "./styleChip.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

assertEq(chipText("精炼要点", "app", "微信"), "精炼要点 · 微信", "app rule shows app name");
assertEq(chipText("精炼要点", "manual", "微信"), "精炼要点", "manual choice hides app name");
assertEq(chipText("自然书面", "default", null), "自然书面", "default shows label only");
assertEq(chipText("自然书面", "app", null), "自然书面", "app source without name shows label");

assertEq(shouldShowDigitHint(2, true), true, "hint shown for first 3 sessions");
assertEq(shouldShowDigitHint(3, true), false, "hint hidden after 3 sessions");
assertEq(shouldShowDigitHint(0, false), false, "hint hidden when keys disabled");

console.log("styleChip.test.ts: all checks passed");
