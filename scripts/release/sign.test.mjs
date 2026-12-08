import {
  defaultKeyPath,
  generateKeyPair,
  keyPath,
  loadPrivateKey,
  publicFromPrivate,
  signBytes,
  verifyBytes,
} from "./sign.mjs";

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const a = generateKeyPair();
const b = generateKeyPair();
assert(Buffer.from(a.publicRawB64, "base64").length === 32, "raw public key is 32 bytes");

const msg = Buffer.from('{"schema":1,"latest":"0.2.0","releases":[]}');
const sig = signBytes(a.privatePem, msg);
assert(verifyBytes(a.publicRawB64, msg, sig), "valid signature verifies");

const tampered = Buffer.from(msg);
tampered[5] ^= 1;
assert(!verifyBytes(a.publicRawB64, tampered, sig), "tampered message rejected");
assert(!verifyBytes(b.publicRawB64, msg, sig), "wrong key rejected");
assert(!verifyBytes(a.publicRawB64, msg, "not base64!!"), "garbage signature rejected");

// Fixed vector shared with the Rust tests (src-tauri/src/updater/manifest.rs).
const FIXED_PEM = `-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIBqJ7c3yYwq7xJ0y2Zb0bqk3H1o7l4kQb5sHn1m2d3Xa
-----END PRIVATE KEY-----
`;
const FIXED_MSG = Buffer.from('{"schema":1,"latest":"0.2.0","releases":[]}');
const fixedSig = signBytes(FIXED_PEM, FIXED_MSG);
const fixedPub = publicFromPrivate(FIXED_PEM);
assert(verifyBytes(fixedPub, FIXED_MSG, fixedSig), "fixed vector verifies");
// Where the private key comes from: env content first (op run / CI secret), then a file.
const noFile = { exists: () => false, read: () => { throw new Error("no file"); } };
const fromEnv = loadPrivateKey({ NEATSAY_SIGNING_KEY: FIXED_PEM.replace(/\n/g, "\r\n") }, noFile);
assert(fromEnv.source === "NEATSAY_SIGNING_KEY", "env content wins");
assert(publicFromPrivate(fromEnv.pem) === fixedPub, "env PEM (CRLF) usable");

// Password fields in 1Password store the PEM on one line (line breaks become spaces).
const oneLine = FIXED_PEM.trim().replace(/\n/g, " ");
assert(publicFromPrivate(loadPrivateKey({ NEATSAY_SIGNING_KEY: oneLine }, noFile).pem) === fixedPub, "one-line PEM usable");
const noSpaces = FIXED_PEM.trim().replace(/\n/g, "");
assert(publicFromPrivate(loadPrivateKey({ NEATSAY_SIGNING_KEY: noSpaces }, noFile).pem) === fixedPub, "PEM without separators usable");

const files = { exists: (p) => p === "C:/k/custom.key", read: () => FIXED_PEM };
const fromPath = loadPrivateKey({ NEATSAY_SIGNING_KEY_PATH: "C:/k/custom.key" }, files);
assert(fromPath.source === "C:/k/custom.key" && publicFromPrivate(fromPath.pem) === fixedPub, "path override read");

const defaultFile = { exists: (p) => p === defaultKeyPath(), read: () => FIXED_PEM };
assert(loadPrivateKey({}, defaultFile).source === defaultKeyPath(), "falls back to the default file");
assert(keyPath({}) === defaultKeyPath() && keyPath({ NEATSAY_SIGNING_KEY_PATH: "x.key" }) === "x.key", "keyPath");

function throwsWith(fn, text) {
  try {
    fn();
  } catch (e) {
    return String(e.message).includes(text);
  }
  return false;
}
assert(throwsWith(() => loadPrivateKey({}, noFile), "找不到签名私钥"), "missing key explained");
assert(
  throwsWith(() => loadPrivateKey({ NEATSAY_SIGNING_KEY: "op://员工/NeatSay PrivateKey/notesPlain" }, noFile), "op run"),
  "unresolved 1Password reference explained"
);
assert(throwsWith(() => loadPrivateKey({ NEATSAY_SIGNING_KEY: "C:/k/custom.key" }, noFile), "PEM"), "non-PEM content rejected");

if (process.argv.includes("--print-vector")) {
  console.log(JSON.stringify({ pub: fixedPub, sig: fixedSig, msg: FIXED_MSG.toString() }));
}

console.log("sign.test.mjs: all checks passed");
