import fs from "node:fs";
import path from "node:path";

/** Every file that carries the app version. */
export const VERSION_FILES = [
  "package.json",
  "src-tauri/Cargo.toml",
  "src-tauri/tauri.conf.json",
  "src-installer/Cargo.toml",
  "src-installer/tauri.conf.json",
];

export function parseSemver(s) {
  const m = /^(\d+)\.(\d+)\.(\d+)$/.exec(String(s).trim());
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

export function compareSemver(a, b) {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) throw new Error(`无效的版本号: ${!pa ? a : b}`);
  for (let i = 0; i < 3; i++) {
    if (pa[i] !== pb[i]) return pa[i] > pb[i] ? 1 : -1;
  }
  return 0;
}

const COMMIT_RE = /^(\w+)(?:\([^)]*\))?(!)?:\s*/;

export function classifyCommit(subject, body = "") {
  const m = COMMIT_RE.exec(subject);
  const breaking = Boolean(m?.[2]) || /^BREAKING[ -]CHANGE:/m.test(body);
  return { type: m ? m[1].toLowerCase() : "other", breaking };
}

/** Strips the `type(scope)!:` prefix from a commit subject. */
export function commitTitle(subject) {
  return subject.replace(COMMIT_RE, "").trim();
}

export function bumpLevel(commits) {
  if (!commits.length) throw new Error("没有新提交");
  let level = "patch";
  for (const { subject, body } of commits) {
    const { type, breaking } = classifyCommit(subject, body);
    if (breaking) return "major";
    if (type === "feat") level = "minor";
  }
  return level;
}

export function nextVersion(current, level) {
  const v = parseSemver(current);
  if (!v) throw new Error(`无效的版本号: ${current}`);
  const [maj, min, pat] = v;
  if (level === "major") return `${maj + 1}.0.0`;
  if (level === "minor") return `${maj}.${min + 1}.0`;
  if (level === "patch") return `${maj}.${min}.${pat + 1}`;
  throw new Error(`未知的升级级别: ${level}`);
}

function setCargoPackageVersion(text, version) {
  const lines = text.split(/(\r?\n)/);
  let section = "";
  let done = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const header = /^\s*\[([^\]]+)\]\s*$/.exec(line);
    if (header) {
      section = header[1].trim();
      continue;
    }
    if (!done && section === "package" && /^\s*version\s*=/.test(line)) {
      lines[i] = line.replace(/"[^"]*"/, `"${version}"`);
      done = true;
    }
  }
  if (!done) throw new Error("Cargo.toml 中找不到 [package] version");
  return lines.join("");
}

function setJsonVersion(text, version) {
  const json = JSON.parse(text);
  if (typeof json.version !== "string") throw new Error("JSON 中找不到顶层 version");
  // Edit the text in place so the file's own formatting survives.
  const needle = `"version": "${json.version}"`;
  const at = text.indexOf(needle);
  if (at < 0) throw new Error("JSON 中找不到顶层 version");
  return text.slice(0, at) + `"version": "${version}"` + text.slice(at + needle.length);
}

export function setVersionInFiles(root, version) {
  if (!parseSemver(version)) throw new Error(`无效的版本号: ${version}`);
  for (const rel of VERSION_FILES) {
    const abs = path.join(root, rel);
    const text = fs.readFileSync(abs, "utf8");
    const next = rel.endsWith(".toml")
      ? setCargoPackageVersion(text, version)
      : setJsonVersion(text, version);
    fs.writeFileSync(abs, next);
  }
}
