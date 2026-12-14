import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Check,
  FolderOpen,
  Minus,
  Trash,
  WarningCircle,
  X,
} from "@phosphor-icons/react";
import { BrandMark } from "@/components/BrandMark";
import {
  closeSetupWindow,
  fitSetupWindow,
  getSetupState,
  isTauri,
  launchApp,
  minimizeSetupWindow,
  onSetupDone,
  onSetupProgress,
  pickInstallDir,
  showSetupWindow,
  startInstall,
  startUninstall,
  type SetupDonePayload,
  type SetupStateDto,
  type SetupWindowFit,
  type UnlistenFn,
} from "@/installer/bridge";

type ViewPhase =
  | "ready"
  | "installing"
  | "installed"
  | "uninstall-confirm"
  | "uninstalling"
  | "uninstalled";

const EASE_QUINT = [0.2, 0, 0, 1] as const;
const MIN_PROGRESS_MS = 1150;
const SETTLE_AT_100_MS = 220;
const BASE_WIDTH = 480;
const BASE_HEIGHT_INSTALL = 368;
const BASE_HEIGHT_UNINSTALL = 324;

function compareSemver(a: string, b: string): number {
  const pa = a.split(".").map((n) => parseInt(n, 10) || 0);
  const pb = b.split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < 3; i++) {
    const da = pa[i] ?? 0;
    const db = pb[i] ?? 0;
    if (da > db) return 1;
    if (da < db) return -1;
  }
  return 0;
}

function Toggle({
  checked,
  onChange,
  disabled,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={[
        "relative inline-flex h-[18px] w-8 shrink-0 cursor-default items-center rounded-full border transition-colors duration-150",
        checked
          ? "border-acc bg-acc"
          : "border-line-2 bg-bg hover:border-ink-3",
        disabled ? "opacity-50" : "",
      ].join(" ")}
    >
      <span
        className={[
          "inline-block h-3 w-3 rounded-full transition-transform duration-150",
          checked
            ? "translate-x-[15px] bg-on-acc"
            : "translate-x-[2px] bg-ink-3",
        ].join(" ")}
      />
    </button>
  );
}

