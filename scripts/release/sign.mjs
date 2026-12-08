import crypto from "node:crypto";
import os from "node:os";
import path from "node:path";

/** Private signing key. Lives outside the repo; back it up offline. */
export const KEY_PATH =
  process.env.NEATSAY_SIGNING_KEY ||
  path.join(os.homedir(), ".neatsay", "release-signing.key");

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
