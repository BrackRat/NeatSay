/**
 * Live caption glyphs (ported from the approved prototype capsule-glyph-v5).
 *
 * Recognised text gathers out of the waveform's own dots as it flows left: the
 * sound a word came from becomes that word, drawn on the caption's 14px font.
 * The glyphs sit on one continuous line (no overlap), keep flowing left and fade
 * at the capsule's left edge. The caption above shows each character the moment it
 * arrives (the app's `ns-incoming-in` entrance), at the same time as it starts to
 * form in the capsule, so someone reading the caption sees no extra delay. When
 * speech outruns the line, the line speeds up smoothly.
 */
import type { createCapsuleMotion } from "@/lib/capsuleMotion";
import { commonPrefix, lineSpeedTarget } from "@/lib/liveCaption";

type Engine = ReturnType<typeof createCapsuleMotion>;

const INK = "#F2F2F0";
const GRAY = "#8A8A90";
const STEP = 42; // ms per waveform column (the engine's)
const FONT_PX = 14;
const ROWS = 15; // 15 × 1.1 = 16.5px glyph box, centred in the waveform
const DOT_G = 0.9; // a glyph dot on the 1.1px grid

interface Sample { adv: number; cols: number; dots: Array<{ c: number; r: number; a: number }> }
interface Seed { x: number; y: number; a: number }
interface Dot { x: number; y: number; a: number; sz: number; g: number; tx: number; ty: number; ta: number; tsz: number; tg: number; dead?: boolean }
interface Cell { s: { c: number; r: number; a: number }; lx: number; ly: number; seed: Seed; share: number; dot: Dot }
interface Glyph { ch: string; span: HTMLSpanElement; pending: boolean; sample: Sample; cells: Cell[]; sx: number; shown: boolean; shownAt: number; word?: Word }
interface Word { glyphs: Glyph[]; t0: number; sc0: number; sc1: number; seeds: Seed[]; startX: number; flushed: boolean }
interface Entry { ch: string; span: HTMLSpanElement; glyph: Glyph; final: boolean }

const LINE_H = 22; // the caption's line height
const ENTRANCE_MS = 340; // ns-incoming-in, plus a frame

const easeK = (dt: number, tau: number) => 1 - Math.exp(-dt / tau);
const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));

const sampleCache = new Map<string, Sample>();
function sample(ch: string, pd: number): Sample {
  const hit = sampleCache.get(ch);
  if (hit) return hit;
  const K = 8;
  const c = document.createElement("canvas");
  const x = c.getContext("2d");
  const font = (px: number) => `400 ${px}px "NS Latin", "NS Sans"`;
  const out: Sample = { adv: FONT_PX * 0.6, cols: 1, dots: [] };
  if (!x) return out;
  x.font = font(FONT_PX);
  out.adv = x.measureText(ch).width; // the same advance the caption uses
  out.cols = Math.max(1, Math.round(out.adv / pd));
  if (ch.trim()) {
    c.width = out.cols * K;
    c.height = ROWS * K;
    x.font = font(FONT_PX * K);
    x.textBaseline = "middle";
    x.fillStyle = "#000";
    x.fillText(ch, (c.width - out.adv * K) / 2, c.height / 2 + FONT_PX * K * 0.04);
    const img = x.getImageData(0, 0, c.width, c.height).data;
    for (let r = 0; r < ROWS; r++) for (let q = 0; q < out.cols; q++) {
      let s = 0;
      for (let yy = 0; yy < K; yy++) for (let xx = 0; xx < K; xx++) s += img[((r * K + yy) * c.width + q * K + xx) * 4 + 3];
      const cov = s / (K * K * 255);
      // Coverage becomes brightness, so the dot glyph keeps the font's weight.
      if (cov > 0.1) out.dots.push({ c: q, r, a: Math.min(1, 0.15 + cov * 1.05) });
    }
  }
  sampleCache.set(ch, out);
  return out;
}

export interface LiveGlyphsParts {
  fx: HTMLCanvasElement; // covers the whole window
  wave: HTMLCanvasElement; // the engine's canvas
  caption: HTMLElement; // the caption box (sized here)
  text: HTMLElement; // the caption's text layer (filled here)
  engine: Engine;
}

