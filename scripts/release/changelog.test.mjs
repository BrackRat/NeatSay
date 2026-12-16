import { DRAFT_MARKER, buildManifest, draftFromCommits, parseChangelog } from "./changelog.mjs";

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}
function throws(fn, msg) {
  try {
    fn();
  } catch {
    return;
  }
  throw new Error(`Assertion failed (expected throw): ${msg}`);
}
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const c = (subject, body = "") => ({ subject, body });

// draftFromCommits
const draft = draftFromCommits([
  c("feat(styles): 支持拖拽排序"),
  c("fix: 修复托盘菜单"),
  c("perf: 加快启动"),
  c("chore: bump"),
]);
assert(draft.startsWith(DRAFT_MARKER), "draft starts with marker");
assert(draft.includes("## 新增\n- 支持拖拽排序"), "feat under 新增");
assert(draft.includes("## 修复\n- 修复托盘菜单"), "fix under 修复");
assert(draft.includes("## 改进\n- 加快启动"), "perf under 改进");
assert(!draft.includes("bump"), "chore excluded");

// parseChangelog
assert(
  same(parseChangelog("## 新增\n- A\n## 修复\n- B\n"), { new: ["A"], improved: [], fixed: ["B"] }),
  "parse sections"
);
assert(
  same(parseChangelog("## 改进\r\n- C\r\n"), { new: [], improved: ["C"], fixed: [] }),
  "parse CRLF"
);
throws(() => parseChangelog(draft), "draft rejected");
throws(() => parseChangelog(""), "empty rejected");
throws(() => parseChangelog("## 新增\n"), "zero items rejected");
throws(() => parseChangelog("## 其他\n- X\n"), "unknown section rejected");

// buildManifest
const notes = new Map([
  ["0.2.0", { new: ["A"], improved: [], fixed: [] }],
  ["0.3.0", { new: [], improved: [], fixed: ["B"] }],
]);
const oldPayload = { url: "https://dl.neatsay.app/v/0.2.0/neatsay.exe.br", size: 10, sha256: "aa" };
const existing = {
  schema: 1,
  latest: "0.2.0",
  releases: [{ version: "0.2.0", date: "2026-12-10", notes: notes.get("0.2.0"), payload: oldPayload }],
};
const current = {
  version: "0.3.0",
  date: "2026-12-20",
  payload: { url: "https://dl.neatsay.app/v/0.3.0/neatsay.exe.br", size: 20, sha256: "bb" },
};
const m = buildManifest(notes, existing, current);
assert(m.schema === 1 && m.latest === "0.3.0", "latest");
assert(same(m.releases.map((r) => r.version), ["0.3.0", "0.2.0"]), "descending order");
assert(same(m.releases[1].payload, oldPayload) && m.releases[1].date === "2026-12-10", "old entry kept");
assert(same(m.releases[0].notes, notes.get("0.3.0")), "notes from changelog");
const withUnpublished = new Map(notes).set("0.2.5", { new: ["X"], improved: [], fixed: [] });
throws(() => buildManifest(withUnpublished, existing, current), "unpublished version rejected");
// first release: no existing manifest
const first = buildManifest(new Map([["0.3.0", notes.get("0.3.0")]]), null, current);
assert(first.releases.length === 1, "first release");

// multi-platform manifest preserves current and previous platforms
const macPayload = { url: "https://dl.neatsay.app/v/0.3.0/neatsay-macos-arm64.br", size: 30, sha256: "cc" };
const multi = buildManifest(notes, existing, {
  ...current,
  platforms: { "windows-x64": current.payload, "macos-arm64": macPayload },
});
assert(same(multi.releases[0].platforms["macos-arm64"], macPayload), "new platforms preserved");
assert(!("platforms" in multi.releases[1]), "legacy release omits empty platforms");
const multiNext = buildManifest(
  new Map([...notes, ["0.4.0", { new: ["D"], improved: [], fixed: [] }]]),
  multi,
  { version: "0.4.0", date: "2026-12-25", payload: current.payload }
);
assert(same(multiNext.releases[1].platforms["macos-arm64"], macPayload), "previous platforms preserved");

console.log("changelog.test.mjs: all checks passed");
