import * as React from "react";
import { createCapsuleMotion, fakeSpeech } from "@/lib/capsuleMotion";
import { isTauriRuntime, DEV_WECHAT_ICON } from "@/lib/tauri";
import type { OverlayPayload } from "@/lib/types";

/**
 * Dev only, outside Tauri: loops through a dictation so the capsule can be
 * reviewed in a browser. Does nothing in the app.
 */
export function useDevCapsuleLoop(
  commitPayload: (p: OverlayPayload) => void,
  engineRef: React.RefObject<ReturnType<typeof createCapsuleMotion> | null>,
  setLiveMs: (ms: number) => void
) {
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
      commitPayload(p);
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
}
