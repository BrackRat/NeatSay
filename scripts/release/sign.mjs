import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export function defaultKeyPath() {
  return path.join(os.homedir(), ".neatsay", "release-signing.key");
}

/** Key file location: NEATSAY_SIGNING_KEY_PATH, else ~/.neatsay/release-signing.key. */
export function keyPath(env = process.env) {
  return env.NEATSAY_SIGNING_KEY_PATH || defaultKeyPath();
}

/** Rebuilds a PEM whose line breaks were lost or turned into spaces (1Password password fields). */
function normalizePem(text) {
  const m = text.match(/^(-----BEGIN [A-Z ]+-----)([\s\S]*?)(-----END [A-Z ]+-----)$/);
  if (!m) return `${text.replace(/\r\n/g, "\n")}\n`;
  const body = m[2].replace(/\s+/g, "");
  const lines = body.match(/.{1,64}/g) ?? [];
  return [m[1], ...lines, m[3], ""].join("\n");
}

const realFs = { exists: fs.existsSync, read: (p) => fs.readFileSync(p, "utf8") };

/**
 * The private signing key, never stored in the repo. NEATSAY_SIGNING_KEY holds the PEM
 * itself (injected by `op run` locally or a CI secret); otherwise the key file is read.
 * Returns { pem, source }; throws with a readable message when no usable key is found.
 */
export function loadPrivateKey(env = process.env, files = realFs) {
  const content = env.NEATSAY_SIGNING_KEY;
  if (content && content.trim()) {
    const text = content.trim();
    if (text.startsWith("op://")) {
      throw new Error("NEATSAY_SIGNING_KEY 还是 1Password 引用：请用 op run --env-file .env.release -- 运行");
    }
    if (!text.startsWith("-----BEGIN")) {
      throw new Error("NEATSAY_SIGNING_KEY 应是 PEM 私钥内容（文件路径请用 NEATSAY_SIGNING_KEY_PATH）");
    }
    return { pem: normalizePem(text), source: "NEATSAY_SIGNING_KEY" };
  }
  const file = keyPath(env);
  if (!files.exists(file)) {
    throw new Error(`找不到签名私钥：设置 NEATSAY_SIGNING_KEY（推荐用 op run），或放到 ${file}`);
  }
  return { pem: files.read(file), source: file };
}

function rawPublicB64(publicKey) {
  const { x } = publicKey.export({ format: "jwk" });
  return Buffer.from(x, "base64url").toString("base64");
}

export function generateKeyPair() {
  const { privateKey, publicKey } = crypto.generateKeyPairSync("ed25519");
  return {
    privatePem: privateKey.export({ format: "pem", type: "pkcs8" }).toString(),
    publicRawB64: rawPublicB64(publicKey),
  };
}

export function publicFromPrivate(privatePem) {
  return rawPublicB64(crypto.createPublicKey(crypto.createPrivateKey(privatePem)));
}

export function signBytes(privatePem, bytes) {
  return crypto.sign(null, bytes, crypto.createPrivateKey(privatePem)).toString("base64");
}

export function verifyBytes(publicRawB64, bytes, sigB64) {
  try {
    const raw = Buffer.from(publicRawB64, "base64");
    const sig = Buffer.from(sigB64, "base64");
    if (raw.length !== 32 || sig.length !== 64) return false;
    const key = crypto.createPublicKey({
      key: { kty: "OKP", crv: "Ed25519", x: raw.toString("base64url") },
      format: "jwk",
    });
    return crypto.verify(null, bytes, key, sig);
  } catch {
    return false;
  }
}
