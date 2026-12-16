/**
 * The real backend: every call goes to a Rust `#[tauri::command]` or event.
 * Besides window.ts, the only module that imports `@tauri-apps`.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentInfo,
  AgentView,
  AppConfig,
  AppIdentity,
  BootstrapState,
  ConnectionCheckResult,
  HistoryItem,
  OverlayPayload,
  PermissionsStatus,
  PolishStyle,
  ProviderId,
  Release,
  UpdateStatus,
  OverlayRegion,
} from "../types.ts";

export async function getBootstrapState(): Promise<BootstrapState> {
  return invoke<BootstrapState>("get_bootstrap_state");
}

export async function saveConfig(config: AppConfig): Promise<BootstrapState> {
  return invoke<BootstrapState>("save_config", { config });
}

export async function exportBackup(includeHistory: boolean): Promise<string> {
  return invoke<string>("export_backup", { includeHistory });
}

export async function importBackup(
  json: string,
  includeHistory: boolean
): Promise<BootstrapState> {
  return invoke<BootstrapState>("import_backup", { json, includeHistory });
}

/** Doubao's default advanced parameters, as pretty JSON. */
export async function doubaoDefaultParams(): Promise<string> {
  return invoke<string>("doubao_default_params");
}

export async function testProviderConnection(
  config: AppConfig,
  provider?: ProviderId
): Promise<ConnectionCheckResult> {
  return invoke<ConnectionCheckResult>("test_provider_connection", {
    config,
    provider: provider ?? null,
  });
}

export async function fetchProviderModels(
  config: AppConfig,
  provider: ProviderId,
  role: "asr" | "llm" | "all"
): Promise<string[]> {
  return invoke<string[]>("fetch_provider_models", {
    config,
    provider,
    role,
  });
}

export async function addDictionaryWord(words: string[]): Promise<string[]> {
  return invoke<string[]>("add_dictionary_word", { words });
}

export async function removeDictionaryWord(word: string): Promise<string[]> {
  return invoke<string[]>("remove_dictionary_word", { word });
}

export async function deleteHistoryItem(id: string): Promise<HistoryItem[]> {
  return invoke<HistoryItem[]>("delete_history_item", { id });
}

export async function clearHistory(): Promise<void> {
  return invoke("clear_history");
}

export async function repolishHistoryItem(
  id: string,
  style: PolishStyle
): Promise<HistoryItem> {
  return invoke<HistoryItem>("repolish_history_item", { id, style });
}

export async function retryHistoryItem(id: string): Promise<HistoryItem> {
  return invoke<HistoryItem>("retry_history_item", { id });
}

export async function listMicrophones(): Promise<string[]> {
  return invoke<string[]>("list_microphones");
}

export async function setHotkeyCaptureMode(capturing: boolean): Promise<void> {
  return invoke("set_hotkey_capture_mode", { capturing });
}

export async function triggerWebviewHotkey(
  action: "toggle" | "start" | "stop" | "cancel" | "flip-arm" | "flip"
): Promise<void> {
  return invoke("trigger_webview_hotkey", { action });
}

export async function copyText(text: string): Promise<void> {
  return invoke("copy_text", { text });
}

export async function getPermissionsStatus(): Promise<PermissionsStatus> {
  return invoke<PermissionsStatus>("get_permissions_status");
}

export async function requestPermission(
  kind: "accessibility" | "microphone" | "screen_recording"
): Promise<void> {
  return invoke("request_permission", { kind });
}

export async function dismissOverlay(): Promise<void> {
  return invoke("dismiss_overlay");
}

export async function getOverlayState(): Promise<OverlayPayload> {
  return invoke<OverlayPayload>("get_overlay_state");
}

export async function ackOverlayState(gen: number): Promise<void> {
  if (gen <= 0) return;
  return invoke("ack_overlay_state", { gen });
}

export async function cancelDictation(): Promise<void> {
  return invoke("cancel_dictation");
}

export async function retryLastDictation(): Promise<void> {
  return invoke("retry_last_dictation");
}

