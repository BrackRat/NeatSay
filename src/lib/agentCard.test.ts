import { ALU_CARD, cardTitle, refusalStep } from "./agentCard.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

assertEq(cardTitle(false), "新对话", "a new conversation");
assertEq(cardTitle(true), "继续对话", "a continued conversation");
assertEq(ALU_CARD.bg, "#FFFFFF", "Aluminium card");
assertEq(ALU_CARD.accent, "#FF5A1F", "Aluminium accent");
assertEq(ALU_CARD.text, "#141517", "Aluminium ink");

// Only listening payloads carry the real refusal counter; others default to 0.
let seen: number | undefined;
const step = (state: string, n: number | undefined) => {
  const r = refusalStep(seen, state, n);
  seen = r.seen;
  return r.shake;
};
assertEq(step("listening", 0), false, "first value is only remembered");
assertEq(step("listening", 1), true, "a refusal shakes");
assertEq(step("polishing", 0), false, "a default 0 elsewhere is ignored");
assertEq(step("hidden", 0), false, "hidden is ignored");
assertEq(step("listening", 1), false, "the next press with the same counter does not shake");
assertEq(step("listening", 2), true, "another refusal shakes");
assertEq(step("listening", 0), false, "a lower counter is a fresh run");
assertEq(step("listening", undefined), false, "no counter, no shake");

console.log("agentCard ok");
