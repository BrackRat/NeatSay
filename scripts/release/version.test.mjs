import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  VERSION_FILES,
  bumpLevel,
  compareSemver,
  nextVersion,
  parseSemver,
  setVersionInFiles,
} from "./version.mjs";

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
const c = (subject, body = "") => ({ subject, body });

assert(bumpLevel([c("fix: a")]) === "patch", "fix -> patch");
assert(bumpLevel([c("fix: a"), c("feat(ui): b")]) === "minor", "feat -> minor");
assert(bumpLevel([c("feat!: drop old config")]) === "major", "bang -> major");
assert(bumpLevel([c("fix: x", "BREAKING CHANGE: y")]) === "major", "breaking body -> major");
assert(bumpLevel([c("chore: deps")]) === "patch", "chore -> patch");
throws(() => bumpLevel([]), "no commits");

assert(nextVersion("0.3.7", "minor") === "0.4.0", "minor bump");
assert(nextVersion("0.3.7", "major") === "1.0.0", "major bump");
assert(nextVersion("0.3.7", "patch") === "0.3.8", "patch bump");

assert(compareSemver("0.10.0", "0.9.9") === 1, "numeric compare");
assert(compareSemver("0.2.0", "0.2.0") === 0, "equal");
assert(compareSemver("0.1.0", "0.2.0") === -1, "less");
assert(parseSemver("1.2") === null, "two-part rejected");
assert(parseSemver("1.2.3").join(".") === "1.2.3", "parse ok");

// setVersionInFiles on a fake repo
const root = fs.mkdtempSync(path.join(os.tmpdir(), "neatsay-ver-"));
const cargo = `[package]\nname = "x"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\ntauri = { version = "2", features = [] }\nserde = "1"\n`;
for (const rel of VERSION_FILES) {
  const abs = path.join(root, rel);
  fs.mkdirSync(path.dirname(abs), { recursive: true });
  if (rel.endsWith(".toml")) fs.writeFileSync(abs, cargo);
  else fs.writeFileSync(abs, `{\n  "name": "x",\n  "version": "0.1.0",\n  "targets": ["nsis"],\n  "other": { "version": "9" }\n}\n`);
}
setVersionInFiles(root, "1.2.3");
assert(VERSION_FILES.length === 5, "five version files");
for (const rel of VERSION_FILES) {
  const text = fs.readFileSync(path.join(root, rel), "utf8");
  if (rel.endsWith(".toml")) {
    assert(text.includes('version = "1.2.3"'), `${rel} package version`);
    assert(text.includes('tauri = { version = "2"'), `${rel} dep untouched`);
    assert(!text.includes('version = "0.1.0"'), `${rel} old version gone`);
  } else {
    const json = JSON.parse(text);
    assert(json.version === "1.2.3", `${rel} json version`);
    assert(json.other.version === "9", `${rel} nested untouched`);
    assert(text.includes(`"targets": ["nsis"],`), `${rel} formatting preserved`);
  }
}
fs.rmSync(root, { recursive: true, force: true });

console.log("version.test.mjs: all checks passed");
