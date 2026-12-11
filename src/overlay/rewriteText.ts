/**
 * The selected text, drawn in the capsule's dot field while it is rewritten.
 *
 * The user should feel their words being read, over and over, while they say
 * what to change:
 *
 *   listening  the selection arrives character by character, each one coming
 *              out of a blur (soft, faint, a little low) into focus. Then it
 *              drifts left as an endless stream, end joined to start. Both edges
 *              are a variable blur: a character sharpens as it comes in from the
 *              right and dissolves as it leaves on the left. The voice
 *              (the engine's waveform history) brightens the characters it
 *              passes.
 *   polishing  the stream slows to a stop; the print head blurs the old text
 *              away, character by character, as it writes the new lines.
 *   after      everything blurs out.
 *
 * Each character is drawn on its own, with its own blur, opacity and colour.
 */
import type { createCapsuleMotion } from "@/lib/capsuleMotion";
import { ELLIPSIS, PARAGRAPH, rewriteExcerpt } from "@/lib/rewriteExcerpt";
import type { OverlayState } from "@/lib/types";

type Engine = ReturnType<typeof createCapsuleMotion>;

const FONT = `400 12px "NS Latin", "NS Sans", "HarmonyOS Sans SC", "Microsoft YaHei UI", sans-serif`;
const REST = [150, 150, 156]; // resting text
const LIT = [242, 242, 240]; // under the voice
const BASELINE = 14; // px from the field's top: the text sits on the field's centre
const SPEED = 15; // px/s, reading speed
const START = 0.75; // s before the stream starts to move
const GAP = 30; // px between the end of the selection and its start, going round
const EDGE = 22; // px of variable blur at each edge
const EDGE_BLUR = 3.2; // px, blur at the very edge
const IN_BLUR = 7; // px, a character arriving
const IN_TIME = 0.55; // s, one character coming into focus
const IN_SPREAD = 0.5; // s, from the first character arriving to the last in view
const OUT_BLUR = 6; // px, a character the head has overwritten
const OUT_TIME = 0.32; // s
const PARA_GAP = 14; // px, a paragraph break
const CUT_PAD = 5; // px each side of the ellipsis where a long selection is cut
const CUT_ALPHA = 0.55;

interface Char { ch: string; x: number; w: number; dim: boolean }
interface Ink { a: number; lit: number; gone: number }

const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const easeOut = (t: number) => 1 - Math.pow(1 - clamp01(t), 3);
const smooth = (t: number) => { const u = clamp01(t); return u * u * (3 - 2 * u); };
const mix = (p: number[], q: number[], t: number) => p.map((v, i) => Math.round(v + (q[i] - v) * t));

