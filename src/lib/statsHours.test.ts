import { hourlyTotals } from "./statsHours.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const h = (pairs: [number, number][]) => {
  const out = new Array<number>(24).fill(0);
  for (const [i, n] of pairs) out[i] = n;
  return out;
};

const none = hourlyTotals({});
assert(none.hours.length === 24 && none.hours.every((n) => n === 0) && none.peak === null, "no data");

const t = hourlyTotals({
  "2026-12-01": { count: 3, chars: 30, duration_ms: 0, hours: h([[9, 1], [14, 2]]) },
  "2026-12-02": { count: 2, chars: 20, duration_ms: 0, hours: h([[14, 1], [22, 1]]) },
  // Recorded before hourly counts existed: contributes nothing.
  "2026-11-01": { count: 9, chars: 90, duration_ms: 0 },
});
assert(t.hours[9] === 1 && t.hours[14] === 3 && t.hours[22] === 1, "summed per hour: " + t.hours.join());
assert(t.peak === 14, "peak hour");

// Ties go to the earliest hour.
assert(hourlyTotals({ d: { count: 2, chars: 0, duration_ms: 0, hours: h([[20, 1], [8, 1]]) } }).peak === 8, "tie -> earliest");

console.log("statsHours.test.ts: all checks passed");
