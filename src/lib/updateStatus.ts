import type { Release, ReleaseNotes, UpdateStatus } from "./types.ts";

export function hasUpdateBadge(s: UpdateStatus | null): boolean {
  if (!s || s.latest_version === null) return false;
  return s.phase === "available" || s.phase === "downloading" || s.phase === "ready";
}

export function statusLine(s: UpdateStatus): string {
  switch (s.phase) {
    case "checking":
      return "正在检查…";
    case "available":
      return `发现新版本 ${s.latest_version ?? ""}`.trim();
    case "downloading":
      return `正在下载 ${s.progress ?? 0}%`;
    case "ready":
      return "已就绪，将在闲置时更新";
    case "error":
      return `检查失败：${s.error ?? ""}`;
    default:
      return "已是最新版本";
  }
}

export function primaryAction(s: UpdateStatus): "check" | "install" | null {
  if (s.phase === "available" || s.phase === "ready") return "install";
  if (s.phase === "downloading" || s.phase === "checking") return null;
  return "check";
}

const SECTIONS: [string, keyof ReleaseNotes][] = [
  ["新增", "new"],
  ["改进", "improved"],
  ["修复", "fixed"],
];

export function notesSections(n: ReleaseNotes): { title: string; items: string[] }[] {
  return SECTIONS.map(([title, key]) => ({ title, items: n[key] ?? [] })).filter((s) => s.items.length > 0);
}

function parse(v: string): [number, number, number] | null {
  const m = /^(\d+)\.(\d+)\.(\d+)$/.exec(v.trim());
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

/** -1 / 0 / 1; unparsable versions compare as equal. */
export function compareVersions(a: string, b: string): number {
  const pa = parse(a);
  const pb = parse(b);
  if (!pa || !pb) return 0;
  for (let i = 0; i < 3; i++) {
    if (pa[i] !== pb[i]) return pa[i] > pb[i] ? 1 : -1;
  }
  return 0;
}

/** Releases after `fromExclusive` up to `toInclusive`, newest first. */
export function notesSince(releases: Release[], fromExclusive: string, toInclusive: string): Release[] {
  if (!parse(fromExclusive) || !parse(toInclusive)) return [];
  return releases
    .filter((r) => parse(r.version))
    .filter((r) => compareVersions(r.version, fromExclusive) > 0 && compareVersions(r.version, toInclusive) <= 0)
    .sort((a, b) => compareVersions(b.version, a.version));
}
