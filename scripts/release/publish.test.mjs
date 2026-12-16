import {
  LONG_CACHE,
  parsePorcelain,
  publishBlockers,
  releaseGitCommands,
  SHORT_CACHE,
  signBlockers,
  uploadPlan,
} from "./publish.mjs";

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const allowed = ["package.json", "src-tauri/Cargo.toml", "changelog/0.3.0.md"];
const ok = { version: "0.3.0", tagExists: false, liveVersions: ["0.2.0"], dirtyFiles: ["changelog/0.3.0.md"], allowedFiles: allowed };

assert(publishBlockers(ok).length === 0, "clean case publishes");
assert(publishBlockers({ ...ok, tagExists: true }).some((m) => m.includes("v0.3.0")), "existing tag blocks");
assert(publishBlockers({ ...ok, liveVersions: ["0.3.0", "0.2.0"] }).some((m) => m.includes("0.3.0")), "already published blocks");
const dirty = publishBlockers({ ...ok, dirtyFiles: ["changelog/0.3.0.md", "src/App.tsx"] });
assert(dirty.some((m) => m.includes("src/App.tsx")), "unrelated uncommitted change blocks");

const git = releaseGitCommands("0.3.0", "main");
assert(JSON.stringify(git.tag) === JSON.stringify(["tag", "-a", "v0.3.0", "-m", "v0.3.0"]), "annotated tag");
assert(JSON.stringify(git.push) === JSON.stringify(["push", "origin", "main", "v0.3.0"]), "push branch and tag explicitly");

const files = parsePorcelain(' M scripts/release.mjs\n?? changelog/0.3.0.md\r\nR  a.txt -> b.txt\n M "src/with space.ts"\n');
assert(JSON.stringify(files) === JSON.stringify(["scripts/release.mjs", "changelog/0.3.0.md", "b.txt", "src/with space.ts"]), "porcelain parsed: " + JSON.stringify(files));
assert(parsePorcelain("").length === 0, "empty status");

const signOk = { version: "0.3.0", refName: "v0.3.0", liveVersions: ["0.2.0"] };
assert(signBlockers(signOk).length === 0, "matching tag signs");
assert(signBlockers({ ...signOk, refName: "v0.2.9" }).some((m) => m.includes("v0.2.9")), "tag/version mismatch blocks");
assert(signBlockers({ ...signOk, refName: "main" }).length === 1, "branch ref blocks");
assert(signBlockers({ ...signOk, liveVersions: ["0.3.0"] }).some((m) => m.includes("0.3.0")), "live version blocks signing");

const plan = uploadPlan("0.3.0", { payload: "p.br", setup: "s.exe", manifest: "r.json", sig: "r.sig" });
assert(
  JSON.stringify(plan.map((u) => u.key)) ===
    JSON.stringify(["v/0.3.0/neatsay.exe.br", "v/0.3.0/NeatSay_0.3.0_x64-setup.exe", "NeatSay_x64-setup.exe", "releases.json.sig", "releases.json"]),
  "payloads before manifest: " + JSON.stringify(plan.map((u) => u.key))
);
assert(plan.filter((u) => u.key.startsWith("v/")).every((u) => u.cacheControl === LONG_CACHE), "versioned keys cached forever");
assert(plan.filter((u) => !u.key.startsWith("v/")).every((u) => u.cacheControl === SHORT_CACHE), "moving keys short cache");
assert(plan.every((u) => !u.key.includes("\t") && !u.file.includes("\t")), "tsv-safe");

const multiPlan = uploadPlan("0.3.0", {
  payload: "p.br",
  setup: "s.exe",
  macosArm64Payload: "arm64.br",
  macosArm64Dmg: "arm64.dmg",
  macosX64Payload: "x64.br",
  macosX64Dmg: "x64.dmg",
  manifest: "r.json",
  sig: "r.sig",
});
assert(
  JSON.stringify(multiPlan.map((u) => u.key)) ===
    JSON.stringify([
      "v/0.3.0/neatsay.exe.br",
      "v/0.3.0/NeatSay_0.3.0_x64-setup.exe",
      "NeatSay_x64-setup.exe",
      "v/0.3.0/neatsay-macos-arm64.br",
      "v/0.3.0/NeatSay_0.3.0_arm64.dmg",
      "NeatSay_arm64.dmg",
      "v/0.3.0/neatsay-macos-x64.br",
      "v/0.3.0/NeatSay_0.3.0_x64.dmg",
      "NeatSay_x64.dmg",
      "releases.json.sig",
      "releases.json",
    ]),
  "multi-platform upload order: " + JSON.stringify(multiPlan.map((u) => u.key))
);
assert(
  multiPlan.filter((u) => u.key.startsWith("v/")).every((u) => u.cacheControl === LONG_CACHE),
  "multi-platform versioned keys cached forever"
);
assert(
  multiPlan.filter((u) => !u.key.startsWith("v/")).every((u) => u.cacheControl === SHORT_CACHE),
  "multi-platform moving keys short cache"
);

console.log("publish.test.mjs: all checks passed");
