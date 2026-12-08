import type { Release, ReleaseNotes, UpdateStatus } from "./types.ts";

/** A newer version exists; transient phases (checking, a failed check) don't hide it. */
export function hasUpdateBadge(s: UpdateStatus | null): boolean {
  return Boolean(s && s.latest_version !== null);
}

/** `size`: the new version's download size in bytes, shown while it is still to be downloaded. */
export function statusLine(s: UpdateStatus, size?: number | null): string {
  const withSize = (text: string) => (size ? `${text} · ${formatSize(size)}` : text);
  switch (s.phase) {
    case "checking":
      return "正在检查…";
    case "available":
      return withSize(`发现新版本 ${s.latest_version ?? ""}`.trim());
    case "downloading":
      return `正在下载 ${s.progress ?? 0}%`;
    case "ready":
      return `${s.latest_version ?? "新版本"} 已下载`;
    case "error":
      return `检查失败：${s.error ?? ""}`;
    default:
      return "已是最新版本";
  }
}

/** "restart" = the new version is downloaded and installing means relaunching now. */
export function primaryAction(s: UpdateStatus): "check" | "install" | "restart" | null {
  if (s.phase === "downloading" || s.phase === "checking") return null;
  if (s.phase === "ready") return "restart";
  if (s.latest_version !== null) return "install";
  return "check";
}

/** Bytes per second over the samples from the last `windowMs`; null until there is enough to tell. */
export function downloadSpeed(samples: { t: number; bytes: number }[], windowMs = 2000): number | null {
  if (samples.length < 2) return null;
  const last = samples[samples.length - 1];
  const first = samples.find((x) => last.t - x.t <= windowMs) ?? samples[0];
  const dt = last.t - first.t;
  if (dt < 200) return null;
  return Math.max(0, ((last.bytes - first.bytes) * 1000) / dt);
}

export function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

/** "3.2 / 8.0 MB" */
export function formatProgress(downloaded: number, total: number): string {
  return `${(downloaded / 1024 / 1024).toFixed(1)} / ${formatSize(total)}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (bytesPerSec >= 1024 * 1024) return `${(bytesPerSec / 1024 / 1024).toFixed(1)} MB/s`;
  return `${Math.max(1, Math.round(bytesPerSec / 1024))} KB/s`;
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
