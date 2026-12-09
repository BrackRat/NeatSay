/** Controls for the current webview window (no-ops in the browser preview). */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "./runtime.ts";

export async function minimizeWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().minimize();
}

/** Hides to the tray; the app keeps running. */
export async function hideWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().hide();
}
