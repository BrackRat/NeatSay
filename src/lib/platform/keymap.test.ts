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
const rightOpt = mac.codeToVkAndLabel("AltRight", "Alt", 18, 2);
assert(rightOpt?.vk === 0xa5 && rightOpt.label === "右 Option", "macOS maps right Option to VK_RMENU");
const leftCmd = mac.codeToVkAndLabel("MetaLeft", "Meta", 91, 1);
assert(leftCmd?.vk === 0x5b && leftCmd.label === "左 Command", "macOS maps left Command to VK_LWIN");
assert(mac.codeToVkAndLabel("Escape", "Escape") === null, "Escape is never a hotkey key on macOS");
assert(mac.presetHotkeys[0].label === "右 Option", "macOS default preset first");

assert(currentPlatform() === "windows", "defaults to Windows before bootstrap");
setCurrentPlatform("macos");
assert(keymap() === mac, "keymap follows the reported platform");
setCurrentPlatform("windows");

console.log("keymap.test.ts: all checks passed");
