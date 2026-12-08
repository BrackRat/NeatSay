import type { DailyStat } from "./types.ts";

/**
 * Dictations per local hour across all days, from the hourly counts kept in daily stats
 * (independent of history). `peak` is the busiest hour, the earliest on a tie.
 */
export function hourlyTotals(daily: Record<string, DailyStat>): { hours: number[]; peak: number | null } {
  const hours = new Array<number>(24).fill(0);
  for (const s of Object.values(daily)) {
    s.hours?.forEach((n, i) => {
      if (i < 24) hours[i] += n;
    });
  }
  const max = Math.max(...hours);
  return { hours, peak: max > 0 ? hours.indexOf(max) : null };
}
