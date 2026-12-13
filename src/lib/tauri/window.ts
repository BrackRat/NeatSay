/** Controls for the current webview window (no-ops in the browser preview). */
import { invoke } from "@tauri-apps/api/core";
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

/** Shows the main window once after the initial UI frame is painted. */
export async function revealMainWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("reveal_main_window");
}
