import { execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { writeDmgDsStore } from "./dmg-ds-store.mjs";

const repoRoot = path.resolve(import.meta.dirname, "..");
const tauriDir = path.join(repoRoot, "src-tauri");
const releaseDir = path.join(repoRoot, "target", "release");
const bundleDir = path.join(releaseDir, "bundle");
const appBundle = path.join(bundleDir, "macos", "NeatSay.app");
const appBinary = path.join(appBundle, "Contents", "MacOS", "neatsay");

const tauriConf = JSON.parse(
  fs.readFileSync(path.join(tauriDir, "tauri.conf.json"), "utf8")
);
const version = tauriConf.version || "0.1.0";
const arch = process.arch === "arm64" ? "arm64" : "x64";

const dmgOnly = process.argv.includes("--dmg-only");
const dmgBgSrc = path.join(tauriDir, "icons", "dmg-background.png");

function run(cmd, cwd = repoRoot) {
  console.log(`\n> ${cmd}`);
  execSync(cmd, { cwd, stdio: "inherit", env: process.env });
}

function mb(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

// 1. Build release NeatSay.app
if (!dmgOnly) {
  run("pnpm tauri build --bundles app");
}

if (!fs.existsSync(appBinary)) {
  throw new Error(`Expected built macOS binary not found: ${appBinary}`);
}

// 2. Sign NeatSay.app (APPLE_SIGNING_IDENTITY if configured, else ad-hoc "-")
if (!dmgOnly) {
  const identity = process.env.APPLE_SIGNING_IDENTITY?.trim() || "-";
  run(`codesign --force --deep --sign ${JSON.stringify(identity)} ${JSON.stringify(appBundle)}`);
}

// 3. Create styled drag-to-Applications DMG containing the signed NeatSay.app
const dmgDir = path.join(bundleDir, "dmg");
fs.mkdirSync(dmgDir, { recursive: true });
const volName = `NeatSay ${version}`;
const dmgPath = path.join(dmgDir, `NeatSay_${version}_${arch}.dmg`);
const stageDir = fs.mkdtempSync(path.join(os.tmpdir(), "neatsay-dmg-"));
const rwDmgPath = path.join(os.tmpdir(), `neatsay-rw-${process.pid}.dmg`);
try {
  run(`cp -R ${JSON.stringify(appBundle)} ${JSON.stringify(path.join(stageDir, "NeatSay.app"))}`);
  fs.symlinkSync("/Applications", path.join(stageDir, "Applications"));

  const hasBg = fs.existsSync(dmgBgSrc);
  if (hasBg) {
    const bgDir = path.join(stageDir, ".background");
    fs.mkdirSync(bgDir, { recursive: true });
    fs.copyFileSync(dmgBgSrc, path.join(bgDir, "background.png"));
  }

  // Detach any existing mounted volume with the same name so Finder targets our image
  try {
    execSync(`hdiutil detach ${JSON.stringify(`/Volumes/${volName}`)} -quiet`, { stdio: "ignore" });
  } catch {}

  if (fs.existsSync(rwDmgPath)) fs.rmSync(rwDmgPath);
  if (fs.existsSync(dmgPath)) fs.rmSync(dmgPath);

  run(
    `hdiutil create -volname ${JSON.stringify(volName)} -srcfolder ${JSON.stringify(stageDir)} -ov -format UDRW -fs HFS+ ${JSON.stringify(rwDmgPath)}`
  );

  // Mount UDRW image and write `.DS_Store` directly (no Finder/AppleScript Automation required)
  let mountedDev = null;
  try {
    const attachOut = execSync(
      `hdiutil attach -readwrite -noverify -noautoopen ${JSON.stringify(rwDmgPath)}`,
      { encoding: "utf8" }
    );
    const devMatch = attachOut.match(/^(\/dev\/disk\d+)/m);
    mountedDev = devMatch ? devMatch[1] : null;
    const volPath = `/Volumes/${volName}`;
    const bgOnVol = hasBg ? path.join(volPath, ".background", "background.png") : null;

    writeDmgDsStore({
      volumePath: volPath,
      backgroundPath: bgOnVol,
      windowBounds: { x: 160, y: 140, width: 600, height: 360 },
      iconSize: 96,
      items: [
        { name: "NeatSay.app", x: 170, y: 175 },
        { name: "Applications", x: 430, y: 175 },
      ],
    });

    // Also prevent Spotlight from indexing the DMG volume
    try {
      fs.writeFileSync(path.join(volPath, ".metadata_never_index"), "");
    } catch {}

    execSync("sync", { stdio: "ignore" });
  } finally {
    if (mountedDev) {
      try {
        execSync(`hdiutil detach ${JSON.stringify(mountedDev)} -quiet`, { stdio: "ignore" });
      } catch {
        execSync(`hdiutil detach ${JSON.stringify(mountedDev)} -force -quiet`, { stdio: "ignore" });
      }
    }
  }

  // Prevent Spotlight from indexing Rust/Tauri build outputs in target/
  try {
    fs.writeFileSync(path.join(repoRoot, "target", ".metadata_never_index"), "");
  } catch {}

  run(
    `hdiutil convert ${JSON.stringify(rwDmgPath)} -format UDZO -imagekey zlib-level=9 -o ${JSON.stringify(dmgPath)}`
  );
} finally {
  fs.rmSync(stageDir, { recursive: true, force: true });
  fs.rmSync(rwDmgPath, { force: true });
}

if (dmgOnly) {
  const dmgStat = fs.statSync(dmgPath);
  console.log(`\nBuilt macOS DMG:     ${dmgPath} (${mb(dmgStat.size)})`);
  process.exit(0);
}

// 4. Compress the signed macOS binary with Brotli + 8-byte LE uncompressed size header
console.log("\n> Compressing macOS update payload (Brotli level 9)...");
const rawBin = fs.readFileSync(appBinary);
const compressed = zlib.brotliCompressSync(rawBin, {
  params: {
    [zlib.constants.BROTLI_PARAM_QUALITY]: 9,
    [zlib.constants.BROTLI_PARAM_SIZE_HINT]: rawBin.length,
  },
});
const header = Buffer.alloc(8);
header.writeBigUInt64LE(BigInt(rawBin.length), 0);

const payloadPath = path.join(bundleDir, `neatsay-macos-${arch}.br`);
fs.writeFileSync(payloadPath, Buffer.concat([header, compressed]));

const dmgStat = fs.statSync(dmgPath);
console.log(`\nBuilt macOS DMG:     ${dmgPath} (${mb(dmgStat.size)})`);
console.log(
  `Built macOS payload: ${payloadPath} (${mb(rawBin.length)} -> ${mb(compressed.length)}, ${((compressed.length / rawBin.length) * 100).toFixed(1)}%)`
);
