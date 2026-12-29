import * as React from "react";
import { motion } from "motion/react";
import {
  BookBookmark,
  CaretRight,
  ChartBar,
  ClockCounterClockwise,
  GearSix,
  PaintBrushBroad,
  type Icon,
} from "@phosphor-icons/react";
import { Toaster, toast } from "sonner";
import { AboutView } from "@/components/AboutView";
import { BrandMark } from "@/components/BrandMark";
import { DashboardView } from "@/components/DashboardView";
import { DictionaryView } from "@/components/DictionaryView";
import { HistoryView } from "@/components/HistoryView";
import { ProviderIcon } from "@/components/ProviderIcon";
import { SettingsView } from "@/components/settings/SettingsView";
import { StylesView } from "@/components/StylesView";
import { TitleBar } from "@/components/TitleBar";
import { MacPermissionsBanner } from "@/components/MacPermissionsBanner";

// Only lazy-load rarely shown flows; keep the 5 main nav tabs synchronous so switching tabs is instant.
const OnboardingView = React.lazy(() =>
  import("@/components/OnboardingView").then((m) => ({ default: m.OnboardingView }))
);
const WhatsNewDialog = React.lazy(() =>
  import("@/components/WhatsNewDialog").then((m) => ({ default: m.WhatsNewDialog }))
);
import { SimpleTooltip, TooltipProvider } from "@/components/ui/tooltip";
import {
  getBindingKeys,
  hasExtraModifiers,
  isHotkeyChordSatisfied,
  isModifierOnlyChord,
  keyBelongsToHotkey,
} from "@/lib/hotkeys";
import { keymap, setCurrentPlatform } from "@/lib/platform";
import { ALL_PROVIDER_LABELS } from "@/lib/providers";
import {
  ackWhatsNew,
  addDictionaryWord,
  checkForUpdates,
  clearHistory,
  deleteHistoryItem,
  getBootstrapState,
  getReleaseNotes,
  getUpdateStatus,
  installUpdateNow,
  importBackup,
  isTauriRuntime,
  listenEvent,
  removeDictionaryWord,
  repolishHistoryItem,
  retryHistoryItem,
  revealMainWindow,
  saveConfig,
  triggerWebviewHotkey,
} from "@/lib/tauri";
import { withConfig } from "@/lib/bootstrapState";
import type {
  AppConfig,
  BootstrapState,
  DailyStat,
  HistoryItem,
  PolishStyle,
  Release,
  ThemeMode,
  UpdateStatus,
} from "@/lib/types";
import { hasUpdateBadge, notesSince } from "@/lib/updateStatus";
import { cn } from "@/lib/utils";
import { hotwordLimit, overflowCount, OVERFLOW_SEEN_KEY, showOverflowDot } from "@/lib/dictionaryBudget";

type NavTab = "dashboard" | "styles" | "dictionary" | "history" | "settings" | "about";
const NAV_TABS: NavTab[] = ["dashboard", "styles", "dictionary", "history", "settings", "about"];

function applyThemeClass(theme: ThemeMode) {
  const root = document.documentElement;
  if (theme === "dark") {
    root.classList.add("dark");
  } else if (theme === "light") {
    root.classList.remove("dark");
  } else {
    const prefersDark = window.matchMedia(
      "(prefers-color-scheme: dark)"
    ).matches;
    root.classList.toggle("dark", prefersDark);
  }
}

/** Logo, name, and version in the rail header; an accent dot appears when an update is available. */
function BrandContent({
  version,
  hasUpdate,
  interactive,
}: {
  version?: string;
  hasUpdate?: boolean;
  interactive?: boolean;
}) {
  return (
    <span className="relative z-10 flex w-full min-w-0 items-center gap-2.5">
      <BrandMark size={26} />
      <span className="flex min-w-0 items-center gap-1.5">
        <span className="text-sm font-semibold leading-none tracking-[-0.02em] text-ink">NeatSay</span>
        {version ? (
          <span className="flex items-center gap-1 font-mono text-[10.5px] leading-none tabular-nums text-ink-3 transition-colors group-hover:text-ink-2 group-aria-[current=page]:text-ink-2">
            v{version}
            {hasUpdate ? (
              <span className="ns-update-dot" aria-hidden>
                <i className="ns-ring bg-acc" />
                <i className="ns-ring bg-acc" />
                <i className="ns-core bg-acc" />
              </span>
            ) : null}
          </span>
        ) : null}
      </span>
      {interactive ? (
        <CaretRight
          size={12}
          aria-hidden="true"
          className="ml-auto shrink-0 text-ink-4 transition-colors group-hover:text-ink-2 group-aria-[current=page]:text-ink-2"
        />
      ) : null}
    </span>
  );
}

