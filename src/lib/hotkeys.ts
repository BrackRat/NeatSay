/**
 * Hotkey chords as stored in the config: lists of Windows virtual-key codes
 * (the config format on every OS). How a browser key event becomes a code is
 * platform-specific and lives in `platform/keymap.*.ts`.
 */
import type { HotkeyBinding } from "./types.ts";

export interface KeyEntry {
  vk: number;
  label: string;
  order: number;
}

export function buildChordBinding(entries: KeyEntry[]): HotkeyBinding | null {
  if (entries.length === 0) return null;
  const deduped: KeyEntry[] = [];
  for (const item of entries) {
    if (!deduped.some((x) => x.vk === item.vk)) {
      deduped.push(item);
    }
  }
  const sorted = [...deduped].sort((a, b) => a.order - b.order || a.vk - b.vk);
  const keys = sorted.map((s) => s.vk);
  return {
    keys,
    vk_code: keys[keys.length - 1] ?? 0,
    ctrl: false,
    alt: false,
    shift: false,
    label: sorted.map((s) => s.label).join(" + "),
  };
}

export function getBindingKeys(binding: HotkeyBinding): number[] {
  if (binding.keys && binding.keys.length > 0) return binding.keys;
  const out: number[] = [];
  if (binding.ctrl) out.push(0x11);
  if (binding.alt) out.push(0x12);
  if (binding.shift) out.push(0x10);
  if (binding.vk_code && !out.includes(binding.vk_code)) out.push(binding.vk_code);
  return out;
}

function isVkSatisfied(target: number, held: ReadonlySet<number>): boolean {
  switch (target) {
    case 0x11:
      return held.has(0x11) || held.has(0xa2) || held.has(0xa3);
    case 0x10:
      return held.has(0x10) || held.has(0xa0) || held.has(0xa1);
    case 0x12:
      return held.has(0x12) || held.has(0xa4) || held.has(0xa5);
    default:
      return held.has(target);
  }
}

export function keyBelongsToHotkey(keys: number[], vk: number): boolean {
  return keys.some((target) => {
    if (target === 0x11) return vk === 0x11 || vk === 0xa2 || vk === 0xa3;
    if (target === 0x10) return vk === 0x10 || vk === 0xa0 || vk === 0xa1;
    if (target === 0x12) return vk === 0x12 || vk === 0xa4 || vk === 0xa5;
    return vk === target;
  });
}

export function isHotkeyChordSatisfied(keys: number[], held: ReadonlySet<number>): boolean {
  return keys.length > 0 && keys.every((target) => isVkSatisfied(target, held));
}

const ALL_CONCRETE_MODIFIERS = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0x5b, 0x5c];

export function isModifierVk(vk: number): boolean {
  return (
    vk === 0x10 ||
    vk === 0x11 ||
    vk === 0x12 ||
    ALL_CONCRETE_MODIFIERS.includes(vk)
  );
}

export function isModifierOnlyChord(keys: number[]): boolean {
  return keys.length > 0 && keys.every(isModifierVk);
}

export function hasExtraModifiers(
  keys: number[],
  held: ReadonlySet<number>,
  e?: Pick<KeyboardEvent, "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "key" | "code">
): boolean {
  const isAltGr = Boolean(e && (e.key === "AltGraph" || e.code === "AltRight"));
  const allowsAlt = keys.some((k) => k === 0x12 || k === 0xa4 || k === 0xa5);
  if (
    ALL_CONCRETE_MODIFIERS.some(
      (m) => !(m === 0xa2 && isAltGr && allowsAlt) && !keyBelongsToHotkey(keys, m) && held.has(m)
    )
  ) {
    return true;
  }
  if (!e) return false;
  const allowsCtrl = keys.some((k) => k === 0x11 || k === 0xa2 || k === 0xa3);
  const allowsShift = keys.some((k) => k === 0x10 || k === 0xa0 || k === 0xa1);
  const allowsMeta = keys.some((k) => k === 0x5b || k === 0x5c);
  return (
    (e.ctrlKey && !allowsCtrl && !(isAltGr && allowsAlt)) ||
    (e.altKey && !allowsAlt) ||
    (e.shiftKey && !allowsShift) ||
    (e.metaKey && !allowsMeta)
  );
}

export function sameHotkeyBinding(
  a: HotkeyBinding,
  b: HotkeyBinding
): boolean {
  const ka = [...getBindingKeys(a)].sort((x, y) => x - y);
  const kb = [...getBindingKeys(b)].sort((x, y) => x - y);
  if (ka.length !== kb.length) return false;
  return ka.every((v, idx) => v === kb[idx]);
}
