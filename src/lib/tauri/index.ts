/**
 * Everything the UI asks of the backend. Inside Tauri this is bridge.ts; in a
 * plain browser (UI preview) it is mock.ts. Both must have the same shape —
 * the assignment below fails to type-check if mock.ts falls behind.
 */
import * as bridge from "./bridge.ts";
import * as mock from "./mock.ts";

import { isTauriRuntime } from "./runtime.ts";

export { isTauriRuntime };
export { hideWindow, minimizeWindow, revealMainWindow } from "./window.ts";

const api: typeof bridge = isTauriRuntime() ? bridge : mock;

export const {
  getBootstrapState,
  saveConfig,
  exportBackup,
  importBackup,
  testProviderConnection,
  fetchProviderModels,
  doubaoDefaultParams,
  addDictionaryWord,
  removeDictionaryWord,
  deleteHistoryItem,
  clearHistory,
  repolishHistoryItem,
  retryHistoryItem,
  listMicrophones,
  setHotkeyCaptureMode,
  triggerWebviewHotkey,
  copyText,
  getPermissionsStatus,
  requestPermission,
  dismissOverlay,
  getOverlayState,
  ackOverlayState,
  cancelDictation,
  retryLastDictation,
  selectDictationStyle,
  rememberAppStyle,
  setOverlayHover,
  getAppIcons,
  listRecentApps,
  startManualDictation,
  stopManualDictation,
  listenEvent,
  getUpdateStatus,
  checkForUpdates,
  installUpdateNow,
  getReleaseNotes,
  ackWhatsNew,
  openUrl,
  listAgents,
  prepareAgentAdapter,
  removeAgentAdapter,
  clearAgentAdapters,
  agentAdaptersSize,
  agentAnswerPermission,
  agentCancel,
  agentClose,
  setOverlayRegion,
  revealFile,
  setRehearsal,
  rehearsalShow,
  rehearsalClose,
} = api;

/** Mock icon for the overlay's browser dev loop. */
export { DEV_WECHAT_ICON } from "./mock.ts";
