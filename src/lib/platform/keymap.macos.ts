import type { KeyEntry } from "../hotkeys.ts";
import type { HotkeyBinding } from "../types.ts";

/** Not written yet: no presets, and no key can be recorded. */
export const presetHotkeys: HotkeyBinding[] = [];

export function codeToVkAndLabel(
  _code: string,
  _key: string,
  _keyCode?: number,
  _location?: number
): KeyEntry | null {
  return null;
}
