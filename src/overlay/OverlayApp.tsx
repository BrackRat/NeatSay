import * as React from "react";
import { ArrowClockwise, ChatCircleDots, Copy, MicrophoneSlash, PushPin, WarningCircle, X } from "@phosphor-icons/react";
import { Odometer } from "@/components/instrument";
import { createCapsuleMotion, type MotionState } from "@/lib/capsuleMotion";
import { spokenAt } from "@/lib/liveCaption";
import {
  ackOverlayState,
  cancelDictation,
  copyText,
  dismissOverlay,
  getBootstrapState,
  getOverlayState,
  isTauriRuntime,
  listenEvent,
  rememberAppStyle,
  retryLastDictation,
  selectDictationStyle,
  setOverlayHover,
  setOverlayRegion,
} from "@/lib/tauri";
import { quickStyles, stepStyle, styleName as nameOf } from "@/lib/styleLibrary";
import { DIGIT_HINT_KEY, offerText, REMEMBERED_TEXT, shouldShowDigitHint, shouldShowWheelHint, WHEEL_HINT_LIMIT } from "@/lib/styleChip";
import { CLOSED_PICKER, PICKER_CLOSE_DELAY_MS, pickerReducer, type PickerEvent } from "@/lib/stylePicker";
import type { AppConfig, OverlayPayload, OverlayState, PolishStyle } from "@/lib/types";
import { cn } from "@/lib/utils";
import { AppIcon } from "@/components/AppIcon";
import { ACC, EASE, ERR, formatTimer, HIDDEN_PAYLOAD, INK, LABEL, polishingLabel, PrintLabel, REWRITE_LABEL, Slot } from "./capsuleParts";
import { DevStateSwitcher } from "./DevStateSwitcher";
import { useDevCapsuleLoop } from "./useDevCapsuleLoop";
import { AgentPanel, type Handoff, type Reserve } from "./AgentPanel";
import { createRewriteText } from "./rewriteText";
import { createLiveGlyphs, type LiveGlyphs } from "./liveGlyphs";
import { ALU_CARD, cardTitle, refusalStep } from "@/lib/agentCard";

/**
 * The recording capsule: the hero motion from the art bible (07).
 *
 * One pool of dots lives through the whole dictation. Listening is a waveform
 * flowing in from the right; polishing folds it into three lines that an orange
 * print head typesets; done merges them into one line that reels into the check
 * mark. Every other part of the capsule is a "slot" that animates its own width,
 * so the capsule grows and shrinks with its content instead of snapping.
 */

/** Shown in the agent window (see `overlay::agent_sized`): fixed size, clicks pass outside what shows. */
const agentSized = (p: OverlayPayload) =>
  p.state === "agent" ||
  (!!p.agent_window && p.state !== "hidden") ||
  ((p.state === "listening" || p.state === "polishing") && !!p.agent_target);
/** Room kept around what shows, for shadows and enter motion (CSS px). */
const REGION_PAD = 24;

const WAVE_MASK = "linear-gradient(to right, transparent 0%, black 12%, black 90%, transparent 100%)";

/** The capsule's hairline ring and drop shadow. */
const RING = "0 0 0 1px rgba(255,255,255,.08), 0 16px 36px -14px rgba(0,0,0,.75)";
/** The same shadows at nothing, so the ring fades out instead of switching off. */
const RING_NONE = "0 0 0 1px rgba(255,255,255,0), 0 16px 36px -14px rgba(0,0,0,0)";
/** The live glyphs' still-forming colour on the dark capsule (liveGlyphs' default). */
const GLYPH_GRAY = "#8A8A90";
/** The agent card: the capsule's row height, under which the card's divider sits. */
const ROW_H = 44;
/** The card's title row: who the words go to, and whether it is a new conversation. */
const TITLE_H = 34;

/** #rrggbb → #rrggbb at t, per channel. */
function mixHex(a: string, b: string, t: number): string {
  const p = (h: string, i: number) => parseInt(h.slice(1 + i * 2, 3 + i * 2), 16);
  return `#${[0, 1, 2].map((i) => Math.round(p(a, i) + (p(b, i) - p(a, i)) * t).toString(16).padStart(2, "0")).join("")}`;
}