export function App() {
  const [tab, setTab] = React.useState<NavTab>("dashboard");
  const [mountedTabs, setMountedTabs] = React.useState<Set<NavTab>>(() => new Set(["dashboard"]));
  const selectTab = React.useCallback((next: NavTab) => {
    setMountedTabs((prev) => (prev.has(next) ? prev : new Set(prev).add(next)));
    setTab(next);
  }, []);
  /** Onboarding reopened from Settings (starts at its first step). */
  const [replayingOnboarding, setReplayingOnboarding] = React.useState(false);
  const [updateStatus, setUpdateStatus] = React.useState<UpdateStatus | null>(null);
  const [releases, setReleases] = React.useState<Release[]>([]);
  const [whatsNewOpen, setWhatsNewOpen] = React.useState(false);

  React.useEffect(() => {
    let unlisten: (() => void) | undefined;
    getUpdateStatus().then(setUpdateStatus);
    getReleaseNotes().then(setReleases);
    listenEvent<UpdateStatus>("update-status", (s) => {
      setUpdateStatus(s);
      getReleaseNotes().then(setReleases);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, []);

  // After an update the window is usually hidden; show "what’s new" once it is seen.
  const whatsNewFrom = updateStatus?.whats_new_from ?? null;
  React.useEffect(() => {
    if (!whatsNewFrom) return;
    const maybeOpen = () => {
      if (document.visibilityState === "visible" && document.hasFocus()) setWhatsNewOpen(true);
    };
    maybeOpen();
    window.addEventListener("focus", maybeOpen);
    document.addEventListener("visibilitychange", maybeOpen);
    return () => {
      window.removeEventListener("focus", maybeOpen);
      document.removeEventListener("visibilitychange", maybeOpen);
    };
  }, [whatsNewFrom]);

  const closeWhatsNew = () => {
    setWhatsNewOpen(false);
    setUpdateStatus((prev) => (prev ? { ...prev, whats_new_from: null } : prev));
    void ackWhatsNew();
  };
  const [state, setState] = React.useState<BootstrapState | null>(null);
  const [isRecording, setIsRecording] = React.useState(false);
  const isRecordingRef = React.useRef(isRecording);
  isRecordingRef.current = isRecording;
  const mainRef = React.useRef<HTMLElement>(null);

  React.useEffect(() => {
    let disposed = false;
    let retryTimer: number | undefined;
    // A failed call would otherwise leave the loading screen up for good.
    const loadBootstrap = () => {
      getBootstrapState().then(
        (boot) => {
          if (disposed) return;
          setCurrentPlatform(boot.platform);
          setState(boot);
          applyThemeClass(boot.config.theme);
        },
        (err) => {
          if (disposed) return;
          console.error("get_bootstrap_state failed, retrying", err);
          retryTimer = window.setTimeout(loadBootstrap, 500);
        },
      );
    };
    loadBootstrap();

    let unlistenHistory: (() => void) | undefined;
    let unlistenStats: (() => void) | undefined;
    let unlistenToast: (() => void) | undefined;
    let unlistenRecording: (() => void) | undefined;
    let unlistenConfig: (() => void) | undefined;
    let unlistenNavigate: (() => void) | undefined;

    listenEvent<HistoryItem[]>("history-updated", (items) => {
      setState((prev) => (prev ? { ...prev, history: items } : prev));
    }).then((fn) => {
      unlistenHistory = fn;
    });

    listenEvent<Record<string, DailyStat>>("stats-updated", (stats) => {
      setState((prev) => (prev ? { ...prev, daily_stats: stats } : prev));
    }).then((fn) => {
      unlistenStats = fn;
    });

    listenEvent<string>("toast-warning", (msg) => {
      toast.warning(msg);
    }).then((fn) => {
      unlistenToast = fn;
    });

    listenEvent<boolean>("recording-state", (active) => {
      setIsRecording(active);
    }).then((fn) => {
      unlistenRecording = fn;
    });

    listenEvent<AppConfig>("config-updated", (config) => {
      setState((prev) => withConfig(prev, config));
    }).then((fn) => {
      unlistenConfig = fn;
    });

    // The tray's "管理风格…" opens a tab.
    listenEvent<string>("navigate", (target) => {
      if ((NAV_TABS as string[]).includes(target)) selectTab(target as NavTab);
    }).then((fn) => {
      unlistenNavigate = fn;
    });

    return () => {
      disposed = true;
      window.clearTimeout(retryTimer);
      unlistenConfig?.();
      unlistenNavigate?.();
      unlistenHistory?.();
      unlistenStats?.();
      unlistenToast?.();
      unlistenRecording?.();
    };
  }, []);

  const revealedRef = React.useRef(false);
  React.useEffect(() => {
    if (!state || revealedRef.current) return;
    // Hidden WebView2 windows can throttle or suspend requestAnimationFrame, so
    // reveal on the next macrotask once React has committed the initial tree.
    const timer = window.setTimeout(() => {
      if (revealedRef.current) return;
      revealedRef.current = true;
      void revealMainWindow();
    }, 0);
    return () => window.clearTimeout(timer);
  }, [state]);

  // Pre-mount the other main tabs one by one during idle time after first paint
  // so even the very first click on a tab switches instantly without frame drops.
  React.useEffect(() => {
    if (!state || !state.config.onboarding_completed) return;
    const queue: NavTab[] = ["styles", "dictionary", "history", "settings"];
    const timers: number[] = [];
    queue.forEach((t, idx) => {
      const id = window.setTimeout(() => {
        React.startTransition(() => {
          setMountedTabs((prev) => (prev.has(t) ? prev : new Set(prev).add(t)));
        });
      }, 250 + idx * 140);
      timers.push(id);
    });
    return () => {
      timers.forEach((id) => window.clearTimeout(id));
    };
  }, [Boolean(state), state?.config.onboarding_completed]);

  React.useLayoutEffect(() => {
    if (mainRef.current) mainRef.current.scrollTop = 0;
  }, [tab]);

  React.useEffect(() => {
    if (!state) return;
    applyThemeClass(state.config.theme);
    if (state.config.theme !== "system") return;

    const mql = window.matchMedia("(prefers-color-scheme: dark)");
    const listener = () => applyThemeClass("system");
    mql.addEventListener("change", listener);
    return () => mql.removeEventListener("change", listener);
  }, [state?.config.theme]);

  // Hotkey inside the NeatSay window. With a NeatSay window in front the global
  // WH_KEYBOARD_LL hook acts on the key but lets it through, so this listener
  // sees it too; the backend keeps one of the two (claim_trigger), so the press
  // works even if security software hides our own window's keys from the hook.
  // HotkeyPicker runs in capture phase and calls stopPropagation().
  // Not gated on active_provider_ready: the backend answers an unready press
  // with a "configure your API key" toast, same as from another app.
  React.useEffect(() => {
    if (!isTauriRuntime() || !state) return;
    const bindingKeys = getBindingKeys(state.config.hotkey);
    if (bindingKeys.length === 0) return;
    const triggerMode = state.config.trigger_mode;
    const AUTO_HOLD_THRESHOLD_MS = 350;
    const PURE_MODIFIER_HOLD_GRACE_MS = 160;
    const pureModifier = isModifierOnlyChord(bindingKeys);
    const held = new Set<number>();
    let chordActive = false;
    let chordDownAt = 0;
    let autoStopOnUp = false;
    let pendingModifierChord = false;
    let pendingDownAt = 0;
    let graceTimer: number | null = null;
    const clearGraceTimer = () => {
      if (graceTimer !== null) {
        window.clearTimeout(graceTimer);
        graceTimer = null;
      }
    };
    const cancelPending = () => {
      pendingModifierChord = false;
      clearGraceTimer();
    };
    // Flip key tapped alone while recording flips dictation and agent. The global
    // hook does this in other apps; it can't see keys while this window is in front.
    // WebView2 often reports modifiers without a side (code "", location 0: the IME
    // re-sends it), so matching modifier key arms here and the backend checks the
    // physical key state via `is_vk_down`.
    const flipVk = state.config.flip_hotkey?.vk_code ?? 0xa1;
    const flipKeyIsHotkey = flipVk === 0 || keyBelongsToHotkey(bindingKeys, flipVk);
    const matchesFlipKey = (e: KeyboardEvent) => {
      if (flipKeyIsHotkey) return false;
      if (flipVk === 0xa1) return e.key === "Shift" && e.code !== "ShiftLeft" && e.location !== 1;
      if (flipVk === 0xa0) return e.key === "Shift" && e.code !== "ShiftRight" && e.location !== 2;
      if (flipVk === 0xa3) return e.key === "Control" && e.code !== "ControlLeft" && e.location !== 1;
      if (flipVk === 0xa2) return e.key === "Control" && e.code !== "ControlRight" && e.location !== 2;
      if (flipVk === 0xa5) return e.key === "Alt" && e.code !== "AltLeft" && e.location !== 1;
      if (flipVk === 0xa4) return e.key === "Alt" && e.code !== "AltRight" && e.location !== 2;
      return keymap().codeToVkAndLabel(e.code, e.key, e.keyCode, e.location)?.vk === flipVk;
    };
    let flipArmed = false;

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if (isRecordingRef.current && matchesFlipKey(e)) {
        if (!e.repeat) {
          cancelPending();
          flipArmed = true;
          void triggerWebviewHotkey("flip-arm");
        }
        if (flipArmed) e.preventDefault();
        return;
      }
      if (!e.repeat) flipArmed = false;
      if (e.key === "Escape") {
        cancelPending();
        if (isRecordingRef.current) {
          e.preventDefault();
          void triggerWebviewHotkey("cancel");
        }
        return;
      }
      if (e.repeat) return;
      const entry = keymap().codeToVkAndLabel(e.code, e.key, e.keyCode, e.location);
      if (!entry) {
        cancelPending();
        return;
      }
      // Prune stale modifier bits if a key-up was missed (e.g. screenshot tool ate Ctrl up).
      if (!e.ctrlKey) {
        held.delete(0x11);
        held.delete(0xa2);
        held.delete(0xa3);
      }
      if (!e.altKey) {
        held.delete(0x12);
        held.delete(0xa4);
        held.delete(0xa5);
      }
      if (!e.shiftKey) {
        held.delete(0x10);
        held.delete(0xa0);
        held.delete(0xa1);
      }
      if (!e.metaKey) {
        held.delete(0x5b);
        held.delete(0x5c);
      }
      if (!keyBelongsToHotkey(bindingKeys, entry.vk)) {
        cancelPending();
        if (
          (entry.vk === 0x09 || entry.vk === 0x73) &&
          pureModifier &&
          chordActive &&
          bindingKeys.some((k) => k === 0x12 || k === 0xa4 || k === 0xa5)
        ) {
          chordActive = false;
          autoStopOnUp = false;
          void triggerWebviewHotkey("cancel");
        }
      }
      held.add(entry.vk);
      if (
        keyBelongsToHotkey(bindingKeys, entry.vk) &&
        isHotkeyChordSatisfied(bindingKeys, held) &&
        !chordActive
      ) {
        if (hasExtraModifiers(bindingKeys, held, e)) {
          cancelPending();
          return;
        }
        if (pureModifier) {
          if (!pendingModifierChord) {
            pendingModifierChord = true;
            pendingDownAt = performance.now();
            if (triggerMode === "hold" || triggerMode === "auto") {
              clearGraceTimer();
              graceTimer = window.setTimeout(() => {
                graceTimer = null;
                if (
                  !pendingModifierChord ||
                  !isHotkeyChordSatisfied(bindingKeys, held) ||
                  hasExtraModifiers(bindingKeys, held)
                ) {
                  pendingModifierChord = false;
                  return;
                }
                pendingModifierChord = false;
                chordActive = true;
                if (triggerMode === "auto") {
                  chordDownAt = pendingDownAt;
                  autoStopOnUp = !isRecordingRef.current;
                  void triggerWebviewHotkey("toggle");
                } else {
                  void triggerWebviewHotkey("start");
                }
              }, PURE_MODIFIER_HOLD_GRACE_MS);
            }
          }
          return;
        }
        chordActive = true;
        e.preventDefault();
        if (triggerMode === "auto") {
          chordDownAt = performance.now();
          autoStopOnUp = !isRecordingRef.current;
          void triggerWebviewHotkey("toggle");
        } else {
          void triggerWebviewHotkey(triggerMode === "toggle" ? "toggle" : "start");
        }
      }
    };

    const onKeyUp = (e: KeyboardEvent) => {
      if (flipArmed && matchesFlipKey(e)) {
        flipArmed = false;
        e.preventDefault();
        if (isRecordingRef.current) void triggerWebviewHotkey("flip");
        return;
      }
      const entry = keymap().codeToVkAndLabel(e.code, e.key, e.keyCode, e.location);
      if (entry) held.delete(entry.vk);
      if (pendingModifierChord && !isHotkeyChordSatisfied(bindingKeys, held)) {
        cancelPending();
        if (triggerMode === "toggle" || triggerMode === "auto") {
          e.preventDefault();
          void triggerWebviewHotkey("toggle");
        }
      }
      if (chordActive && !isHotkeyChordSatisfied(bindingKeys, held)) {
        chordActive = false;
        if (triggerMode === "hold") {
          void triggerWebviewHotkey("stop");
        } else if (triggerMode === "auto") {
          const shouldStop =
            autoStopOnUp && performance.now() - chordDownAt >= AUTO_HOLD_THRESHOLD_MS;
          autoStopOnUp = false;
          if (shouldStop) {
            void triggerWebviewHotkey("stop");
          }
        }
      }
    };

    // Only forget local state: focus can move to the overlay mid-press, and a
    // release outside this window is caught by the global hook.
    const onBlur = () => {
      flipArmed = false;
      cancelPending();
      held.clear();
      chordActive = false;
      autoStopOnUp = false;
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      clearGraceTimer();
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [
    Boolean(state),
    state?.config.hotkey,
    state?.config.flip_hotkey?.vk_code,
    state?.config.trigger_mode,
  ]);

  const handleSaveConfig = async (
    next: AppConfig
  ): Promise<{ ok: boolean; ready: boolean }> => {
    const prevTheme = state?.config.theme;
    applyThemeClass(next.theme);
    try {
      const updated = await saveConfig(next);
      setState(updated);
      applyThemeClass(updated.config.theme);
      return { ok: true, ready: updated.active_provider_ready };
    } catch (err) {
      if (prevTheme) applyThemeClass(prevTheme);
      toast.error(err instanceof Error ? err.message : String(err));
      return { ok: false, ready: false };
    }
  };

  const handleFinishOnboarding = async () => {
    if (!state) return;
    await handleSaveConfig({ ...state.config, onboarding_completed: true });
    setReplayingOnboarding(false);
    setTab("about");
  };

  // Replaying clears the flag again, so the real agent stays off while the guide shows.
  const handleReplayOnboarding = async () => {
    if (!state) return;
    setReplayingOnboarding(true);
    await handleSaveConfig({ ...state.config, onboarding_completed: false });
  };

  const handleAddWords = async (words: string[]) => {
    const updated = await addDictionaryWord(words);
    setState((prev) => (prev ? { ...prev, dictionary: updated } : prev));
  };

  const handleRemoveWord = async (word: string) => {
    const updated = await removeDictionaryWord(word);
    setState((prev) => (prev ? { ...prev, dictionary: updated } : prev));
  };

  const handleDeleteHistory = async (id: string) => {
    const updated = await deleteHistoryItem(id);
    setState((prev) => (prev ? { ...prev, history: updated } : prev));
  };

  const handleClearHistory = async () => {
    await clearHistory();
    setState((prev) => (prev ? { ...prev, history: [] } : prev));
  };

  const handleRepolish = async (id: string, style: PolishStyle) => {
    const item = await repolishHistoryItem(id, style);
    setState((prev) =>
      prev
        ? {
            ...prev,
            history: prev.history.map((h) => (h.id === item.id ? item : h)),
          }
        : prev
    );
  };

  const handleRetryItem = async (id: string) => {
    const item = await retryHistoryItem(id);
    setState((prev) =>
      prev
        ? {
            ...prev,
            history: prev.history.map((h) => (h.id === item.id ? item : h)),
          }
        : prev
    );
    return item.polished_text;
  };

  const navItems: { id: NavTab; label: string; icon: Icon }[] = [
    { id: "dashboard", label: "统计", icon: ChartBar },
    { id: "styles", label: "风格", icon: PaintBrushBroad },
    { id: "dictionary", label: "词典", icon: BookBookmark },
    { id: "history", label: "记录", icon: ClockCounterClockwise },
    { id: "settings", label: "设置", icon: GearSix },
  ];

  const statusPrimaryProvider = state
    ? state.config.split_providers
      ? state.config.asr_provider ?? state.config.active_provider
      : state.config.active_provider
    : "openai";
  // Dictionary past the speech provider's hotword limit: a dot on 词典 until it is viewed.
  const hotwordCap = hotwordLimit(statusPrimaryProvider);
  const dictOverflow = overflowCount(state?.dictionary.length ?? 0, hotwordCap);
  const [overflowSeen, setOverflowSeen] = React.useState(() => Number(localStorage.getItem(OVERFLOW_SEEN_KEY)) || 0);
  React.useEffect(() => {
    if (tab !== "dictionary" || dictOverflow === overflowSeen) return;
    localStorage.setItem(OVERFLOW_SEEN_KEY, String(dictOverflow));
    setOverflowSeen(dictOverflow);
  }, [tab, dictOverflow, overflowSeen]);
  const dictionaryDot = tab !== "dictionary" && showOverflowDot(dictOverflow, overflowSeen);

  const llmForStatus = state?.config.split_providers
    ? state.config.llm_provider ?? state.config.active_provider
    : statusPrimaryProvider;
  const statusLlmProvider =
    llmForStatus !== statusPrimaryProvider && !state?.config.skip_polish
      ? llmForStatus
      : null;
  const providerStatusText = statusLlmProvider
    ? `${ALL_PROVIDER_LABELS[statusPrimaryProvider]} → ${ALL_PROVIDER_LABELS[statusLlmProvider]}`
    : ALL_PROVIDER_LABELS[statusPrimaryProvider];

  const renderProviderStatus = (className?: string) => (
    <span className={cn("inline-flex min-w-0 items-center gap-1 font-mono text-[10.5px]", className)}>
      <ProviderIcon provider={statusPrimaryProvider} size={12} framed={false} className="shrink-0" />
      <span className="truncate">{ALL_PROVIDER_LABELS[statusPrimaryProvider]}</span>
      {statusLlmProvider ? (
        <>
          <span className="shrink-0 text-ink-3">→</span>
          <ProviderIcon provider={statusLlmProvider} size={12} framed={false} className="shrink-0" />
          <span className="truncate">{ALL_PROVIDER_LABELS[statusLlmProvider]}</span>
        </>
      ) : null}
    </span>
  );

  const toaster = (
    <Toaster
      position="bottom-right"
      toastOptions={{
        className:
          "!bg-mod-2 !text-ink !border-0 !shadow-[0_0_0_1px_var(--line-2),0_16px_40px_-16px_rgba(0,0,0,.5)] !rounded-lg !text-xs !font-sans",
      }}
    />
  );

  // First run: a standalone landing instead of the main layout.
  if (state && !state.config.onboarding_completed) {
    return (
      <TooltipProvider>
        <div className="relative flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
          <React.Suspense fallback={null}>
            <OnboardingView
              config={state.config}
              isReady={state.active_provider_ready}
              onSaveConfig={async (next) => {
                await handleSaveConfig(next);
              }}
              onFinish={handleFinishOnboarding}
              replay={replayingOnboarding}
            />
          </React.Suspense>
          {toaster}
        </div>
      </TooltipProvider>
    );
  }

  return (
    <TooltipProvider>
      <div className="flex h-screen w-screen overflow-hidden bg-background text-foreground">
        {/* Rail */}
        <aside
          className={cn(
            "flex w-[200px] shrink-0 flex-col border-r border-line bg-bg px-2.5 pb-2.5 select-none",
            state?.platform === "macos" ? "pt-0" : "pt-2.5"
          )}
        >
          {state?.platform === "macos" && (
            <div data-tauri-drag-region className="h-9 w-full shrink-0" />
          )}
          <div data-tauri-drag-region className="flex items-center pb-3">
            {updateStatus ? (
              <SimpleTooltip
                content={hasUpdateBadge(updateStatus) ? "关于 NeatSay · 有新版本" : "关于 NeatSay"}
                side="right"
              >
                <button
                  type="button"
                  onClick={() => selectTab("about")}
                  aria-label={hasUpdateBadge(updateStatus) ? "关于（有新版本）" : "关于"}
                  aria-current={tab === "about" ? "page" : undefined}
                  className="group relative flex h-[38px] w-full cursor-default items-center rounded-lg pl-2 pr-2"
                >
                  {tab === "about" ? (
                    <motion.span
                      layoutId="nav-active"
                      transition={{ type: "spring", stiffness: 520, damping: 40 }}
                      className="absolute inset-0 rounded-lg border border-line/90 bg-mod shadow-[0_1px_2px_rgba(0,0,0,0.05),inset_0_1px_0_rgba(255,255,255,0.5)] dark:shadow-[0_1px_2px_rgba(0,0,0,0.35),inset_0_1px_0_rgba(255,255,255,0.04)]"
                    />
                  ) : (
                    <span className="absolute inset-0 rounded-lg border border-transparent transition-colors group-hover:border-line/70 group-hover:bg-mod/70" />
                  )}
                  <BrandContent
                    version={updateStatus.current_version}
                    hasUpdate={hasUpdateBadge(updateStatus)}
                    interactive
                  />
                </button>
              </SimpleTooltip>
            ) : (
              <div className="flex h-[38px] items-center pl-2 pr-2.5">
                <BrandContent />
              </div>
            )}
          </div>

          <nav className="space-y-0.5">
            {navItems.map((item) => {
              const active = tab === item.id;
              const NavIcon = item.icon;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => selectTab(item.id)}
                  aria-current={active ? "page" : undefined}
                  className={cn(
                    "group relative flex h-[38px] w-full cursor-default items-center gap-2.5 rounded-lg pl-[9px] pr-2.5 text-[13px] transition-colors",
                    active ? "font-medium text-ink" : "text-ink-2 hover:text-ink"
                  )}
                >
                  {active ? (
                    <motion.span
                      layoutId="nav-active"
                      transition={{ type: "spring", stiffness: 520, damping: 40 }}
                      className="absolute inset-0 rounded-lg border border-line/90 bg-mod shadow-[0_1px_2px_rgba(0,0,0,0.05),inset_0_1px_0_rgba(255,255,255,0.5)] dark:shadow-[0_1px_2px_rgba(0,0,0,0.35),inset_0_1px_0_rgba(255,255,255,0.04)]"
                    />
                  ) : null}
                  <span className="relative z-10 flex items-center gap-2.5">
                    <NavIcon
                      size={16}
                      weight={active ? "fill" : "bold"}
                      className={cn(active ? "text-acc" : "text-ink-3 transition-colors group-hover:text-ink")}
                    />
                    {item.label}
                  </span>
                  {item.id === "dictionary" && dictionaryDot ? (
                    <span className="relative z-10 ml-auto h-1.5 w-1.5 rounded-full bg-err" />
                  ) : null}
                </button>
              );
            })}
          </nav>

          {/* Status module */}
          {state ? (
            <div className="mt-auto rounded-xl border border-line/90 bg-mod p-3 shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.45)] dark:shadow-[0_1px_3px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.03)]">
              {isRecording || !state.active_provider_ready ? (
                <div className="flex items-center justify-between gap-2 text-[11px] leading-4">
                  <span
                    className={cn(
                      "inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap font-medium",
                      isRecording ? "text-acc" : "text-ink-2"
                    )}
                  >
                    <i
                      className={cn(
                        "block h-2 w-2 shrink-0 rounded-full",
                        isRecording ? "bg-acc" : "bg-err"
                      )}
                      style={isRecording ? { animation: "ns-breathe 1.2s ease-in-out infinite" } : undefined}
                    />
                    {isRecording ? "聆听中" : "未连接"}
                  </span>
                  <SimpleTooltip content={providerStatusText}>
                    {renderProviderStatus("text-right text-ink-3")}
                  </SimpleTooltip>
                </div>
              ) : (
                <SimpleTooltip content={providerStatusText}>
                  <div className="flex min-w-0 items-center text-[11px] leading-4 text-ink-2">
                    {renderProviderStatus("w-full")}
                  </div>
                </SimpleTooltip>
              )}
              {state.active_provider_ready ? (
                <div className="mt-2.5 flex flex-wrap items-center gap-x-2 gap-y-1.5 text-xs text-ink-2">
                  <span className="keycap max-w-full">
                    <span className="truncate">{state.config.hotkey.label}</span>
                  </span>
                  <span className="shrink-0 whitespace-nowrap">
                    {isRecording
                      ? state.config.trigger_mode === "toggle"
                        ? "再按结束"
                        : state.config.trigger_mode === "auto"
                          ? "松开或再按结束"
                          : "松开结束"
                      : state.config.trigger_mode === "toggle"
                        ? "按一下说话"
                        : state.config.trigger_mode === "auto"
                          ? "短按或长按说话"
                          : "按住说话"}
                  </span>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => setTab("settings")}
                  className="mt-2.5 h-7 w-full cursor-default rounded-md bg-acc text-xs font-medium text-on-acc transition-colors hover:bg-acc/90"
                >
                  连接服务
                </button>
              )}
            </div>
          ) : null}
        </aside>

        {/* Main Content Canvas */}
        <div className="flex min-w-0 flex-1 flex-col">
          <TitleBar />
          {state?.platform === "macos" && <MacPermissionsBanner />}
          <main
            ref={mainRef}
            className="flex-1 overflow-y-auto overflow-x-clip px-5 pb-5 [scrollbar-gutter:stable]"
          >
            {state ? (
              <>
                {mountedTabs.has("dashboard") ? (
                  <div className={tab === "dashboard" ? "ns-tab-active" : "hidden"} aria-hidden={tab !== "dashboard"}>
                    <DashboardView
                      dailyStats={state.daily_stats}
                      typingCpm={state.config.typing_cpm ?? null}
                      onUpdateTypingCpm={(cpm) => {
                        void handleSaveConfig({ ...state.config, typing_cpm: cpm });
                      }}
                      onOpenHistory={() => selectTab("history")}
                    />
                  </div>
                ) : null}
                {mountedTabs.has("styles") ? (
                  <div className={tab === "styles" ? "ns-tab-active" : "hidden"} aria-hidden={tab !== "styles"}>
                    <StylesView
                      config={state.config}
                      defaultPrompts={state.default_prompts}
                      onSaveConfig={async (next) => {
                        await handleSaveConfig(next);
                      }}
                      onOpenSettings={() => selectTab("settings")}
                    />
                  </div>
                ) : null}
                {mountedTabs.has("dictionary") ? (
                  <div className={tab === "dictionary" ? "ns-tab-active" : "hidden"} aria-hidden={tab !== "dictionary"}>
                    <DictionaryView
                      words={state.dictionary}
                      hotwordLimit={hotwordCap}
                      onAddWords={handleAddWords}
                      onRemoveWord={handleRemoveWord}
                    />
                  </div>
                ) : null}
                {mountedTabs.has("history") ? (
                  <div className={tab === "history" ? "ns-tab-active" : "hidden"} aria-hidden={tab !== "history"}>
                    <HistoryView
                      active={tab === "history"}
                      config={state.config}
                      history={state.history}
                      onDeleteItem={handleDeleteHistory}
                      onRepolishItem={handleRepolish}
                      onRetryItem={handleRetryItem}
                    />
                  </div>
                ) : null}
                {mountedTabs.has("settings") ? (
                  <div className={tab === "settings" ? "ns-tab-active" : "hidden"} aria-hidden={tab !== "settings"}>
                    <SettingsView
                      config={state.config}
                      isReady={state.active_provider_ready}
                      microphones={state.microphones}
                      historyCount={state.history.length}
                      onSaveConfig={handleSaveConfig}
                      onClearHistory={handleClearHistory}
                      onReplayOnboarding={() => void handleReplayOnboarding()}
                      version={updateStatus?.current_version}
                      hasUpdate={hasUpdateBadge(updateStatus)}
                      onOpenAbout={() => selectTab("about")}
                      onImportBackup={async (json, includeHistory) => {
                        const next = await importBackup(json, includeHistory);
                        setState(next);
                        applyThemeClass(next.config.theme);
                      }}
                    />
                  </div>
                ) : null}
                {mountedTabs.has("about") && updateStatus ? (
                  <div className={tab === "about" ? "ns-tab-active" : "hidden"} aria-hidden={tab !== "about"}>
                    <AboutView
                      active={tab === "about"}
                      config={state.config}
                      status={updateStatus}
                      releases={releases}
                      onSaveConfig={async (next) => {
                        await handleSaveConfig(next);
                      }}
                      onCheck={async () => {
                        setUpdateStatus(await checkForUpdates());
                      }}
                      onInstall={async () => {
                        try {
                          await installUpdateNow();
                        } catch (err) {
                          toast.error(err instanceof Error ? err.message : String(err));
                        }
                      }}
                    />
                  </div>
                ) : null}
              </>
            ) : (
              <div className="flex h-full items-center justify-center text-xs text-ink-3">
                正在唤醒 NeatSay<span className="ellip"><i /><i /><i /></span>
              </div>
            )}
          </main>
        </div>

        {updateStatus && whatsNewOpen ? (
          <React.Suspense fallback={null}>
            <WhatsNewDialog
              open={whatsNewOpen}
              version={updateStatus.current_version}
              releases={
                whatsNewFrom ? notesSince(releases, whatsNewFrom, updateStatus.current_version) : []
              }
              onClose={closeWhatsNew}
            />
          </React.Suspense>
        ) : null}

        {toaster}
      </div>
    </TooltipProvider>
  );
}

export default App;