export function InstallerApp() {
  const urlMode = React.useMemo(() => {
    const params = new URLSearchParams(window.location.search);
    return params.get("mode") === "uninstall" ? "uninstall" : "install";
  }, []);

  const [setupState, setSetupState] = React.useState<SetupStateDto | null>(null);
  const [phase, setPhase] = React.useState<ViewPhase>(
    urlMode === "uninstall" ? "uninstall-confirm" : "ready"
  );
  const [installDir, setInstallDir] = React.useState("");
  const [createDesktopShortcut, setCreateDesktopShortcut] = React.useState(true);
  const [autostart, setAutostart] = React.useState(true);
  const [deleteUserData, setDeleteUserData] = React.useState(false);
  const [errorMsg, setErrorMsg] = React.useState<string | null>(null);
  const [displayPercent, setDisplayPercent] = React.useState(0);

  const phaseRef = React.useRef<ViewPhase>(phase);
  phaseRef.current = phase;
  const realPercentRef = React.useRef(0);
  const pendingDoneRef = React.useRef<SetupDonePayload | null>(null);
  const rootRef = React.useRef<HTMLDivElement | null>(null);
  const mainRef = React.useRef<HTMLElement | null>(null);
  const shownRef = React.useRef(false);

  const baseHeight =
    (setupState?.mode ?? urlMode) === "uninstall"
      ? BASE_HEIGHT_UNINSTALL
      : BASE_HEIGHT_INSTALL;

  const measureFit = React.useCallback(
    (overrideBaseHeight?: number): SetupWindowFit => {
      const targetBaseH = overrideBaseHeight ?? baseHeight;
      const root = rootRef.current;
      const main = mainRef.current;
      const contentH =
        root && main
          ? root.offsetHeight - main.clientHeight + main.scrollHeight
          : targetBaseH;
      return {
        viewportW: window.innerWidth,
        viewportH: window.innerHeight,
        desiredW: BASE_WIDTH,
        desiredH: Math.ceil(Math.max(targetBaseH, contentH)),
      };
    },
    [baseHeight]
  );
  const measureFitRef = React.useRef(measureFit);
  measureFitRef.current = measureFit;

  React.useEffect(() => {
    let unlistenProgress: UnlistenFn | undefined;
    let unlistenDone: UnlistenFn | undefined;

    const init = async () => {
      if (isTauri()) {
        unlistenProgress = await onSetupProgress((p) => {
          realPercentRef.current = Math.max(
            realPercentRef.current,
            p.percent
          );
        });
        unlistenDone = await onSetupDone((done) => {
          if (done.ok) {
            realPercentRef.current = 100;
            pendingDoneRef.current = done;
          } else {
            pendingDoneRef.current = null;
            setErrorMsg(done.error ?? "操作未完成，请重试");
            if (phaseRef.current === "installing") {
              setPhase("ready");
            } else if (phaseRef.current === "uninstalling") {
              setPhase("uninstall-confirm");
            }
          }
        });

        const st = await getSetupState();
        setSetupState(st);
        setInstallDir(st.existing_install?.install_dir || st.default_dir);
        if (st.mode === "uninstall") {
          setPhase("uninstall-confirm");
        }
        const resolvedBaseH =
          st.mode === "uninstall" ? BASE_HEIGHT_UNINSTALL : BASE_HEIGHT_INSTALL;
        requestAnimationFrame(() => {
          requestAnimationFrame(() => {
            shownRef.current = true;
            void showSetupWindow(measureFitRef.current(resolvedBaseH));
          });
        });
      } else {
        const mock: SetupStateDto = {
          mode: urlMode,
          version: "0.1.0",
          default_dir: "C:\\Users\\Demo\\AppData\\Local\\NeatSay",
          existing_install: null,
          payload_size_bytes: 0,
        };
        setSetupState(mock);
        setInstallDir(mock.default_dir);
      }
    };

    void init();
    return () => {
      unlistenProgress?.();
      unlistenDone?.();
    };
  }, [urlMode]);

  // Re-fit window on DPI/monitor/zoom changes or when an error banner expands content.
  React.useEffect(() => {
    if (!isTauri()) return;
    let rafId = 0;
    const scheduleFit = () => {
      if (!shownRef.current) return;
      cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => {
        void fitSetupWindow(measureFit());
      });
    };
    scheduleFit();
    window.addEventListener("resize", scheduleFit);
    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener("resize", scheduleFit);
    };
  }, [errorMsg, measureFit]);

  // Smooth 60fps progress pacing so fast installs feel tactile rather than flashing past.
  React.useEffect(() => {
    if (phase !== "installing" && phase !== "uninstalling") return;

    const activePhase = phase;
    const startTime = performance.now();
    let current = 0;
    let rafId = 0;
    let settleTimer = 0;

    const tick = (now: number) => {
      const t = Math.min(1, (now - startTime) / MIN_PROGRESS_MS);
      const eased = 1 - Math.pow(1 - t, 3);
      const pacedCap = eased * 100;
      const done = pendingDoneRef.current;

      if (done?.ok) {
        const target = pacedCap;
        current += (target - current) * 0.22;
        if (t >= 1 && 100 - current < 0.4) {
          current = 100;
        }
      } else {
        const target = Math.min(
          Math.max(realPercentRef.current, 12),
          pacedCap,
          94
        );
        current += (target - current) * 0.18;
      }

      setDisplayPercent(current);

      if (done?.ok && current >= 100) {
        settleTimer = window.setTimeout(() => {
          setPhase(activePhase === "installing" ? "installed" : "uninstalled");
        }, SETTLE_AT_100_MS);
        return;
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(rafId);
      window.clearTimeout(settleTimer);
    };
  }, [phase]);

  const busy = phase === "installing" || phase === "uninstalling";

  const handleMinimize = () => {
    if (isTauri()) void minimizeSetupWindow();
  };

  const handleClose = () => {
    if (busy) return;
    if (isTauri()) void closeSetupWindow();
  };

  const handleBrowse = async () => {
    if (!isTauri() || busy) return;
    setErrorMsg(null);
    try {
      const picked = await pickInstallDir(installDir);
      if (picked) {
        setInstallDir(picked);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const handleStartInstall = async () => {
    if (busy) return;
    setErrorMsg(null);
    const trimmed = installDir.trim();
    if (!trimmed) {
      setErrorMsg("请选择或输入安装位置");
      return;
    }
    realPercentRef.current = 0;
    pendingDoneRef.current = null;
    setDisplayPercent(0);
    setPhase("installing");
    if (!isTauri()) return;
    try {
      await startInstall({
        installDir: trimmed,
        createDesktopShortcut,
        autostart,
      });
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
      setPhase("ready");
    }
  };

  const handleStartUninstall = async () => {
    if (busy) return;
    setErrorMsg(null);
    const targetDir =
      setupState?.existing_install?.install_dir || installDir.trim();
    realPercentRef.current = 0;
    pendingDoneRef.current = null;
    setDisplayPercent(0);
    setPhase("uninstalling");
    if (!isTauri()) return;
    try {
      await startUninstall({
        installDir: targetDir,
        deleteData: deleteUserData,
      });
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
      setPhase("uninstall-confirm");
    }
  };

  const handleLaunchNow = () => {
    if (isTauri()) {
      void launchApp(installDir);
    }
  };

  const existing = setupState?.existing_install ?? null;
  const version = setupState?.version ?? "0.1.0";
  const installActionLabel = React.useMemo(() => {
    if (!existing) return "安装";
    if (existing.version && compareSemver(version, existing.version) > 0) {
      return "升级";
    }
    return "重新安装";
  }, [existing, version]);

  return (
    <div
      ref={rootRef}
      className="flex h-screen w-screen flex-col border border-line bg-bg text-ink"
    >
      {/* Custom Frameless Titlebar */}
      <header
        data-tauri-drag-region
        className="flex h-9 w-full shrink-0 items-center justify-end px-2"
      >
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={handleMinimize}
            aria-label="最小化"
            className="inline-flex h-7 w-7 cursor-default items-center justify-center rounded-md text-ink-3 transition-colors hover:bg-mod-2 hover:text-ink"
          >
            <Minus size={14} />
          </button>
          <button
            type="button"
            onClick={handleClose}
            disabled={busy}
            aria-label="关闭"
            className="inline-flex h-7 w-7 cursor-default items-center justify-center rounded-md text-ink-3 transition-colors hover:bg-mod-2 hover:text-ink disabled:pointer-events-none disabled:opacity-35"
          >
            <X size={14} />
          </button>
        </div>
      </header>

      {/* Brand Header */}
      <div className="flex items-center gap-3 px-6 pb-4 pt-0.5">
        <BrandMark size={44} />
        <h1 className="text-[22px] font-semibold leading-none tracking-tight text-ink">
          NeatSay
        </h1>
      </div>

      {/* Main Content */}
      <main
        ref={mainRef}
        className="flex min-h-0 flex-1 flex-col justify-between overflow-y-auto overflow-x-hidden px-6 pb-5"
      >
        <AnimatePresence mode="wait" initial={false}>
          {phase === "ready" && (
            <motion.div
              key="ready"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.16, ease: EASE_QUINT }}
              className="flex flex-1 flex-col justify-between"
            >
              <div className="space-y-2.5">
                <div className="rounded-[12px] border border-line bg-mod p-3.5">
                  <span className="text-[12px] font-medium text-ink-2">
                    安装位置
                  </span>
                  <div className="mt-2.5 flex items-center gap-2">
                    <input
                      type="text"
                      value={installDir}
                      onChange={(e) => {
                        setErrorMsg(null);
                        setInstallDir(e.target.value);
                      }}
                      spellCheck={false}
                      title={installDir}
                      className="h-8 min-w-0 flex-1 rounded-[6px] border border-line bg-bg px-2.5 font-mono text-[11.5px] text-ink outline-none transition-colors focus:border-acc"
                    />
                    <button
                      type="button"
                      onClick={handleBrowse}
                      className="inline-flex h-8 shrink-0 cursor-default items-center gap-1.5 rounded-[6px] border border-line-2 bg-mod-2 px-3 text-[12px] font-medium text-ink transition-colors hover:border-ink-3 hover:bg-line"
                    >
                      <FolderOpen size={14} className="text-ink-2" />
                      <span>更改</span>
                    </button>
                  </div>
                </div>

                <div className="divide-y divide-line rounded-[12px] border border-line bg-mod px-3.5">
                  <div className="flex items-center justify-between py-2.5">
                    <span className="text-[13px] text-ink">创建桌面快捷方式</span>
                    <Toggle
                      checked={createDesktopShortcut}
                      onChange={setCreateDesktopShortcut}
                    />
                  </div>
                  <div className="flex items-center justify-between py-2.5">
                    <span className="text-[13px] text-ink">开机自动启动</span>
                    <Toggle
                      checked={autostart}
                      onChange={setAutostart}
                    />
                  </div>
                </div>

                {errorMsg ? (
                  <div className="flex items-center gap-2 rounded-[6px] border border-err/30 bg-err/10 px-3 py-1.5 text-[11.5px] text-err">
                    <WarningCircle size={14} className="shrink-0" />
                    <span className="truncate" title={errorMsg}>
                      {errorMsg}
                    </span>
                  </div>
                ) : null}
              </div>

              <div className="flex items-center justify-between pt-3">
                <div>
                  {existing ? (
                    <button
                      type="button"
                      onClick={() => {
                        setErrorMsg(null);
                        setPhase("uninstall-confirm");
                      }}
                      className="cursor-default text-[12px] text-ink-3 transition-colors hover:text-err"
                    >
                      卸载
                    </button>
                  ) : null}
                </div>

                <button
                  type="button"
                  onClick={handleStartInstall}
                  className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] bg-acc px-5 text-[13px] font-semibold text-on-acc transition-opacity hover:opacity-90 active:scale-[0.99]"
                >
                  {installActionLabel}
                </button>
              </div>
            </motion.div>
          )}

          {(phase === "installing" || phase === "uninstalling") && (
            <motion.div
              key="progress"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.16, ease: EASE_QUINT }}
              className="flex flex-1 flex-col justify-center"
            >
              <div className="rounded-[12px] border border-line bg-mod p-5">
                <div className="flex items-baseline justify-between gap-4">
                  <span className="text-[15px] font-medium text-ink">
                    {phase === "installing" ? "正在安装" : "正在卸载"}
                  </span>
                  <span className="font-mono text-[28px] font-medium leading-none tracking-tight tabular-nums text-ink">
                    {Math.round(displayPercent)}%
                  </span>
                </div>

                <div className="mt-5 h-2 w-full overflow-hidden rounded-[3px] border border-line bg-bg">
                  <div
                    className="h-full bg-acc"
                    style={{
                      width: `${Math.min(100, Math.max(0, displayPercent))}%`,
                    }}
                  />
                </div>
              </div>
            </motion.div>
          )}

          {phase === "installed" && (
            <motion.div
              key="installed"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.16, ease: EASE_QUINT }}
              className="flex flex-1 flex-col justify-between"
            >
              <div className="rounded-[12px] border border-line bg-mod p-5">
                <div className="flex items-center gap-2.5">
                  <span className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] bg-acc text-on-acc">
                    <Check size={14} weight="bold" />
                  </span>
                  <span className="text-[16px] font-semibold text-ink">
                    安装完成
                  </span>
                </div>
              </div>

              <div className="flex items-center justify-end gap-2 pt-3">
                <button
                  type="button"
                  onClick={handleClose}
                  className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] border border-line-2 bg-mod px-4 text-[12.5px] font-medium text-ink transition-colors hover:bg-mod-2"
                >
                  关闭
                </button>
                <button
                  type="button"
                  onClick={handleLaunchNow}
                  className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] bg-acc px-5 text-[13px] font-semibold text-on-acc transition-opacity hover:opacity-90"
                >
                  立即启动
                </button>
              </div>
            </motion.div>
          )}

          {phase === "uninstall-confirm" && (
            <motion.div
              key="uninstall-confirm"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.16, ease: EASE_QUINT }}
              className="flex flex-1 flex-col justify-between"
            >
              <div className="space-y-2.5">
                <div className="rounded-[12px] border border-line bg-mod p-4">
                  <div className="flex items-center gap-2">
                    <Trash size={15} className="text-err" />
                    <span className="text-[14px] font-medium text-ink">
                      卸载 NeatSay
                    </span>
                  </div>
                  <div
                    className="mt-2.5 truncate rounded-[6px] border border-line bg-bg px-2.5 py-1.5 font-mono text-[11px] text-ink-3"
                    title={existing?.install_dir || installDir}
                  >
                    {existing?.install_dir || installDir}
                  </div>

                  <div className="mt-3.5 flex items-center justify-between gap-4 border-t border-line pt-3">
                    <span className="text-[13px] text-ink">
                      同时清除本地数据
                    </span>
                    <Toggle
                      checked={deleteUserData}
                      onChange={setDeleteUserData}
                    />
                  </div>
                </div>

                {errorMsg ? (
                  <div className="flex items-center gap-2 rounded-[6px] border border-err/30 bg-err/10 px-3 py-1.5 text-[11.5px] text-err">
                    <WarningCircle size={14} className="shrink-0" />
                    <span className="truncate" title={errorMsg}>
                      {errorMsg}
                    </span>
                  </div>
                ) : null}
              </div>

              <div className="flex items-center justify-between pt-3">
                {setupState?.mode === "install" ? (
                  <button
                    type="button"
                    onClick={() => {
                      setErrorMsg(null);
                      setPhase("ready");
                    }}
                    className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] border border-line-2 bg-mod px-4 text-[12.5px] font-medium text-ink transition-colors hover:bg-mod-2"
                  >
                    返回
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={handleClose}
                    className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] border border-line-2 bg-mod px-4 text-[12.5px] font-medium text-ink transition-colors hover:bg-mod-2"
                  >
                    取消
                  </button>
                )}

                <button
                  type="button"
                  onClick={handleStartUninstall}
                  className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] bg-err px-5 text-[13px] font-semibold text-white transition-opacity hover:opacity-90"
                >
                  卸载
                </button>
              </div>
            </motion.div>
          )}

          {phase === "uninstalled" && (
            <motion.div
              key="uninstalled"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.16, ease: EASE_QUINT }}
              className="flex flex-1 flex-col justify-between"
            >
              <div className="rounded-[12px] border border-line bg-mod p-5">
                <div className="flex items-center gap-2.5">
                  <span className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] border border-line-2 bg-mod-2 text-ink">
                    <Check size={14} weight="bold" />
                  </span>
                  <span className="text-[16px] font-semibold text-ink">
                    已卸载
                  </span>
                </div>
              </div>

              <div className="flex items-center justify-end pt-3">
                <button
                  type="button"
                  onClick={handleClose}
                  className="inline-flex h-9 cursor-default items-center justify-center rounded-[6px] bg-ink px-5 text-[13px] font-semibold text-bg transition-opacity hover:opacity-90"
                >
                  完成
                </button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </main>
    </div>
  );
}
