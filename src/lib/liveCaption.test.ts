import { commonPrefix, lineSpeedTarget, spokenAt, RECOGNITION_LAG_MS } from "./liveCaption.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

const chars = (s: string) => Array.from(s);

// A revision keeps the shared start.
assertEq(commonPrefix(chars("明天下午三点和产品主"), chars("明天下午三点和产品组开")), 9, "revision prefix");
assertEq(commonPrefix([], chars("好")), 0, "empty prefix");
assertEq(commonPrefix(chars("好的"), chars("好的")), 2, "same text");
assertEq(commonPrefix(chars("👍好"), chars("👍不")), 1, "surrogate pair is one char");

// Line speed: the waveform's until 60%, then up to 3× at 90%.
assertEq(lineSpeedTarget(1, 50, 100), 1, "short line");
assertEq(lineSpeedTarget(1, 60, 100), 1, "at 60%");
assertEq(lineSpeedTarget(1, 90, 100), 3, "at 90%");
assertEq(lineSpeedTarget(1, 200, 100), 3, "capped at 3x");
const mid = lineSpeedTarget(1, 75, 100);
assertEq(mid > 1 && mid < 3, true, "in between");

// Timing: server position when known, else arrival minus the lag; never backwards, never ahead.
assertEq(spokenAt(5000, 1000, 3000, 0), 4000, "server position");
assertEq(spokenAt(5000, 1000, null, 0), 5000 - RECOGNITION_LAG_MS, "arrival minus lag");
assertEq(spokenAt(5000, 1000, null, 4800), 4800, "never before the cursor");
assertEq(spokenAt(5000, 1000, 9000, 0), 5000, "never after arrival");

console.log("liveCaption ok");
