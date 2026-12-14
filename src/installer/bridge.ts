/**
 * The setup/uninstall window's calls into its Rust host (`src-installer/` for
 * setup, the app's `--uninstall` mode for uninstall). The only installer module
 * that imports `@tauri-apps`.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type { UnlistenFn };

export interface ExistingInstall {
  install_dir: string;
  version: string;
}

export interface SetupStateDto {
  mode: "install" | "uninstall";
  version: string;
  default_dir: string;
  existing_install: ExistingInstall | null;
  payload_size_bytes: number;
}

export interface SetupProgress {
  percent: number;
  stage: string;
  detail: string;
}

export interface SetupDonePayload {
  ok: boolean;
  error?: string | null;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const isTauri = () => typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);

export function onSetupProgress(handler: (p: SetupProgress) => void): Promise<UnlistenFn> {
  return listen<SetupProgress>("setup-progress", (e) => handler(e.payload));
}

export function onSetupDone(handler: (p: SetupDonePayload) => void): Promise<UnlistenFn> {
  return listen<SetupDonePayload>("setup-done", (e) => handler(e.payload));
}

export interface SetupWindowFit {
  viewportW: number;
  viewportH: number;
  desiredW: number;
  desiredH: number;
}

export const getSetupState = () => invoke<SetupStateDto>("get_setup_state");
export const showSetupWindow = (fit?: SetupWindowFit) =>
  invoke("show_setup_window", fit ? { ...fit } : {});
export const fitSetupWindow = (fit: SetupWindowFit) =>
  invoke("fit_setup_window", { ...fit });
export const minimizeSetupWindow = () => invoke("minimize_setup_window");
export const closeSetupWindow = () => invoke("close_setup_window");
export const pickInstallDir = (currentDir: string) => invoke<string | null>("pick_install_dir", { currentDir });

export const startInstall = (args: { installDir: string; createDesktopShortcut: boolean; autostart: boolean }) =>
  invoke("start_install", args);

export const startUninstall = (args: { installDir: string; deleteData: boolean }) => invoke("start_uninstall", args);

export const launchApp = (installDir: string) => invoke("launch_app", { installDir });
