import { parsePorcelain, publishBlockers, releaseGitCommands } from "./publish.mjs";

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

console.log("publish.test.mjs: all checks passed");
