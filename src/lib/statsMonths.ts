import type { DailyStat } from "./types.ts";

export interface MonthTotal {
  /** "YYYY-MM" */
  key: string;
  year: number;
  /** 1–12 */
  month: number;
  chars: number;
  count: number;
}

const MAX_MONTHS = 12;
/** A new user still sees a span of months, not one lone bar. */
const MIN_MONTHS = 6;

function monthKey(year: number, month: number): string {
  return `${year}-${String(month).padStart(2, "0")}`;
}

/**
 * Daily stats ("YYYY-MM-DD" keys) summed per month, from the first month with any use
 * through the month of `today`: at least the most recent 6 (earlier months padded as
 * zero) and at most 12. Empty months in between stay as zero; days after `today` are ignored.
 */
export function monthlyTotals(daily: Record<string, DailyStat>, today: Date): MonthTotal[] {
  const endYear = today.getFullYear();
  const endMonth = today.getMonth() + 1;
  const endKey = monthKey(endYear, endMonth);

  const sums = new Map<string, { chars: number; count: number }>();
  let firstKey = endKey;
  for (const [day, s] of Object.entries(daily)) {
    if (s.count <= 0 && s.chars <= 0) continue;
    const key = day.slice(0, 7);
    if (key > endKey) continue;
    const acc = sums.get(key) ?? { chars: 0, count: 0 };
    acc.chars += s.chars;
    acc.count += s.count;
    sums.set(key, acc);
    if (key < firstKey) firstKey = key;
  }

  const out: MonthTotal[] = [];
  let year = endYear;
  let month = endMonth;
  while (out.length < MAX_MONTHS) {
    const key = monthKey(year, month);
    const acc = sums.get(key) ?? { chars: 0, count: 0 };
    out.push({ key, year, month, chars: acc.chars, count: acc.count });
    if (key <= firstKey && out.length >= MIN_MONTHS) break;
    month -= 1;
    if (month === 0) {
      month = 12;
      year -= 1;
    }
  }
  return out.reverse();
}
