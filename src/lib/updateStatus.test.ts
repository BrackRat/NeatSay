import {
  compareVersions,
  hasUpdateBadge,
  notesSections,
  notesSince,
  downloadSpeed,
  formatProgress,
  formatSize,
  formatSpeed,
  primaryAction,
  statusLine,
} from "./updateStatus.ts";
import type { Release, UpdateStatus } from "./types.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const base: UpdateStatus = {
  current_version: "0.2.0",
  latest_version: null,
  phase: "idle",
  progress: null,
  downloaded: null,
  total: null,
  error: null,
  whats_new_from: null,
};
const s = (patch: Partial<UpdateStatus>): UpdateStatus => ({ ...base, ...patch });

assert(hasUpdateBadge(s({ latest_version: "0.3.0", phase: "available" })), "badge when available");
assert(hasUpdateBadge(s({ latest_version: "0.3.0", phase: "ready" })), "badge when ready");
assert(hasUpdateBadge(s({ latest_version: "0.3.0", phase: "downloading", progress: 10 })), "badge when downloading");
assert(!hasUpdateBadge(s({})), "no badge when idle");
assert(hasUpdateBadge(s({ latest_version: "0.3.0", phase: "checking" })), "badge stays during a background check");
assert(hasUpdateBadge(s({ latest_version: "0.3.0", phase: "error", error: "x" })), "badge stays after a failed check");
assert(primaryAction(s({ latest_version: "0.3.0", phase: "error", error: "x" })) === "install", "install stays after a failed check");
assert(!hasUpdateBadge(null), "no badge without status");
assert(!hasUpdateBadge(s({ latest_version: null, phase: "error", error: "x" })), "no badge on error without update");

assert(statusLine(s({})) === "已是最新版本", "idle line");
assert(statusLine(s({ phase: "checking" })) === "正在检查…", "checking line");
assert(statusLine(s({ phase: "available", latest_version: "0.3.0" })) === "发现新版本 0.3.0", "available line");
assert(statusLine(s({ phase: "downloading", progress: 45 })) === "正在下载 45%", "downloading line");
assert(statusLine(s({ phase: "ready", latest_version: "0.3.0" })) === "0.3.0 已下载", "ready line");
assert(statusLine(s({ phase: "ready", latest_version: "0.3.0" }), 8_388_608) === "0.3.0 已下载", "no size once downloaded");
assert(statusLine(s({ phase: "available", latest_version: "0.3.0" }), 8_388_608) === "发现新版本 0.3.0 · 8.0 MB", "available line with size");
assert(formatSize(512 * 1024) === "512 KB", "KB size");
assert(formatProgress(3_355_443, 8_388_608) === "3.2 / 8.0 MB", "progress text");
assert(statusLine(s({ phase: "error", error: "网络请求失败" })) === "检查失败：网络请求失败", "error line");

assert(primaryAction(s({ phase: "available", latest_version: "0.3.0" })) === "install", "install when available");
assert(primaryAction(s({ phase: "ready", latest_version: "0.3.0" })) === "restart", "restart when ready");

assert(downloadSpeed([]) === null, "no speed without samples");
assert(downloadSpeed([{ t: 0, bytes: 0 }, { t: 100, bytes: 50_000 }]) === null, "too short to tell");
assert(downloadSpeed([{ t: 0, bytes: 0 }, { t: 1000, bytes: 2_000_000 }]) === 2_000_000, "bytes per second");
const win = [{ t: 0, bytes: 0 }, { t: 5000, bytes: 100 }, { t: 6000, bytes: 1100 }, { t: 7000, bytes: 2100 }];
assert(downloadSpeed(win) === 1000, "only the last two seconds count");
assert(formatSpeed(2.4 * 1024 * 1024) === "2.4 MB/s", "MB/s");
assert(formatSpeed(300 * 1024) === "300 KB/s", "KB/s");
assert(primaryAction(s({ phase: "downloading" })) === null, "disabled while downloading");
assert(primaryAction(s({ phase: "checking" })) === null, "disabled while checking");
assert(primaryAction(s({ phase: "idle" })) === "check", "check when idle");
assert(primaryAction(s({ phase: "error" })) === "check", "check after error");

const sections = notesSections({ new: ["A"], improved: [], fixed: ["B"] });
assert(sections.length === 2, "empty section omitted");
assert(sections[0].title === "新增" && sections[0].items[0] === "A", "新增 first");
assert(sections[1].title === "修复" && sections[1].items[0] === "B", "修复 second");

assert(compareVersions("0.10.0", "0.9.1") === 1, "numeric compare");
assert(compareVersions("0.2.0", "0.2.0") === 0, "equal");
assert(compareVersions("0.1.0", "0.2.0") === -1, "less");

const rel = (version: string): Release => ({
  version,
  date: "2026-12-20",
  notes: { new: [version], improved: [], fixed: [] },
  payload: { url: "", size: 0, sha256: "" },
});
const releases = [rel("0.2.0"), rel("0.4.0"), rel("0.3.0"), rel("0.5.0")];
const since = notesSince(releases, "0.2.0", "0.4.0").map((r) => r.version);
assert(JSON.stringify(since) === JSON.stringify(["0.4.0", "0.3.0"]), "skipped versions, newest first");
assert(notesSince(releases, "garbage", "0.4.0").length === 0, "malformed from yields nothing");

console.log("updateStatus.test.ts: all checks passed");
