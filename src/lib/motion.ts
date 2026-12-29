/** Springs and pacing for the agent panel's motion. Pure, so they can be tested. */

export type Spring = { x: number; v: number };
export type SpringConfig = { stiffness: number; damping: number };

/** Damping that just avoids overshoot, for a given stiffness. */
const critical = (stiffness: number, ratio = 1): SpringConfig => ({ stiffness, damping: 2 * Math.sqrt(stiffness) * ratio });

/** Size and scroll: no overshoot, settles in about 0.4 s. */
export const CALM = critical(260);
/** The capsule turning into the panel: a touch livelier. */
export const MORPH = critical(230, 0.86);
/** The spoken text flying into the panel. */
export const GLIDE = critical(150);

const STEP = 1 / 240;
/** Longest frame gap that is simulated; past it (a stall) the motion just continues. */
const MAX_DT = 1 / 15;

/** Advances a spring toward `target` by `dt` seconds. */
export function stepSpring(s: Spring, target: number, dt: number, c: SpringConfig): Spring {
  let { x, v } = s;
  let left = Math.min(Math.max(dt, 0), MAX_DT);
  while (left > 0) {
    const h = Math.min(left, STEP);
    v += (-c.stiffness * (x - target) - c.damping * v) * h;
    x += v * h;
    left -= h;
  }
  if (Math.abs(x - target) < 0.3 && Math.abs(v) < 4) return { x: target, v: 0 };
  return { x, v };
}

/** At rest on its target. */
export const settle = (s: Spring, target: number): boolean => s.x === target && s.v === 0;

/**
 * How many characters of streamed text to show after `dt` seconds, given `shown`
 * of `total`: a steady pace that speeds up to clear a backlog within a few frames.
 */
export function revealStep(shown: number, total: number, dt: number): number {
  if (shown >= total) return total;
  const backlog = total - shown;
  const rate = Math.max(120, backlog * 12);
  return Math.min(total, shown + Math.max(rate * Math.min(dt, MAX_DT), 0.5));
}

/** The first `n` UTF-16 units of `text`, never ending inside a surrogate pair. */
export function safeCut(text: string, n: number): string {
  if (n >= text.length) return text;
  let end = Math.max(0, Math.floor(n));
  const c = text.charCodeAt(end - 1);
  if (c >= 0xd800 && c <= 0xdbff) end--;
  return text.slice(0, end);
}

export const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

/** 0 below `a`, 1 above `b`, smooth in between. */
export function smoothstep(a: number, b: number, x: number): number {
  if (a === b) return x >= b ? 1 : 0;
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
}