export function OverlayApp() {
  const [payload, setPayload] = React.useState<OverlayPayload>(HIDDEN_PAYLOAD);
  const [exiting, setExiting] = React.useState<OverlayPayload | null>(null);
  const [liveMs, setLiveMs] = React.useState(0);
  const [elapsed, setElapsed] = React.useState(0);
  const [readoutRoll, setReadoutRoll] = React.useState<{ seq: number; prev: string; tint: "acc" | "ink" } | null>(null);
  const readoutSeqRef = React.useRef(0);
  const prevReadoutRef = React.useRef<{ kind: string; text: string }>({ kind: "none", text: "" });
  const [copied, setCopied] = React.useState(false);
  const [canvasW, setCanvasW] = React.useState(114);
  const [config, setConfig] = React.useState<
    Pick<AppConfig, "styles" | "quick_count" | "style_hotkeys_enabled" | "wheel_style_hint_count"> | null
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
  const [showWheelHint, setShowWheelHint] = React.useState(false);
  const [remembered, setRemembered] = React.useState(false);
  const [styleRoll, setStyleRoll] = React.useState<{ prev: string; dir: 1 | -1; seq: number } | null>(null);
  const [pillRect, setPillRect] = React.useState<{ left: number; width: number; animate: boolean } | null>(null);

  const capsuleRef = React.useRef<HTMLDivElement>(null);
  const canvasRef = React.useRef<HTMLCanvasElement>(null);
  const lampRef = React.useRef<HTMLSpanElement>(null);
  const pickerRowRef = React.useRef<HTMLSpanElement>(null);
  const engineRef = React.useRef<ReturnType<typeof createCapsuleMotion> | null>(null);
  const fxRef = React.useRef<HTMLCanvasElement>(null);
  const rewriteCanvasRef = React.useRef<HTMLCanvasElement>(null);
  const rewriteTextRef = React.useRef<ReturnType<typeof createRewriteText> | null>(null);
  const captionRef = React.useRef<HTMLDivElement>(null);
  const captionTextRef = React.useRef<HTMLDivElement>(null);
  const glyphsRef = React.useRef<LiveGlyphs | null>(null);
  const listenStartRef = React.useRef(0);
  const payloadRef = React.useRef<OverlayPayload>(HIDDEN_PAYLOAD);
  const stateRef = React.useRef<OverlayState>("hidden");
  const exitTimerRef = React.useRef(0);
  const wheelAccRef = React.useRef(0);
  const pendingDirRef = React.useRef<1 | -1 | null>(null);
  const prevChipRef = React.useRef("");
  const prevIdxRef = React.useRef(-1);
  const wasPickerOpenRef = React.useRef(false);
  const rollSeqRef = React.useRef(0);
  const rollTimerRef = React.useRef(0);
  const wheelHintLockedRef = React.useRef(false);
  const syncingRef = React.useRef(false);

  const commitPayload = React.useCallback(
    (nextOrUpdater: OverlayPayload | ((prev: OverlayPayload) => OverlayPayload)) => {
      window.clearTimeout(exitTimerRef.current);
      const prev = payloadRef.current;
      const next = typeof nextOrUpdater === "function" ? nextOrUpdater(prev) : nextOrUpdater;
      payloadRef.current = next;
      stateRef.current = next.state;
      setPayload(next);
      if (next.state === "hidden") {
        if (prev.state !== "hidden") {
          // Freeze the outgoing snapshot during the 220ms exit fade-out so slots don't collapse/empty mid-fade.
          setExiting(prev);
          exitTimerRef.current = window.setTimeout(() => setExiting(null), 240);
        }
      } else {
        setExiting(null);
      }
    },
    []
  );

  React.useEffect(() => () => {
    window.clearTimeout(exitTimerRef.current);
    window.clearTimeout(rollTimerRef.current);
  }, []);

  const { state } = payload;
  const rewriteExcerpt = payload.rewrite?.excerpt || null;
  stateRef.current = state;
  const visible = state !== "hidden";
  const shown = visible ? payload : (exiting ?? payload);
  const shownState = shown.state;
  const snapSlots = !visible && shownState === "hidden";
  const canvasOpen = shownState === "listening" || shownState === "polishing";
  const timerText = formatTimer(liveMs);
  const elapsedText = `${elapsed.toFixed(1)}s`;
  const doneCount = shown.preview ? String(Array.from(shown.preview).length) : "0";

  React.useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const engine = createCapsuleMotion(canvas, { ink: INK, accent: ACC, error: ERR });
    engineRef.current = engine;
    setCanvasW(engine.size.width);
    const fx = fxRef.current, caption = captionRef.current, text = captionTextRef.current;
    const glyphs = fx && caption && text ? createLiveGlyphs({ fx, wave: canvas, caption, text, engine }) : null;
    glyphsRef.current = glyphs;
    const rwCanvas = rewriteCanvasRef.current;
    const rewriteText = rwCanvas ? createRewriteText({ canvas: rwCanvas, engine }) : null;
    rewriteTextRef.current = rewriteText;
    return () => {
      rewriteText?.destroy();
      glyphs?.destroy();
      engine.destroy();
    };
  }, []);

  React.useEffect(() => {
    let cancelled = false;
    let receivedEvent = false;
    let stateSeq = 0;
    let unlistenState: (() => void) | undefined;
    let unlistenLevel: (() => void) | undefined;
    let unlistenLive: (() => void) | undefined;

    const applyPayload = (next: OverlayPayload) => {
      const wasListening = stateRef.current === "listening";
      commitPayload(next);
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
      const seqAtStart = stateSeq;
      getOverlayState()
        .then((current) => {
          if (cancelled || stateSeq !== seqAtStart) return;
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
      stateSeq += 1;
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
        commitPayload((prev) =>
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

    // Recognition while speaking (Doubao): text gathers out of the waveform into the caption.
    void listenEvent<{ text: string; definite: number }>("overlay-live", (data) => {
      const s = stateRef.current;
      if (s !== "listening" && s !== "polishing") return;
      glyphsRef.current?.applyText(data.text, data.definite, spokenAt(performance.now(), listenStartRef.current, null, 0));
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenLive = fn;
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
      unlistenLive?.();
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
      wheelAccRef.current = 0;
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

  // Dev only: lets a console script replay recognition results into the caption.
  if (import.meta.env.DEV && !isTauriRuntime()) {
    (window as unknown as { __nsLive?: (t: string, d: number) => void }).__nsLive = (text, definite) =>
      glyphsRef.current?.applyText(text, definite, spokenAt(performance.now(), listenStartRef.current, null, 0));
  }
  const devLoop = useDevCapsuleLoop(commitPayload, engineRef, setLiveMs, (text, definite) =>
    glyphsRef.current?.applyText(text, definite, spokenAt(performance.now(), listenStartRef.current, null, 0))
  );

  // The live caption follows the dictation: fresh on listening, flushed on release, gone after.
  const prevStateRef = React.useRef<OverlayState>("hidden");
  React.useEffect(() => {
    const prev = prevStateRef.current;
    prevStateRef.current = state;
    const glyphs = glyphsRef.current;
    if (!glyphs || prev === state) return;
    if (state === "listening") {
      // Rewriting: the dots hold the selected text, so the instruction stays in the caption.
      glyphs.reset(rewriteExcerpt === null);
      listenStartRef.current = performance.now();
    } else if (state === "polishing") {
      glyphs.flush(rewriteExcerpt === null);
    } else {
      glyphs.flush(false);
      glyphs.close();
    }
  }, [state]);

  // Drive the dot engine and the per-state choreography.
  React.useEffect(() => {
    const engine = engineRef.current;
    const motion: MotionState = state === "hidden" ? "idle" : state === "agent" ? "polishing" : state;
    // Before the state: entering listening with a selection lays the text out first,
    // and entering polishing sets the sub-stage before the dot engine chooses its layout.
    rewriteTextRef.current?.setState(state, rewriteExcerpt);
    engine?.setStage(state === "polishing" ? payload.live_stage ?? null : null);
    engine?.setState(motion);
    if (state !== "listening") engine?.setLevel(0);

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
  }, [state, payload.live_stage, payload.preview, rewriteExcerpt]);

  // Keep the outgoing readout string synced while staying in the same state/stage,
  // so every transition (listening -> ASR -> LLM -> done) rolls the exact previous value out.
  const readoutKind =
    state === "listening"
      ? "listening"
      : state === "polishing"
        ? `polishing:${payload.live_stage ?? ""}`
        : state === "done"
          ? "done"
          : "none";
  const currentReadoutText =
    state === "listening"
      ? timerText
      : state === "polishing"
        ? elapsedText
        : state === "done"
          ? `${doneCount}字`
          : "";
  if (prevReadoutRef.current.kind === readoutKind) {
    prevReadoutRef.current.text = currentReadoutText;
  }

  // Unified mechanical roll whenever the right-hand readout changes meaning
  // (recording time -> ASR time -> LLM time -> character count).
  // useLayoutEffect commits before paint so the stale readout never flashes for a frame.
  React.useLayoutEffect(() => {
    const prev = prevReadoutRef.current;
    const enteringPolishing = readoutKind.startsWith("polishing:");
    let clearId = 0;
    if (prev.kind !== "none" && readoutKind !== "none" && prev.kind !== readoutKind && prev.text) {
      const tint = readoutKind === "polishing:llm" || readoutKind === "polishing:" ? "acc" : "ink";
      readoutSeqRef.current += 1;
      setReadoutRoll({ seq: readoutSeqRef.current, prev: prev.text, tint });
      clearId = window.setTimeout(() => setReadoutRoll(null), 620);
    } else {
      setReadoutRoll(null);
    }
    prevReadoutRef.current = { kind: readoutKind, text: enteringPolishing ? "0.0s" : currentReadoutText };
    if (!enteringPolishing) {
      return () => {
        if (clearId) window.clearTimeout(clearId);
      };
    }
    const start = performance.now();
    setElapsed(0);
    const id = window.setInterval(() => setElapsed((performance.now() - start) / 1000), 100);
    return () => {
      clearInterval(id);
      if (clearId) window.clearTimeout(clearId);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [readoutKind]);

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
    if (!shown.raw_text) return;
    await copyText(shown.raw_text);
    setCopied(true);
    setTimeout(() => dismissOverlay(), 700);
  };

  const rw = shown.rewrite ?? null;
  // A press that goes to the agent: caption and capsule merge into one Aluminium card.
  const join = (shownState === "listening" || shownState === "polishing") && !!shown.agent_target;
  const label =
    shownState === "hidden"
      ? ""
      : shownState === "error" || shownState === "silent"
        ? shown.error ?? LABEL[shownState]
        : shownState === "polishing"
          ? polishingLabel(shown.live_stage, !!rw && !join)
          : join
            ? LABEL[shownState]
            : (rw ? REWRITE_LABEL[shownState] : undefined) ?? LABEL[shownState];

  const card = ALU_CARD;
  // The title keeps its words while the card folds away after a flip back to dictation.
  const titleRef = React.useRef({ name: "", continuing: false });
  if (join) titleRef.current = { name: shown.agent_target!, continuing: !!shown.agent_continuing };
  const title = titleRef.current;
  // A flip to the agent that couldn't happen (none ready): the capsule shakes once.
  const refusedRef = React.useRef<number | undefined>(undefined);
  React.useEffect(() => {
    const r = refusalStep(refusedRef.current, payload.state, payload.flip_refused);
    refusedRef.current = r.seen;
    if (!r.shake) return;
    capsuleRef.current?.animate(
      [{ translate: "0" }, { translate: "-4px" }, { translate: "4px" }, { translate: "-2px" }, { translate: "0" }],
      { duration: 260, easing: "ease-in-out" },
    );
  }, [payload.state, payload.flip_refused]);
  const stackRef = React.useRef<HTMLDivElement>(null);
  // Whether the caption is showing words (live glyphs toggle its "on" class).
  const [captionOn, setCaptionOn] = React.useState(false);
  React.useEffect(() => {
    const c = captionRef.current;
    if (!c) return;
    const mo = new MutationObserver(() => setCaptionOn(c.classList.contains("on")));
    mo.observe(c, { attributes: true, attributeFilter: ["class"] });
    return () => mo.disconnect();
  }, []);
  const inkRef = React.useRef(INK);
  const glyphInkRef = React.useRef({ ink: INK, gray: GLYPH_GRAY });
  React.useEffect(() => {
    const engine = engineRef.current;
    if (!engine) return;
    const from = inkRef.current;
    // The waveform's ink turns to the card's (and back) instead of switching.
    const to = join ? card.wave : INK;
    if (from === to) return;
    // The words forming in the capsule follow too, or they vanish on the white card.
    const glyphTo = join ? { ink: card.text, gray: card.muted } : { ink: INK, gray: GLYPH_GRAY };
    const glyphFrom = glyphInkRef.current;
    const start = performance.now();
    let raf = 0;
    const step = (now: number) => {
      const t = Math.min(1, (now - start) / 320);
      const e = 1 - Math.pow(1 - t, 3);
      inkRef.current = mixHex(from, to, e);
      engine.setColors({ ink: inkRef.current });
      glyphInkRef.current = { ink: mixHex(glyphFrom.ink, glyphTo.ink, e), gray: mixHex(glyphFrom.gray, glyphTo.gray, e) };
      glyphsRef.current?.setColors(glyphInkRef.current);
      if (t < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [join, card.wave]);
  const library = config?.styles ?? [];
  const quick = quickStyles(library, config?.quick_count);
  React.useEffect(() => {
    if (state !== "listening") {
      wheelHintLockedRef.current = false;
      return;
    }
    if (!config || wheelHintLockedRef.current) return;
    wheelHintLockedRef.current = true;
    setShowWheelHint(shouldShowWheelHint(config.wheel_style_hint_count ?? 0, quick.length));
  }, [state, config, quick.length]);
  // The style belongs to dictation: hidden while the press goes to the agent.
  const styleShown = !!shown.style && !rw && !join && (shownState === "listening" || shownState === "polishing");
  const locked = !!shown.style_locked || shownState !== "listening";
  const canPick = !locked && quick.length > 0 && !rw;
  const styleName = shown.style ? shown.style_label ?? nameOf(library, shown.style) : "";
  // Just the style name: an app or icon beside it makes the chip busier than it helps.
  const chip = styleName;
  const offer = offerText(styleName, shown.app_name ?? "", !!shown.app_icon);
  const applyStyle = (style: PolishStyle, viaWheel: boolean) => {
    commitPayload((p) =>
      p.state === "listening"
        ? { ...p, style, style_label: nameOf(library, style), style_source: "manual" }
        : p
    );
    if (isTauriRuntime()) {
      void selectDictationStyle(style, viaWheel);
    } else {
      setConfig((c) => {
        if (!c) return c;
        const cur = c.wheel_style_hint_count ?? 0;
        const next = viaWheel ? WHEEL_HINT_LIMIT : Math.min(WHEEL_HINT_LIMIT, cur + 1);
        return next === cur ? c : { ...c, wheel_style_hint_count: next };
      });
    }
  };
  const pickStyle = (style: PolishStyle) => {
    applyStyle(style, false);
    pickerEvent("pick");
  };
  const handleWheel = (e: React.WheelEvent) => {
    if (!visible || !canPick || !styleShown || quick.length < 2) return;
    const raw = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
    if (!raw) return;
    const scale = e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? 120 : 1;
    const delta = raw * scale;
    if (wheelAccRef.current * delta < 0) wheelAccRef.current = 0;
    wheelAccRef.current += delta;
    if (Math.abs(wheelAccRef.current) < 40) return;
    const dir: 1 | -1 = wheelAccRef.current > 0 ? 1 : -1;
    wheelAccRef.current = 0;
    const next = stepStyle(quick, shown.style, dir);
    if (next && next !== shown.style) {
      pendingDirRef.current = dir;
      applyStyle(next, true);
    }
  };
  const pickerExpanded = pickerOpen && canPick;
  const curStyleIdx = shown.style ? quick.indexOf(shown.style) : -1;
  React.useLayoutEffect(() => {
    const wasPickerOpen = wasPickerOpenRef.current;
    wasPickerOpenRef.current = pickerExpanded;
    if (!styleShown) {
      prevChipRef.current = "";
      prevIdxRef.current = -1;
      pendingDirRef.current = null;
      window.clearTimeout(rollTimerRef.current);
      setStyleRoll(null);
      return;
    }
    if (pickerExpanded) {
      prevChipRef.current = chip;
      prevIdxRef.current = curStyleIdx;
      pendingDirRef.current = null;
      window.clearTimeout(rollTimerRef.current);
      setStyleRoll(null);
      return;
    }
    if (!wasPickerOpen && prevChipRef.current && prevChipRef.current !== chip) {
      const dir = pendingDirRef.current ?? (curStyleIdx >= 0 && prevIdxRef.current >= 0 && curStyleIdx < prevIdxRef.current ? -1 : 1);
      const seq = ++rollSeqRef.current;
      window.clearTimeout(rollTimerRef.current);
      setStyleRoll({ prev: prevChipRef.current, dir, seq });
      rollTimerRef.current = window.setTimeout(() => {
        setStyleRoll((cur) => (cur?.seq === seq ? null : cur));
      }, 260);
    }
    pendingDirRef.current = null;
    prevChipRef.current = chip;
    prevIdxRef.current = curStyleIdx;
  }, [styleShown, shownState, pickerExpanded, chip, curStyleIdx]);

  React.useLayoutEffect(() => {
    if (!pickerExpanded) {
      setPillRect(null);
      return;
    }
    const row = pickerRowRef.current;
    const activeBtn = row?.querySelector<HTMLButtonElement>("[data-active='true']");
    if (!activeBtn) {
      setPillRect(null);
      return;
    }
    const left = activeBtn.offsetLeft;
    const width = activeBtn.offsetWidth;
    setPillRect((prev) => ({ left, width, animate: prev !== null }));
  }, [pickerExpanded, shown.style, quick.length]);
  const offerShown = shownState === "done" && !!shown.offer_rule && !!shown.app_name;
  const hoverReported = React.useRef(false);
  const reportHover = (hovering: boolean) => {
    if (hoverReported.current === hovering) return;
    hoverReported.current = hovering;
    void setOverlayHover(hovering);
  };
  // The offer went away (hidden, or a new dictation) while the pointer was on it.
  React.useEffect(() => {
    if (!offerShown || !visible) reportHover(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [offerShown, visible]);
  const lampOn = shownState === "listening" || shownState === "polishing";

  const agentView = shownState === "agent" ? shown.agent ?? null : null;
  // In-place follow-up: the Agent panel stays open above the listening/polishing bar.
  const docked = join && !!shown.agent;
  const panelView = agentView ?? (docked ? shown.agent ?? null : null);
  const wasDockedOverlayRef = React.useRef(false);
  React.useLayoutEffect(() => {
    if (!wasDockedOverlayRef.current && docked && stackRef.current) {
      stackRef.current.animate(
        [
          { opacity: 0, transform: "translateY(4px)" },
          { opacity: 1, transform: "none" },
        ],
        { duration: 200, easing: "cubic-bezier(.16,1,.3,1)" },
      );
    }
    wasDockedOverlayRef.current = docked;
  }, [docked]);

  // The agent window is larger than what it shows: tell the backend where the
  // capsule, caption and panel are, so clicks anywhere else reach the app below.
  const reserveRef = React.useRef<Reserve | null>(null);
  const regionKeyRef = React.useRef("");
  const regionRafRef = React.useRef(0);
  const sendRegion = React.useCallback(() => {
    regionRafRef.current = 0;
    const p = payloadRef.current;
    if (p.state === "hidden") {
      regionKeyRef.current = "";
      return;
    }
    if (!agentSized(p)) {
      if (regionKeyRef.current !== "none") {
        regionKeyRef.current = "none";
        void setOverlayRegion(null);
      }
      return;
    }
    let l = Infinity;
    let t = Infinity;
    let r = -Infinity;
    let b = -Infinity;
    const add = (x: { left: number; top: number; right: number; bottom: number }) => {
      l = Math.min(l, x.left);
      t = Math.min(t, x.top);
      r = Math.max(r, x.right);
      b = Math.max(b, x.bottom);
    };
    const panel = document.querySelector("[data-ns-panel]");
    // The stack holds the agent card's title, earlier line and caret above the caption.
    for (const el of [stackRef.current, captionRef.current, capsuleRef.current, panel]) {
      if (!el || !el.getClientRects().length) continue;
      const rc = el.getBoundingClientRect();
      if (rc.width > 0 && rc.height > 0) add(rc);
    }
    const res = reserveRef.current;
    if (res) add({ left: res.l, top: res.t, right: res.r, bottom: res.b });
    if (!Number.isFinite(l)) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const x = Math.max(0, Math.floor((l - REGION_PAD) / 4) * 4);
    const y = Math.max(0, Math.floor((t - REGION_PAD) / 4) * 4);
    const x2 = Math.min(vw, Math.ceil((r + REGION_PAD) / 4) * 4);
    // Down to the window's foot: the drop shadows reach further below than REGION_PAD,
    // and only the gap under the capsule is there.
    const y2 = vh;
    const key = [x, y, x2, y2, vw, vh].join();
    if (key === regionKeyRef.current) return;
    regionKeyRef.current = key;
    void setOverlayRegion({ x, y, w: x2 - x, h: y2 - y, vw, vh });
  }, []);
  const scheduleRegion = React.useCallback(() => {
    if (!regionRafRef.current) regionRafRef.current = requestAnimationFrame(sendRegion);
  }, [sendRegion]);
  React.useLayoutEffect(() => {
    scheduleRegion();
    // Again once enter motion has settled.
    const id = window.setTimeout(scheduleRegion, 460);
    return () => window.clearTimeout(id);
  }, [payload, scheduleRegion]);
  React.useEffect(() => {
    const ro = new ResizeObserver(scheduleRegion);
    for (const el of [stackRef.current, captionRef.current, capsuleRef.current]) if (el) ro.observe(el);
    // The window was resized: the backend dropped the region, so send it again.
    const onResize = () => {
      regionKeyRef.current = "";
      scheduleRegion();
    };
    window.addEventListener("resize", onResize);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", onResize);
      cancelAnimationFrame(regionRafRef.current);
      regionRafRef.current = 0;
    };
  }, [scheduleRegion]);
  const onReserve = React.useCallback(
    (r: Reserve | null) => {
      reserveRef.current = r;
      scheduleRegion();
    },
    [scheduleRegion],
  );

  // Where the capsule and caption are while a spoken task is on its way, so the
  // panel can grow out of the one and the spoken text can glide in from the other.
  const handoffRef = React.useRef<{ capsule: DOMRect; caption: DOMRect | null; at: number } | null>(null);
  React.useLayoutEffect(() => {
    if (!agentSized(payload) || payload.state === "agent") return;
    // The panel grows from the whole agent card.
    const cap = (join ? stackRef : capsuleRef).current?.getBoundingClientRect();
    const c = captionRef.current;
    const cr = c && c.classList.contains("on") && c.getClientRects().length ? c.getBoundingClientRect() : null;
    if (cap && cap.width > 0) {
      handoffRef.current = { capsule: cap, caption: cr && cr.width > 8 && cr.height > 8 ? cr : null, at: performance.now() };
    }
  });
  const takeHandoff = React.useCallback((): Handoff | null => {
    const h = handoffRef.current;
    handoffRef.current = null;
    if (!h || performance.now() - h.at > 1500) return null;
    // Copied before the caption is cleared: the copy is what glides into the panel.
    const node = h.caption && captionRef.current ? (captionRef.current.cloneNode(true) as HTMLElement) : null;
    return { capsule: h.capsule, caption: node ? h.caption : null, captionNode: node };
  }, []);

  return (
    <div className="flex h-screen w-screen flex-col items-center justify-end gap-2.5 bg-transparent pb-10 select-none">
      {devLoop ? <DevStateSwitcher dev={devLoop} /> : null}
      <canvas ref={fxRef} className="pointer-events-none fixed inset-0 z-10 h-full w-full" />
      <div
        className="flex flex-col items-center"
        style={
          docked
            ? {
                borderRadius: 16,
                overflow: "hidden",
                background: card.bg,
                boxShadow: card.ring,
              }
            : undefined
        }
      >
      {panelView ? (
        <AgentPanel
          view={panelView}
          visible={visible}
          docked={docked}
          dockedElRef={stackRef}
          takeHandoff={takeHandoff}
          onReserve={onReserve}
        />
      ) : null}
      <div
        ref={stackRef}
        className={cn("relative flex flex-col items-center", agentView && "hidden", docked && "w-[480px]")}
        style={{
          gap: join ? 0 : 10,
          // The card leaves as one piece: title, words and capsule together.
          opacity: join && !visible ? 0 : 1,
          transform: join && !visible ? "translateY(14px) scale(.94)" : undefined,
          borderTop: docked ? `1px solid ${card.line}` : undefined,
          transition: join
            ? `gap .3s ${EASE}, opacity .2s ease-in, transform .22s cubic-bezier(.4,0,1,1)`
            : `gap .3s ${EASE}`,
        }}
      >
      {/* The agent card: one surface holds the words and the capsule, as a message to send. */}
          <span
            aria-hidden
            className="pointer-events-none absolute inset-0"
            style={{
              background: card.bg,
              boxShadow: docked ? "none" : card.ring,
              borderRadius: docked ? 0 : join ? 16 : 12,
              opacity: !docked && join && visible ? 1 : 0,
              transition: join
                ? `opacity .12s ease-out, background-color .24s ${EASE}, box-shadow .3s ${EASE}, border-radius .3s ${EASE}`
                : "opacity .2s ease-in, border-radius .3s",
            }}
          />
          <span
            aria-hidden
            // Above the caption and the capsule (z-[1]): under them, the caption hid its middle.
            className="pointer-events-none absolute inset-x-0 z-[2] h-px"
            style={{ bottom: ROW_H, background: card.line, opacity: join && visible ? 1 : 0, transition: "opacity .2s, background-color .24s" }}
          />
          {/* The title row: the card is addressed to the agent, like the panel it becomes. */}
          <div
            aria-hidden
            className="relative z-[1] flex items-end justify-center self-stretch overflow-hidden"
            style={{
              height: join && !docked ? TITLE_H : 0,
              opacity: join && !docked && visible ? 1 : 0,
              transition: join && !docked ? `height .34s ${EASE}, opacity .22s ease-out .06s` : `height .26s ${EASE}, opacity .12s`,
            }}
          >
            <span className="inline-flex h-[22px] shrink-0 items-center gap-1.5 whitespace-nowrap px-3.5 text-[12px] leading-none">
              <ChatCircleDots size={14} weight="fill" style={{ color: card.accent }} />
              <span className="font-medium" style={{ color: card.text, transition: "color .24s" }}>
                {title.name}
              </span>
              <span style={{ color: card.muted, transition: "color .24s" }}>{cardTitle(title.continuing)}</span>
            </span>
          </div>
          <div
            aria-hidden
            className="relative z-[1] self-stretch overflow-hidden"
            style={{
              height: join && !docked && shown.agent_earlier ? 24 : 0,
              opacity: join && !docked && visible && shown.agent_earlier ? 1 : 0,
              transition: `height .32s ${EASE}, opacity .2s`,
            }}
          >
            <div
              className="mx-auto max-w-[392px] truncate px-3.5 pt-1 text-center text-[12px] leading-5"
              style={{ color: card.faint, transition: "color .24s" }}
            >
              {shown.agent_earlier}
            </div>
          </div>
          <div
            aria-hidden
            className="relative z-[1] flex items-center justify-center self-stretch overflow-hidden px-3.5"
            style={{ height: join && !captionOn ? 40 : 0, transition: `height .28s ${EASE}` }}
          >
            <span className="block h-4 w-[2px] rounded-full" style={{ background: card.accent, animation: "ns-blink 1.06s steps(1) infinite" }} />
          </div>
      <div
        ref={captionRef}
        aria-hidden
        className={cn("ns-caption pointer-events-none relative z-[1] shrink-0 overflow-hidden rounded-xl", agentView && "hidden")}
        style={{
          background: join ? card.bg : "#111113",
          color: join ? card.text : INK,
          // Inside the card the caption keeps its fill (no frame shows through) and drops its ring.
          boxShadow: join ? RING_NONE : RING,
          transitionProperty: "opacity, transform, width, height, box-shadow, background-color, color",
        }}
      >
        <div className="absolute inset-x-3.5 inset-y-2.5 overflow-hidden">
          <div
            ref={captionTextRef}
            className="absolute top-0 left-0 w-max text-[14px] leading-[22px] break-all whitespace-pre-wrap"
            style={{ maxWidth: "min(392px, calc(100vw - 52px))", transition: `transform .24s ${EASE}` }}
          />
        </div>
      </div>
      <div
        ref={capsuleRef}
        aria-live="polite"
        onMouseEnter={() => {
          if (offerShown && visible) reportHover(true);
          if (pickerOpen) window.clearTimeout(closeTimer.current);
        }}
        onMouseMove={() => offerShown && visible && reportHover(true)}
        onMouseLeave={() => {
          reportHover(false);
          if (pickerOpen) pickerEvent("leave");
        }}
        onWheel={handleWheel}
        className={cn(
          "relative z-[1] flex h-11 max-w-[calc(100vw-24px)] items-center rounded-xl px-3.5 text-[12.5px]",
          !visible && "pointer-events-none",
          agentView && "hidden"
        )}
        style={{
          background: join ? card.bg : "#111113",
          color: join ? card.text : INK,
          boxShadow: join ? RING_NONE : RING,
          // In the card, its corners follow the card's.
          borderRadius: join ? 16 : undefined,
          opacity: visible ? 1 : 0,
          // In the card, the card moves (see the stack above).
          transform: visible || join ? "translateY(0) scale(1)" : "translateY(14px) scale(.94)",
          transition: visible
            ? `opacity .16s ease-out, transform .42s cubic-bezier(.16,1,.3,1), box-shadow .32s ${EASE}, background-color .24s ${EASE}, color .24s, border-radius .3s ${EASE}`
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
                background: shownState === "polishing" ? INK : ACC,
                animation: shownState === "polishing" ? "ns-breathe 1.6s ease-in-out infinite" : undefined,
                transition: "background-color .2s",
              }}
            />
          </span>
          <svg
            viewBox="0 0 256 256"
            width="20"
            height="20"
            className="absolute"
            style={{ opacity: shownState === "done" ? 1 : 0, transition: "opacity .18s" }}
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
                strokeDashoffset: shownState === "done" ? 0 : 300,
                transition: shownState === "done" ? `stroke-dashoffset .22s ${EASE}` : "none",
              }}
            />
          </svg>
          <span
            className="absolute flex"
            style={{
              color: shownState === "error" ? ERR : "#8A8A90",
              opacity: shownState === "error" || shownState === "silent" ? 1 : 0,
              transform: shownState === "error" || shownState === "silent" ? "scale(1)" : "scale(.5)",
              transition: "opacity .18s, transform .32s cubic-bezier(.16,1,.3,1)",
            }}
          >
            {shownState === "silent" && !shown.error ? <MicrophoneSlash size={20} /> : <WarningCircle size={20} />}
          </span>
        </span>

        <Slot open={shownState !== "hidden"} snap={snapSlots} contentKey={label}>
          <span
            title={shownState === "error" || shownState === "silent" ? label : undefined}
            className="block max-w-[260px] truncate font-medium leading-none"
          >
            {label ? <PrintLabel text={label} /> : null}
          </span>
        </Slot>

        <Slot open={canvasOpen} snap={snapSlots} contentKey={`cv-${canvasW}`}>
          <span className="relative block" style={{ width: canvasW }}>
            <canvas
              ref={canvasRef}
              className="block"
              style={{
                width: canvasW,
                // A selection is drawn edge to edge (the text fades itself where it runs on).
                maskImage: shown.rewrite ? "none" : WAVE_MASK,
                WebkitMaskImage: shown.rewrite ? "none" : WAVE_MASK,
              }}
            />
            <canvas
              ref={rewriteCanvasRef}
              aria-hidden="true"
              className="pointer-events-none absolute inset-0 h-full w-full"
            />
          </span>
        </Slot>

        <Slot
          open={shownState === "listening" || shownState === "polishing" || shownState === "done"}
          snap={snapSlots}
          contentKey={
            shownState === "done"
              ? `done-${doneCount}`
              : shownState === "listening"
                ? `listening-${timerText.length}`
                : shownState === "polishing"
                  ? `polishing-${elapsedText.length}`
                  : shownState
          }
          className={cn("font-mono text-[12px] leading-none transition-colors", join ? "text-[#6E737D]" : "text-[#8A8A90]")}
        >
          {shownState === "listening" || shownState === "polishing" || shownState === "done" ? (
            <span className="relative inline-flex h-4 items-center overflow-hidden leading-none tabular-nums">
              {readoutRoll ? (
                <span
                  key={`out-${readoutRoll.seq}`}
                  aria-hidden="true"
                  className="ns-timer-out pointer-events-none absolute inset-0 inline-flex items-center justify-end whitespace-nowrap"
                  style={{ animation: "ns-timer-out 0.28s cubic-bezier(0.22, 1, 0.36, 1) forwards" }}
                >
                  {readoutRoll.prev}
                </span>
              ) : null}
              <span
                key={`in-${readoutSeqRef.current}`}
                className={cn(
                  "inline-flex items-center gap-1.5 whitespace-nowrap",
                  readoutRoll && "ns-timer-in",
                  readoutRoll && (readoutRoll.tint === "acc" ? "ns-timer-tint-acc" : "ns-timer-tint-ink"),
                )}
                style={
                  readoutRoll
                    ? {
                        animation: `ns-timer-in 0.32s cubic-bezier(0.22, 1, 0.36, 1) both, ${
                          readoutRoll.tint === "acc" ? "ns-timer-tint-acc" : "ns-timer-tint-ink"
                        } 0.55s ease-out both`,
                      }
                    : undefined
                }
              >
                {shownState === "listening" ? (
                  <Odometer text={timerText} />
                ) : shownState === "polishing" ? (
                  elapsedText
                ) : (
                  <>
                    <Odometer text={doneCount} />
                    <span className="inline-flex h-4 items-center font-sans text-[11.5px] leading-none">字</span>
                  </>
                )}
              </span>
            </span>
          ) : null}
        </Slot>

        <Slot
          open={styleShown}
          snap={snapSlots}
          contentKey={`style-${pickerExpanded ? `open-${showWheelHint}` : chip}-${showHint && shownState === "listening" && quick.length > 0}`}
        >
          <span
            ref={pickerRowRef}
            className="relative inline-flex items-center gap-1"
            onMouseEnter={() => canPick && pickerEvent("enter")}
            onMouseLeave={() => {
              if (!pickerOpen) pickerEvent("leave");
            }}
          >
            {pickerExpanded ? (
              <>
                {pillRect ? (
                  <span
                    aria-hidden="true"
                    className="pointer-events-none absolute top-0 bottom-0 left-0 rounded-md bg-[#2C2C31]"
                    style={{
                      width: pillRect.width,
                      transform: `translateX(${pillRect.left}px)`,
                      transition: pillRect.animate ? `transform .24s ${EASE}, width .24s ${EASE}` : "none",
                    }}
                  />
                ) : null}
                {/* Only the quick-switch styles: the same ones as keys 1–4 and the tray. */}
                {quick.map((s, i) => (
                  <button
                    key={s}
                    type="button"
                    data-active={s === shown.style ? "true" : undefined}
                    onClick={() => pickStyle(s)}
                    title={config?.style_hotkeys_enabled ? `按 ${i + 1}` : undefined}
                    className={cn(
                      "relative z-10 inline-flex h-6 items-center rounded-md px-2 text-[11.5px] font-medium transition-colors",
                      s === shown.style
                        ? "text-[#F2F2F0]"
                        : "text-[#8A8A90] hover:bg-[#222226]/70 hover:text-[#F2F2F0]"
                    )}
                  >
                    {nameOf(library, s)}
                  </button>
                ))}
                {showWheelHint ? (
                  <span className="pointer-events-none ml-1 text-[11px] text-[#6E6E74]">可滚轮切换</span>
                ) : null}
              </>
            ) : (
              <span
                className={cn(
                  "relative inline-flex h-6 items-center overflow-hidden rounded-md px-2 text-[11.5px] font-medium transition-colors duration-200",
                  locked ? "text-[#6E6E74]" : "bg-[#1C1C1F] text-[#C8C8CC]"
                )}
              >
                {styleRoll ? (
                  <span
                    key={`out-${styleRoll.seq}`}
                    aria-hidden="true"
                    className={cn(
                      "pointer-events-none absolute inset-x-2 inset-y-0 inline-flex items-center justify-center whitespace-nowrap",
                      styleRoll.dir > 0 ? "ns-style-roll-out-up" : "ns-style-roll-out-down"
                    )}
                  >
                    {styleRoll.prev}
                  </span>
                ) : null}
                <span
                  key={styleRoll ? `in-${styleRoll.seq}` : "static"}
                  className={cn(
                    "inline-flex items-center whitespace-nowrap",
                    styleRoll && (styleRoll.dir > 0 ? "ns-style-roll-in-up" : "ns-style-roll-in-down")
                  )}
                >
                  {chip}
                </span>
              </span>
            )}
            {showHint && shownState === "listening" && !pickerOpen && quick.length > 0 ? (
              <span className="text-[11px] text-[#6E6E74]">
                {quick.length === 1 ? "按 1 切换风格" : `1–${quick.length} 切换风格`}
              </span>
            ) : null}
          </span>
        </Slot>

        <Slot open={offerShown} snap={snapSlots} contentKey={`offer-${remembered}`}>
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
                <AppIcon src={shown.app_icon} name={shown.app_name ?? ""} size={14} className="mx-1 rounded-[3px]" />
              )}
              {offer.after}
            </button>
          )}
        </Slot>

        <Slot open={shownState === "listening" || shownState === "polishing"} snap={snapSlots} contentKey="cancel">
          <button
            type="button"
            onClick={() => {
              if (!isTauriRuntime()) {
                commitPayload((p) => ({ ...p, state: "hidden" }));
                return;
              }
              void cancelDictation();
            }}
            aria-label="取消 (Esc)"
            className={cn(
              "inline-flex h-6 w-6 items-center justify-center rounded-md transition-colors",
              join ? "text-[#8B909A] hover:bg-[#F1F2F4] hover:text-[#141517]" : "text-[#6E6E74] hover:bg-[#222226] hover:text-[#F2F2F0]"
            )}
          >
            <X size={13} />
          </button>
        </Slot>

        <Slot open={shownState === "error"} snap={snapSlots} contentKey={`act-${shown.raw_text ? 1 : 0}-${rw ? 1 : 0}-${copied}`}>
          {/* A finished rewrite that could not be put back: its text is the thing to keep. */}
          {rw && shown.raw_text ? null : (
            <button
              type="button"
              onClick={() => retryLastDictation()}
              className="inline-flex h-7 items-center gap-1.5 rounded-md bg-[#222226] pl-[7px] pr-2.5 text-[11.5px] font-medium text-[#F2F2F0] transition-colors hover:bg-[#2C2C31]"
            >
              <ArrowClockwise size={14} />
              重试
            </button>
          )}
          {shown.raw_text ? (
            <button
              type="button"
              onClick={handleCopyRaw}
              className="inline-flex h-7 items-center gap-1.5 rounded-md bg-[#222226] pl-[7px] pr-2.5 text-[11.5px] font-medium text-[#F2F2F0] transition-colors hover:bg-[#2C2C31]"
            >
              <Copy size={14} />
              {copied ? "已复制" : rw ? "复制结果" : "复制原文"}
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
      </div>
    </div>
  );
}
