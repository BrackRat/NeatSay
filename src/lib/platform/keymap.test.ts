import { currentPlatform, keymap, keymapFor, setCurrentPlatform } from "./index.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

const win = keymapFor("windows");
const rightAlt = win.codeToVkAndLabel("AltRight", "Alt", 18, 2);
assert(rightAlt?.vk === 0xa5 && rightAlt.label === "右 Alt", "Windows maps right Alt to VK_RMENU");
assert(win.codeToVkAndLabel("Escape", "Escape") === null, "Escape is never a hotkey key");
assert(win.presetHotkeys[0].label === "右 Alt", "Windows default preset first");

const mac = keymapFor("macos");
assert(mac.codeToVkAndLabel("AltRight", "Alt", 18, 2) === null, "macOS keymap records nothing yet");
assert(mac.presetHotkeys.length === 0, "macOS has no presets yet");

assert(currentPlatform() === "windows", "defaults to Windows before bootstrap");
setCurrentPlatform("macos");
assert(keymap() === mac, "keymap follows the reported platform");
setCurrentPlatform("windows");

console.log("keymap.test.ts: all checks passed");