/** Change the style of the dictation being recorded. False once it is locked. */
export async function selectDictationStyle(style: PolishStyle, viaWheel = false): Promise<boolean> {
  return invoke<boolean>("select_dictation_style", { style, viaWheel });
}

/** Save the last dictation's style as its app's rule. */
export async function rememberAppStyle(): Promise<AppConfig | null> {
  return invoke<AppConfig>("remember_app_style");
}

/** Pointer over the done capsule's "remember" offer: keep it from hiding. */
export async function setOverlayHover(hovering: boolean): Promise<void> {
  return invoke("set_overlay_hover", { hovering });
}

/** Cached app icons (PNG data URLs) by exe; exes without one are left out. */
export async function getAppIcons(exes: string[]): Promise<Record<string, string>> {
  return invoke<Record<string, string>>("get_app_icons", { exes });
}

/** Apps NeatSay has recently dictated into, newest first. */
export async function listRecentApps(): Promise<AppIdentity[]> {
  return invoke<AppIdentity[]>("list_recent_apps");
}

export async function startManualDictation(): Promise<void> {
  return invoke("start_manual_dictation");
}

export async function stopManualDictation(): Promise<void> {
  return invoke("stop_manual_dictation");
}

export async function listenEvent<T>(
  event: string,
  handler: (payload: T) => void
): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload));
}

export async function getUpdateStatus(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("get_update_status");
}

export async function checkForUpdates(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("check_for_updates");
}

export async function installUpdateNow(): Promise<void> {
  return invoke("install_update_now");
}

export async function getReleaseNotes(): Promise<Release[]> {
  return invoke<Release[]>("get_release_notes");
}

export async function ackWhatsNew(): Promise<void> {
  return invoke("ack_whats_new");
}

/** Opens an external link in the default browser (the webview ignores target="_blank"). */
export async function openUrl(url: string): Promise<void> {
  if (!url) return;
  await invoke("open_url", { url });
}


export async function listAgents(): Promise<AgentInfo[]> {
  return invoke<AgentInfo[]>("list_agents");
}

export async function prepareAgentAdapter(id: string): Promise<AgentInfo[]> {
  return invoke<AgentInfo[]>("prepare_agent_adapter", { id });
}

export async function removeAgentAdapter(id: string): Promise<AgentInfo[]> {
  return invoke<AgentInfo[]>("remove_agent_adapter", { id });
}

export async function clearAgentAdapters(): Promise<AgentInfo[]> {
  return invoke<AgentInfo[]>("clear_agent_adapters");
}

export async function agentAdaptersSize(): Promise<number> {
  return invoke<number>("agent_adapters_size");
}

export async function agentAnswerPermission(requestId: number, optionId: string | null): Promise<void> {
  await invoke("agent_answer_permission", { requestId, optionId });
}

export async function agentCancel(): Promise<void> {
  await invoke("agent_cancel");
}

export async function agentClose(): Promise<void> {
  await invoke("agent_close");
}

/** Where the overlay shows something (CSS px of a `vw` x `vh` page); clicks elsewhere go through. */
export async function setOverlayRegion(region: OverlayRegion | null): Promise<void> {
  await invoke("set_overlay_region", { region });
}

export async function revealFile(url: string): Promise<void> {
  await invoke("reveal_file", { url });
}

/** The onboarding playground beat showing (1–3), or null once it is left. */
/** The playground beat showing (1–5, or null once left), and the chat box's selected text. */
export async function setRehearsal(beat: number | null, source: string | null = null): Promise<void> {
  await invoke("set_rehearsal", { beat, source });
}

/** Draws a frame of the playground's scripted agent in the real panel. */
/** `opens`: the run's first frame; later frames don't reopen a panel the user closed. */
export async function rehearsalShow(view: AgentView, opens: boolean): Promise<void> {
  await invoke("rehearsal_show", { view, opens });
}

export async function rehearsalClose(): Promise<void> {
  await invoke("rehearsal_close");
}
