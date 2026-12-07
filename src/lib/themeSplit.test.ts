import {
  SPLIT_POSITIONS,
  computeDiagonalGeometry,
  targetSplitPosition,
} from "./themeSplit.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) {
    throw new Error(`Assertion failed: ${msg}`);
  }
}

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed (${msg}): expected ${String(expected)}, got ${String(actual)}`);
  }
}

// 1. Full dark: completely covers viewport, blade invisible
const fullDark = computeDiagonalGeometry(SPLIT_POSITIONS.FULL_DARK);
assert(fullDark.topPct > 100 && fullDark.bottomPct > 100, "FULL_DARK exceeds 100% on both edges");
assertEq(fullDark.bladeVisibility, 0, "FULL_DARK hides diagonal blade");

// 2. Full light: completely off-screen left, blade invisible
const fullLight = computeDiagonalGeometry(SPLIT_POSITIONS.FULL_LIGHT);
assert(fullLight.topPct < 0 && fullLight.bottomPct < 0, "FULL_LIGHT is < 0% on both edges");
assertEq(fullLight.bladeVisibility, 0, "FULL_LIGHT hides diagonal blade");

// 3. Center split
const center = computeDiagonalGeometry(SPLIT_POSITIONS.CENTER);
assertEq(center.topPct, 57, "CENTER topPct");
assertEq(center.bottomPct, 43, "CENTER bottomPct");
assertEq(center.bladeVisibility, 1, "CENTER blade fully visible");
assertEq(center.svgX1, 570, "CENTER svgX1");
assertEq(center.svgX2, 430, "CENTER svgX2");

// 4. Peek states show a corner slice
const peekDark = computeDiagonalGeometry(SPLIT_POSITIONS.PEEK_DARK);
assert(peekDark.topPct > 0 && peekDark.bottomPct < 0, "PEEK_DARK reveals top-left dark slice");
assert(peekDark.bladeVisibility > 0, "PEEK_DARK blade visible");

const peekLight = computeDiagonalGeometry(SPLIT_POSITIONS.PEEK_LIGHT);
assert(peekLight.topPct > 100 && peekLight.bottomPct < 100, "PEEK_LIGHT reveals bottom-right light slice");
assert(peekLight.bladeVisibility > 0, "PEEK_LIGHT blade visible");

// 5. All 9 (selected, hovered) combinations
assertEq(targetSplitPosition(null, null), SPLIT_POSITIONS.CENTER, "null + null -> CENTER");
assertEq(targetSplitPosition(null, "dark"), SPLIT_POSITIONS.HOVER_DARK, "null + dark -> HOVER_DARK");
assertEq(targetSplitPosition(null, "light"), SPLIT_POSITIONS.HOVER_LIGHT, "null + light -> HOVER_LIGHT");

assertEq(targetSplitPosition("dark", null), SPLIT_POSITIONS.FULL_DARK, "dark + null -> FULL_DARK");
assertEq(targetSplitPosition("dark", "dark"), SPLIT_POSITIONS.FULL_DARK, "dark + dark -> FULL_DARK");
assertEq(targetSplitPosition("dark", "light"), SPLIT_POSITIONS.PEEK_LIGHT, "dark + light -> PEEK_LIGHT");

assertEq(targetSplitPosition("light", null), SPLIT_POSITIONS.FULL_LIGHT, "light + null -> FULL_LIGHT");
assertEq(targetSplitPosition("light", "light"), SPLIT_POSITIONS.FULL_LIGHT, "light + light -> FULL_LIGHT");
assertEq(targetSplitPosition("light", "dark"), SPLIT_POSITIONS.PEEK_DARK, "light + dark -> PEEK_DARK");

console.log("themeSplit.test.ts: all checks passed");
