import {
  DEFAULT_TYPING_CPM,
  EN_PASSAGES,
  MAX_TYPING_CPM,
  MIN_TYPING_CPM,
  ZH_PASSAGES,
  evaluateTyping,
  expectedKeyCode,
  pickPassage,
  resolveTypingCpm,
} from "./typingGame.ts";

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

// 1. resolveTypingCpm defaults, rounding, clamping
assertEq(resolveTypingCpm(null), DEFAULT_TYPING_CPM, "null falls back to default");
assertEq(resolveTypingCpm(undefined), DEFAULT_TYPING_CPM, "undefined falls back to default");
assertEq(resolveTypingCpm(Number.NaN), DEFAULT_TYPING_CPM, "NaN falls back to default");
assertEq(resolveTypingCpm(0), MIN_TYPING_CPM, "clamps below min");
assertEq(resolveTypingCpm(999), MAX_TYPING_CPM, "clamps above max");
assertEq(resolveTypingCpm(72.6), 73, "rounds valid value");

// 2. English WPM: 250 correct chars in 60s => 50 WPM
const enTarget = "a".repeat(250);
const enMetrics = evaluateTyping(enTarget, enTarget, "en", 60_000, false);
assertEq(enMetrics.speed, 50, "en WPM calculation");
assertEq(enMetrics.accuracy, 100, "en accuracy 100%");
assertEq(enMetrics.completed, true, "en completed");
assertEq(enMetrics.benchmarkCpm, 50, "en benchmarkCpm synced");

// 3. Chinese CPM & half-width/full-width punctuation equivalence
const zhTarget = "你好，世界。";
const zhTypedHalfPunct = "你好,世界.";
const zhMetrics = evaluateTyping(zhTarget, zhTypedHalfPunct, "zh", 12_000, false);
assertEq(zhMetrics.correctChars, 6, "half-width punctuation matches full-width in zh");
assertEq(zhMetrics.accuracy, 100, "zh accuracy 100%");
assertEq(zhMetrics.speed, 30, "6 chars in 12s => 30 CPM");
assertEq(zhMetrics.completed, true, "zh completed");
assertEq(zhMetrics.benchmarkCpm, 30, "zh benchmarkCpm synced");

// 4. Composing guard & low-accuracy guard
const composingMetrics = evaluateTyping(zhTarget, zhTarget, "zh", 10_000, true);
assertEq(composingMetrics.completed, false, "isComposing prevents premature completion");
assertEq(composingMetrics.benchmarkCpm, null, "isComposing does not produce benchmarkCpm");

const lowAccTarget = "abcdefg";
const lowAccTyped = "abxxxxx"; // 2/7 = 29% < 50%
const lowAccMetrics = evaluateTyping(lowAccTarget, lowAccTyped, "en", 10_000, false);
assertEq(lowAccMetrics.completed, true, "completed even with mistakes");
assert(lowAccMetrics.accuracy < 50, "accuracy below 50%");
assertEq(lowAccMetrics.benchmarkCpm, null, "low accuracy does not overwrite benchmark");

// 5. Early division spike guard (< 500ms)
const earlyMetrics = evaluateTyping(enTarget, "abcde", "en", 200, false);
assertEq(earlyMetrics.speed, 0, "speed stays 0 before 500ms");

// 6. Passage picker & virtual keyboard mapping
assert(ZH_PASSAGES.length >= 10 && EN_PASSAGES.length >= 10, "curated passage pools populated");
for (let i = 0; i < 10; i++) {
  assert(pickPassage("zh", ZH_PASSAGES[0]) !== ZH_PASSAGES[0], "pickPassage avoids excluded zh");
  assert(pickPassage("en", EN_PASSAGES[0]) !== EN_PASSAGES[0], "pickPassage avoids excluded en");
}
assertEq(expectedKeyCode("a"), "KeyA", "lowercase letter keycode");
assertEq(expectedKeyCode("Z"), "KeyZ", "uppercase letter keycode");
assertEq(expectedKeyCode(" "), "Space", "space keycode");
assertEq(expectedKeyCode(","), "Comma", "comma keycode");
assertEq(expectedKeyCode("."), "Period", "period keycode");

console.log("typingGame.test.ts: all checks passed");
