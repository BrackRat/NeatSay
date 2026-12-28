/**
 * NeatSay hero motion.
 *
 * One pool of dots (COLS × 7) lives for the whole dictation. Every state is a
 * different arrangement of the same dots, so a state change is never a cut:
 *
 *   listening  a mirrored waveform that flows in from the right. The dots ride
 *              with the wave (state is handed column to column), so the scroll
 *              is continuous instead of stepping one column at a time.
 *   polishing  when sub-stage is "asr" (transcription), the captured waveform
 *              stays centered and a cool-white vertical playhead scans through
 *              it left to right ("reading your voice"). Once "llm" (polishing)
 *              or single-step begins, the waveform folds vertically into three
 *              lines of "text" that an orange print head typesets, feeding up
 *              one line when the block is full.
 *   done       the lines merge into one and the line reels in to the left,
 *              into the check mark, as the text is handed to the cursor.
 *   error      everything settles on the baseline and turns signal red.
 *
 * Rewriting a selection (setRewrite): the selected text itself is drawn over
 * the dot field (overlay/rewriteText.ts); the dots carry what happens to it.
 *
 *   listening  the dots step aside (the text is the picture); the voice still
 *              runs through the waveform history, and voiceAt lends it to the
 *              text so the characters it passes brighten.
 *   polishing  the print head as in dictation, unchanged; as it passes, the old text blurs
 *              away (rewriteFront says how far it has got).
 *
 * Positions and opacity are exponentially smoothed, so interrupting any state
 * with another is always continuous. Colour is blended (ink ↔ orange), never
 * switched.
 */

const ROWS = 9;
// Row slots grow out from the centre: 0, -1, +1, -2, +2, -3, +3, -4, +4.
const SLOT = [0, -1, 1, -2, 2, -3, 3, -4, 4];
const STEP = 42; // ms per waveform column
const CPS = 116; // typeset speed, columns per second
const FEED = 0.26; // s, one line feed
// Polishing: which dot row carries which text line, and its offset from centre.
// Line 3 waits below the window and rises in during a feed.
const LINE_K = [5, 0, 6, 8];
const LINE_Y = [-3, 0, 3, 6];
// Rows that are not a line fold into their nearest line and fade out.
const FOLD_Y: Record<number, number> = { 1: -3, 2: 3, 3: -3, 4: 3, 7: -3 };

const DRAFT_ALPHA = 0.17;
const MORPH_LEAD_IN = 0.045; // s, brief settle while live scroll brakes before sweep launches
const MORPH_SWEEP = 0.5; // s, left-to-right cascade duration
const MORPH_COL_DUR = 0.34; // s, per-column vertical fold duration

export type MotionState = "idle" | "listening" | "polishing" | "done" | "error" | "silent";
export type AsrMotionVariant = "decode" | "condense" | "transcribe";
export type MorphParticleKind = "primary" | "merging" | "split";

export interface MorphSeedDot {
  x: number; // grid column (fractional)
  y: number; // grid row (fractional)
  a: number;
  sz: number; // dot size in CSS px
}

export interface MorphParticle {
  c: number;
  sx: number;
  sy: number;
  sa: number;
  ssz: number;
  shot: number;
  ty: number;
  ta: number;
  delay: number;
  kind: MorphParticleKind;
}

type RGB = [number, number, number];

interface Dot { x: number; y: number; a: number; hot: number; tx: number; ty: number; ta: number; thot: number; wait: number }

