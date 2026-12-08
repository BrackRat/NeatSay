import * as React from "react";
import { intDigits } from "./rollingDigits.ts";

/** How long the count takes from the old value to the new one. */
export const COUNT_MS = 1400;
/** How quickly a wheel catches up with its figure; one step rolls over in about 3× this. */
export const WHEEL_TAU_MS = 55;

/** Ease-out cubic: the count starts brisk and slows into the final value. */
export function easeOut(t: number): number {
  return 1 - Math.pow(1 - t, 3);
}

/** The counted value `elapsed` ms into a count from `from` to `to`. */
export function countFrame(from: number, to: number, elapsed: number, duration = COUNT_MS): number {
  if (duration <= 0 || elapsed >= duration) return to;
  const t = Math.max(0, elapsed) / duration;
  return from + (to - from) * easeOut(t);
}

/**
 * Where each wheel should stand for `value`: place p (0 = last digit) at
 * floor(x / 10^p) turns, x being the value in its last displayed digit.
 * So 9,999 → 10,000 turns every wheel over at once, and a leading wheel only
 * leaves 0 once the value really reaches its place.
 */
export function targetTurns(value: number, decimals: number, places: number): number[] {
  const x = Math.floor(Math.max(0, value) * 10 ** decimals + 1e-6);
  return Array.from({ length: places }, (_, p) => Math.floor(x / 10 ** p));
}

/** Moves each wheel toward its target turns over `dt` ms, like a damped mechanism. */
export function chaseTurns(cur: number[], target: number[], dt: number): number[] {
  const k = 1 - Math.exp(-Math.max(0, dt) / WHEEL_TAU_MS);
  return target.map((tg, p) => {
    const c = cur[p] ?? 0;
    const next = c + (tg - c) * k;
    return Math.abs(tg - next) < 0.002 ? tg : next;
  });
}

/** Wheel turns for a counter that counts to `value` and rolls each digit as it changes. */
export function useOdometer(value: number, decimals: number): number[] {
  const places = (v: number) => decimals + intDigits(v);
  const [turns, setTurns] = React.useState(() => targetTurns(value, decimals, places(value)));
  const anim = React.useRef({ from: value, to: value, start: 0, shown: value, turns, raf: 0, last: 0 });

  React.useEffect(() => {
    const a = anim.current;
    if (a.to === value) return;
    a.from = a.shown;
    a.to = value;
    a.start = performance.now();
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      a.shown = value;
      a.turns = targetTurns(value, decimals, places(value));
      setTurns(a.turns);
      return;
    }
    if (a.raf) return;
    a.last = a.start;
    const tick = (now: number) => {
      a.shown = countFrame(a.from, a.to, now - a.start);
      const n = places(Math.max(a.shown, a.to, a.from));
      const target = targetTurns(a.shown, decimals, n);
      a.turns = chaseTurns(a.turns, target, now - a.last);
      a.last = now;
      setTurns(a.turns);
      const settled = a.shown === a.to && a.turns.every((t, p) => t === target[p]);
      if (settled) {
        a.turns = target.slice(0, places(a.to));
        setTurns(a.turns);
        a.raf = 0;
      } else {
        a.raf = requestAnimationFrame(tick);
      }
    };
    a.raf = requestAnimationFrame(tick);
  }, [value, decimals]);

  React.useEffect(
    () => () => {
      cancelAnimationFrame(anim.current.raf);
      anim.current.raf = 0;
    },
    []
  );

  return turns;
}
