import * as React from "react";
import { createCapsuleMotion, fakeSpeech } from "@/lib/capsuleMotion";
import { isTauriRuntime, DEV_WECHAT_ICON } from "@/lib/tauri";
import type { AgentToolView, AgentView, OverlayPayload } from "@/lib/types";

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
    // ?agent: a task handed to an agent, from the press to its reply.
    const agentMode = new URLSearchParams(window.location.search).has("agent");
    const view = (v: Partial<AgentView>): AgentView => ({
      agent_id: "claude", agent_name: "Claude Code", instruction: "把桌面上的截图都移到“截图”文件夹里",
      phase: "working", text: "", tools: [], plan: [], permission: null, error: null, ...v,
    });
    const agentAt = (v: Partial<AgentView>, ms: number): [OverlayPayload, number] => [{ ...base, state: "agent", agent: view(v) }, ms];
    const tools = (n: number, last: AgentToolView["status"]): AgentToolView[] =>
      ["列出桌面文件", "创建文件夹 截图", "移动 7 个文件"].slice(0, n).map((title, i) => ({ id: String(i), title, status: i === n - 1 ? last : "completed" }));
    const reply = "好的。桌面上有 7 张截图（Screenshot 开头的 PNG），我会新建“截图”文件夹并把它们移进去。";
    const agentSteps: [OverlayPayload, number][] = [
      [{ ...base, state: "hidden" }, 900],
      [{ ...base, state: "listening", agent_target: "Claude Code" }, 3200],
      [{ ...base, state: "polishing" }, 1200],
      agentAt({ phase: "starting" }, 900),
      agentAt({ phase: "thinking" }, 1100),
      agentAt({ text: reply.slice(0, 14) }, 400),
      agentAt({ text: reply, tools: tools(1, "in_progress") }, 900),
      agentAt({ text: reply, tools: tools(2, "completed") }, 700),
      agentAt({
        phase: "waiting", text: reply, tools: tools(3, "pending"),
        permission: { request_id: 1, title: "New-Item -ItemType Directory -Path \"$env:USERPROFILE\\Desktop\\截图\" -Force; Get-ChildItem \"$env:USERPROFILE\\Desktop\" -Filter \"Screenshot*.png\" | Move-Item -Destination \"$env:USERPROFILE\\Desktop\\截图\"", options: [
          { id: "once", label: "允许", kind: "allow_once" }, { id: "always", label: "总是允许", kind: "allow_always" }, { id: "no", label: "拒绝", kind: "reject_once" }] },
      }, 3000),
      agentAt({ text: reply, tools: tools(3, "in_progress") }, 900),
      agentAt({ phase: "done", text: `${reply}\n\n已完成，移动了这些文件：\n- [Screenshot 2026-12-01.png](file:///C:/Users/me/Desktop/%E6%88%AA%E5%9B%BE/Screenshot%202026-12-01.png)（1560×1080，169.7 KB）\n- [Screenshot 2026-12-03.png](file:///C:/Users/me/Desktop/%E6%88%AA%E5%9B%BE/Screenshot%202026-12-03.png)\n- 另外 5 个，见 \`C:\\Users\\me\\Desktop\\截图\`\n\n如果需要**同时删除**原来的文件，告诉我即可。`, tools: tools(3, "completed") }, 3600),
      [{ ...base, state: "hidden" }, 900],
      agentAt({ phase: "failed", error: "Claude Code 未登录，请先在终端运行 claude 登录" }, 3000),
    ];
    const steps = agentMode ? agentSteps : rewrite ? rewriteSteps : dictationSteps;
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
    const hold = agentMode ? Number(new URLSearchParams(window.location.search).get("agent") || NaN) : NaN;
    const next = () => {
      if (!Number.isNaN(hold)) {
        commitPayload(steps[hold % steps.length][0]);
        return;
      }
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
