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
    // ?rewrite: loop a rewrite of selected text instead; ?rewrite=long selects three paragraphs.
    const rewriteMode = new URLSearchParams(window.location.search).get("rewrite");
    const rewriteText = rewriteMode === "long"
      ? "各位同事：\n\n明天下午三点和产品组开个会，主要讨论豆包接入方案，包括流式识别的延迟、断句策略和费用估算。请大家提前看一下上周的测试记录。\n\n另外顺便把词典的红点提示也过一遍，确认新用户第一次打开时不会被打扰。会议预计一个小时，地点在三楼小会议室。"
      : "明天下午三点和产品组开个会，讨论一下豆包接入方案，顺便把词典的红点提示也过一遍。";
    const rewrite = rewriteMode !== null
      ? { chars: Array.from(rewriteText).length, excerpt: rewriteText }
      : null;
    const rewriteSteps: [OverlayPayload, number][] = [
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON }, 5200],
      [{ ...base, state: "polishing", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, 2400],
      [{ ...base, state: "done", rewrite, preview: "各位好，明天下午 3 点将与产品组开会，讨论豆包接入方案，并一同评审词典的红点提示。", app_name: "微信", app_icon: DEV_WECHAT_ICON }, 2600],
      // A selection that is refused, and a rewrite whose selection moved before it came back.
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "silent", error: "选中内容含图片，暂不支持修改" }, 2200],
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON }, 2600],
      [{ ...base, state: "polishing", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, 1600],
      [{ ...base, state: "error", rewrite, error: "选区已变化，没有替换", raw_text: "各位好，明天下午 3 点将与产品组开会。" }, 3000],
    ];
    const dictationSteps: [OverlayPayload, number][] = [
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
    const steps = rewrite ? rewriteSteps : dictationSteps;
    // A rewrite instruction is short: recognised words, then a settle.
    const instruction: [number, string, number][] = [
      [600, "改得", 0], [1000, "改得正式", 0], [1400, "改得正式一点", 0], [1900, "改得正式一点，", 99],
      [2500, "改得正式一点，适合", 7], [2900, "改得正式一点，适合发到群里", 7], [3600, "改得正式一点，适合发到群里。", 99],
    ];
    const live = rewrite ? instruction : stream;
    let i = 0;
    let timer = 0;
    let listenStart = 0;
    let liveTimers: number[] = [];
    const next = () => {
      const [p, ms] = steps[i++ % steps.length];
      if (p.state === "listening") listenStart = performance.now();
      commitPayload(p);
      if (p.caption && p.state === "listening" && applyLive) {
        liveTimers = live.map(([at, text, definite]) => window.setTimeout(() => applyLive(text, definite), at));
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
