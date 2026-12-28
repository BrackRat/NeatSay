import * as React from "react";
import type { OverlayPayload, OverlayState } from "@/lib/types";
import { cn } from "@/lib/utils";

export const INK = "#F2F2F0";
export const ACC = "#FF6A2B";
export const ERR = "#FF5A5F";
export const EASE = "cubic-bezier(.2,0,0,1)";

export const LABEL: Record<Exclude<OverlayState, "hidden">, string> = {
  listening: "聆听中",
  polishing: "整理中",
  done: "已输入",
  silent: "没听到声音",
  error: "处理失败",
  agent: "Agent",
};

/** Labels while rewriting a selection: the speech is an instruction, not text to type. */
export const REWRITE_LABEL: Partial<Record<OverlayState, string>> = {
  listening: "修改中",
  polishing: "修改中",
  done: "已修改",
};

/** Processing label inside `polishing`: honest per-stage wording for two-step vs single-step. */
export function polishingLabel(stage?: string | null, rewrite?: boolean): string {
  if (stage === "asr") return "转录中";
  if (stage === "llm") return rewrite ? "修改中" : "润色中";
  return rewrite ? "修改中" : "整理中";
}

export function formatTimer(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** A capsule section that animates its width to fit its content (0 when closed). */
export function Slot({
  open,
  contentKey,
  snap,
  className,
  children,
}: {
  open: boolean;
  contentKey: string;
  snap?: boolean;
  className?: string;
  children?: React.ReactNode;
}) {
  const outer = React.useRef<HTMLSpanElement>(null);
  const inner = React.useRef<HTMLSpanElement>(null);
  const noAnim = !open && !!snap;
  React.useLayoutEffect(() => {
    const el = outer.current;
    const content = inner.current;
    if (!el || !content) return;
    if (noAnim) {
      el.style.width = "0px";
      return;
    }
    const sync = () => {
      const w0 = el.offsetWidth;
      const w1 = open ? content.offsetWidth : 0;
      if (w0 === w1) return;
      el.style.width = `${w0}px`;
      void el.offsetWidth;
      el.style.width = `${w1}px`;
    };
    sync();
    if (!open || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(sync);
    ro.observe(content);
    return () => ro.disconnect();
  }, [open, contentKey, noAnim]);
  return (
    <span
      ref={outer}
      className={cn("inline-flex shrink-0 items-center overflow-hidden", open ? "ml-3 opacity-100" : "ml-0 opacity-0", className)}
      style={{
        width: 0,
        transition: noAnim ? "none" : `width .24s ${EASE}, margin .24s ${EASE}, opacity .18s`,
      }}
    >
      <span ref={inner} className="inline-flex w-max items-center gap-1.5 whitespace-nowrap">
        {children}
      </span>
    </span>
  );
}

/** Label that prints in with an orange head whenever it changes. */
export function PrintLabel({ text, className }: { text: string; className?: string }) {
  return (
    <span key={text} className={cn("print", className)}>
      <span className="ink-in">{text}</span>
      <span className="head" style={{ background: ACC }} />
    </span>
  );
}

export const HIDDEN_PAYLOAD: OverlayPayload = {
  state: "hidden",
  level: 0,
  duration_ms: 0,
  preview: null,
  raw_text: null,
  error: null,
};
