import { retryAndCopy } from "./historyRetry.ts";

const retry = async (id: string) => "result-" + id;
let clipboard = "";
const copy = async (text: string) => { clipboard = text; };
if (!(await retryAndCopy("1", retry, copy)) || clipboard !== "result-1") {
  throw new Error("A successful retry must copy the resulting text");
}

const fail = async () => { throw new Error("busy"); };
if (await retryAndCopy("2", retry, fail)) {
  throw new Error("Clipboard failures must not report copy success");
}

let rejected = false;
try {
  await retryAndCopy("3", fail, copy);
} catch {
  rejected = true;
}
if (!rejected || clipboard !== "result-1") {
  throw new Error("A failed retry must propagate the error and preserve the clipboard");
}
