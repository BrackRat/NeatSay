import { generateKeyPair, publicFromPrivate, signBytes, verifyBytes } from "./sign.mjs";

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
if (process.argv.includes("--print-vector")) {
  console.log(JSON.stringify({ pub: fixedPub, sig: fixedSig, msg: FIXED_MSG.toString() }));
}

console.log("sign.test.mjs: all checks passed");