export function createLiveGlyphs({ fx, wave, caption, text, engine }: LiveGlyphsParts) {
  // Formed glyphs in ink, still-forming ones in gray; the agent card's light surface swaps both.
  let ink = INK, gray = GRAY;
  const P = engine.pitch;
  const PD = P / 2;
  const COLS = Math.round(engine.size.width / P);
  const V0 = P / STEP; // the waveform's speed, px/ms
  const fctx = fx.getContext("2d");

  let dots: Dot[] = [];
  let words: Word[] = [];
  let model: Entry[] = [];
  // Characters whose entrance has finished join one plain text run, so the caption
  // is set like any other text (kerning, punctuation spacing, CJK–Latin spacing).
  // Only the newest few stay separate boxes while they animate in.
  const settled = document.createElement("span");
  text.appendChild(settled);
  let settledN = 0;
  const syncSettled = () => {
    const s = model.slice(0, settledN).map((m) => m.ch).join("");
    if (settled.textContent !== s) settled.textContent = s;
  };
  const line = { off: 0, tail: 0, v: V0 };
  let scrolling = true;
  let audioCursor = 0;
  let capW = 0, capH = 0, capY = 0;
  let open = false;
  let raf = 0;
  let lastT = performance.now();

  const waveRect = () => {
    const f = fx.getBoundingClientRect(), r = wave.getBoundingClientRect();
    return { x: r.left - f.left, y: r.top - f.top, w: r.width, h: r.height };
  };
  const colFor = (t: number, audioT: number) => COLS - 1 - (t - audioT) / STEP;
  const makeDot = (x: number, y: number): Dot => {
    const d: Dot = { x, y, a: 0, sz: engine.dot, g: 0, tx: x, ty: y, ta: 0, tsz: engine.dot, tg: 0 };
    dots.push(d);
    return d;
  };

  // Each cell grows out of the waveform dot at the same relative place in the stretch.
  function buildCells(g: Glyph) {
    const word = g.word!;
    const old = g.cells;
    const last = word.glyphs[word.glyphs.length - 1];
    const x0 = word.glyphs[0].sx, x1 = last.sx + last.sample.adv;
    const sx0 = word.sc0 * P, sw = (word.sc1 - word.sc0) * P;
    const wr = waveRect(), oy = (wr.h - ROWS * PD) / 2;
    g.cells = g.sample.dots.map((s, i) => {
      const lx = s.c * PD, ly = oy + s.r * PD;
      const ux = sx0 + ((g.sx + lx - x0) / Math.max(1, x1 - x0)) * sw;
      let best = 0, bd = Infinity;
      word.seeds.forEach((sd, k) => {
        const d = (sd.x - ux) ** 2 + (sd.y - ly) ** 2 * 0.35;
        if (d < bd) { bd = d; best = k; }
      });
      const prev = old[i];
      const dot = prev ? prev.dot : makeDot(wr.x + word.seeds[best].x, wr.y + word.seeds[best].y);
      return { s, lx, ly, seed: word.seeds[best], share: 0, dot };
    });
    // The first cell on a seed carries its brightness; the others are born from it.
    const used = new Set<Seed>();
    for (const c of g.cells) if (!used.has(c.seed)) { used.add(c.seed); c.share = 1; }
    for (let i = g.cells.length; i < old.length; i++) old[i].dot.dead = true;
  }

  function claimWord(glyphs: Glyph[], a0: number, a1: number, t: number) {
    const w = waveRect();
    const c0 = Math.max(1, Math.floor(colFor(t, a0)));
    const c1 = Math.min(COLS, Math.max(c0 + 1, Math.ceil(colFor(t, a1))));
    // Only sound to the right of the previous word can gather (no crossing, no sharing).
    const prev = words[words.length - 1];
    const prevSound = prev && !prev.flushed ? (prev.sc1 - (t - prev.t0) / STEP) * P : 0;
    const floor = Math.max(line.tail - line.off, prevSound);
    let seeds: Seed[] = engine.snapshot(c0, c1).filter((d) => d.x >= floor);
    if (!seeds.length) seeds = [{ x: Math.max(floor, ((c0 + c1) * P) / 2), y: w.h / 2, a: 0.24 }];
    const sc0 = Math.max(c0, floor / P);
    // The word starts where its sound starts, or right after the previous word.
    let sx = Math.max(c0 * P + line.off, line.tail);
    for (const g of glyphs) { g.sx = sx; sx += g.sample.adv; }
    line.tail = sx;
    const word: Word = { glyphs, t0: t, sc0, sc1: Math.max(sc0 + 1, c1), seeds, startX: glyphs[0].sx - line.off, flushed: false };
    for (const g of glyphs) { g.word = word; buildCells(g); }
    words.push(word);
  }

  const showGlyph = (g: Glyph) => { g.shown = true; g.shownAt = performance.now(); g.span.classList.add("show"); };

  function stepWords(t: number, dtMs: number) {
    const w = waveRect();
    const fadeW = 0.12 * w.w; // the waveform canvas's own left fade
    const formX = fadeW + 6; // fully formed here
    line.v += (lineSpeedTarget(V0, line.tail - line.off, w.w) - line.v) * easeK(dtMs, 220);
    if (scrolling) line.off += line.v * dtMs;

    const holds: Array<[number, number]> = [];
    for (const word of words) {
      if (word.flushed) continue;
      const ride = (t - word.t0) / STEP; // columns the sound has moved
      // Formation follows distance travelled, so a faster line also forms faster.
      const x = word.glyphs[0].sx - line.off;
      const need = Math.max(V0 * 420, word.startX - formX);
      const e = easeInOut(clamp01((word.startX - x) / need));
      let alive = false, gx0 = Infinity, gx1 = -Infinity;
      for (const g of word.glyphs) {
        const gx = g.sx - line.off;
        gx0 = Math.min(gx0, gx);
        gx1 = Math.max(gx1, gx + g.sample.adv);
        for (const c of g.cells) {
          const d = c.dot;
          const sx = c.seed.x - ride * P, sy = c.seed.y;
          const tx = sx + (gx + c.lx - sx) * e, ty = sy + (c.ly - sy) * e;
          d.tx = w.x + tx;
          d.ty = w.y + ty;
          d.ta = (c.seed.a * c.share * (1 - e) + c.s.a * e) * clamp01(tx / fadeW) * clamp01((w.w - tx) / 4);
          d.tsz = engine.dot + (DOT_G - engine.dot) * e;
          d.tg = g.pending ? e : 1; // ink as it takes shape
          if (tx > -2) alive = true;
        }
      }
      // The used-up stretch of waveform stays hidden as it rides out; so does what lies under the glyphs.
      holds.push([word.sc0 - ride, word.sc1 - ride]);
      if (gx1 > gx0) holds.push([gx0 / P - 0.5, gx1 / P + 0.5]);
      if (!alive && word.glyphs.every((g) => g.shown)) {
        word.flushed = true;
        word.glyphs.forEach((g) => g.cells.forEach((c) => (c.dot.dead = true)));
      }
    }
    engine.setHold(scrolling ? holds : []);
  }

  function layoutCaption() {
    const now = performance.now();
    let n = settledN;
    while (n < model.length && model[n].glyph.shown && now - model[n].glyph.shownAt > ENTRANCE_MS) model[n++].span.remove();
    if (n !== settledN) { settledN = n; syncSettled(); }
    let right = 0, bottom = 0;
    if (settledN) {
      right = settled.offsetLeft + settled.offsetWidth;
      bottom = Math.ceil((settled.offsetTop + settled.offsetHeight) / LINE_H) * LINE_H;
    }
    for (let k = settledN; k < model.length; k++) {
      const m = model[k];
      if (!m.glyph.shown) break;
      right = Math.max(right, m.span.offsetLeft + m.span.offsetWidth);
      bottom = Math.max(bottom, m.span.offsetTop + m.span.offsetHeight);
    }
    const visH = Math.min(bottom, 44); // two lines; older lines scroll up out of view
    const w = right ? Math.ceil(right) + 28 : 0, h = bottom ? visH + 20 : 0, y = -(bottom - visH);
    if (w !== capW) { caption.style.width = `${w}px`; capW = w; }
    if (h !== capH) { caption.style.height = `${h}px`; capH = h; }
    if (y !== capY) { text.style.transform = `translateY(${y}px)`; capY = y; }
    caption.classList.toggle("on", open && w > 0);
  }

  function frame() {
    raf = requestAnimationFrame(frame);
    const t = performance.now();
    const rawMs = Math.min(1000, t - lastT);
    const dt = Math.min(0.25, rawMs / 1000);
    lastT = t;
    if (!open && !dots.length) return;

    stepWords(t, rawMs); // the line moves on real elapsed time, like the waveform
    const kFade = easeK(dt, 0.055), kTrack = easeK(dt, 0.03);
    for (const d of dots) {
      // A dot no glyph owns any more fades out where it stands (nothing else updates it).
      if (d.dead) d.ta = 0;
      d.x += (d.tx - d.x) * kTrack;
      d.y += (d.ty - d.y) * kTrack;
      d.sz += (d.tsz - d.sz) * kTrack;
      d.a += (d.ta - d.a) * (d.dead ? kFade : kTrack);
      d.g += (d.tg - d.g) * kFade;
    }
    dots = dots.filter((d) => !(d.dead && d.a < 0.02));

    if (fctx) {
      const dpr = window.devicePixelRatio || 1;
      const bw = Math.round(fx.clientWidth * dpr), bh = Math.round(fx.clientHeight * dpr);
      if (fx.width !== bw || fx.height !== bh) { fx.width = bw; fx.height = bh; }
      fctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      fctx.clearRect(0, 0, fx.clientWidth, fx.clientHeight);
      for (const [color, pick] of [[ink, (d: Dot) => d.g], [gray, (d: Dot) => 1 - d.g]] as const) {
        fctx.fillStyle = color;
        for (const d of dots) {
          const a = pick(d) * Math.min(1, d.a);
          if (a < 0.02) continue;
          fctx.globalAlpha = a;
          fctx.fillRect(d.x, d.y, d.sz, d.sz);
        }
      }
      fctx.globalAlpha = 1;
    }
    layoutCaption();
  }
  raf = requestAnimationFrame(frame);

  return {
    /** The glyphs' colours, to match the surface they form on. */
    setColors(c: { ink: string; gray: string }) {
      ink = c.ink;
      gray = c.gray;
    },
    /** A new recognition result: `spokenAt` is when its newest sound was spoken (page clock). */
    applyText(next: string, definite: number, spokenAt: number) {
      const t = performance.now();
      if (!open) { open = true; audioCursor = Math.min(spokenAt, t - 600); }
      const chars = Array.from(next);
      const i = commonPrefix(model.map((m) => m.ch), chars);
      for (let j = i; j < Math.min(model.length, chars.length); j++) {
        const m = model[j], g = m.glyph;
        m.ch = chars[j];
        g.ch = chars[j];
        if (j < settledN) {
          // Settled text is corrected in place.
        } else if (g.shown) {
          // A revision in the caption is a quiet swap.
          m.span.classList.add("snap");
          m.span.classList.remove("show");
          void m.span.offsetWidth;
          m.span.classList.remove("snap");
          m.span.textContent = chars[j];
          requestAnimationFrame(() => m.span.classList.add("show"));
        } else {
          // Still forming: the same dots rearrange into the corrected glyph.
          m.span.textContent = chars[j];
          g.sample = sample(chars[j], PD);
          if (g.word && !g.word.flushed) buildCells(g);
        }
      }
      for (let j = chars.length; j < model.length; j++) {
        model[j].span.remove();
        model[j].glyph.cells.forEach((c) => (c.dot.dead = true));
        model[j].glyph.cells = [];
      }
      model.length = Math.min(model.length, chars.length);
      settledN = Math.min(settledN, model.length);
      syncSettled();
      const fresh: Glyph[] = [];
      for (let j = model.length; j < chars.length; j++) {
        const span = document.createElement("span");
        span.className = "ns-cap-g";
        span.textContent = chars[j];
        text.appendChild(span);
        const g: Glyph = { ch: chars[j], span, pending: true, sample: sample(chars[j], PD), cells: [], sx: 0, shown: false, shownAt: 0 };
        fresh.push(g);
        model.push({ ch: chars[j], span, glyph: g, final: false });
      }
      if (fresh.length) {
        if (scrolling) {
          const end = Math.max(spokenAt, audioCursor + 1);
          claimWord(fresh, audioCursor, end, t);
          audioCursor = end;
        }
        // The caption and the capsule start together.
        fresh.forEach(showGlyph);
      }
      for (let j = 0; j < Math.min(definite, model.length); j++) {
        const m = model[j];
        if (!m.final) { m.final = true; m.glyph.pending = false; }
      }
    },
    /** Recording stopped: the waveform stops, so what is still in the capsule goes to the caption. */
    flush(handoff = false) {
      scrolling = false;
      engine.setHold([]);
      for (const word of words) {
        if (word.flushed) continue;
        word.flushed = true;
        for (const g of word.glyphs) {
          g.cells.forEach((c) => { c.dot.ta = 0; c.dot.dead = true; });
          if (!g.shown) showGlyph(g);
        }
      }
      if (handoff && dots.length) {
        const w = waveRect();
        const seeded = [];
        for (const d of dots) {
          const visA = Math.min(1, d.a) * (0.55 + 0.45 * d.g);
          if (visA < 0.02) continue;
          const gx = (d.x - w.x - (P - d.sz) / 2) / P;
          const gy = (d.y - w.y - (P - d.sz) / 2) / P;
          if (gx < -0.5 || gx >= COLS + 0.5) continue;
          seeded.push({ x: gx, y: gy, a: visA, sz: d.sz });
        }
        engine.seedMorphDots(seeded);
        dots = [];
        if (fctx) fctx.clearRect(0, 0, fx.clientWidth, fx.clientHeight);
      }
    },
    /** Caption fades out (done, error, hidden). */
    close() {
      open = false;
      caption.classList.remove("on");
    },
    /**
     * Ready for the next dictation. `fromWave` false: the dots are not a waveform
     * (they hold the text being rewritten), so words only appear in the caption.
     */
    reset(fromWave = true) {
      for (const m of model) m.span.remove();
      model = [];
      settledN = 0;
      settled.textContent = "";
      words = [];
      for (const d of dots) d.dead = true;
      line.off = 0; line.tail = 0; line.v = V0;
      scrolling = fromWave;
      open = false;
      engine.setHold([]);
      caption.classList.remove("on");
      layoutCaption();
    },
    destroy() {
      cancelAnimationFrame(raf);
      for (const m of model) m.span.remove();
      settled.remove();
      engine.setHold([]);
    },
  };
}

export type LiveGlyphs = ReturnType<typeof createLiveGlyphs>;
