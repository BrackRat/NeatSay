import { CALM, revealStep, safeCut, settle, stepSpring, type Spring } from "./motion.ts";

function assert(cond: boolean, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

// A calm spring reaches its target without overshooting and comes to rest.
{
  let s: Spring = { x: 0, v: 0 };
  let peak = 0;
  let t = 0;
  while (!settle(s, 100) && t < 3) {
    s = stepSpring(s, 100, 1 / 60, CALM);
    peak = Math.max(peak, s.x);
    t += 1 / 60;
  }
  assert(settle(s, 100), "comes to rest");
  assert(s.x === 100 && s.v === 0, "snaps exactly onto the target at rest");
  assert(peak <= 100.5, `no visible overshoot (peak ${peak})`);
  assert(t < 0.8, `settles quickly (${t.toFixed(2)} s)`);
}

// A new target mid-flight keeps the motion going instead of restarting it.
{
  let s: Spring = { x: 0, v: 0 };
  for (let i = 0; i < 6; i++) s = stepSpring(s, 100, 1 / 60, CALM);
  const before = s.v;
  s = stepSpring(s, 160, 1 / 60, CALM);
  assert(before > 0 && s.v > before * 0.8, "velocity carries over a retarget");
}

// A long stall (a hidden window) does not blow up.
{
  const s = stepSpring({ x: 0, v: 0 }, 100, 5, CALM);
  assert(Number.isFinite(s.x) && s.x >= 0 && s.x <= 100.5, `stays sane after a stall (${s.x})`);
}

// Streamed text is revealed at a pace that catches up with a backlog.
{
  assert(revealStep(10, 10, 1 / 60) === 10, "nothing left to reveal");
  const slow = revealStep(0, 4, 1 / 60) - 0;
  const fast = revealStep(0, 400, 1 / 60) - 0;
  assert(slow > 0 && slow < 4, "a short backlog appears over a few frames");
  assert(fast > slow * 10, "a long backlog speeds up");
  let n = 0;
  let frames = 0;
  while (n < 600 && frames < 600) {
    n = revealStep(n, 600, 1 / 60);
    frames++;
  }
  assert(frames <= 30, `a burst is shown within half a second (${frames} frames)`);
  assert(revealStep(3, 2, 1 / 60) === 2, "never past the text");
}

// Cuts never split a surrogate pair.
{
  const s = "ab😀c";
  assert(safeCut(s, 3) === "ab", "backs off half an emoji");
  assert(safeCut(s, 4) === "ab😀", "keeps a whole emoji");
  assert(safeCut(s, 99) === s, "past the end is the whole text");
}

console.log("motion ok");
