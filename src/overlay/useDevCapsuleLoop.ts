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
  setLiveMs: (ms: number) => void,
  applyLive?: (text: string, definite: number) => void
) {
  React.useEffect(() => {
    if (!import.meta.env.DEV || isTauriRuntime()) return;
    document.documentElement.style.background = "#2A2A2E";
    const base = { level: 0, duration_ms: 0, preview: null, raw_text: null, error: null };
    const steps: [OverlayPayload, number][] = [
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening", caption: true, style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON }, 10000],
      [{ ...base, state: "polishing", caption: true, style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, 2400],
      [{ ...base, state: "done", preview: "下午三点半先过一下界面细节，重点看胶囊动效。", style: "concise", app_name: "微信", app_icon: DEV_WECHAT_ICON, offer_rule: true }, 2600],
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening" }, 2600],
      [{ ...base, state: "polishing" }, 1400],
      [{ ...base, state: "error", error: "网络超时", raw_text: "那个，下午三点半咱们先过一下" }, 3000],
    ];
    // Live recognition for the caption: [ms after listening starts, text, settled chars].
    const S = "明天下午三点和产品组开个会，讨论一下 NeatSay 的豆包接入方案，顺便把词典的红点提示也过一遍。";
    const stream: [number, string, number][] = [
      [700, "明天", 0], [1100, "明天下午", 0], [1500, "明天下午三点", 0], [1950, "明天下午三点和产品主", 0],
      [2400, "明天下午三点和产品组开个会", 0], [2850, "明天下午三点和产品组开个会，", 99],
      [3800, S.slice(0, 18), 14], [4300, S.slice(0, 26), 14], [4800, S.slice(0, 29), 14], [5350, S.slice(0, 33), 14],
      [6200, S.slice(0, 34), 99], [7150, S.slice(0, 37), 34], [7650, S.slice(0, 42), 34], [8250, S.slice(0, 47), 34], [9250, S, 99],
    ];
    let i = 0;
    let timer = 0;
    let listenStart = 0;
    let liveTimers: number[] = [];
    const next = () => {
      const [p, ms] = steps[i++ % steps.length];
      if (p.state === "listening") listenStart = performance.now();
      commitPayload(p);
      if (p.caption && p.state === "listening" && applyLive) {
        liveTimers = stream.map(([at, text, definite]) => window.setTimeout(() => applyLive(text, definite), at));
      }
      timer = window.setTimeout(next, ms);
    };
    next();
    const level = window.setInterval(() => {
      const t = (performance.now() - listenStart) / 1000;
      engineRef.current?.setLevel(engineRef.current.state === "listening" ? fakeSpeech(t) : 0);
      setLiveMs(performance.now() - listenStart);
    }, 30);
    return () => { clearTimeout(timer); clearInterval(level); liveTimers.forEach(clearTimeout); };
  }, []);
}
