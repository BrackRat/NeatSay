import { evalMorphParticle, morphDelay, morphEase, pairMorphColumn } from "./capsuleMotion.ts";

function assert(cond: boolean, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

// 1. Zero t=0 flash: split particles are invisible at u=0, so quiet columns do not flash brighter.
{
  const srcs = [{ y: 4, a: 0.35, hot: 0 }];
  const tgts = [1, 4, 7];
  const ps = pairMorphColumn(10, srcs, tgts, 4, 0.1, 0.17);
  const atZero = ps.map((p) => ({ p, v: evalMorphParticle(p, 0) })).filter(({ v }) => v.a > 0.001);
  assert(atZero.length === 1, `only the real source dot is visible at u=0 (got ${atZero.length})`);
  assert(atZero[0].v.y === 4 && Math.abs(atZero[0].v.a - 0.35) < 1e-6, "source dot stays pixel-identical at u=0");

  const atEnd = ps.map((p) => evalMorphParticle(p, 1));
  assert(atEnd.length === 3, "all 3 target rails are populated at u=1");
  for (let i = 0; i < 3; i++) {
    assert(Math.abs(atEnd[i].a - 0.17) < 1e-6, `rail ${i} lands at exact draft alpha`);
  }
}

// 2. Nearest-pair anchoring: a bright dot already on the center rail stays primary instead of dying.
{
  const srcs = [
    { y: 2, a: 0.25, hot: 0 },
    { y: 3, a: 0.7, hot: 0 },
    { y: 4, a: 0.95, hot: 0 },
    { y: 5, a: 0.7, hot: 0 },
    { y: 6, a: 0.25, hot: 0 },
  ];
  const tgts = [1, 4, 7];
  const ps = pairMorphColumn(20, srcs, tgts, 4, 0.2, 0.17);
  const centerPrimary = ps.find((p) => p.kind === "primary" && p.ty === 4);
  assert(!!centerPrimary && centerPrimary.sy === 4, "center rail anchors the existing y=4 dot");

  // Merging dots dissolve ahead of arrival so they never stack hotspots on the rail.
  const merging = ps.filter((p) => p.kind === "merging");
  assert(merging.length === 2, "two surplus dots merge");
  for (const m of merging) {
    const mid = evalMorphParticle(m, 0.65);
    assert(mid.a < m.sa * 0.12, `merging dot mostly dissolved before landing (${mid.a.toFixed(3)})`);
    assert(evalMorphParticle(m, 1).a === 0, "merging dot reaches 0 at u=1");
  }
}

// 3. Sweep pacing: non-zero lead-in, strictly monotonic, no clumping at ends, gentle deceleration on the right.
{
  const cols = 52;
  const d0 = morphDelay(0, cols);
  const d1 = morphDelay(1, cols);
  const dMid0 = morphDelay(25, cols);
  const dMid1 = morphDelay(26, cols);
  const dEnd0 = morphDelay(cols - 2, cols);
  const dEnd1 = morphDelay(cols - 1, cols);
  assert(d0 >= 0.03, `has a brief settle lead-in (${d0})`);
  assert(d1 - d0 >= 0.005, `left edge does not clump into one frame (${((d1 - d0) * 1000).toFixed(1)}ms)`);
  assert(dEnd1 - dEnd0 > dMid1 - dMid0 && dMid1 - dMid0 > d1 - d0, "sweep gently decelerates left -> right");
}

// 4. Vertical ease: zero-jerk departure and landing.
{
  assert(morphEase(0) === 0 && morphEase(1) === 1, "exact endpoints");
  assert(morphEase(0.05) < 0.03, "smooth departure");
  assert(morphEase(0.95) > 0.99, "silky damped landing");
}

// 5. Glyph-covered column (empty srcs): zero ghost waveform at u=0, cleanly reveals draft rails at u=1.
{
  const ps = pairMorphColumn(5, [], [1, 4, 7], 4, 0.08, 0.17);
  assert(ps.every((p) => evalMorphParticle(p, 0).a === 0), "no ghost dots appear before sweep");
  assert(ps.length === 3 && ps.every((p) => Math.abs(evalMorphParticle(p, 1).a - 0.17) < 1e-6), "all 3 rails reveal cleanly");
}

console.log("capsuleMotion ok");
