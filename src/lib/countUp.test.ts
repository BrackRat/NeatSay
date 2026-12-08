import { COUNT_MS, countFrame } from "./countUp.ts";

function check(cond: boolean, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

// Starts at the old value and lands exactly on the new one.
check(countFrame(306, 1000, 0) === 306, "starts at old value");
check(countFrame(306, 1000, COUNT_MS) === 1000, "ends at new value");
check(countFrame(306, 1000, COUNT_MS + 500) === 1000, "stays at new value");

// Passes through intermediate whole values, rising monotonically.
const seen: number[] = [];
for (let ms = 0; ms <= COUNT_MS; ms += 16) seen.push(Math.round(countFrame(306, 1000, ms)));
for (let i = 1; i < seen.length; i++) check(seen[i] >= seen[i - 1], `monotonic at ${i}`);
check(seen.some((n) => n > 306 && n < 1000), "has intermediate values");
check(new Set(seen).size > 20, "shows many intermediate values");

// Counting down works too.
check(countFrame(50, 10, COUNT_MS) === 10, "counts down to target");
check(countFrame(50, 10, COUNT_MS / 2) < 50, "counts down midway");

console.log("countUp ok");
