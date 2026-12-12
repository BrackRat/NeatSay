/** Small pieces of the agent panel that don't need React. */
import type { AgentPhase, AgentToolView } from "./types.ts";

const PHASE_LABEL: Record<AgentPhase, string> = {
  starting: "准备中",
  thinking: "思考中",
  working: "执行中",
  waiting: "等待你确认",
  done: "完成",
  failed: "失败",
  cancelled: "已取消",
};

export function phaseLabel(phase: AgentPhase): string {
  return PHASE_LABEL[phase];
}

export function isFinished(phase: AgentPhase): boolean {
  return phase === "done" || phase === "failed" || phase === "cancelled";
}

const TOOL_GLYPH: Record<string, string> = {
  pending: "○",
  in_progress: "◐",
  completed: "✓",
  failed: "✕",
};

/** For tool calls and plan entries (whose status is pending / in_progress / completed). */
export function toolGlyph(status: AgentToolView["status"] | string): string {
  return TOOL_GLYPH[status] ?? "○";
}

/** The last `n` lines of `text`, without blank lines at either end. */
export function tailLines(text: string, n: number): string {
  const lines = text.trim().split("\n");
  return lines.slice(Math.max(0, lines.length - n)).join("\n");
}

/** "12 秒", "1 分 5 秒". */
export function formatElapsed(ms: number): string {
  const s = Math.floor(ms / 1000);
  return s < 60 ? `${s} 秒` : `${Math.floor(s / 60)} 分 ${s % 60} 秒`;
}

/** `C:\a b.txt:12` -> `file:///C:/a%20b.txt`, for revealing it in Explorer. */
export function fileUrl(path: string): string {
  return "file:///" + encodeURI(path.replace(/:\d+$/, "").replace(/\\/g, "/"));
}
