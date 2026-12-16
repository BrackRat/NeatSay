import { classifyCommit, commitTitle, compareSemver } from "./version.mjs";

export const DRAFT_MARKER = "<!-- draft -->";

/** Section titles in display order, mapped to the manifest's notes keys. */
const SECTIONS = [
  ["新增", "new"],
  ["改进", "improved"],
  ["修复", "fixed"],
];
const TYPE_TO_KEY = { feat: "new", perf: "improved", fix: "fixed" };

export function draftFromCommits(commits) {
  const buckets = { new: [], improved: [], fixed: [] };
  for (const { subject, body } of commits) {
    const key = TYPE_TO_KEY[classifyCommit(subject, body).type];
    if (key) buckets[key].push(commitTitle(subject));
  }
  let out = `${DRAFT_MARKER}\n`;
  for (const [title, key] of SECTIONS) {
    if (!buckets[key].length) continue;
    out += `\n## ${title}\n${buckets[key].map((t) => `- ${t}`).join("\n")}\n`;
  }
  return out;
}

export function parseChangelog(md) {
  if (md.includes(DRAFT_MARKER)) throw new Error("更新日志仍是草稿：请改写后删除 <!-- draft --> 标记");
  const notes = { new: [], improved: [], fixed: [] };
  let key = null;
  for (const raw of md.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    const heading = /^##\s+(.+)$/.exec(line);
    if (heading) {
      const found = SECTIONS.find(([title]) => title === heading[1].trim());
      if (!found) throw new Error(`未知的小节: ${heading[1]}（只允许 新增 / 改进 / 修复）`);
      key = found[1];
      continue;
    }
    const item = /^[-*]\s+(.+)$/.exec(line);
    if (item && key) {
      notes[key].push(item[1].trim());
      continue;
    }
    throw new Error(`无法解析的行: ${line}`);
  }
  if (!notes.new.length && !notes.improved.length && !notes.fixed.length) {
    throw new Error("更新日志至少要有一条");
  }
  return notes;
}

/**
 * Rebuilds the full manifest from every changelog file. Dates and payloads of
 * earlier versions come from the live manifest; the version being published
 * comes from `current`.
 */
export function buildManifest(notesByVersion, existing, current) {
  const previous = new Map((existing?.releases ?? []).map((r) => [r.version, r]));
  const versions = [...notesByVersion.keys()].sort((a, b) => compareSemver(b, a));
  const releases = versions.map((version) => {
    const notes = notesByVersion.get(version);
    if (version === current.version) {
      const entry = { version, date: current.date, notes, payload: current.payload };
      if (current.platforms && Object.keys(current.platforms).length) {
        entry.platforms = current.platforms;
      }
      return entry;
    }
    const prev = previous.get(version);
    if (!prev) throw new Error(`版本 ${version} 有更新日志，但从未发布过`);
    const entry = { version, date: prev.date, notes, payload: prev.payload };
    if (prev.platforms && Object.keys(prev.platforms).length) {
      entry.platforms = prev.platforms;
    }
    return entry;
  });
  if (!notesByVersion.has(current.version)) {
    throw new Error(`缺少 ${current.version} 的更新日志`);
  }
  return { schema: 1, latest: current.version, releases };
}
