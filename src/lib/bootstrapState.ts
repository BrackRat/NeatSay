import type { AppConfig, BootstrapState } from "./types.ts";

/**
 * Apply a config the backend changed on its own (tray menu, the capsule's
 * "remember for this app"). Without it the settings page would save a stale
 * copy back over the change.
 */
export function withConfig(prev: BootstrapState | null, config: AppConfig): BootstrapState | null {
  return prev ? { ...prev, config } : prev;
}
