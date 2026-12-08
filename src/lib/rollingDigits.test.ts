import { countFrame } from "./countUp.ts";
import { intDigits, rollColumns, wheelTurns } from "./rollingDigits.ts";

function check(cond: boolean, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

/** What the counter reads when every wheel is at rest. */
function read(turns: number[], decimals: number): string {
  return rollColumns(turns, decimals)
    .filter((c) => c.on > 0)
    .map((c) => (c.kind === "sep" ? c.ch : String(Math.round(c.pos) % 10)))
    .join("");
}

/** Wheels tweened `frac` of the way from one value to another, as the hook does. */
function between(from: number, to: number, decimals: number, frac: number): number[] {
  const a = wheelTurns(from, decimals);
  const b = wheelTurns(to, decimals);
  const n = Math.max(a.length, b.length);
  return Array.from({ length: n }, (_, p) => (a[p] ?? 0) + ((b[p] ?? 0) - (a[p] ?? 0)) * frac);
}

check(intDigits(0) === 1 && intDigits(9) === 1 && intDigits(10) === 2 && intDigits(1000) === 4, "intDigits");
check(wheelTurns(54596, 0).join() === "54596,5459,545,54,5", "turns per place");

check(read(wheelTurns(306, 0), 0) === "306", "306");
check(read(wheelTurns(1000, 0), 0) === "1,000", "1000 with grouping");
check(read(wheelTurns(54596, 0), 0) === "54,596", "54596 with grouping");
check(read(wheelTurns(1.6, 1), 1) === "1.6", "one decimal");
check(read(wheelTurns(12.3, 1), 1) === "12.3", "two int digits and a decimal");

// Switching 3,287 → 54,596: every wheel, high places included, is between figures mid-roll.
const mid = rollColumns(between(3287, 54596, 0, 0.5), 0).filter((c) => c.kind === "digit");
for (const c of mid) {
  check(c.kind === "digit" && Math.abs(c.pos - Math.round(c.pos)) > 1e-6, `place ${c.kind === "digit" ? c.place : "?"} rolls`);
}
// The new ten-thousands wheel grows in as it leaves 0.
const lead = rollColumns(between(3287, 54596, 0, 0.1), 0)[0];
check(lead.kind === "digit" && lead.place === 4 && lead.on > 0 && lead.on < 1, "leading wheel grows in");

// Counting down collapses the leading wheel again.
check(read(between(54596, 3287, 0, 1), 0) === "3,287", "counts down to 3,287");

// The shared ease lands exactly on the target.
check(countFrame(306, 1000, 5000) === 1000, "ease lands on target");

console.log("rollingDigits ok");
