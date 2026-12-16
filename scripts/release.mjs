// NeatSay release command.
//
//   pnpm release keygen                     once, before the first release
//   pnpm release prepare [--major|--minor|--patch|--version x.y.z] [--dry-run]
//   (rewrite changelog/<version>.md for users, remove the draft marker)
//   pnpm release tag [--dry-run]            commit the release files, tag v<version>, push:
//                                           GitHub Actions builds it and waits for your approval
//   node scripts/release.mjs sign --payload <neatsay.exe.br> --setup <setup.exe> [--ref v<version>]
//                                           CI only: sign releases.json, write the R2 upload plan
//   pnpm release publish [--dry-run]        local fallback: build, sign, upload, tag and push here

import { execFileSync, execSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { buildManifest, draftFromCommits, parseChangelog } from "./release/changelog.mjs";
import {
  parsePorcelain,
  publishBlockers,
  releaseGitCommands,
  signBlockers,
  uploadPlan,
} from "./release/publish.mjs";
import { generateKeyPair, keyPath, loadPrivateKey, publicFromPrivate, signBytes, verifyBytes } from "./release/sign.mjs";
import { bumpLevel, nextVersion, parseSemver, setVersionInFiles, VERSION_FILES } from "./release/version.mjs";

const ROOT = path.resolve(import.meta.dirname, "..");
const CHANGELOG_DIR = path.join(ROOT, "changelog");
const PUBLIC_KEY_FILE = path.join(ROOT, "src-tauri", "src", "updater", "public_key.txt");
const OUT_DIR = path.join(ROOT, "dist-release");
const PAYLOAD = path.join(ROOT, "src-installer", "payload", "neatsay.exe.br");
const BUNDLE_DIR = path.join(ROOT, "target", "release", "bundle");
const BUCKET = "neatsay-releases";
const BASE_URL = "https://dl.neatsay.app";

function fail(msg) {
  console.error(`\n✗ ${msg}`);
  process.exit(1);
}

function git(args) {
  return execFileSync("git", args, {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

function run(cmd) {
  console.log(`\n> ${cmd}`);
  execSync(cmd, { cwd: ROOT, stdio: "inherit" });
}

function currentVersion() {
  return JSON.parse(fs.readFileSync(path.join(ROOT, "src-tauri", "tauri.conf.json"), "utf8")).version;
}

function lastTag() {
  try {
    return git(["describe", "--tags", "--abbrev=0", "--match", "v*"]);
  } catch {
    return null;
  }
}

function commitsSince(tag) {
  const range = tag ? [`${tag}..HEAD`] : [];
  const out = execFileSync("git", ["log", ...range, "--no-merges", "--format=%s%x1f%b%x1e"], {
    cwd: ROOT,
    encoding: "utf8",
  });
  return out
    .split("\x1e")
    .map((s) => s.trim())
    .filter(Boolean)
    .map((entry) => {
      const [subject, body = ""] = entry.split("\x1f");
      return { subject: subject.trim(), body: body.trim() };
    });
}

function ensureCleanMain() {
  if (git(["status", "--porcelain"])) fail("工作区有未提交的改动");
  const branch = git(["rev-parse", "--abbrev-ref", "HEAD"]);
  if (branch !== "main") fail(`请在 main 分支上发版（当前：${branch}）`);
}

function keygen() {
  const keyFile = keyPath();
  if (fs.existsSync(keyFile)) fail(`签名私钥已存在，拒绝覆盖：${keyFile}`);
  const { privatePem, publicRawB64 } = generateKeyPair();
  fs.mkdirSync(path.dirname(keyFile), { recursive: true });
  fs.writeFileSync(keyFile, privatePem, { mode: 0o600 });
  fs.writeFileSync(PUBLIC_KEY_FILE, `${publicRawB64}\n`);
  console.log(`公钥已写入 ${path.relative(ROOT, PUBLIC_KEY_FILE)}`);
  console.log(`私钥已写入 ${keyFile}：存进 1Password 后删除这个文件`);
  console.log("私钥丢失后，已安装的 NeatSay 将无法再自动更新。");
}

function prepare(flags) {
  const dryRun = flags.has("--dry-run");
  if (!dryRun) ensureCleanMain();
  const tag = lastTag();
  const commits = commitsSince(tag);
  let version;
  const explicit = flags.get("--version");
  if (explicit) {
    if (!parseSemver(explicit)) fail(`无效的版本号：${explicit}`);
    version = explicit;
  } else {
    if (!tag) fail("还没有任何 v* tag：首个版本请用 --version x.y.z 指定");
    const forced = ["--major", "--minor", "--patch"].find((f) => flags.has(f));
    let level;
    try {
      level = forced ? forced.slice(2) : bumpLevel(commits);
    } catch (e) {
      fail(e.message);
    }
    version = nextVersion(tag.slice(1), level);
  }
  const draft = draftFromCommits(commits);
  console.log(`上个版本：${tag ?? "（无）"}，提交 ${commits.length} 个 → 新版本 ${version}`);
  if (dryRun) {
    console.log(`\n--- changelog/${version}.md（草稿）---\n${draft}`);
    return;
  }
  setVersionInFiles(ROOT, version);
  run("cargo update --workspace");
  fs.mkdirSync(CHANGELOG_DIR, { recursive: true });
  const file = path.join(CHANGELOG_DIR, `${version}.md`);
  fs.writeFileSync(file, draft);
  console.log(`\n已写入草稿 ${path.relative(ROOT, file)}。`);
  console.log("把它改写成面向用户的中文（小节只能是 新增 / 改进 / 修复），删除 <!-- draft --> 标记，");
  console.log("然后运行：pnpm release tag（GitHub Actions 构建后等你批准再发布）");
}

function readAllChangelogs() {
  const map = new Map();
  for (const name of fs.readdirSync(CHANGELOG_DIR)) {
    const m = /^(\d+\.\d+\.\d+)\.md$/.exec(name);
    if (!m) continue;
    try {
      map.set(m[1], parseChangelog(fs.readFileSync(path.join(CHANGELOG_DIR, name), "utf8")));
    } catch (e) {
      fail(`changelog/${name}：${e.message}`);
    }
  }
  return map;
}

async function fetchLiveManifest(dryRun) {
  let problem;
  try {
    const res = await fetch(`${BASE_URL}/releases.json?t=${Date.now()}`);
    if (res.status === 404) return null;
    if (res.ok) return await res.json();
    problem = `HTTP ${res.status}`;
  } catch (e) {
    problem = e.cause?.code ?? e.message;
  }
  if (dryRun) {
    console.warn(`（dry-run）读取线上 releases.json 失败，按首次发布处理：${problem}`);
    return null;
  }
  fail(`读取线上 releases.json 失败：${problem}`);
}

function readPublicKey() {
  const publicKey = fs.existsSync(PUBLIC_KEY_FILE) ? fs.readFileSync(PUBLIC_KEY_FILE, "utf8").trim() : "";
  if (!publicKey) fail("public_key.txt 为空：请先运行 pnpm release keygen 并提交公钥");
  return publicKey;
}

/** The private key, checked against the committed public key. */
function loadSigningKey(publicKey) {
  let privatePem;
  try {
    privatePem = loadPrivateKey().pem;
  } catch (e) {
    fail(e.message);
  }
  if (publicFromPrivate(privatePem) !== publicKey) fail("签名私钥与 public_key.txt 中的公钥不匹配");
  return privatePem;
}

function tagExists(version) {
  try {
    git(["rev-parse", "-q", "--verify", `refs/tags/v${version}`]);
    return true;
  } catch {
    return false;
  }
}

function dirtyFiles() {
  return parsePorcelain(execFileSync("git", ["status", "--porcelain", "-uall"], { cwd: ROOT, encoding: "utf8" }));
}

/** Builds a PayloadInfo object for a release payload file. */
function payloadInfo(filePath, url) {
  const bytes = fs.readFileSync(filePath);
  return {
    url,
    size: bytes.length,
    sha256: crypto.createHash("sha256").update(bytes).digest("hex"),
  };
}

/** Builds releases.json for `version` around `payloadFile` (and optional macOS payloads), signs it, writes both into dist-release/. */
function writeSignedManifest({
  version,
  payloadFile,
  macosArm64Payload,
  macosX64Payload,
  notesByVersion,
  live,
  privatePem,
  publicKey,
}) {
  const winPayload = payloadInfo(payloadFile, `${BASE_URL}/v/${version}/neatsay.exe.br`);
  const platforms = { "windows-x64": winPayload };
  if (macosArm64Payload) {
    platforms["macos-arm64"] = payloadInfo(macosArm64Payload, `${BASE_URL}/v/${version}/neatsay-macos-arm64.br`);
  }
  if (macosX64Payload) {
    platforms["macos-x64"] = payloadInfo(macosX64Payload, `${BASE_URL}/v/${version}/neatsay-macos-x64.br`);
  }
  let manifest;
  try {
    manifest = buildManifest(notesByVersion, live, {
      version,
      date: new Date().toISOString().slice(0, 10),
      payload: winPayload,
      platforms,
    });
  } catch (e) {
    fail(e.message);
  }
  fs.mkdirSync(OUT_DIR, { recursive: true });
  const manifestBytes = Buffer.from(JSON.stringify(manifest, null, 2) + "\n");
  const sig = signBytes(privatePem, manifestBytes);
  if (!verifyBytes(publicKey, manifestBytes, sig)) fail("签名自检失败");
  const manifestFile = path.join(OUT_DIR, "releases.json");
  const sigFile = path.join(OUT_DIR, "releases.json.sig");
  fs.writeFileSync(manifestFile, manifestBytes);
  fs.writeFileSync(sigFile, sig);
  console.log(`\n已生成 ${path.relative(ROOT, manifestFile)}（${manifest.releases.length} 个版本）`);
  return { manifestFile, sigFile };
}

/** Everything `tag` and `publish` refuse before touching git, the build or R2. */
async function localBlockers(version, dryRun) {
  const changelogFile = path.join(CHANGELOG_DIR, `${version}.md`);
  if (!fs.existsSync(changelogFile)) fail(`找不到 changelog/${version}.md，请先运行 pnpm release prepare`);
  const notesByVersion = readAllChangelogs();
  const changelogRel = path.relative(ROOT, changelogFile).replaceAll("\\", "/");
  const releaseFiles = [...VERSION_FILES, "Cargo.lock", changelogRel];
  const branch = git(["rev-parse", "--abbrev-ref", "HEAD"]);
  const live = await fetchLiveManifest(dryRun);
  const dirty = dirtyFiles();
  const blockers = publishBlockers({
    version,
    tagExists: tagExists(version),
    liveVersions: (live?.releases ?? []).map((r) => r.version),
    dirtyFiles: dirty,
    allowedFiles: releaseFiles,
  });
  if (!dryRun && branch !== "main") blockers.push(`请在 main 分支上发版（当前：${branch}）`);
  if (blockers.length) fail(blockers.join("\n  "));
  const placeholder = { url: `${BASE_URL}/v/${version}/neatsay.exe.br`, size: 0, sha256: "" };
  try {
    buildManifest(notesByVersion, live, { version, date: "", payload: placeholder });
  } catch (e) {
    fail(e.message);
  }
  return { notesByVersion, releaseFiles, branch, live, dirty };
}

/** Local: commit the release files, tag, push. CI builds the tag and waits for approval. */
async function tag(flags) {
  const dryRun = flags.has("--dry-run");
  const version = currentVersion();
  readPublicKey();
  const { releaseFiles, branch, dirty } = await localBlockers(version, dryRun);
  if (dryRun) {
    console.log(`\n（dry-run）v${version} 可以打 tag。`);
    return;
  }
  if (dirty.length) {
    git(["add", ...releaseFiles]);
    git(["commit", "-m", `chore(release): v${version}`]);
  }
  const cmds = releaseGitCommands(version, branch);
  git(cmds.tag);
  run(`git ${cmds.push.join(" ")}`);
  console.log(`\n✓ 已推送 v${version}。GitHub Actions 构建完成后会等待 production 环境审批，批准后才签名并发布。`);
}

/** CI: sign the manifest for the artifacts the build job produced and write the R2 upload plan. */
async function sign(flags) {
  const version = currentVersion();
  const refName = flags.get("--ref") ?? process.env.GITHUB_REF_NAME ?? "";
  const payloadFile = flags.get("--payload");
  const setupFile = flags.get("--setup");
  const macosArm64Payload = flags.get("--macos-arm64-payload");
  const macosArm64Dmg = flags.get("--macos-arm64-dmg");
  const macosX64Payload = flags.get("--macos-x64-payload");
  const macosX64Dmg = flags.get("--macos-x64-dmg");
  if (!payloadFile || !setupFile) fail("用法：sign --payload <neatsay.exe.br> --setup <setup.exe> [--macos-arm64-payload ...] [--ref v<version>]");
  for (const f of [payloadFile, setupFile, macosArm64Payload, macosArm64Dmg, macosX64Payload, macosX64Dmg].filter(Boolean)) {
    if (!fs.existsSync(f)) fail(`找不到文件：${f}`);
  }
  const expectedSetup = `NeatSay_${version}_x64-setup.exe`;
  if (path.basename(setupFile) !== expectedSetup) fail(`安装包文件名应为 ${expectedSetup}`);
  if (macosArm64Dmg && path.basename(macosArm64Dmg) !== `NeatSay_${version}_arm64.dmg`) {
    fail(`macOS arm64 安装包文件名应为 NeatSay_${version}_arm64.dmg`);
  }
  if (macosX64Dmg && path.basename(macosX64Dmg) !== `NeatSay_${version}_x64.dmg`) {
    fail(`macOS x64 安装包文件名应为 NeatSay_${version}_x64.dmg`);
  }

  const publicKey = readPublicKey();
  const privatePem = loadSigningKey(publicKey);
  const notesByVersion = readAllChangelogs();
  const live = await fetchLiveManifest(false);
  const blockers = signBlockers({ version, refName, liveVersions: (live?.releases ?? []).map((r) => r.version) });
  if (blockers.length) fail(blockers.join("\n  "));

  const { manifestFile, sigFile } = writeSignedManifest({
    version,
    payloadFile,
    macosArm64Payload,
    macosX64Payload,
    notesByVersion,
    live,
    privatePem,
    publicKey,
  });
  const plan = uploadPlan(version, {
    payload: path.resolve(payloadFile),
    setup: path.resolve(setupFile),
    macosArm64Payload: macosArm64Payload ? path.resolve(macosArm64Payload) : undefined,
    macosArm64Dmg: macosArm64Dmg ? path.resolve(macosArm64Dmg) : undefined,
    macosX64Payload: macosX64Payload ? path.resolve(macosX64Payload) : undefined,
    macosX64Dmg: macosX64Dmg ? path.resolve(macosX64Dmg) : undefined,
    manifest: manifestFile,
    sig: sigFile,
  });
  const planFile = path.join(OUT_DIR, "uploads.tsv");
  fs.writeFileSync(planFile, plan.map((u) => [u.key, u.file, u.contentType, u.cacheControl].join("\t")).join("\n") + "\n");
  console.log(`上传清单：${path.relative(ROOT, planFile)}（${plan.length} 个对象）`);
  if (process.env.GITHUB_OUTPUT) {
    fs.appendFileSync(process.env.GITHUB_OUTPUT, `version=${version}\nbucket=${BUCKET}\nplan=${planFile}\n`);
  }
}

function upload(key, file, contentType, cacheControl) {
  run(
    `pnpm exec wrangler r2 object put "${BUCKET}/${key}" --file "${file}" ` +
      `--content-type "${contentType}" --cache-control "${cacheControl}" --remote`
  );
}

async function publish(flags) {
  const dryRun = flags.has("--dry-run");
  const version = currentVersion();
  const publicKey = readPublicKey();
  const privatePem = loadSigningKey(publicKey);
  const { notesByVersion, releaseFiles, branch, live } = await localBlockers(version, dryRun);
  const setupFile = path.join(BUNDLE_DIR, `NeatSay_${version}_x64-setup.exe`);
  if (!dryRun) {
    try {
      execSync("pnpm exec wrangler whoami", { cwd: ROOT, stdio: "pipe" });
    } catch {
      fail("wrangler 未登录：请先运行 pnpm exec wrangler login");
    }
    run("node scripts/build-installer.mjs");
    git(["add", ...releaseFiles]);
    git(["commit", "-m", `chore(release): v${version}`]);
    git(releaseGitCommands(version, branch).tag);
  }
  if (!fs.existsSync(PAYLOAD)) fail(`找不到更新包：${PAYLOAD}`);
  const { manifestFile, sigFile } = writeSignedManifest({ version, payloadFile: PAYLOAD, notesByVersion, live, privatePem, publicKey });
  if (dryRun) return;

  if (!fs.existsSync(setupFile)) fail(`找不到安装包：${setupFile}`);
  // Payloads first, manifest last: a client never sees a manifest whose files are missing.
  for (const u of uploadPlan(version, { payload: PAYLOAD, setup: setupFile, manifest: manifestFile, sig: sigFile })) {
    upload(u.key, u.file, u.contentType, u.cacheControl);
  }
  git(releaseGitCommands(version, branch).push);
  console.log(`\n✓ v${version} 已发布`);
}

function parseFlags(argv) {
  const flags = new Map();
  const valueFlags = [
    "--version",
    "--payload",
    "--setup",
    "--ref",
    "--macos-arm64-payload",
    "--macos-arm64-dmg",
    "--macos-x64-payload",
    "--macos-x64-dmg",
  ];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (valueFlags.includes(a)) flags.set(a, argv[++i]);
    else flags.set(a, true);
  }
  return flags;
}

const [cmd, ...rest] = process.argv.slice(2);
const flags = parseFlags(rest);
if (cmd === "keygen") keygen();
else if (cmd === "prepare") prepare(flags);
else if (cmd === "tag") await tag(flags);
else if (cmd === "sign") await sign(flags);
else if (cmd === "publish") await publish(flags);
else fail("用法：pnpm release <keygen|prepare|tag|sign|publish> [选项]");
