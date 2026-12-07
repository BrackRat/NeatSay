import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const repoRoot = path.resolve(import.meta.dirname, "..");
const tauriDir = path.join(repoRoot, "src-tauri");
const installerDir = path.join(repoRoot, "src-installer");
const payloadDir = path.join(installerDir, "payload");
const targetDir = path.join(tauriDir, "target");
const releaseDir = path.join(targetDir, "release");
const bundleDir = path.join(releaseDir, "bundle");

const tauriConf = JSON.parse(
  fs.readFileSync(path.join(tauriDir, "tauri.conf.json"), "utf8")
);
const version = tauriConf.version || "0.1.0";

function run(cmd, cwd = repoRoot, extraEnv = {}) {
  console.log(`\n> ${cmd}`);
  execSync(cmd, {
    cwd,
    stdio: "inherit",
    env: { ...process.env, ...extraEnv },
  });
}

function mb(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

// 1. Build main application binary (no NSIS/MSI bundle)
run("pnpm tauri build --no-bundle");

const appExe = path.join(releaseDir, "neatsay.exe");
if (!fs.existsSync(appExe)) {
  throw new Error(`Expected built binary not found: ${appExe}`);
}

// 2. Build lightweight installer frontend assets (dist-installer/)
run("pnpm exec vite build --config vite.installer.config.ts");

// 3. Compress neatsay.exe with Brotli + 8-byte little-endian uncompressed size header
console.log("\n> Compressing neatsay.exe payload (Brotli level 9)...");
const rawExe = fs.readFileSync(appExe);
const compressed = zlib.brotliCompressSync(rawExe, {
  params: {
    [zlib.constants.BROTLI_PARAM_QUALITY]: 9,
    [zlib.constants.BROTLI_PARAM_SIZE_HINT]: rawExe.length,
  },
});

const header = Buffer.alloc(8);
header.writeBigUInt64LE(BigInt(rawExe.length), 0);

fs.mkdirSync(payloadDir, { recursive: true });
const payloadPath = path.join(payloadDir, "neatsay.exe.br");
fs.writeFileSync(payloadPath, Buffer.concat([header, compressed]));
console.log(
  `Payload ready: ${mb(rawExe.length)} -> ${mb(compressed.length)} (${((compressed.length / rawExe.length) * 100).toFixed(1)}%)`
);

// 4. Compile standalone NeatSay Setup executable reusing src-tauri/target
run("cargo build --release --manifest-path src-installer/Cargo.toml", repoRoot, {
  CARGO_TARGET_DIR: targetDir,
});

const builtSetupExe = path.join(releaseDir, "neatsay-setup.exe");
if (!fs.existsSync(builtSetupExe)) {
  throw new Error(`Expected setup binary not found: ${builtSetupExe}`);
}

fs.mkdirSync(bundleDir, { recursive: true });
const finalSetupExe = path.join(bundleDir, `NeatSay_${version}_x64-setup.exe`);
fs.copyFileSync(builtSetupExe, finalSetupExe);

const finalStat = fs.statSync(finalSetupExe);
console.log(`\nBuilt custom installer: ${finalSetupExe} (${mb(finalStat.size)})`);
