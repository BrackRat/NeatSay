import { setAppRule } from "./appRules.ts";
import type { AppStyleRule } from "./types.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const wechat = { exe: "wechat.exe", display_name: "微信" };
const empty: AppStyleRule[] = [];

const one = setAppRule(empty, wechat, "concise");
assert(one.length === 1 && one[0].style === "concise" && one[0].display_name === "微信", "add to empty");
assert(empty.length === 0, "input array not mutated");

const changed = setAppRule(one, wechat, "light");
assert(changed.length === 1 && changed[0].style === "light", "same exe replaces style");
assert(one[0].style === "concise", "previous array not mutated");

const removed = setAppRule(changed, wechat, null);
assert(removed.length === 0, "null (跟随默认) removes the rule");

const two = setAppRule(one, { exe: "code.exe", display_name: "VS Code" }, "natural");
assert(two.length === 2 && two[0].exe === "wechat.exe" && two[1].exe === "code.exe", "other exe appends");

console.log("appRules.test.ts: all checks passed");