export function createRewriteText({ canvas, engine }: { canvas: HTMLCanvasElement; engine: Engine }) {
  const ctx = canvas.getContext("2d");
  const W = engine.size.width, H = engine.size.height;
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let chars: Char[] = [];
  let textW = 0;
  let loops = false; // the selection is longer than the field: it streams
  let phase: "off" | "listening" | "polishing" | "closing" = "off";
  let t0 = 0, tEnd = 0;
  let off = 0; // stream offset, px
  let v = 0; // stream speed, px/s
  let travelled = 0; // px moved so far: the left edge only blurs what the stream has carried there
  // Per drawn character (index + lap): smoothed state, so nothing ever jumps.
  const ink = new Map<number, Ink>();
  let raf = 0;
  let running = false;
  let last = performance.now();

  function layout(text: string) {
    chars = [];
    textW = 0;
    if (!ctx) return;
    ctx.font = FONT;
    // A long selection shows its start and end; a paragraph break is a gap.
    for (const ch of rewriteExcerpt(text)) {
      if (ch === PARAGRAPH) { textW += PARA_GAP; continue; }
      const cut = ch === ELLIPSIS;
      if (cut) textW += CUT_PAD;
      const w = ctx.measureText(ch).width;
      chars.push({ ch, x: textW, w, dim: cut });
      textW += w + (cut ? CUT_PAD : 0);
    }
    loops = textW > W - 6;
  }

  function frame() {
    const now = performance.now();
    const dt = Math.min(0.05, (now - last) / 1000);
    last = now;
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const bw = Math.ceil(W * dpr), bh = Math.ceil(H * dpr);
    if (canvas.width !== bw || canvas.height !== bh) { canvas.width = bw; canvas.height = bh; }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    if (phase === "off") { running = false; ink.clear(); return; }
    raf = requestAnimationFrame(frame);

    const t = (now - t0) / 1000;
    // The stream eases in, and eases to a stop when the rewrite starts.
    const vT = phase === "listening" && loops && t > START && !reduce ? SPEED : 0;
    v += (vT - v) * (1 - Math.exp(-dt / (vT > v ? 0.9 : 0.28)));
    if (loops) { off = (off + v * dt) % (textW + GAP); travelled += v * dt; }
    const leftIn = smooth(travelled / EDGE);
    // At rest, settle on a whole device pixel so the glyphs are sharp.
    const ox = v < 0.5 ? Math.round(off * dpr) / dpr : off;
    const front = phase === "polishing" ? engine.rewriteFront : 0;
    const closing = phase === "closing" ? smooth((now - tEnd) / 1000 / 0.3) : 0;
    const kLit = 1 - Math.exp(-dt / 0.09);
    const kGone = dt / OUT_TIME;

    ctx.font = FONT;
    ctx.textBaseline = "alphabetic";
    const period = textW + GAP;
    const laps = loops ? [0, 1, 2] : [0];
    let alive = closing < 1;
    for (const lap of laps) {
      for (let i = 0; i < chars.length; i++) {
        const c = chars[i];
        const x = c.x + lap * period - ox;
        if (x > W || x + c.w < 0) continue;
        const key = lap * chars.length + i;
        let s = ink.get(key);
        if (!s) { s = { a: 0, lit: 0, gone: 0 }; ink.set(key, s); }
        const mid = x + c.w / 2;

        // Arriving: left to right across the field, each out of a blur into focus.
        const at = ((c.x + lap * period) / W) * IN_SPREAD;
        const e = reduce ? 1 : easeOut((t - at) / IN_TIME);
        // The edges: a character focuses as it comes in and dissolves as it goes.
        const edge = loops ? smooth(Math.min(mid + EDGE * (1 - leftIn), W - mid) / EDGE) : 1;
        // The voice brightens what it passes.
        const voice = phase === "listening" ? engine.voiceAt(mid) : 0;
        s.lit += (clamp01(voice * 1.7 - 0.05) - s.lit) * kLit;
        // The head blurs away what it has written over.
        if (phase === "polishing" && x + c.w * 0.5 < front) s.gone = Math.min(1, s.gone + kGone);
        const g = smooth(s.gone);

        const a = e * edge * (1 - g) * (1 - closing) * (c.dim ? CUT_ALPHA : 1);
        if (a < 0.01) continue;
        const blur = reduce ? 0 : (1 - e) * IN_BLUR + (1 - edge) * EDGE_BLUR + g * OUT_BLUR + closing * 5;
        const y = BASELINE + (1 - e) * 3.5 - g * 2;
        const rgb = mix(REST, LIT, s.lit);
        ctx.filter = blur > 0.15 ? `blur(${blur.toFixed(2)}px)` : "none";
        ctx.globalAlpha = a;
        ctx.fillStyle = `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`;
        ctx.fillText(c.ch, x, v < 0.5 && e >= 1 ? Math.round(y * dpr) / dpr : y);
      }
    }
    ctx.filter = "none";
    ctx.globalAlpha = 1;
    if (!alive) phase = "off";
  }

  function wake() {
    if (running) return;
    running = true;
    last = performance.now();
    raf = requestAnimationFrame(frame);
  }

  return {
    /** Follow the capsule. `text` is the selection, or null for ordinary dictation. Call before the engine's setState. */
    setState(state: OverlayState, text: string | null) {
      if (state === "listening") {
        if (text && phase !== "listening") {
          layout(text);
          ink.clear();
          phase = "listening";
          t0 = performance.now();
          off = 0; v = 0; travelled = 0;
          wake();
        } else if (!text) {
          phase = "off";
        }
        engine.setRewrite(phase === "listening" ? Math.min(textW, W) : null);
      } else if (state === "polishing") {
        if (phase === "listening") phase = "polishing";
      } else if (phase === "listening" || phase === "polishing") {
        phase = "closing";
        tEnd = performance.now();
      }
      if (state === "hidden") engine.setRewrite(null);
    },
    destroy() { cancelAnimationFrame(raf); running = false; },
  };
}
