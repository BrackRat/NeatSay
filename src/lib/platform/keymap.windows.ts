import type { KeyEntry } from "../hotkeys.ts";
import type { HotkeyBinding } from "../types.ts";

export const presetHotkeys: HotkeyBinding[] = [
  {
    keys: [0xa5],
    vk_code: 0xa5,
    ctrl: false,
    alt: false,
    shift: false,
    label: "右 Alt",
  },
  {
    keys: [0xa3, 0xa1],
    vk_code: 0,
    ctrl: false,
    alt: false,
    shift: false,
    label: "右 Ctrl + 右 Shift",
  },
  {
    keys: [0xa3],
    vk_code: 0xa3,
    ctrl: false,
    alt: false,
    shift: false,
    label: "右 Ctrl",
  },
  {
    keys: [0x71],
    vk_code: 0x71,
    ctrl: false,
    alt: false,
    shift: false,
    label: "F2",
  },
  {
    keys: [0x12, 0x20],
    vk_code: 0x20,
    ctrl: false,
    alt: true,
    shift: false,
    label: "Alt + Space",
  },
];

const CODE_MAP: Record<string, { vk: number; label: string; order: number }> = {
  ControlLeft: { vk: 0xa2, label: "左 Ctrl", order: 1 },
  ControlRight: { vk: 0xa3, label: "右 Ctrl", order: 1 },
  AltLeft: { vk: 0xa4, label: "左 Alt", order: 2 },
  AltRight: { vk: 0xa5, label: "右 Alt", order: 2 },
  ShiftLeft: { vk: 0xa0, label: "左 Shift", order: 3 },
  ShiftRight: { vk: 0xa1, label: "右 Shift", order: 3 },
  Space: { vk: 0x20, label: "Space", order: 10 },
  CapsLock: { vk: 0x14, label: "CapsLock", order: 10 },
  Backquote: { vk: 0xc0, label: "`", order: 10 },
  Insert: { vk: 0x2d, label: "Insert", order: 10 },
  Pause: { vk: 0x13, label: "Pause", order: 10 },
  Tab: { vk: 0x09, label: "Tab", order: 10 },
};

export function codeToVkAndLabel(
  code: string,
  key: string,
  keyCode?: number,
  location?: number
): KeyEntry | null {
  if (key === "Escape" || code === "Escape") return null;
  if (CODE_MAP[code]) return CODE_MAP[code];

  const isRight = location === 2;
  if (key === "Control") {
    return isRight
      ? { vk: 0xa3, label: "右 Ctrl", order: 1 }
      : { vk: 0xa2, label: "左 Ctrl", order: 1 };
  }
  if (key === "Alt") {
    return isRight
      ? { vk: 0xa5, label: "右 Alt", order: 2 }
      : { vk: 0xa4, label: "左 Alt", order: 2 };
  }
  if (key === "Shift") {
    return isRight
      ? { vk: 0xa1, label: "右 Shift", order: 3 }
      : { vk: 0xa0, label: "左 Shift", order: 3 };
  }

  if (code.startsWith("Key") && code.length === 4) {
    const ch = code.slice(3);
    return { vk: code.charCodeAt(3), label: ch, order: 10 };
  }
  if (code.startsWith("Digit") && code.length === 6) {
    const d = code.slice(5);
    return { vk: code.charCodeAt(5), label: d, order: 10 };
  }
  if (/^F([1-9]|1[0-2])$/.test(code)) {
    const num = Number(code.slice(1));
    return { vk: 0x70 + (num - 1), label: code, order: 10 };
  }
  if (keyCode && keyCode >= 8 && keyCode <= 222) {
    return { vk: keyCode, label: key.toUpperCase(), order: 10 };
  }
  return null;
}
