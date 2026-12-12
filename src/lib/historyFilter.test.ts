import {
  filterIndexedHistory,
  indexHistoryItems,
  parseSearchTokens,
  splitHighlightSegments,
} from "./historyFilter.ts";
import type { HistoryItem } from "./types.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed (${msg}): expected ${String(expected)}, got ${String(actual)}`);
  }
}

const now = new Date("2026-12-07T14:00:00+08:00");
const items: HistoryItem[] = [
  {
    id: "today-ok",
    created_at: "2026-12-07T09:30:00+08:00",
    duration_ms: 3500,
    provider: "gemini",
    style: "natural",
    raw_text: "呃，那个 NeatSay 今天修复了胶囊截断",
    polished_text: "NeatSay 今天修复了胶囊截断。",
    status: "success",
  },
  {
    id: "yesterday-fail",
    created_at: "2026-12-06T20:15:00+08:00",
    duration_ms: 2100,
    provider: "openai",
    style: "concise",
    raw_text: "测试卡巴斯基 TLS",
    polished_text: "",
    status: "failed",
    error_message: "连接超时",
  },
  {
    id: "old-ok",
    created_at: "2026-11-20T10:00:00+08:00",
    duration_ms: 4000,
    provider: "siliconflow",
    style: "light",
    raw_text: "十一月的笔记",
    polished_text: "十一月的笔记。",
    status: "success",
  },
];

// 1. Indexing & labels
const indexed = indexHistoryItems(items, now);
assertEq(indexed.length, 3, "indexed count");
assertEq(indexed[0].dayLabel, "今天", "today label");
assertEq(indexed[1].dayLabel, "昨天", "yesterday label");
assertEq(indexed[2].dayLabel, "11月20日", "older date label");
assertEq(indexed[0].hasDiff, true, "hasDiff true when raw != polished");
assertEq(indexed[1].hasDiff, false, "failed item hasDiff false");

// 2. Multi-keyword parsing & filtering
const tokens = parseSearchTokens("  neatsay   NEATSAY  胶囊 ");
assertEq(tokens.length, 2, "deduplicated lowercase tokens");
assertEq(tokens[0], "neatsay", "token 0");
assertEq(tokens[1], "胶囊", "token 1");

const andHit = filterIndexedHistory(indexed, tokens, "all", now);
assertEq(andHit.length, 1, "multi-token AND matches");
assertEq(andHit[0].item.id, "today-ok", "matched id");

const rawOnlyHit = filterIndexedHistory(indexed, parseSearchTokens("那个"), "all", now);
assertEq(rawOnlyHit.length, 1, "matches raw_text too");

assertEq(filterIndexedHistory(indexed, [], "today", now).length, 1, "today filter");
assertEq(filterIndexedHistory(indexed, [], "7d", now).length, 2, "7d filter");
assertEq(filterIndexedHistory(indexed, [], "failed", now).length, 1, "failed filter");
assertEq(filterIndexedHistory(indexed, [], "failed", now)[0].item.id, "yesterday-fail", "failed item id");

// 3. Highlight splitting (case-insensitive & regex metacharacters)
const segs = splitHighlightSegments("Use C++ or NeatSay (v1)?", ["c++", "neatsay", "(v1)"]);
const hits = segs.filter((s) => s.hit).map((s) => s.text);
assertEq(hits.join("|"), "C++|NeatSay|(v1)", "preserves original casing and matches metacharacters");
assertEq(segs.map((s) => s.text).join(""), "Use C++ or NeatSay (v1)?", "reconstructs exact original string");

// 4. A rewrite: "before" is the selected text, and the instruction is searchable too.
const [rw] = indexHistoryItems(
  [
    {
      id: "rewrite",
      created_at: "2026-12-07T10:00:00+08:00",
      duration_ms: 2000,
      provider: "gemini",
      style: "natural",
      raw_text: "改正式一点",
      polished_text: "明日下午三点召开会议。",
      rewrite_source: "明天下午三点开个会",
      status: "success",
    },
  ],
  now
);
assertEq(rw.hasDiff, true, "rewrite shows its before text");
assertEq(rw.rawSearchText.includes("明天下午三点开个会"), true, "rewrite before text is the raw side");
assertEq(rw.rawSearchText.includes("改正式一点"), true, "rewrite instruction is searchable");
assertEq(rw.searchText.includes("开个会"), true, "rewrite source in full search");

console.log("historyFilter.test.ts: all checks passed");

// An agent task: the spoken words are the instruction, not a struck-out original.
const [ag] = indexHistoryItems(
  [
    {
      id: "ag",
      created_at: "2026-12-07T10:00:00+08:00",
      duration_ms: 2000,
      provider: "gemini",
      style: "natural",
      raw_text: "整理桌面",
      polished_text: "已把 7 张截图移到“截图”文件夹。",
      status: "success",
      agent: { agent_id: "claude", agent_name: "Claude Code", cwd: "C:\\", outcome: "done" },
    },
  ],
  now
);
assertEq(ag.hasDiff, false, "agent task has no diff");
