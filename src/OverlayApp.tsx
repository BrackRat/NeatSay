import * as React from "react";
import { ArrowClockwise, Copy, MicrophoneSlash, PushPin, WarningCircle, X } from "@phosphor-icons/react";
import { Odometer } from "@/components/instrument";
import { createCapsuleMotion, fakeSpeech, type MotionState } from "@/lib/capsuleMotion";
import { ackOverlayState, cancelDictation, copyText, dismissOverlay, getBootstrapState, getOverlayState, isTauriRuntime, listenEvent, rememberAppStyle, retryLastDictation, selectDictationStyle, setOverlayHover, DEV_WECHAT_ICON } from "@/lib/tauri";
import { quickStyles, styleName as nameOf } from "@/lib/styleLibrary";
import { DIGIT_HINT_KEY, offerText, REMEMBERED_TEXT, shouldShowDigitHint } from "@/lib/styleChip";
import { CLOSED_PICKER, PICKER_CLOSE_DELAY_MS, pickerReducer, type PickerEvent } from "@/lib/stylePicker";
import type { AppConfig, OverlayPayload, OverlayState, PolishStyle } from "@/lib/types";
import { cn } from "@/lib/utils";
import { AppIcon } from "@/components/AppIcon";

/**
 * The recording capsule: the hero motion from the art bible (07).
 *
 * One pool of dots lives through the whole dictation. Listening is a waveform
 * flowing in from the right; polishing folds it into three lines that an orange
 * print head typesets; done merges them into one line that reels into the check
 * mark. Every other part of the capsule is a "slot" that animates its own width,
 * so the capsule grows and shrinks with its content instead of snapping.
 */

const INK = "#F2F2F0";
const ACC = "#FF6A2B";
const ERR = "#FF5A5F";
const EASE = "cubic-bezier(.2,0,0,1)";

const LABEL: Record<Exclude<OverlayState, "hidden">, string> = {
  listening: "聆听中",
  polishing: "整理中",
  done: "已输入",
  silent: "没听到声音",
  error: "处理失败",
};

