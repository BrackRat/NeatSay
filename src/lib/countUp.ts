import * as React from "react";

/** How long a readout takes to count from its old value to the new one. */
export const COUNT_MS = 1200;

/** Ease-out quint: quick start, gentle landing on the final value. */
function easeOut(t: number): number {
  return 1 - Math.pow(1 - t, 5);
}

/** The value shown `elapsed` ms into a count from `from` to `to`. */
export function countFrame(from: number, to: number, elapsed: number, duration = COUNT_MS): number {
  if (duration <= 0 || elapsed >= duration) return to;
  const t = Math.max(0, elapsed) / duration;
  return from + (to - from) * easeOut(t);
}

/**
 * Counts through every intermediate value (306 → 307 … 786 → 1000) instead of
 * rolling digits independently. A new target mid-count continues from what is shown.
 */
export function useCountUp(value: number): number {
  const [shown, setShown] = React.useState(value);
  const shownRef = React.useRef(value);

  React.useEffect(() => {
    const from = shownRef.current;
    if (from === value) return;
    const set = (n: number) => {
      shownRef.current = n;
      setShown(n);
    };
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      set(value);
      return;
    }
    let raf = 0;
    const start = performance.now();
    const tick = (now: number) => {
      const n = countFrame(from, value, now - start);
      set(n);
      if (n !== value) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [value]);

  return shown;
}
