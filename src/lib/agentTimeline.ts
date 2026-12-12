// How the agent panel lays out its timeline: consecutive tool calls fold
// into one group with a summary line; text, thoughts and pictures stand alone.

import type { AgentStep, AgentToolView } from "./types.ts";

export type TimelineItem =
  | { kind: "text"; key: string; text: string }
  | { kind: "thought"; key: string; text: string }
  | { kind: "image"; key: string; mime: string; data: string }
  | { kind: "tools"; key: string; tools: AgentToolView[] };

export function groupTimeline(entries: AgentStep[]): TimelineItem[] {
  const out: TimelineItem[] = [];
  entries.forEach((e, i) => {
    if (e.type === "tool") {
      const last = out[out.length - 1];
      if (last?.kind === "tools") last.tools.push(e.tool);
      else out.push({ kind: "tools", key: `g${e.tool.id}`, tools: [e.tool] });
    } else if (e.type === "image") {
      out.push({ kind: "image", key: `i${i}`, mime: e.mime, data: e.data });
    } else {
      out.push({ kind: e.type, key: `${e.type[0]}${i}`, text: e.text });
    }
  });
  return out;
}

const VERB: Record<string, [string, string]> = {
  execute: ["运行了", "条命令"],
  read: ["读取了", "个文件"],
  edit: ["编辑了", "个文件"],
  delete: ["删除了", "个文件"],
  move: ["移动了", "个文件"],
  search: ["搜索了", "次"],
  fetch: ["访问了", "个网页"],
  think: ["思考了", "次"],
  other: ["执行了", "个操作"],
};

/** "运行了 2 条命令，读取了 1 个文件": counts by kind, in first-seen order. */
export function toolSummary(tools: AgentToolView[]): string {
  const counts = new Map<string, number>();
  for (const t of tools) {
    const k = VERB[t.kind] ? t.kind : "other";
    counts.set(k, (counts.get(k) ?? 0) + 1);
  }
  return [...counts].map(([k, n]) => `${VERB[k][0]} ${n} ${VERB[k][1]}`).join("，");
}

/** The file name of a path, without folders or a trailing `:line`. */
export function basename(path: string): string {
  const noLine = path.replace(/:\d+$/, "");
  const parts = noLine.split(/[\\/]/);
  return parts[parts.length - 1] || noLine;
}

const FILE_KINDS = new Set(["read", "edit", "delete", "move"]);

/** What a tool row says: the command for a shell call, else its title. */
export function toolLabel(t: AgentToolView): string {
  if (t.kind === "execute" && t.command) return t.command;
  const bare = !t.title || t.title.toLowerCase() === t.kind;
  if (bare && FILE_KINDS.has(t.kind) && t.locations.length) return basename(t.locations[0]);
  return t.title || t.kind;
}