function formatTimer(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** A capsule section that animates its width to fit its content (0 when closed). */
function Slot({
  open,
  contentKey,
  className,
  children,
}: {
  open: boolean;
  contentKey: string;
  className?: string;
  children?: React.ReactNode;
}) {
  const outer = React.useRef<HTMLSpanElement>(null);
  const inner = React.useRef<HTMLSpanElement>(null);
  React.useLayoutEffect(() => {
    const el = outer.current;
    const content = inner.current;
    if (!el || !content) return;
    const sync = () => {
      const w0 = el.offsetWidth;
      const w1 = open ? content.offsetWidth : 0;
      if (w0 === w1) return;
      el.style.width = `${w0}px`;
      void el.offsetWidth;
      el.style.width = `${w1}px`;
    };
    sync();
    if (!open || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(sync);
    ro.observe(content);
    return () => ro.disconnect();
  }, [open, contentKey]);
  return (
    <span
      ref={outer}
      className={cn("inline-flex shrink-0 items-center overflow-hidden", open ? "ml-3 opacity-100" : "ml-0 opacity-0", className)}
      style={{ width: 0, transition: `width .24s ${EASE}, margin .24s ${EASE}, opacity .18s` }}
    >
      <span ref={inner} className="inline-flex w-max items-center gap-1.5 whitespace-nowrap">
        {children}
      </span>
    </span>
  );
}

/** Label that prints in with an orange head whenever it changes. */
function PrintLabel({ text, className }: { text: string; className?: string }) {
  return (
    <span key={text} className={cn("print", className)}>
      <span className="ink-in">{text}</span>
      <span className="head" style={{ background: ACC }} />
    </span>
  );
}

export function OverlayApp() {
  const [payload, setPayload] = React.useState<OverlayPayload>({
    state: "hidden",
    level: 0,
    duration_ms: 0,
    preview: null,
    raw_text: null,
    error: null,
  });
  const [liveMs, setLiveMs] = React.useState(0);
  const [elapsed, setElapsed] = React.useState(0);
  const [copied, setCopied] = React.useState(false);
  const [canvasW, setCanvasW] = React.useState(114);
  const [canvasOpen, setCanvasOpen] = React.useState(false);
  const [config, setConfig] = React.useState<
    Pick<AppConfig, "styles" | "quick_count" | "style_hotkeys_enabled"> | null
  >(null);
  const [picker, dispatchPicker] = React.useReducer(pickerReducer, CLOSED_PICKER);
  const pickerOpen = picker.open;
  const closeTimer = React.useRef(0);
  const pickerEvent = (event: PickerEvent) => {
    window.clearTimeout(closeTimer.current);
    if (event === "leave") {
      closeTimer.current = window.setTimeout(() => dispatchPicker("leave"), PICKER_CLOSE_DELAY_MS);
    } else {
      dispatchPicker(event);
    }
  };
  const [showHint, setShowHint] = React.useState(false);
  const [remembered, setRemembered] = React.useState(false);

  const capsuleRef = React.useRef<HTMLDivElement>(null);
  const canvasRef = React.useRef<HTMLCanvasElement>(null);
  const lampRef = React.useRef<HTMLSpanElement>(null);
  const engineRef = React.useRef<ReturnType<typeof createCapsuleMotion> | null>(null);
  const stateRef = React.useRef<OverlayState>("hidden");
  const syncingRef = React.useRef(false);

  const { state } = payload;
  stateRef.current = state;
  const visible = state !== "hidden";
  const timerText = formatTimer(liveMs);
  const elapsedText = `${elapsed.toFixed(1)}s`;
  const doneCount = payload.preview ? String(Array.from(payload.preview).length) : "0";

  React.useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const engine = createCapsuleMotion(canvas, { ink: INK, accent: ACC, error: ERR });
    engineRef.current = engine;
    setCanvasW(engine.size.width);
    return () => engine.destroy();
  }, []);

  React.useEffect(() => {
    let cancelled = false;
    let receivedEvent = false;
    let unlistenState: (() => void) | undefined;
    let unlistenLevel: (() => void) | undefined;

    const applyPayload = (next: OverlayPayload) => {
      const wasListening = stateRef.current === "listening";
      stateRef.current = next.state;
      setPayload(next);
      setCopied(false);
      if (next.state === "listening") {
        // Style switches and re-focuses emit a fresh listening payload with duration_ms=0;
        // keep the running timer monotonic instead of jumping the odometer back to 0:00.
        setLiveMs((cur) => (wasListening ? Math.max(cur, next.duration_ms) : next.duration_ms));
        if (!wasListening || next.level > 0) {
          engineRef.current?.setLevel(next.level);
        }
      }
      if (next.state !== "hidden" && typeof next.gen === "number" && next.gen > 0) {
        const ackGen = next.gen;
        requestAnimationFrame(() => {
          void ackOverlayState(ackGen);
        });
      }
    };

    const pullState = (force = true) => {
      if (!isTauriRuntime() || syncingRef.current) return;
      syncingRef.current = true;
      getOverlayState()
        .then((current) => {
          if (cancelled) return;
          if (force || !receivedEvent) {
            applyPayload(current);
          }
        })
        .catch(() => {})
        .finally(() => {
          syncingRef.current = false;
        });
    };

    const pState = listenEvent<OverlayPayload>("overlay-state", (next) => {
      receivedEvent = true;
      applyPayload(next);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenState = fn;
      }
    });

    const pLevel = listenEvent<{ level: number; duration_ms: number }>("overlay-level", (data) => {
      if (stateRef.current === "hidden") {
        stateRef.current = "listening";
        setPayload((prev) =>
          prev.state === "hidden"
            ? { ...prev, state: "listening", level: data.level, duration_ms: data.duration_ms }
            : prev
        );
        pullState(true);
      }
      engineRef.current?.setLevel(data.level);
      setLiveMs(data.duration_ms);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenLevel = fn;
      }
    });

    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        pullState(true);
      }
    };
    const onShowOrFocus = () => pullState(true);
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("focus", onShowOrFocus);
    window.addEventListener("pageshow", onShowOrFocus);

    // Pull current overlay state after listeners attach so early events during
    // WebView2 initialization are never missed.
    Promise.all([pState, pLevel])
      .then(() => {
        if (!cancelled) pullState(true);
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("focus", onShowOrFocus);
      window.removeEventListener("pageshow", onShowOrFocus);
      unlistenState?.();
      unlistenLevel?.();
    };
  }, []);

  // The style library and the digit-key setting, for the style picker.
  React.useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    getBootstrapState()
      .then((b) => {
        if (!cancelled) setConfig(b.config);
      })
      .catch(() => {});
    void listenEvent<AppConfig>("config-updated", (c) => setConfig(c)).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // Each dictation: close the picker, reset "remembered", count the digit hint.
  React.useEffect(() => {
    if (state !== "listening") {
      window.clearTimeout(closeTimer.current);
      dispatchPicker("leave");
      return;
    }
    setRemembered(false);
    const count = Number(localStorage.getItem(DIGIT_HINT_KEY) ?? "0") || 0;
    const show = shouldShowDigitHint(count, !!config?.style_hotkeys_enabled);
    setShowHint(show);
    if (show) localStorage.setItem(DIGIT_HINT_KEY, String(count + 1));
    // Count once per listening session, not on config changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  // Dev only, outside Tauri: loop through a dictation so the capsule can be reviewed in a browser.
  React.useEffect(() => {
    if (!import.meta.env.DEV || isTauriRuntime()) return;
    document.documentElement.style.background = "#2A2A2E";
    const base = { level: 0, duration_ms: 0, preview: null, raw_text: null, error: null };
    const steps: [OverlayPayload, number][] = [
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening", style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON }, 4200],
      [{ ...base, state: "polishing", style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, 2400],
      [{ ...base, state: "done", preview: "下午三点半先过一下界面细节，重点看胶囊动效。", style: "concise", app_name: "微信", app_icon: DEV_WECHAT_ICON, offer_rule: true }, 2600],
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening" }, 2600],
      [{ ...base, state: "polishing" }, 1400],
      [{ ...base, state: "error", error: "网络超时", raw_text: "那个，下午三点半咱们先过一下" }, 3000],
    ];
    let i = 0;
    let timer = 0;
    let listenStart = 0;
    const next = () => {
      const [p, ms] = steps[i++ % steps.length];
      if (p.state === "listening") listenStart = performance.now();
      setPayload(p);
      timer = window.setTimeout(next, ms);
    };
    next();
    const level = window.setInterval(() => {
      const t = (performance.now() - listenStart) / 1000;
      engineRef.current?.setLevel(engineRef.current.state === "listening" ? fakeSpeech(t) : 0);
      setLiveMs(performance.now() - listenStart);
    }, 30);
    return () => { clearTimeout(timer); clearInterval(level); };
  }, []);

  // Drive the dot engine and the per-state choreography.
  React.useEffect(() => {
    const engine = engineRef.current;
    const motion: MotionState = state === "hidden" ? "idle" : state;
    engine?.setState(motion);
    if (state !== "listening") engine?.setLevel(0);

    setCanvasOpen(state === "listening" || state === "polishing");
    if (state === "error") {
      const el = capsuleRef.current;
      el?.animate(
        [
          { transform: "translateX(0)" },
          { transform: "translateX(-4px)" },
          { transform: "translateX(3px)" },
          { transform: "translateX(-1.5px)" },
          { transform: "translateX(0)" },
        ],
        { duration: 320, easing: "linear" }
      );
    }
  }, [state, payload.preview]);

  // Polishing: elapsed seconds, to the tenth.
  React.useEffect(() => {
    if (state !== "polishing") return;
    const start = performance.now();
    setElapsed(0);
    const id = window.setInterval(() => setElapsed((performance.now() - start) / 1000), 100);
    return () => clearInterval(id);
  }, [state]);

  // Listening: the lamp's brightness and glow follow the voice envelope.
  React.useEffect(() => {
    if (state !== "listening") {
      if (lampRef.current) {
        lampRef.current.style.opacity = "";
        lampRef.current.style.boxShadow = "";
      }
      return;
    }
    let raf = 0;
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      const lamp = lampRef.current;
      const e = engineRef.current?.envelope ?? 0;
      if (!lamp) return;
      const breathe = 0.5 + 0.5 * Math.sin(now / 380);
      lamp.style.opacity = (0.5 + 0.5 * Math.min(1, e * 1.8 + breathe * 0.25)).toFixed(3);
      lamp.style.boxShadow = `0 0 ${(3 + 16 * e).toFixed(1)}px ${(1 + 3 * e).toFixed(1)}px rgba(255,106,43,${(0.22 + 0.5 * e).toFixed(2)})`;
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [state]);

  const handleCopyRaw = async () => {
    if (!payload.raw_text) return;
    await copyText(payload.raw_text);
    setCopied(true);
    setTimeout(() => dismissOverlay(), 700);
  };

  const label = state === "hidden" ? "" : state === "error" ? payload.error ?? LABEL.error : LABEL[state];
  const library = config?.styles ?? [];
  const quick = quickStyles(library, config?.quick_count);
  const styleShown = !!payload.style && (state === "listening" || state === "polishing");
  const locked = !!payload.style_locked || state !== "listening";
  const canPick = !locked && quick.length > 0;
  const styleName = payload.style ? payload.style_label ?? nameOf(library, payload.style) : "";
  // Just the style name: an app or icon beside it makes the chip busier than it helps.
  const chip = styleName;
  const offer = offerText(styleName, payload.app_name ?? "", !!payload.app_icon);
  const pickStyle = (style: PolishStyle) => {
    if (!isTauriRuntime()) {
      setPayload((p) => ({ ...p, style, style_label: nameOf(library, style), style_source: "manual" }));
    } else {
      void selectDictationStyle(style);
    }
    pickerEvent("pick");
  };
  const offerShown = state === "done" && !!payload.offer_rule && !!payload.app_name;
  const hoverReported = React.useRef(false);
  const reportHover = (hovering: boolean) => {
    if (hoverReported.current === hovering) return;
    hoverReported.current = hovering;
    void setOverlayHover(hovering);
  };
  // The offer went away (hidden, or a new dictation) while the pointer was on it.
  React.useEffect(() => {
    if (!offerShown) reportHover(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [offerShown]);
  const lampOn = state === "listening" || state === "polishing";

  return (
    <div className="flex h-screen w-screen items-end justify-center bg-transparent pb-10 select-none">
      <div
        ref={capsuleRef}
        aria-live="polite"
        onMouseEnter={() => offerShown && reportHover(true)}
        onMouseMove={() => offerShown && reportHover(true)}
        onMouseLeave={() => reportHover(false)}
        className="flex h-11 max-w-[calc(100vw-24px)] items-center rounded-xl px-3.5 text-[12.5px]"
        style={{
          background: "#111113",
          color: INK,
          boxShadow: "0 0 0 1px rgba(255,255,255,.08), 0 16px 36px -14px rgba(0,0,0,.75)",
          opacity: visible ? 1 : 0,
          transform: visible ? "translateY(0) scale(1)" : "translateY(14px) scale(.94)",
          transition: visible
            ? "opacity .16s ease-out, transform .42s cubic-bezier(.16,1,.3,1)"
            : "opacity .2s ease-in, transform .22s cubic-bezier(.4,0,1,1)",
        }}
      >
        {/* Status mark: lamp → check → warning, all stacked in one 20px box. */}
        <span className="relative grid h-5 w-5 shrink-0 place-items-center">
          <span
            className="absolute grid place-items-center"
            style={{
              opacity: lampOn ? 1 : 0,
              transform: lampOn ? "scale(1)" : "scale(.5)",
              transition: "opacity .18s, transform .32s cubic-bezier(.16,1,.3,1)",
            }}
          >
            <span
              ref={lampRef}
              className="block h-2 w-2 rounded-[2px]"
              style={{
                background: state === "polishing" ? INK : ACC,
                animation: state === "polishing" ? "ns-breathe 1.6s ease-in-out infinite" : undefined,
                transition: "background-color .2s",
              }}
            />
          </span>
          <svg
            viewBox="0 0 256 256"
            width="20"
            height="20"
            className="absolute"
            style={{ opacity: state === "done" ? 1 : 0, transition: "opacity .18s" }}
          >
            <path
              d="M40 144l56 56L224 72"
              fill="none"
              stroke={INK}
              strokeWidth="20"
              strokeLinecap="round"
              strokeLinejoin="round"
              style={{
                strokeDasharray: 300,
                strokeDashoffset: state === "done" ? 0 : 300,
                transition: state === "done" ? `stroke-dashoffset .22s ${EASE}` : "none",
              }}
            />
          </svg>
          <span
            className="absolute flex"
            style={{
              color: state === "error" ? ERR : "#8A8A90",
              opacity: state === "error" || state === "silent" ? 1 : 0,
              transform: state === "error" || state === "silent" ? "scale(1)" : "scale(.5)",
              transition: "opacity .18s, transform .32s cubic-bezier(.16,1,.3,1)",
            }}
          >
            {state === "silent" ? <MicrophoneSlash size={20} /> : <WarningCircle size={20} />}
          </span>
        </span>

        <Slot open={visible} contentKey={label}>
          <span
            title={state === "error" ? label : undefined}
            className="block max-w-[260px] truncate font-medium leading-none"
          >
            {label ? <PrintLabel text={label} /> : null}
          </span>
        </Slot>

        <Slot open={canvasOpen} contentKey={`cv-${canvasW}`}>
          <canvas
            ref={canvasRef}
            className="block"
            style={{
              width: canvasW,
              maskImage: "linear-gradient(to right, transparent 0%, black 12%, black 90%, transparent 100%)",
              WebkitMaskImage: "linear-gradient(to right, transparent 0%, black 12%, black 90%, transparent 100%)",
            }}
          />
        </Slot>

        <Slot
          open={state === "listening" || state === "polishing" || state === "done"}
          contentKey={
            state === "done"
              ? `done-${doneCount}`
              : state === "listening"
                ? `listening-${timerText.length}`
                : state === "polishing"
                  ? `polishing-${elapsedText.length}`
                  : state
          }
          className="font-mono text-[12px] leading-none text-[#8A8A90]"
        >
          {state === "listening" ? (
            <Odometer text={timerText} />
          ) : state === "polishing" ? (
            <span className="inline-flex h-4 items-center leading-none tabular-nums">{elapsedText}</span>
          ) : state === "done" ? (
            <>
              <Odometer text={doneCount} />
              <span className="inline-flex h-4 items-center font-sans text-[11.5px] leading-none">字</span>
            </>
          ) : null}
        </Slot>

        <Slot
          open={styleShown}
          contentKey={`style-${pickerOpen && canPick ? "open" : chip}-${showHint && state === "listening" && quick.length > 0}`}
        >
          <span
            className="inline-flex items-center gap-1"
            onMouseEnter={() => canPick && pickerEvent("enter")}
            onMouseLeave={() => pickerEvent("leave")}
          >
            {pickerOpen && canPick ? (
              // Only the quick-switch styles: the same ones as keys 1–4 and the tray.
              quick.map((s, i) => (
                <button
                  key={s}
                  type="button"
                  onClick={() => pickStyle(s)}
                  title={config?.style_hotkeys_enabled ? `按 ${i + 1}` : undefined}
                  className={cn(
                    "inline-flex h-6 items-center rounded-md px-2 text-[11.5px] font-medium transition-colors",
                    s === payload.style
                      ? "bg-[#2C2C31] text-[#F2F2F0]"
                      : "text-[#8A8A90] hover:bg-[#222226] hover:text-[#F2F2F0]"
                  )}
                >
                  {nameOf(library, s)}
                </button>
              ))
            ) : (
              <span
                className={cn(
                  "inline-flex h-6 items-center rounded-md px-2 text-[11.5px] font-medium",
                  locked ? "text-[#6E6E74]" : "bg-[#1C1C1F] text-[#C8C8CC]"
                )}
              >
                {chip}
              </span>
            )}
            {showHint && state === "listening" && !pickerOpen && quick.length > 0 ? (
              <span className="text-[11px] text-[#6E6E74]">
                {quick.length === 1 ? "按 1 切换风格" : `1–${quick.length} 切换风格`}
              </span>
            ) : null}
          </span>
        </Slot>

        <Slot open={offerShown} contentKey={`offer-${remembered}`}>
          {remembered ? (
            <span className="text-[11.5px] text-[#8A8A90]">{REMEMBERED_TEXT}</span>
          ) : (
            <button
              type="button"
              onClick={() => {
                void rememberAppStyle().then(() => setRemembered(true));
              }}
              // The only orange control in the capsule, so it reads as something to click.
              className="group inline-flex h-7 cursor-default items-center rounded-md border border-[#FF6A2B]/70 pl-2 pr-2.5 text-[11.5px] font-medium text-[#FF6A2B] transition-colors hover:border-[#FF6A2B] hover:bg-[#FF6A2B] hover:text-[#111113]"
            >
              <PushPin size={13} weight="fill" className="mr-1.5 shrink-0" />
              {offer.before}
              {offer.appName ? (
                <span className="mx-1">{offer.appName}</span>
              ) : (
                <AppIcon src={payload.app_icon} name={payload.app_name ?? ""} size={14} className="mx-1 rounded-[3px]" />
              )}
              {offer.after}
            </button>
          )}
        </Slot>

        <Slot open={state === "listening" || state === "polishing"} contentKey="cancel">
          <button
            type="button"
            onClick={() => {
              if (!isTauriRuntime()) {
                setPayload((p) => ({ ...p, state: "hidden" }));
                return;
              }
              void cancelDictation();
            }}
            aria-label="取消 (Esc)"
            className="inline-flex h-6 w-6 items-center justify-center rounded-md text-[#6E6E74] transition-colors hover:bg-[#222226] hover:text-[#F2F2F0]"
          >
            <X size={13} />
          </button>
        </Slot>

        <Slot open={state === "error"} contentKey={`act-${payload.raw_text ? 1 : 0}-${copied}`}>
          <button
            type="button"
            onClick={() => retryLastDictation()}
            className="inline-flex h-7 items-center gap-1.5 rounded-md bg-[#222226] pl-[7px] pr-2.5 text-[11.5px] font-medium text-[#F2F2F0] transition-colors hover:bg-[#2C2C31]"
          >
            <ArrowClockwise size={14} />
            重试
          </button>
          {payload.raw_text ? (
            <button
              type="button"
              onClick={handleCopyRaw}
              className="inline-flex h-7 items-center gap-1.5 rounded-md bg-[#222226] pl-[7px] pr-2.5 text-[11.5px] font-medium text-[#F2F2F0] transition-colors hover:bg-[#2C2C31]"
            >
              <Copy size={14} />
              {copied ? "已复制" : "复制原文"}
            </button>
          ) : null}
          <button
            type="button"
            onClick={() => dismissOverlay()}
            aria-label="关闭"
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-[#8A8A90] transition-colors hover:bg-[#222226] hover:text-[#F2F2F0]"
          >
            <X size={14} />
          </button>
        </Slot>
      </div>
    </div>
  );
}
