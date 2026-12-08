import { COUNT_MS, chaseTurns, countFrame, targetTurns } from "./countUp.ts";
import { intDigits, rollColumns } from "./rollingDigits.ts";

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
const rest = (v: number, decimals = 0) => read(targetTurns(v, decimals, decimals + intDigits(v)), decimals);

/** Runs the counter like useOdometer at 60 fps; returns each frame's counted value and wheels. */
function run(from: number, to: number, decimals = 0) {
  const places = decimals + intDigits(Math.max(from, to));
  let turns = targetTurns(from, decimals, places);
  const frames: { shown: number; turns: number[] }[] = [];
  for (let ms = 16; ms <= COUNT_MS + 1000; ms += 16) {
    const shown = countFrame(from, to, ms);
    turns = chaseTurns(turns, targetTurns(shown, decimals, places), 16);
    frames.push({ shown, turns });
  }
  return frames;
}

check(rest(306) === "306", "306");
check(rest(1000) === "1,000", "1000 with grouping");
check(rest(54596) === "54,596", "54596 with grouping");
check(rest(1.6, 1) === "1.6", "one decimal");
check(rest(12.3, 1) === "12.3", "two int digits and a decimal");

// Counting up 2,051 → 54,596: real counting, every wheel only ever rolls forward,
// and the ten-thousands wheel stays at 0 until the count reaches 10,000.
const up = run(2051, 54596);
for (let i = 1; i < up.length; i++) {
  check(up[i].shown >= up[i - 1].shown, `count rises at frame ${i}`);
  for (let p = 0; p < 5; p++) check(up[i].turns[p] >= up[i - 1].turns[p], `wheel ${p} rolls forward at frame ${i}`);
  if (up[i].shown < 10_000) check(up[i].turns[4] === 0, `no leading digit before 10,000 (frame ${i})`);
}
check(up.some((f) => f.shown > 12_000 && f.shown < 13_000), "passes through 12,xxx");
check(read(up[up.length - 1].turns, 0) === "54,596", "lands on 54,596");
// High places roll through intermediate positions rather than snapping.
check(up.some((f) => f.turns[3] % 1 > 0.2 && f.turns[3] % 1 < 0.8), "thousands wheel is seen mid-roll");

// Counting down 54,596 → 2,051: wheels only roll back, the number shortens only below 10,000.
const down = run(54596, 2051);
for (let i = 1; i < down.length; i++) {
  for (let p = 0; p < 5; p++) check(down[i].turns[p] <= down[i - 1].turns[p], `wheel ${p} rolls back at frame ${i}`);
  if (down[i].shown >= 10_000) check(down[i].turns[4] >= 1, `still five digits above 10,000 (frame ${i})`);
}
check(read(down[down.length - 1].turns, 0) === "2,051", "lands on 2,051");

console.log("rollingDigits ok");
