import * as React from "react";

/** How long the wheels take to roll from the old value to the new one. */
export const COUNT_MS = 1200;

/** Ease-out quint: quick start, gentle landing on the final value. */
export function easeOut(t: number): number {
  return 1 - Math.pow(1 - t, 5);
}

/** The value shown `elapsed` ms into a count from `from` to `to`. */
export function countFrame(from: number, to: number, elapsed: number, duration = COUNT_MS): number {
  if (duration <= 0 || elapsed >= duration) return to;
  const t = Math.max(0, elapsed) / duration;
  return from + (to - from) * easeOut(t);
}

/**
 * Tweens every entry of `target` (wheel turns, index = place) from what is
 * shown now, on one shared clock so all wheels land together. A new target
 * mid-roll continues from the current positions; missing entries count as 0.
 */
export function useTweenedTurns(target: number[]): number[] {
  const key = target.join(",");
  const [shown, setShown] = React.useState(target);
  const shownRef = React.useRef(target);

  React.useEffect(() => {
    const to = key.split(",").map(Number);
    const cur = shownRef.current;
    const n = Math.max(to.length, cur.length);
    const from = Array.from({ length: n }, (_, p) => cur[p] ?? 0);
    const dest = Array.from({ length: n }, (_, p) => to[p] ?? 0);
    if (from.every((f, p) => f === dest[p])) return;
    const set = (turns: number[]) => {
      shownRef.current = turns;
      setShown(turns);
    };
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      set(dest);
      return;
    }
    let raf = 0;
    const start = performance.now();
    const tick = (now: number) => {
      const elapsed = now - start;
      set(from.map((f, p) => countFrame(f, dest[p], elapsed)));
      if (elapsed < COUNT_MS) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [key]);

  return shown;
}
