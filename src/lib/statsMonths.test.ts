import { monthlyTotals } from "./statsMonths.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const today = new Date(2026, 11, 8); // 2026-12-08
const s = (count: number, chars: number) => ({ count, chars, duration_ms: 0 });

const keys = (list: { key: string }[]) => list.map((x) => x.key).join();

// No data: the six months up to the current one, all empty.
const empty = monthlyTotals({}, today);
assert(keys(empty) === "2026-07,2026-08,2026-09,2026-10,2026-11,2026-12", "empty -> six months: " + keys(empty));
assert(empty.every((x) => x.chars === 0 && x.count === 0), "empty months are zero");

// First month of use: still six months, earlier ones padded as zero.
const first = monthlyTotals({ "2026-12-03": s(2, 80) }, today);
assert(first.length === 6 && first[5].chars === 80 && first[0].chars === 0, "first month padded to six");

// Exactly six months of use: no padding needed.
const six = monthlyTotals({ "2026-07-01": s(1, 1), "2026-12-01": s(1, 1) }, today);
assert(keys(six) === "2026-07,2026-08,2026-09,2026-10,2026-11,2026-12", "six months of use: " + keys(six));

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
assert(keys(m) === "2026-07,2026-08,2026-09,2026-10,2026-11,2026-12", "padded to six through current: " + keys(m));
assert(m[2].chars === 150 && m[2].count === 3, "september summed");
assert(m[3].chars === 0 && m[3].count === 0, "gap month is zero");
assert(m[5].month === 12 && m[5].year === 2026, "month/year fields");

// Crosses a year boundary.
const y = monthlyTotals({ "2025-11-15": s(1, 5) }, new Date(2026, 0, 2));
assert(keys(y) === "2025-08,2025-09,2025-10,2025-11,2025-12,2026-01", "year boundary: " + keys(y));

// Caps at the most recent 12 months.
const long = monthlyTotals({ "2024-01-01": s(1, 1), "2026-12-01": s(1, 1) }, today);
assert(long.length === 12 && long[0].key === "2026-01" && long[11].key === "2026-12", "capped to 12: " + long[0].key);

// Days with neither count nor chars don't move the start; future days are ignored.
const zeros = monthlyTotals({ "2026-05-01": s(0, 0), "2027-03-01": s(5, 5), "2026-12-02": s(1, 7) }, today);
assert(zeros.length === 6 && zeros[5].chars === 7 && zeros.slice(0, 5).every((x) => x.chars === 0), "zero and future days ignored");

console.log("statsMonths.test.ts: all checks passed");
