import { monthlyTotals } from "./statsMonths.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const today = new Date(2026, 11, 8); // 2026-12-08
const s = (count: number, chars: number) => ({ count, chars, duration_ms: 0 });

// No data: just the current month, empty.
const empty = monthlyTotals({}, today);
assert(empty.length === 1 && empty[0].key === "2026-12" && empty[0].chars === 0, "empty -> current month only");

// Sums days into months; months without data in between are kept as zero.
const m = monthlyTotals(
  {
    "2026-09-03": s(2, 100),
    "2026-09-20": s(1, 50),
    "2026-11-01": s(4, 400),
    "2026-12-08": s(1, 10),
  },
  today
);
assert(m.map((x) => x.key).join() === "2026-09,2026-10,2026-11,2026-12", "first month through current: " + m.map((x) => x.key));
assert(m[0].chars === 150 && m[0].count === 3, "september summed");
assert(m[1].chars === 0 && m[1].count === 0, "gap month is zero");
assert(m[3].month === 12 && m[3].year === 2026, "month/year fields");

// Crosses a year boundary.
const y = monthlyTotals({ "2025-11-15": s(1, 5) }, new Date(2026, 0, 2));
assert(y.map((x) => x.key).join() === "2025-11,2025-12,2026-01", "year boundary: " + y.map((x) => x.key));

// Caps at the most recent 12 months.
const long = monthlyTotals({ "2024-01-01": s(1, 1), "2026-12-01": s(1, 1) }, today);
assert(long.length === 12 && long[0].key === "2026-01" && long[11].key === "2026-12", "capped to 12: " + long[0].key);

// Days with neither count nor chars don't move the start; future days are ignored.
const zeros = monthlyTotals({ "2026-05-01": s(0, 0), "2027-03-01": s(5, 5), "2026-12-02": s(1, 7) }, today);
assert(zeros.length === 1 && zeros[0].chars === 7, "zero and future days ignored");

console.log("statsMonths.test.ts: all checks passed");
