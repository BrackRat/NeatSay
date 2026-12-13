import * as React from "react";
import { motion } from "motion/react";
import { cn } from "@/lib/utils";

export interface Bubble {
  me: boolean;
  text: string;
}

/** Select demo timeline (ms): pointer in, press, drag across the text, hold, out. */
const IN = 250;
const DRAG_AT = 650;
const DRAG = 1100;
const OUT_AT = DRAG_AT + DRAG + 500;
const DEMO_END = OUT_AT + 300;

/** Where the box's first line puts the end of `text`, in the stage's coordinates. */
function caretPoint(el: HTMLTextAreaElement, text: string): { x: number; y: number } {
  const cs = getComputedStyle(el);
  const ctx = document.createElement("canvas").getContext("2d")!;
  ctx.font = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
  const left = el.offsetLeft + parseFloat(cs.borderLeftWidth) + parseFloat(cs.paddingLeft);
  const width = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
  const line = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.6;
  const top = el.offsetTop + parseFloat(cs.borderTopWidth) + parseFloat(cs.paddingTop);
  return { x: left + Math.min(ctx.measureText(text).width, width), y: top + line / 2 };
}

/**
 * The chat with a friend. The reply box is a real text box: dictation fills it, and
 * the text selected in it is what a rewrite works on (`onSelection`).
 */
export function ChatStage({
  bubbles,
  box,
  onBox,
  onSelection,
  boxRef,
  highlight,
  selectDemo,
}: {
  bubbles: Bubble[];
  box: string;
  onBox: (text: string) => void;
  onSelection: (start: number, end: number) => void;
  boxRef: React.RefObject<HTMLTextAreaElement | null>;
  /** The box was just rewritten: flashed once. */
  highlight: boolean;
  /** Bumped to play the move once: a pointer drags across the reply and selects it. */
  selectDemo: number;
}) {
  const pointerRef = React.useRef<HTMLDivElement | null>(null);
  const selectionRef = React.useRef(onSelection);
  selectionRef.current = onSelection;

  React.useEffect(() => {
    const el = boxRef.current, cur = pointerRef.current;
    if (!selectDemo || !el || !cur) return;
    const text = el.value;
    if (!text.trim()) return;
    el.focus();
    el.setSelectionRange(text.length, text.length);
    const from = caretPoint(el, ""), to = caretPoint(el, text);
    const t0 = performance.now();
    let raf = 0;
    const step = (now: number) => {
      const t = now - t0;
      const k = Math.min(1, Math.max(0, (t - DRAG_AT) / DRAG));
      const e = k < 0.5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2;
      const x = from.x + (to.x - from.x) * e;
      cur.style.transform = `translate(${x - 5}px, ${from.y - 9}px)`;
      cur.style.opacity = t < IN ? String(t / IN) : t > OUT_AT ? String(Math.max(0, 1 - (t - OUT_AT) / 300)) : "1";
      if (t >= DRAG_AT) {
        // A real selection, grown as the pointer moves.
        let n = 0;
        while (n < text.length && caretPoint(el, text.slice(0, n + 1)).x <= x + 1) n++;
        el.setSelectionRange(0, t >= DRAG_AT + DRAG ? text.length : n);
      }
      if (t < DEMO_END) raf = requestAnimationFrame(step);
      else {
        el.setSelectionRange(0, text.length);
        selectionRef.current(0, text.length);
      }
    };
    raf = requestAnimationFrame(step);
    // The user's own click or key takes over: the demo stops where it is.
    const stop = () => {
      cancelAnimationFrame(raf);
      cur.style.opacity = "0";
    };
    el.addEventListener("pointerdown", stop);
    el.addEventListener("keydown", stop);
    return () => {
      stop();
      el.removeEventListener("pointerdown", stop);
      el.removeEventListener("keydown", stop);
    };
  }, [selectDemo, boxRef]);

  const listRef = React.useRef<HTMLDivElement | null>(null);
  React.useEffect(() => {
    listRef.current?.scrollTo({ top: listRef.current.scrollHeight, behavior: "smooth" });
  }, [bubbles.length]);

  // Every selection change in the box, collapses included (React's onSelect misses
  // those, and a click's selection settles only after its mouseup).
  React.useEffect(() => {
    const onChange = () => {
      const el = boxRef.current;
      if (el && document.activeElement === el) selectionRef.current(el.selectionStart, el.selectionEnd);
    };
    document.addEventListener("selectionchange", onChange);
    return () => document.removeEventListener("selectionchange", onChange);
  }, [boxRef]);

  return (
    <div className="absolute inset-0 flex flex-col bg-[#F5F6F8] text-[#141517]">
      <div
        ref={pointerRef}
        className="pointer-events-none absolute top-0 left-0 z-10 opacity-0 drop-shadow-[0_1px_1.5px_rgba(255,255,255,.9)]"
      >
        <svg width="10" height="18" viewBox="0 0 10 18">
          <path d="M1 1 H4 Q5 1 5 2.5 V15.5 Q5 17 4 17 H1 M9 1 H6 Q5 1 5 2.5 M5 15.5 Q5 17 6 17 H9" fill="none" stroke="#141517" strokeWidth="1.4" strokeLinecap="round" />
        </svg>
      </div>
      <div className="flex h-[38px] shrink-0 items-center border-b border-black/[.07] bg-white px-3.5 text-[13px] font-semibold">
        阿杰
      </div>
      <div ref={listRef} className="flex flex-1 flex-col gap-2 overflow-y-auto p-3.5">
        {bubbles.map((b, i) => (
          <motion.div
            key={i}
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.2 }}
            className={cn(
              "max-w-[70%] rounded-xl px-[11px] py-[7px] text-[13px] leading-relaxed shadow-[0_1px_2px_rgba(0,0,0,.05)]",
              b.me ? "self-end bg-[#95EC69]" : "self-start bg-white"
            )}
          >
            {b.text}
          </motion.div>
        ))}
      </div>
      <textarea
        ref={boxRef}
        value={box}
        rows={2}
        spellCheck={false}
        onChange={(e) => onBox(e.target.value)}
        className={cn(
          "mx-3 mb-3 shrink-0 resize-none rounded-lg border border-[#8AB4F8] bg-white px-3 py-[9px] text-[13px] leading-relaxed text-[#141517] shadow-[0_0_0_3px_rgba(138,180,248,.25)] outline-none transition-colors duration-700 selection:bg-[#BBD3FB]",
          highlight && "bg-[#FFF1E8]"
        )}
      />
    </div>
  );
}
