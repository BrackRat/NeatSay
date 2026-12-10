import { withConfig } from "./bootstrapState.ts";
import type { AppConfig, BootstrapState } from "./types.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const oldConfig = { polish_style: "natural", app_style_rules: [] } as unknown as AppConfig;
const prev = { config: oldConfig, history: [], dictionary: ["词"] } as unknown as BootstrapState;
const next = {
  polish_style: "concise",
  app_style_rules: [{ exe: "wechat.exe", display_name: "微信", style: "concise" }],
} as unknown as AppConfig;

const updated = withConfig(prev, next);
assert(updated?.config === next, "config replaced by the pushed one");
assert(updated?.dictionary === prev.dictionary, "rest of the state kept");
const onMac = { ...prev, platform: "macos" } as BootstrapState;
assert(withConfig(onMac, next)?.platform === "macos", "platform kept when config changes");
assert(prev.config === oldConfig, "previous state not mutated");
assert(withConfig(null, next) === null, "no state yet stays null");

console.log("bootstrapState.test.ts: all checks passed");