const clamp = (v: number, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

function parseHex(hex: string): RGB {
  const h = hex.replace("#", "");
  if (h.length !== 6) return [242, 242, 240];
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

/** Crisp domino launch on the left with gentle deceleration into a poised landing on the right. */
export function morphDelay(col: number, cols: number, leadIn = MORPH_LEAD_IN, sweep = MORPH_SWEEP): number {
  const p = clamp(col / Math.max(1, cols - 1));
  return leadIn + sweep * (0.72 * p + 0.28 * p * p);
}

/** Zero-jerk departure, decisive mid-glide, silky damped landing onto the text rails. */
export function morphEase(u: number): number {
  const t = clamp(u);
  const s = 1 - Math.pow(1 - t, 1.6);
  return s * s * (3 - 2 * s);
}

/**
 * Pair one column's visible waveform dots onto its target text rails:
 * - Greedy nearest-pair matching anchors dots already on a rail (zero crossing/flash).
 * - Unclaimed rails bud out as `split` particles starting at alpha 0 (zero t=0 flash).
 * - Surplus waveform dots glide in as `merging` particles and dissolve before arrival.
 */
export function pairMorphColumn(
  c: number,
  srcs: ReadonlyArray<{ x?: number; y: number; a: number; hot: number; sz?: number }>,
  tgts: ReadonlyArray<number>,
  cy: number,
  delay: number,
  landAlpha = DRAFT_ALPHA,
  defaultDot = 1.4,
): MorphParticle[] {
  const out: MorphParticle[] = [];
  if (tgts.length === 0) {
    for (const s of srcs) {
      out.push({ c, sx: s.x ?? c, sy: s.y, sa: s.a, ssz: s.sz ?? defaultDot, shot: s.hot, ty: cy, ta: 0, delay, kind: "merging" });
    }
    return out;
  }
  if (srcs.length === 0) {
    for (const ty of tgts) {
      out.push({ c, sx: c, sy: cy, sa: 0, ssz: defaultDot, shot: 0, ty, ta: landAlpha, delay, kind: "split" });
    }
    return out;
  }

  const usedSrc = new Set<number>();
  const claimedTgt = new Set<number>();
  const pairs = Math.min(srcs.length, tgts.length);
  for (let step = 0; step < pairs; step++) {
    let bestS = -1;
    let bestT = -1;
    let bestDist = Infinity;
    let bestAlpha = -1;
    for (let ti = 0; ti < tgts.length; ti++) {
      if (claimedTgt.has(ti)) continue;
      for (let si = 0; si < srcs.length; si++) {
        if (usedSrc.has(si)) continue;
        const dist = Math.abs(tgts[ti] - srcs[si].y);
        if (dist < bestDist - 1e-6 || (Math.abs(dist - bestDist) <= 1e-6 && srcs[si].a > bestAlpha)) {
          bestDist = dist;
          bestAlpha = srcs[si].a;
          bestS = si;
          bestT = ti;
        }
      }
    }
    if (bestS < 0 || bestT < 0) break;
    usedSrc.add(bestS);
    claimedTgt.add(bestT);
    const s = srcs[bestS];
    out.push({ c, sx: s.x ?? c, sy: s.y, sa: s.a, ssz: s.sz ?? defaultDot, shot: s.hot, ty: tgts[bestT], ta: landAlpha, delay, kind: "primary" });
  }

  for (let si = 0; si < srcs.length; si++) {
    if (usedSrc.has(si)) continue;
    const s = srcs[si];
    let ty = tgts[0];
    let best = Math.abs(ty - s.y);
    for (let ti = 1; ti < tgts.length; ti++) {
      const d = Math.abs(tgts[ti] - s.y);
      if (d < best) { best = d; ty = tgts[ti]; }
    }
    out.push({ c, sx: s.x ?? c, sy: s.y, sa: s.a, ssz: s.sz ?? defaultDot, shot: s.hot, ty, ta: 0, delay, kind: "merging" });
  }

  for (let ti = 0; ti < tgts.length; ti++) {
    if (claimedTgt.has(ti)) continue;
    const ty = tgts[ti];
    let src = srcs[0];
    let best = Math.abs(src.y - ty);
    for (let si = 1; si < srcs.length; si++) {
      const d = Math.abs(srcs[si].y - ty);
      if (d < best) { best = d; src = srcs[si]; }
    }
    out.push({ c, sx: src.x ?? c, sy: src.y, sa: 0, ssz: src.sz ?? defaultDot, shot: src.hot, ty, ta: landAlpha, delay, kind: "split" });
  }

  return out;
}

/** Evaluate a morph particle's vertical position and opacity at local progress u in [0, 1]. */
export function evalMorphParticle(p: MorphParticle, u: number): { y: number; a: number; e: number } {
  const e = morphEase(u);
  const y = p.sy + (p.ty - p.sy) * e;
  let a: number;
  if (p.kind === "primary") {
    a = p.sa + (p.ta - p.sa) * e;
  } else if (p.kind === "split") {
    a = u <= 0 ? 0 : p.ta * clamp(e * 1.15);
  } else {
    a = p.sa * Math.pow(Math.max(0, 1 - e), 1.35);
  }
  return { y, a, e };
}

function rand(seed: number) {
  const s = Math.sin(seed * 127.1 + 311.7) * 43758.5453;
  return s - Math.floor(s);
}

/** A deterministic line of "words": true = ink. Every fourth line ends a paragraph. */
function lineContent(id: number, cols: number): boolean[] {
  const end = id % 4 === 3 ? Math.round(cols * (0.35 + rand(id) * 0.3)) : cols - Math.round(rand(id + 9) * 3);
  const out = new Array(cols).fill(false);
  let c = 0;
  let w = 0;
  while (c < end) {
    const len = 2 + Math.floor(rand(id * 31 + w++) * 6);
    for (let i = 0; i < len && c < end; i++) out[c++] = true;
    c++; // word space
  }
  return out;
}

export interface CapsuleMotionOptions { cols?: number; pitch?: number; dot?: number; ink?: string; accent?: string; error?: string }

export function createCapsuleMotion(
  canvas: HTMLCanvasElement,
  { cols = 52, pitch = 2.2, dot = 1.4, ink = "#F2F2F0", accent = "#FF6A2B", error = "#FF5A5F" }: CapsuleMotionOptions = {},
) {
  const maybeCtx = canvas.getContext("2d");
  if (!maybeCtx) {
    let fallbackState: MotionState = "idle";
    return {
      setState(next: MotionState) { fallbackState = next; },
      setStage(_stage: string | null) {},
      setAsrVariant(_variant: AsrMotionVariant) {},
      setRewrite(_width: number | null) {},
      voiceAt(_x: number) { return 0; },
      get rewriteFront() { return 0; },
      setLevel(_v: number) {},
      get envelope() { return 0; },
      get state() { return fallbackState; },
      setColors(_c: { ink?: string; accent?: string; error?: string }) {},
      destroy() {},
      get size() { return { width: cols * pitch, height: ROWS * pitch }; },
      setHold(_ranges: Array<[number, number]>) {},
      seedMorphDots(_dots: MorphSeedDot[]) {},
      snapshot(_c0: number, _c1: number): Array<{ x: number; y: number; a: number }> { return []; },
      pitch,
      dot,
    };
  }
  const ctx = maybeCtx;
  const cy = (ROWS - 1) / 2;
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let inkRgb = parseHex(ink);
  let accentRgb = parseHex(accent);
  let errorRgb = parseHex(error);

  // grid[c][k]: smoothed state + target for each dot.
  const grid: Dot[][] = [];
  for (let c = 0; c < cols; c++) {
    const col: Dot[] = [];
    for (let k = 0; k < ROWS; k++) col.push({ x: c, y: cy, a: 0, hot: 0, tx: c, ty: cy, ta: 0, thot: 0, wait: 0 });
    grid.push(col);
  }

  let state: MotionState = "idle";
  let stage: string | null = null;
  let asrVariant: AsrMotionVariant = "transcribe";
  let hotMix = 1;
  let scan = -6; // ASR playhead / decode front progress
  let asrElapsed = 0;
  // Per-column exact particle morph (wave -> 3 text lines), sweeping left to right.
  // Each real waveform dot moves vertically to its assigned target rail inside its own
  // column (extra dots merge cleanly into the rail; scarce dots split out from a real
  // neighbor dot). Zero horizontal scatter, zero opacity crossfade mask.
  let morph: {
    start: number;
    colDur: number;
    totalDur: number;
    landAlpha: number;
    particles: MorphParticle[];
  } | null = null;
  // Optional live-caption glyph dots handed off right before entering polishing,
  // so streaming Chinese characters fold directly into the 3 draft rails instead of vanishing.
  let pendingSeedDots: MorphSeedDot[] | null = null;
  let running = false;
  let stateAt = performance.now();
  let level = 0;
  let env = 0;
  const hist = new Array(cols).fill(0);
  // Columns that yield to something drawn in their place (live-caption glyphs).
  // holdT is set per frame; holdV fades toward it and rides with the wave.
  const holdT = new Array(cols).fill(0);
  const holdV = new Array(cols).fill(0);
  let lastPush = performance.now();
  let xOff = 0;
  let raf = 0;
  let last = performance.now();
  // Polishing typesetter.
  const pol = { base: 0, line: 0, head: 0, phase: "wait", until: 0, f: 0 };
  const lines: boolean[][] = [];
  const refreshLines = () => { for (let j = 0; j < 4; j++) lines[j] = lineContent(pol.base + j, cols); };
  // Rewrite: how many columns the selected text spans (null: ordinary dictation),
  // and whether the print head has finished its first pass over it.
  let rwCols: number | null = null;
  let rwFirstPass = false;

  /** The voice at a CSS x in the field, sliding through at sub-column speed. */
  function voiceAt(x: number) {
    const phase = reduce ? 0 : clamp((performance.now() - lastPush) / STEP);
    const c = x / pitch;
    const i = clamp(Math.floor(c), 0, cols - 1), j = clamp(i + 1, 0, cols - 1);
    const at = (k: number) => hist[clamp(k, 0, cols - 1)] + (hist[clamp(k + 1, 0, cols - 1)] - hist[clamp(k, 0, cols - 1)]) * phase;
    return at(i) + (at(j) - at(i)) * (c - Math.floor(c));
  }

  /** A state change travels as a wave: column order, then outward from the centre row. */
  function stagger(dir: number) {
    const now = performance.now();
    for (const col of grid) for (let k = 0; k < ROWS; k++) {
      const d = col[k];
      const order = dir > 0 ? d.x : cols - 1 - d.x;
      d.wait = reduce ? 0 : now + order * (dir > 0 ? 6 : 4) + Math.abs(SLOT[k]) * 14;
    }
  }

  function resetPolish(now: number, delayMs: number, keepLines = false) {
    if (!keepLines || lines.length === 0) {
      pol.base = Math.floor(Math.random() * 1000) * 4;
      refreshLines();
    }
    pol.line = 0; pol.head = 0; pol.f = 0;
    pol.phase = "wait"; pol.until = now + delayMs;
    rwFirstPass = rwCols !== null;
  }

  function clearWait() {
    for (const col of grid) for (const d of col) d.wait = 0;
  }

  function seatDraftLines(alpha = 0.17) {
    for (let c = 0; c < cols; c++) {
      for (let j = 0; j < 3; j++) {
        const d = grid[c][LINE_K[j]];
        d.x = c; d.y = cy + LINE_Y[j]; d.tx = c; d.ty = cy + LINE_Y[j];
        d.a = lines[j]?.[c] ? alpha : 0; d.ta = d.a; d.hot = 0; d.thot = 0; d.wait = 0;
      }
      const d3 = grid[c][LINE_K[3]];
      d3.x = c; d3.y = cy + LINE_Y[3]; d3.tx = c; d3.ty = cy + LINE_Y[3];
      d3.a = 0; d3.ta = 0; d3.hot = 0; d3.thot = 0; d3.wait = 0;
      for (const k of [1, 2, 3, 4, 7]) {
        const d = grid[c][k];
        d.x = c; d.y = cy + (FOLD_Y[k] ?? 0); d.tx = c; d.ty = d.y;
        d.a = 0; d.ta = 0; d.hot = 0; d.thot = 0; d.wait = 0;
      }
    }
    xOff = 0;
  }

  /** Snapshot an in-flight morph back into `grid` so interrupting it (e.g. fast `done`) never teleports back to the stale waveform. */
  function bakeMorphToGrid(now: number) {
    if (!morph) return;
    const mElapsed = (now - morph.start) / 1000;
    const coolT = clamp(mElapsed / 0.24);
    const globalCool = 1 - coolT * coolT * (3 - 2 * coolT);
    for (let c = 0; c < cols; c++) {
      for (let k = 0; k < ROWS; k++) {
        const d = grid[c][k];
        d.x = c; d.y = cy; d.a = 0; d.hot = 0; d.wait = 0;
      }
    }
    const used = new Int8Array(cols);
    for (const p of morph.particles) {
      const u = clamp((mElapsed - p.delay) / morph.colDur);
      const { y, a, e } = evalMorphParticle(p, u);
      if (a < 0.02) continue;
      const slot = used[p.c];
      if (slot >= ROWS) continue;
      used[p.c] = slot + 1;
      const d = grid[p.c][slot];
      d.x = p.sx + (p.c - p.sx) * e;
      d.y = y;
      d.a = a;
      d.hot = p.shot * globalCool * (1 - e);
    }
    xOff = 0;
  }

  /**
   * Clean left-to-right per-column particle transport:
   * - Before the sweep crosses column `c`, the exact live waveform / glyph dots sit untouched.
   * - As the sweep crosses `c`, each visible dot moves smoothly onto its assigned target row on the 3 text rails.
   */
  function startWaveToTextMorph(now: number, landAlpha = DRAFT_ALPHA, brisk = false): number {
    if (reduce || rwCols !== null) {
      pendingSeedDots = null;
      return 0;
    }
    const leadIn = brisk ? 0.03 : MORPH_LEAD_IN;
    const sweep = brisk ? 0.36 : MORPH_SWEEP;
    const colDur = brisk ? 0.26 : MORPH_COL_DUR;
    const totalDur = leadIn + sweep + colDur;
    const seedByCol: Array<Array<{ x: number; y: number; a: number; hot: number; sz: number }>> = Array.from(
      { length: cols },
      () => [],
    );
    if (pendingSeedDots) {
      for (const sd of pendingSeedDots) {
        if (sd.a < 0.02) continue;
        const c = clamp(Math.round(sd.x), 0, cols - 1);
        seedByCol[c].push({ x: sd.x, y: sd.y, a: Math.min(1, sd.a), hot: 0, sz: sd.sz });
      }
      pendingSeedDots = null;
    }

    const particles: MorphParticle[] = [];

    for (let c = 0; c < cols; c++) {
      // Combine handed-off streaming glyph dots with any still-visible waveform dots
      // (weighted by 1 - holdV so hidden waveform behind glyphs never resurrects).
      const keep = 1 - holdV[Math.max(0, Math.min(cols - 1, Math.round(c + xOff)))];
      const srcs: Array<{ x?: number; y: number; a: number; hot: number; sz?: number }> = [...seedByCol[c]];
      if (keep >= 0.02) {
        for (let k = 0; k < ROWS; k++) {
          const d = grid[c][k];
          const visA = Math.min(1, d.a) * keep;
          if (visA >= 0.02) {
            srcs.push({ x: c + xOff, y: d.y, a: visA, hot: d.hot * hotMix, sz: dot });
          }
        }
      }
      srcs.sort((a, b) => a.y - b.y);

      // Target rows in column `c`, sorted top -> bottom.
      const tgts: number[] = [];
      for (let j = 0; j < 3; j++) {
        if (lines[j][c]) tgts.push(cy + LINE_Y[j]);
      }

      const delay = morphDelay(c, cols, leadIn, sweep);
      particles.push(...pairMorphColumn(c, srcs, tgts, cy, delay, landAlpha, dot));
    }

    morph = { start: now, colDur, totalDur, landAlpha, particles };
    return totalDur;
  }

  function setStage(next: string | null) {
    if (next === stage) return;
    const prev = stage;
    stage = next;
    if (state !== "polishing") return;
    wake();
    const now = performance.now();
    if (next === "asr") {
      scan = -6;
      asrElapsed = 0;
      if (lines.length === 0) { pol.base = Math.floor(Math.random() * 1000) * 4; refreshLines(); }
      if (rwCols === null) {
        if (asrVariant === "transcribe") {
          clearWait();
          startWaveToTextMorph(now, DRAFT_ALPHA);
        } else {
          morph = null;
          stagger(1);
        }
      }
    } else if (prev === "asr") {
      if (asrVariant === "transcribe" && rwCols === null) {
        // Keep the exact 3 draft lines that ASR's particles landed on — no re-morph!
        // If the morph is still mid-flight, wait for it to finish, then start printing.
        resetPolish(now, 80, true);
        if (morph) {
          pol.until = morph.start + morph.totalDur * 1000;
        }
      } else {
        morph = null;
        resetPolish(now, 240);
        const morphDur = startWaveToTextMorph(now, DRAFT_ALPHA);
        if (morphDur > 0) {
          pol.until = now + morphDur * 1000;
        } else if (rwCols === null) {
          stagger(1);
        }
      }
    }
  }

  function setAsrVariant(next: AsrMotionVariant) {
    if (next === asrVariant) return;
    asrVariant = next;
    if (state === "polishing" && stage === "asr") {
      wake();
      scan = -6;
      asrElapsed = 0;
      if (lines.length === 0) { pol.base = Math.floor(Math.random() * 1000) * 4; refreshLines(); }
      if (next === "transcribe" && rwCols === null) {
        clearWait();
        startWaveToTextMorph(performance.now(), DRAFT_ALPHA);
      } else {
        morph = null;
      }
    }
  }

  function setState(next: MotionState) {
    if (next === state) return;
    wake();
    const prev = state;
    state = next;
    stateAt = performance.now();
    if (morph) {
      bakeMorphToGrid(stateAt);
      morph = null;
    }
    if (next === "listening" && prev === "idle") hist.fill(0);
    if (next === "polishing") {
      if (stage === "asr") {
        scan = -6;
        asrElapsed = 0;
        if (lines.length === 0) { pol.base = Math.floor(Math.random() * 1000) * 4; refreshLines(); }
        if (asrVariant === "transcribe" && rwCols === null) {
          clearWait();
          startWaveToTextMorph(stateAt, DRAFT_ALPHA);
          return;
        }
      } else {
        clearWait();
        resetPolish(stateAt, 320);
        const morphDur = prev === "listening" || prev === "polishing" ? startWaveToTextMorph(stateAt, DRAFT_ALPHA, true) : 0;
        if (morphDur > 0) {
          pol.until = stateAt + morphDur * 1000;
          return;
        }
      }
    }
    // The selection is already on screen: no wave to sweep in, it is the text that changes.
    if (rwCols !== null && next === "polishing") return;
    // Variant C's decode front IS the left-to-right sweep: running stagger(1) too would
    // freeze the right columns for ~370ms before the transform starts.
    if (next === "polishing" && stage === "asr" && asrVariant === "transcribe") {
      clearWait();
      return;
    }
    stagger(next === "done" ? -1 : 1);
  }

  /** Hand every dot's state to the column on its left (the wave moves, dots ride it). */
  function shiftColumns() {
    holdV.shift();
    holdV.push(0);
    for (let c = 0; c < cols - 1; c++) for (let k = 0; k < ROWS; k++) {
      const a = grid[c][k], b = grid[c + 1][k];
      a.y = b.y; a.a = b.a; a.hot = b.hot;
    }
    const half = clamp(hist[cols - 1] ?? 0) * 4.2;
    for (let k = 0; k < ROWS; k++) {
      const d = grid[cols - 1][k];
      const s = Math.abs(SLOT[k]);
      d.y = cy + SLOT[k];
      d.a = s === 0 ? 0.24 + 0.76 * clamp(half * 1.4) : clamp(half - s + 0.55) * 0.45;
      d.hot = d.a > 0.05 ? 1 : 0;
    }
  }

  /** Paper feed: line j takes over line j+1's dots' state. */
  function shiftLines() {
    for (let c = 0; c < cols; c++) for (let j = 0; j < 3; j++) {
      const a = grid[c][LINE_K[j]], b = grid[c][LINE_K[j + 1]];
      a.y = b.y; a.a = b.a; a.hot = b.hot;
    }
    for (let c = 0; c < cols; c++) { const d = grid[c][LINE_K[3]]; d.y = cy + LINE_Y[3]; d.a = 0; d.hot = 0; }
    rwFirstPass = false;
    pol.base++;
    refreshLines();
  }

  function stepPolish(now: number, dt: number) {
    if (pol.phase === "wait" && now >= pol.until) pol.phase = "type";
    if (pol.phase === "type") {
      pol.head += CPS * dt;
      const len = lines[pol.line].lastIndexOf(true) + 1;
      if (pol.head >= len + 3) {
        if (pol.line < 2) { pol.line++; pol.head = 0; pol.phase = "wait"; pol.until = now + 70; }
        else { pol.phase = "feed"; pol.f = 0; }
      }
    } else if (pol.phase === "feed") {
      pol.f += dt / FEED;
      if (pol.f >= 1) { shiftLines(); pol.f = 0; pol.head = 0; pol.phase = "wait"; pol.until = now + 60; }
    }
  }

  function targets(now: number) {
    const t = (now - stateAt) / 1000;
    if (state === "idle") {
      for (let c = 0; c < cols; c++) for (const d of grid[c]) { d.tx = c; d.ty = cy; d.ta = 0; d.thot = 0; }
      return;
    }

    if (state === "listening" && rwCols !== null) {
      // The selected text is drawn in the dots' place; they rest, unlit, where they are.
      for (let c = 0; c < cols; c++) for (let k = 0; k < ROWS; k++) {
        const d = grid[c][k];
        d.tx = c; d.ty = cy + SLOT[k]; d.ta = 0; d.thot = 0;
      }
      return;
    }

    if (state === "listening") {
      for (let c = 0; c < cols; c++) {
        const age = c / (cols - 1); // 0 = oldest, 1 = newest
        const hPrev = hist[Math.max(0, c - 1)];
        const hCur = hist[c];
        const hNext = hist[Math.min(cols - 1, c + 1)];
        const half = (0.18 * hPrev + 0.64 * hCur + 0.18 * hNext) * 4.2; // half-height in rows, 3-tap smoothed
        const fadeOld = 0.18 + 0.82 * Math.pow(age, 1.25);
        const hot = clamp((age - 0.84) / 0.16);
        for (let k = 0; k < ROWS; k++) {
          const d = grid[c][k];
          const s = Math.abs(SLOT[k]);
          // The outermost lit dot fades with the sub-row remainder: amplitude reads smoothly.
          const a = s === 0 ? 0.24 + 0.76 * clamp(half * 1.4) : clamp(half - s + 0.55);
          d.tx = c; d.ty = cy + SLOT[k]; d.ta = a * fadeOld; d.thot = a > 0.05 ? hot : 0;
        }
      }
      return;
    }

    if (state === "polishing" && stage === "asr") {
      if (rwCols !== null) {
        // Rewrite waiting for the spoken instruction transcript: keep the selection clear.
        for (let c = 0; c < cols; c++) for (let k = 0; k < ROWS; k++) {
          const d = grid[c][k];
          d.tx = c; d.ty = cy + SLOT[k]; d.ta = 0; d.thot = 0;
        }
        return;
      }
      // Shared captured waveform source (falls back to a gentle speech contour when jumping straight to ASR).
      let peak = 0;
      for (let c = 0; c < cols; c++) if (hist[c] > peak) peak = hist[c];
      const useFallback = peak < 0.08;
      const sample = (c: number) => {
        const i = clamp(c, 0, cols - 1);
        if (!useFallback) return hist[i];
        const env = 0.28 + 0.72 * Math.sin((i / (cols - 1)) * Math.PI) ** 0.65;
        const syll = 0.34 + 0.66 * Math.abs(Math.sin(i * 0.34 + 0.8) * Math.cos(i * 0.13));
        return env * syll * 0.86;
      };
      const smoothH = (c: number) => 0.2 * sample(c - 1) + 0.6 * sample(c) + 0.2 * sample(c + 1);

      if (asrVariant === "decode") {
        // A · 声纹读头: soft gaussian playhead glides over the captured voice bars, gently lifting each slice.
        for (let c = 0; c < cols; c++) {
          const h = smoothH(c) * 3.7;
          const dist = c - scan;
          const g = Math.exp(-((dist / 3.8) ** 2));
          const fadeEdges = 0.32 + 0.68 * Math.sin((c / (cols - 1)) * Math.PI) ** 0.4;
          const barOn = c % 2 === 0;
          for (let k = 0; k < ROWS; k++) {
            const d = grid[c][k];
            const s = Math.abs(SLOT[k]);
            const baseA = s === 0 ? 0.32 + 0.28 * clamp(h) : clamp(h - s + 0.55) * 0.62;
            const cadence = barOn ? 1 : 0.34 + 0.45 * g;
            const a = baseA * fadeEdges * cadence * (0.55 + 0.78 * g);
            d.tx = c;
            d.ty = cy + SLOT[k] * (1 + 0.12 * g);
            d.ta = clamp(a);
            d.thot = 0;
          }
        }
        return;
      }

      if (asrVariant === "condense") {
        // B · 中心脉动: waveform compresses into a calm symmetric ribbon with a slow harmonic shimmer.
        for (let c = 0; c < cols; c++) {
          const env = smoothH(c);
          const breathe = 0.84 + 0.16 * Math.sin(asrElapsed * 3.4 - Math.abs(c - cols * 0.5) * 0.14);
          const h = env * 2.55 * breathe;
          const w1 = 0.5 + 0.5 * Math.sin(c * 0.22 - asrElapsed * 4.4);
          const w2 = 0.5 + 0.5 * Math.cos(c * 0.11 + asrElapsed * 2.2);
          const shimmer = 0.55 * w1 + 0.45 * w2;
          const fadeEdges = 0.22 + 0.78 * Math.sin((c / (cols - 1)) * Math.PI) ** 0.55;
          for (let k = 0; k < ROWS; k++) {
            const d = grid[c][k];
            const s = Math.abs(SLOT[k]);
            const body = s === 0 ? 0.48 + 0.42 * shimmer : clamp(h - s + 0.62) * (0.34 + 0.46 * shimmer);
            d.tx = c;
            d.ty = cy + SLOT[k] * 0.86;
            d.ta = clamp(body * fadeEdges);
            d.thot = 0;
          }
        }
        return;
      }

      // C · 声波转字 (after the real 2D particle morph has landed):
      // Hold a brief calm breath after landing, then glide a soft cool-white reading
      // shimmer from off-screen left so there is never an edge pop on handoff.
      const shimmerT = asrElapsed - 0.32;
      const shimmerCycle = shimmerT >= 0 ? shimmerT % 2.2 : -1;
      const shimmerPos = shimmerCycle >= 0 && shimmerCycle <= 1.35 ? -14 + (shimmerCycle / 1.35) * (cols + 28) : -999;
      for (let c = 0; c < cols; c++) {
        const glow = shimmerPos > -500 ? Math.exp(-(((c - shimmerPos) / 7.5) ** 2)) * 0.16 : 0;
        for (let j = 0; j < 3; j++) {
          const d = grid[c][LINE_K[j]];
          d.tx = c;
          d.ty = cy + LINE_Y[j];
          d.ta = lines[j]?.[c] ? DRAFT_ALPHA + glow : 0;
          d.thot = 0;
        }
        for (const k of [1, 2, 3, 4, 7, LINE_K[3]]) {
          const d = grid[c][k];
          d.tx = c;
          d.ty = cy + (FOLD_Y[k] ?? LINE_Y[3]);
          d.ta = 0;
          d.thot = 0;
        }
      }
      return;
    }

    if (state === "polishing") {
      const f = pol.phase === "feed" ? easeInOut(clamp(pol.f)) : 0;
      for (let c = 0; c < cols; c++) {
        for (let j = 0; j < 4; j++) {
          const d = grid[c][LINE_K[j]];
          const on = lines[j][c];
          const typed = j < pol.line || (j === pol.line && c < pol.head);
          let a = on ? (typed ? 1 : 0.17) : 0;
          if (j === 0) a *= 1 - f; // top line leaves
          if (j === 3) a = on ? 0.17 * f : 0; // next line rises in, unprinted
          d.tx = c; d.ty = cy + LINE_Y[j] - 3 * f; d.ta = a;
          d.thot = on && j === pol.line && pol.phase === "type" && c < pol.head && c >= pol.head - 2.5 ? 1 : 0;
        }
        for (const k of [1, 2, 3, 4, 7]) {
          const d = grid[c][k];
          d.tx = c; d.ty = cy + FOLD_Y[k] - 3 * f; d.ta = 0; d.thot = 0;
        }
      }
      return;
    }

    if (state === "done") {
      // 0–0.24s: all rows converge on the centre line. 0.26–0.72s: the line reels in to the left.
      const r = easeInOut(clamp((t - 0.26) / 0.46));
      const len = cols * (1 - r);
      const merged = lineContent(7, cols);
      for (let c = 0; c < cols; c++) {
        for (let k = 0; k < ROWS; k++) {
          const d = grid[c][k];
          d.ty = cy;
          d.thot = 0;
          if (k !== 0) { d.tx = c; if (t > 0.2) d.ta = 0; continue; } // collapse first, then fade
          const inside = c < len;
          d.tx = inside ? c : Math.max(0, len - 1); // dots past the tip are pulled into it
          d.ta = inside && (merged[c] || r > 0.08) ? 1 : 0;
          d.thot = inside && c >= len - 3 && r > 0 && r < 1 ? 1 : 0;
        }
      }
      return;
    }

    if (state === "error" || state === "silent") {
      // Flatline: everything settles on the baseline (red for error, dim ink for silence).
      for (let c = 0; c < cols; c++) for (let k = 0; k < ROWS; k++) {
        const d = grid[c][k];
        d.tx = c; d.ty = cy; d.ta = k === 0 ? (state === "error" ? 0.7 : 0.4) : 0; d.thot = 0;
      }
    }
  }

  function frame(now: number) {
    // Sleep once everything has faded out while idle; setState wakes the loop.
    if (state === "idle" && now - stateAt > 1200) { running = false; ctx.clearRect(0, 0, canvas.width, canvas.height); return; }
    raf = requestAnimationFrame(frame);
    const dt = Math.min(0.05, (now - last) / 1000);
    last = now;

    // Envelope: fast attack, slow release: lively, never jittery.
    const kEnv = level > env ? 1 - Math.exp(-dt / 0.03) : 1 - Math.exp(-dt / 0.2);
    env += (level - env) * kEnv;

    if (state === "listening") {
      while (now - lastPush >= STEP) {
        lastPush += STEP;
        hist.shift();
        hist.push(clamp(Math.pow(env, 0.78) * (0.95 + 0.05 * Math.sin(now * 0.018))));
        // A selection stays put; only the voice moves along it.
        if (rwCols === null) shiftColumns();
      }
      xOff = reduce || rwCols !== null ? 0 : -(now - lastPush) / STEP;
    } else {
      lastPush = now;
      xOff += (0 - xOff) * (1 - Math.exp(-dt / 0.08));
    }
    if (state === "polishing") {
      if (stage === "asr") {
        if (!reduce) {
          asrElapsed += dt;
          scan += dt * (cols / 1.45);
          if (scan > cols + 8) scan = -8;
        }
      } else if (!morph) {
        stepPolish(now, dt);
      }
    }

    if (morph) {
      const mElapsed = (now - morph.start) / 1000;
      if (mElapsed >= morph.totalDur) {
        seatDraftLines(morph.landAlpha);
        morph = null;
        if (stage !== "asr") {
          pol.phase = "type";
          pol.until = now;
        } else {
          asrElapsed = 0;
        }
      }
    }

    if (!morph) targets(now);

    const dpr = window.devicePixelRatio || 1;
    const cssW = cols * pitch;
    const cssH = ROWS * pitch;
    const bufW = Math.ceil(cssW * dpr);
    const bufH = Math.ceil(cssH * dpr);
    if (canvas.width !== bufW || canvas.height !== bufH) {
      canvas.width = bufW;
      canvas.height = bufH;
      canvas.style.width = `${cssW}px`;
      canvas.style.height = `${cssH}px`;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cssW, cssH);

    const pad = (pitch - dot) / 2;
    const kFade = reduce ? 1 : 1 - Math.exp(-dt / 0.055);
    const base = state === "error" ? error : ink;
    const baseRgb = state === "error" ? errorRgb : inkRgb;
    for (let c = 0; c < cols; c++) holdV[c] += (holdT[c] - holdV[c]) * kFade;

    const drawDot = (X: number, Y: number, alpha: number, hot: number, sz = dot) => {
      ctx.globalAlpha = Math.min(1, alpha);
      if (hot <= 0.02) {
        ctx.fillStyle = base;
      } else if (hot >= 0.98) {
        ctx.fillStyle = accent;
      } else {
        const r = Math.round(baseRgb[0] + (accentRgb[0] - baseRgb[0]) * hot);
        const g = Math.round(baseRgb[1] + (accentRgb[1] - baseRgb[1]) * hot);
        const b = Math.round(baseRgb[2] + (accentRgb[2] - baseRgb[2]) * hot);
        ctx.fillStyle = `rgb(${r},${g},${b})`;
      }
      ctx.fillRect(X, Y, sz, sz);
    };

    if (morph) {
      const targetHot = stage === "asr" ? 0 : 1;
      hotMix += (targetHot - hotMix) * (reduce ? 1 : 1 - Math.exp(-dt / 0.1));
      const mElapsed = (now - morph.start) / 1000;
      // Cool the live-mic orange edge smoothly over the first 0.24s in both ASR and LLM stages.
      const coolT = clamp(mElapsed / 0.24);
      const globalCool = 1 - coolT * coolT * (3 - 2 * coolT);
      for (const p of morph.particles) {
        const u = clamp((mElapsed - p.delay) / morph.colDur);
        const { y, a, e } = evalMorphParticle(p, u);
        if (a < 0.02) continue;
        const hot = p.shot * globalCool * (1 - e);
        const sz = p.ssz + (dot - p.ssz) * e;
        const pPad = (pitch - sz) / 2;
        const x = p.sx + (p.c - p.sx) * e;
        const X = x * pitch + pPad;
        const Y = y * pitch + pPad;
        drawDot(X, Y, a, hot, sz);
      }
      ctx.globalAlpha = 1;
      return;
    }

    const kPos = reduce ? 1 : 1 - Math.exp(-dt / 0.075);
    const kHot = reduce ? 1 : 1 - Math.exp(-dt / 0.028);
    const hotTarget = state === "polishing" && stage === "asr" ? 0 : 1;
    hotMix += (hotTarget - hotMix) * (reduce ? 1 : 1 - Math.exp(-dt / 0.14));
    for (const col of grid) for (const d of col) {
      if (now >= d.wait) {
        d.x += (d.tx - d.x) * kPos;
        d.y += (d.ty - d.y) * kPos;
        d.a += (d.ta - d.a) * kFade;
        d.hot += (d.thot - d.hot) * kHot;
      }
      if (d.a < 0.02) continue;
      const keep = 1 - holdV[Math.max(0, Math.min(cols - 1, Math.round(d.x + xOff)))];
      if (keep < 0.02) continue;
      const X = (d.x + xOff) * pitch + pad;
      const Y = d.y * pitch + pad;
      const hot = state === "error" ? 0 : d.hot * hotMix;
      drawDot(X, Y, d.a * keep, hot);
    }
    ctx.globalAlpha = 1;
  }

  function wake() {
    if (running) return;
    running = true;
    last = performance.now();
    raf = requestAnimationFrame(frame);
  }
  wake();

  return {
    setState,
    /** Processing sub-stage: `"asr"` runs the selected ASR motif; `"llm"` or `null` typesets in orange. */
    setStage,
    /** Choose the ASR animation motif while previewing/comparing variants. */
    setAsrVariant,
    /** Rewrite a selection whose text spans this many CSS px (null: ordinary dictation). Set before listening. */
    setRewrite(width: number | null) {
      rwCols = width === null ? null : clamp(Math.ceil(width / pitch), 1, cols);
    },
    /** The voice under a CSS x of the field, 0..1. */
    voiceAt,
    /** Rewriting: the CSS x the print head has overwritten up to (the whole field once its first pass is done). */
    get rewriteFront() {
      if (state !== "polishing" || stage === "asr") return 0;
      if (!rwFirstPass || pol.line > 0) return cols * pitch;
      return pol.phase === "type" ? Math.max(0, pol.head - 1) * pitch : 0;
    },
    setLevel(v: number) { level = clamp(v); },
    /** The smoothed voice envelope, 0..1: drive the lamp with it. */
    get envelope() { return env; },
    get state() { return state; },
    setColors(c: { ink?: string; accent?: string; error?: string }) {
      if (c.ink) { ink = c.ink; inkRgb = parseHex(c.ink); }
      if (c.accent) { accent = c.accent; accentRgb = parseHex(c.accent); }
      if (c.error) { error = c.error; errorRgb = parseHex(c.error); }
    },
    destroy() { cancelAnimationFrame(raf); running = false; },
    /** CSS size of the dot field. */
    get size() { return { width: cols * pitch, height: ROWS * pitch }; },
    /** Screen-column ranges [c0, c1) that yield this frame; everything else shows. */
    setHold(ranges: Array<[number, number]>) {
      holdT.fill(0);
      for (const [c0, c1] of ranges) for (let c = Math.max(0, Math.floor(c0)); c < Math.min(cols, Math.ceil(c1)); c++) holdT[c] = 1;
    },
    /** Hand off live-caption glyph dots so the next wave->text morph folds them directly. */
    seedMorphDots(seedDots: MorphSeedDot[]) {
      pendingSeedDots = seedDots.length ? seedDots : null;
    },
    /** The dots drawn in screen columns [c0, c1), in canvas CSS px. */
    snapshot(c0: number, c1: number) {
      const pad = (pitch - dot) / 2;
      const out: Array<{ x: number; y: number; a: number }> = [];
      for (const col of grid) for (const d of col) {
        const sc = d.x + xOff;
        if (sc < c0 || sc >= c1 || d.a < 0.05) continue;
        out.push({ x: sc * pitch + pad, y: d.y * pitch + pad, a: Math.min(1, d.a) });
      }
      return out;
    },
    pitch,
    dot,
  };
}

/** A believable speech level for demos: syllables inside phrases, with pauses. */
export function fakeSpeech(t: number): number {
  const cycle = t % 3.4;
  if (cycle > 2.6) return 0.03 * Math.random();
  const phraseEnv = Math.sin((cycle / 2.6) * Math.PI) ** 0.4;
  const syll = Math.max(0, Math.sin(t * 14.5) * 0.55 + Math.sin(t * 5.1 + 1) * 0.45);
  return clamp((0.16 + syll * 0.8 + Math.random() * 0.12) * phraseEnv);
}
