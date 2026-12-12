import { ALU_CARD, cardTitle } from "./agentCard.ts";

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

console.log("agentCard ok");
