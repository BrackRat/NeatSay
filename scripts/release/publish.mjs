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

/**
 * Reasons the CI signing step must not sign: it runs on a pushed tag, so the
 * tag has to name the version the tagged commit declares, and that version
 * must not be live yet.
 */
export function signBlockers({ version, refName, liveVersions }) {
  const out = [];
  if (refName !== `v${version}`) out.push(`tag ${refName} 与版本号 ${version} 不一致（应为 v${version}）`);
  if (liveVersions.includes(version)) {
    out.push(`线上 releases.json 已包含 ${version}：同一版本不能重新发布（下载地址带永久缓存）`);
  }
  return out;
}

export const SHORT_CACHE = "public, max-age=300";
export const LONG_CACHE = "public, max-age=31536000, immutable";
const EXE_TYPE = "application/vnd.microsoft.portable-executable";
const DMG_TYPE = "application/x-apple-diskimage";

/**
 * The R2 objects of one release, in upload order: versioned payloads first,
 * the manifest last, so a client never sees a manifest whose files are missing.
 */
export function uploadPlan(version, files) {
  const setupName = `NeatSay_${version}_x64-setup.exe`;
  const items = [
    { key: `v/${version}/neatsay.exe.br`, file: files.payload, contentType: "application/octet-stream", cacheControl: LONG_CACHE },
    { key: `v/${version}/${setupName}`, file: files.setup, contentType: EXE_TYPE, cacheControl: LONG_CACHE },
    { key: "NeatSay_x64-setup.exe", file: files.setup, contentType: EXE_TYPE, cacheControl: SHORT_CACHE },
  ];

  const macosTargets = [
    { arch: "arm64", payload: files.macosArm64Payload, dmg: files.macosArm64Dmg },
    { arch: "x64", payload: files.macosX64Payload, dmg: files.macosX64Dmg },
  ];
  for (const { arch, payload, dmg } of macosTargets) {
    if (payload) {
      items.push({
        key: `v/${version}/neatsay-macos-${arch}.br`,
        file: payload,
        contentType: "application/octet-stream",
        cacheControl: LONG_CACHE,
      });
    }
    if (dmg) {
      items.push(
        {
          key: `v/${version}/NeatSay_${version}_${arch}.dmg`,
          file: dmg,
          contentType: DMG_TYPE,
          cacheControl: LONG_CACHE,
        },
        {
          key: `NeatSay_${arch}.dmg`,
          file: dmg,
          contentType: DMG_TYPE,
          cacheControl: SHORT_CACHE,
        }
      );
    }
  }

  items.push(
    { key: "releases.json.sig", file: files.sig, contentType: "text/plain", cacheControl: SHORT_CACHE },
    { key: "releases.json", file: files.manifest, contentType: "application/json", cacheControl: SHORT_CACHE }
  );
  return items;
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
