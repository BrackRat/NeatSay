import { basename, groupTimeline, toolLabel, toolSummary } from "./agentTimeline.ts";
import { lineDiff } from "./lineDiff.ts";
import type { AgentStep, AgentToolView } from "./types.ts";

function assertJson(actual: unknown, expected: unknown, msg: string): void {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) throw new Error(`Assertion failed: ${msg}\n  got  ${a}\n  want ${e}`);
}

const tool = (id: string, kind: string, status = "completed", extra: Partial<AgentToolView> = {}): AgentToolView => ({
  id, title: `t${id}`, kind, status, locations: [], command: null, content: [], output: null, ...extra,
});
const T = (t: AgentToolView): AgentStep => ({ type: "tool", tool: t });

// Consecutive tool calls fold into one group; text, thoughts and pictures stand alone.
const entries: AgentStep[] = [
  { type: "thought", text: "想" },
  { type: "text", text: "好的" },
  T(tool("1", "execute")),
  T(tool("2", "read")),
  { type: "text", text: "完成" },
  T(tool("3", "edit")),
];
assertJson(
  groupTimeline(entries).map((g) => (g.kind === "tools" ? `tools:${g.tools.map((t) => t.id).join("")}` : g.kind)),
  ["thought", "text", "tools:12", "text", "tools:3"],
  "grouping",
);

// The summary counts by kind, in the order kinds first appear.
assertJson(
  toolSummary([tool("1", "execute"), tool("2", "read"), tool("3", "execute"), tool("4", "edit"), tool("5", "weird")]),
  "运行了 2 条命令，读取了 1 个文件，编辑了 1 个文件，执行了 1 个操作",
  "summary",
);
assertJson(toolSummary([tool("1", "search"), tool("2", "fetch")]), "搜索了 1 次，访问了 1 个网页", "search/fetch summary");

// A row's label: the command for a shell call, else the title; a file kind with no title names the file.
assertJson(toolLabel(tool("1", "execute", "completed", { title: "Run ls", command: "ls -la" })), "ls -la", "command label");
assertJson(toolLabel(tool("1", "read", "completed", { title: "read", locations: ["C:\\w\\a.txt:3"] })), "a.txt", "bare read names its file");
assertJson(toolLabel(tool("1", "edit", "completed", { title: "Edit config" })), "Edit config", "title label");
assertJson(basename("C:\\Users\\me\\a b.png:12"), "a b.png", "basename drops folders and line");
assertJson(basename("/home/x/y.rs"), "y.rs", "basename with slashes");

// Line diff: unchanged lines keep their place, changed ones show as removed then added.
assertJson(
  lineDiff("a\nb\nc\n", "a\nB\nc\nd\n"),
  [
    { op: " ", text: "a" },
    { op: "-", text: "b" },
    { op: "+", text: "B" },
    { op: " ", text: "c" },
    { op: "+", text: "d" },
  ],
  "line diff",
);
// A new file is all added.
assertJson(lineDiff(null, "x\ny"), [{ op: "+", text: "x" }, { op: "+", text: "y" }], "new file");

console.log("agentTimeline tests passed");
