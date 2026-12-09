/**
 * Platform-specific UI pieces, chosen by the `platform` the backend reports in
 * its bootstrap state. Windows is the default until that state arrives.
 */
import type { Platform } from "../types.ts";
import * as macos from "./keymap.macos.ts";
import * as windows from "./keymap.windows.ts";

export type Keymap = typeof windows;

// Fails to type-check if the macOS keymap falls behind the Windows one.
const KEYMAPS: Record<Platform, Keymap> = { windows, macos };

let current: Platform = "windows";

export function setCurrentPlatform(platform: Platform): void {
  current = platform;
}

export function currentPlatform(): Platform {
  return current;
}

export function keymapFor(platform: Platform): Keymap {
  return KEYMAPS[platform];
}

/** Keymap of the platform the app is running on. */
export function keymap(): Keymap {
  return KEYMAPS[current];
}
