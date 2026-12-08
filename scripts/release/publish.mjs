/**
 * Reasons `publish` must not run, checked before anything is built, committed
 * or uploaded. Empty array = go.
 */
export function publishBlockers({ version, tagExists, liveVersions, dirtyFiles, allowedFiles }) {
  const out = [];
  if (tagExists) out.push(`tag v${version} 已存在：这个版本已经发布过，或上次发布中途失败（删除 tag 后重试）`);
  if (liveVersions.includes(version)) {
    out.push(`线上 releases.json 已包含 ${version}：同一版本不能重新发布（下载地址带永久缓存）`);
  }
  const allowed = new Set(allowedFiles);
  const stray = dirtyFiles.filter((f) => !allowed.has(f));
  if (stray.length) out.push(`工作区有与发版无关的改动，请先提交或还原：${stray.join(", ")}`);
  return out;
}

/** Paths from `git status --porcelain` output (untrimmed: the first column can be a space). */
export function parsePorcelain(text) {
  return text
    .split(/\r?\n/)
    .filter((line) => line.length > 3)
    .map((line) => {
      const path = line.slice(3);
      const renamed = path.includes(" -> ") ? path.split(" -> ").pop() : path;
      return renamed.replace(/^"|"$/g, "");
    });
}

/** Annotated tag (so `--follow-tags` style pushes carry it) and an explicit push of branch + tag. */
export function releaseGitCommands(version, branch) {
  return {
    tag: ["tag", "-a", `v${version}`, "-m", `v${version}`],
    push: ["push", "origin", branch, `v${version}`],
  };
}
