/**
 * NeatSay hero motion, v0.4.
 *
 * One pool of dots (COLS × 7) lives for the whole dictation. Every state is a
 * different arrangement of the same dots, so a state change is never a cut:
 *
 *   listening  a mirrored waveform that flows in from the right. The dots ride
 *              with the wave (state is handed column to column), so the scroll
 *              is continuous instead of stepping one column at a time.
 *   polishing  the waveform folds vertically into three lines of "text". An
 *              orange print head typesets the lines; when the block is full the
 *              paper feeds up one line, like a printer that keeps going.
 *   done       the lines merge into one and the line reels in to the left,
 *              into the check mark, as the text is handed to the cursor.
 *   error      everything settles on the baseline and turns signal red.
 *
 * Rewriting a selection (setRewrite): the selected text itself is drawn over
 * the dot field (in the app: overlay/rewriteText.ts); the dots carry what happens to it.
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

const ROWS = 7;
// Row slots grow out from the centre: 0, -1, +1, -2, +2, -3, +3.
const SLOT = [0, -1, 1, -2, 2, -3, 3];
const STEP = 60; // ms per waveform column
const CPS = 86; // typeset speed, columns per second
const FEED = 0.26; // s, one line feed
// Polishing: which dot row carries which text line, and its offset from centre.
// Line 3 waits below the window and rises in during a feed.
const LINE_K = [3, 0, 4, 6];
const LINE_Y = [-2, 0, 2, 4];
// Rows that are not a line fold into their nearest line and fade out.
const FOLD_Y = { 1: -2, 2: 2, 5: -2 };

const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const easeInOut = (t) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

function rand(seed) {
  const s = Math.sin(seed * 127.1 + 311.7) * 43758.5453;
  return s - Math.floor(s);
}

/** A deterministic line of "words": true = ink. Every fourth line ends a paragraph. */
function lineContent(id, cols) {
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

export function createCapsuleMotion(
  canvas,
  { cols = 38, pitch = 3, dot = 2, ink = "#F2F2F0", accent = "#FF6A2B", error = "#FF5A5F" } = {},
) {
  const ctx = canvas.getContext("2d");
  const cy = (ROWS - 1) / 2;
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // grid[c][k]: smoothed state + target for each dot.
  const grid = [];
  for (let c = 0; c < cols; c++) {
    const col = [];
    for (let k = 0; k < ROWS; k++) col.push({ x: c, y: cy, a: 0, hot: 0, tx: c, ty: cy, ta: 0, thot: 0, wait: 0 });
    grid.push(col);
  }

  let state = "idle";
  let stateAt = performance.now();
  let level = 0;
  let env = 0;
  const hist = new Array(cols).fill(0);
  let lastPush = performance.now();
  let xOff = 0;
  let raf = 0;
  let last = performance.now();
  // Polishing typesetter.
  const pol = { base: 0, line: 0, head: 0, phase: "wait", until: 0, f: 0 };
  const lines = [];
  const refreshLines = () => { for (let j = 0; j < 4; j++) lines[j] = lineContent(pol.base + j, cols); };
  // Rewrite: how many columns the selected text spans (null: ordinary dictation),
  // and whether the print head has finished its first pass over it.
  let rwCols = null;
  let rwFirstPass = false;

  /** The voice at a CSS x in the field, sliding through at sub-column speed. */
  function voiceAt(x) {
    const phase = reduce ? 0 : clamp((performance.now() - lastPush) / STEP);
    const c = x / pitch;
    const i = clamp(Math.floor(c), 0, cols - 1), j = clamp(i + 1, 0, cols - 1);
    const at = (k) => hist[clamp(k, 0, cols - 1)] + (hist[clamp(k + 1, 0, cols - 1)] - hist[clamp(k, 0, cols - 1)]) * phase;
    return at(i) + (at(j) - at(i)) * (c - Math.floor(c));
  }

  /** A state change travels as a wave: column order, then outward from the centre row. */
  function stagger(dir) {
    const now = performance.now();
    for (const col of grid) for (let k = 0; k < ROWS; k++) {
      const d = col[k];
      const order = dir > 0 ? d.x : cols - 1 - d.x;
      d.wait = reduce ? 0 : now + order * (dir > 0 ? 6 : 4) + Math.abs(SLOT[k]) * 14;
    }
  }

  function setState(next) {
    if (next === state) return;
    const prev = state;
    state = next;
    stateAt = performance.now();
    if (next === "listening" && prev === "idle") hist.fill(0);
    if (next === "polishing") {
      pol.base = Math.floor(Math.random() * 1000) * 4;
      pol.line = 0; pol.head = 0; pol.f = 0;
      pol.phase = "wait"; pol.until = stateAt + 320;
      refreshLines();
      rwFirstPass = rwCols !== null;
    }
    // The selection is already on screen: no wave to sweep in, it is the text that changes.
    if (rwCols !== null && next === "polishing") return;
    stagger(next === "done" ? -1 : 1);
  }

  /** Hand every dot's state to the column on its left (the wave moves, dots ride it). */
  function shiftColumns() {
    for (let c = 0; c < cols - 1; c++) for (let k = 0; k < ROWS; k++) {
      const a = grid[c][k], b = grid[c + 1][k];
      a.y = b.y; a.a = b.a; a.hot = b.hot;
    }
    for (const d of grid[cols - 1]) { d.y = cy; d.a = 0; d.hot = 0; }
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

  function stepPolish(now, dt) {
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

  function targets(now) {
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
        const half = hist[c] * 3.2; // half-height in rows, continuous
        const fadeOld = 0.22 + 0.78 * Math.pow(age, 1.5);
        const hot = clamp((age - 0.9) / 0.1);
        for (let k = 0; k < ROWS; k++) {
          const d = grid[c][k];
          const s = Math.abs(SLOT[k]);
          // The outermost lit dot fades with the sub-row remainder: amplitude reads smoothly.
          const a = s === 0 ? 0.42 + 0.58 * clamp(half * 1.5) : clamp(half - s + 0.55);
          d.tx = c; d.ty = cy + SLOT[k]; d.ta = a * fadeOld; d.thot = a > 0.05 ? hot : 0;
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
          d.tx = c; d.ty = cy + LINE_Y[j] - 2 * f; d.ta = a;
          d.thot = on && j === pol.line && pol.phase === "type" && c < pol.head && c >= pol.head - 2.5 ? 1 : 0;
        }
        for (const k of [1, 2, 5]) {
          const d = grid[c][k];
          d.tx = c; d.ty = cy + FOLD_Y[k] - 2 * f; d.ta = 0; d.thot = 0;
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

    if (state === "error") {
      for (let c = 0; c < cols; c++) for (let k = 0; k < ROWS; k++) {
        const d = grid[c][k];
        d.tx = c; d.ty = cy; d.ta = k === 0 ? 0.7 : 0; d.thot = 0;
      }
    }
  }

  function frame(now) {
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
        hist.push(clamp(env * (0.82 + Math.random() * 0.36)));
        // A selection stays put; only the voice moves along it.
        if (rwCols === null) shiftColumns();
      }
      xOff = reduce || rwCols !== null ? 0 : -(now - lastPush) / STEP;
    } else {
      lastPush = now;
      xOff += (0 - xOff) * (1 - Math.exp(-dt / 0.08));
    }
    if (state === "polishing") stepPolish(now, dt);

    targets(now);

    // Snap the grid to whole device pixels: at 125% / 150% scaling a fractional
    // pitch would make some gaps vanish and the dots smear into bands.
    const dpr = window.devicePixelRatio || 1;
    const px = Math.max(2, Math.round(pitch * dpr));
    const size = Math.max(1, px - Math.max(1, Math.round((pitch - dot) * dpr)));
    if (canvas.width !== cols * px) {
      canvas.width = cols * px;
      canvas.height = ROWS * px;
      canvas.style.width = `${(cols * px) / dpr}px`;
      canvas.style.height = `${(ROWS * px) / dpr}px`;
    }
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);

    const kPos = reduce ? 1 : 1 - Math.exp(-dt / 0.075);
    const kFade = reduce ? 1 : 1 - Math.exp(-dt / 0.055);
    const kHot = reduce ? 1 : 1 - Math.exp(-dt / 0.028);
    const base = state === "error" ? error : ink;
    for (const col of grid) for (const d of col) {
      if (now >= d.wait) {
        d.x += (d.tx - d.x) * kPos;
        d.y += (d.ty - d.y) * kPos;
        d.a += (d.ta - d.a) * kFade;
        d.hot += (d.thot - d.hot) * kHot;
      }
      if (d.a < 0.02) continue;
      const X = Math.round((d.x + xOff) * px);
      const Y = Math.round(d.y * px);
      const hot = state === "error" ? 0 : d.hot;
      if (hot < 0.98) { ctx.globalAlpha = Math.min(1, d.a) * (1 - hot); ctx.fillStyle = base; ctx.fillRect(X, Y, size, size); }
      if (hot > 0.02) { ctx.globalAlpha = Math.min(1, d.a) * hot; ctx.fillStyle = accent; ctx.fillRect(X, Y, size, size); }
    }
    ctx.globalAlpha = 1;
  }

  raf = requestAnimationFrame(frame);

  return {
    setState,
    /** Rewrite a selection whose text spans this many CSS px (null: ordinary dictation). Set before listening. */
    setRewrite(width) {
      rwCols = width == null ? null : clamp(Math.ceil(width / pitch), 1, cols);
    },
    /** The voice under a CSS x of the field, 0..1. */
    voiceAt,
    /** Rewriting: the CSS x the print head has overwritten up to (the whole field once its first pass is done). */
    get rewriteFront() {
      if (state !== "polishing") return 0;
      if (!rwFirstPass || pol.line > 0) return cols * pitch;
      return pol.phase === "type" ? Math.max(0, pol.head - 1) * pitch : 0;
    },
    setLevel(v) { level = clamp(v); },
    /** The smoothed voice envelope, 0..1: drive the lamp with it. */
    get envelope() { return env; },
    get state() { return state; },
    setColors(c) { if (c.ink) ink = c.ink; if (c.accent) accent = c.accent; if (c.error) error = c.error; },
    destroy() { cancelAnimationFrame(raf); },
    /** CSS size after snapping the grid to device pixels. */
    get size() { const d = window.devicePixelRatio || 1, p = Math.max(2, Math.round(pitch * d)); return { width: (cols * p) / d, height: (ROWS * p) / d }; },
  };
}

/** A believable speech level for demos: syllables inside phrases, with pauses. */
export function fakeSpeech(t) {
  const cycle = t % 3.4;
  if (cycle > 2.6) return 0.03 * Math.random();
  const phraseEnv = Math.sin((cycle / 2.6) * Math.PI) ** 0.4;
  const syll = Math.max(0, Math.sin(t * 14.5) * 0.55 + Math.sin(t * 5.1 + 1) * 0.45);
  return clamp((0.16 + syll * 0.8 + Math.random() * 0.12) * phraseEnv);
}
