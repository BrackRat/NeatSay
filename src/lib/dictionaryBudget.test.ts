import { hotwordLimit, overflowCount, showOverflowDot } from "./dictionaryBudget.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

assertEq(hotwordLimit("doubao"), 5000, "doubao limit");
assertEq(hotwordLimit("deepgram"), 100, "deepgram limit");
assertEq(hotwordLimit("zhipu"), 100, "zhipu limit");
assertEq(hotwordLimit("openai"), null, "no limit elsewhere");

assertEq(overflowCount(5000, 5000), 0, "exactly at the limit");
assertEq(overflowCount(5003, 5000), 3, "over the limit");
assertEq(overflowCount(9999, null), 0, "no limit");

assertEq(showOverflowDot(0, 0), false, "nothing over");
assertEq(showOverflowDot(3, 0), true, "new overflow");
assertEq(showOverflowDot(3, 3), false, "seen");
assertEq(showOverflowDot(5, 3), true, "grew since seen");
assertEq(showOverflowDot(2, 3), false, "shrank since seen");

console.log("dictionaryBudget ok");
