import * as React from "react";
import { createCapsuleMotion, fakeSpeech } from "@/lib/capsuleMotion";
import { isTauriRuntime, DEV_WECHAT_ICON } from "@/lib/tauri";
import type { AgentStep, AgentToolView, AgentView, OverlayPayload } from "@/lib/types";

/**
 * Dev only, outside Tauri: loops through a dictation so the capsule can be
 * reviewed in a browser. Does nothing in the app.
 */
/** A stand-in for the pointer-area thumbnail: a light screen crop with a faint path on it. */
let thumbCache: string | null = null;
function devThumb(): string {
  if (thumbCache) return thumbCache;
  const c = document.createElement("canvas");
  c.width = 192;
  c.height = 80;
  const g = c.getContext("2d")!;
  g.fillStyle = "#F4F4F2";
  g.fillRect(0, 0, 192, 80);
  g.fillStyle = "#D9D9D6";
  for (let i = 0; i < 4; i++) g.fillRect(14 + i * 44, 14, 34, 34);
  g.fillStyle = "#3B82C4";
  g.fillRect(58, 14, 34, 34);
  g.strokeStyle = "rgba(255,106,43,.75)";
  g.lineWidth = 2.5;
  g.lineCap = "round";
  g.beginPath();
  for (let t = 0; t <= 1.6 * Math.PI * 2; t += 0.15) g.lineTo(75 + Math.cos(t) * (24 - t), 31 + Math.sin(t) * (20 - t));
  g.stroke();
  thumbCache = c.toDataURL("image/png").split(",")[1];
  return thumbCache;
}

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
      agent_id: "claude", agent_name: "Claude Code", instruction: "把这里的 PNG 图片都转成 JPG 格式",
      phase: "working", text: "", entries: [], dropped: 0, plan: [], permission: null, error: null,
      earlier: [], attention_thumb: null, ...v,
    });
    const agentAt = (v: Partial<AgentView>, ms: number): [OverlayPayload, number] => [{ ...base, state: "agent", agent: view(v) }, ms];
    const dir = "C:\\Users\\me\\Downloads\\testcase";
    const tool = (id: string, kind: string, status: string, extra: Partial<AgentToolView> = {}): AgentStep => ({
      type: "tool",
      tool: { id, title: kind, kind, status, locations: [], command: null, content: [], output: null, ...extra },
    });
    const ls = (status: string) => tool("1", "execute", status, {
      command: `cd "${dir}" && ls -la`,
      output: status === "completed" ? "icon_showcase.png      741K\nicon_showcase_v2.png   734K\nblender53_optical_concepts.png  263K" : null,
    });
    const read = tool("2", "read", "completed", { title: "Read", locations: [`${dir}\\blender53_optical_concepts.png`] });
    const ffmpeg = (status: string) => tool("3", "execute", status, {
      command: "for f in *.png; do ffmpeg -y -i \"$f\" -q:v 2 -pix_fmt yuvj420p \"${f%.png}.jpg\"; done",
      output: status === "completed" ? "frame=    1 fps=0.0 q=2.0 Lsize=  124kB\nframe=    1 fps=0.0 q=2.0 Lsize=  134kB\nframe=    1 fps=0.0 q=2.0 Lsize=   76kB" : null,
    });
    const edit = tool("4", "edit", "completed", {
      title: "Edit convert.ps1",
      content: [{ type: "diff", path: `${dir}\\convert.ps1`, old_text: "$q = 5\nGet-ChildItem *.png\n", new_text: "$q = 2\nGet-ChildItem *.png\n$fmt = \"yuvj420p\"\n" }],
    });
    const rm = (status: string) => tool("5", "delete", status, { title: "Delete 3 PNG files", command: "rm -f *.png", locations: [`${dir}\\icon_showcase.png`, `${dir}\\icon_showcase_v2.png`] });
    const thought: AgentStep = { type: "thought", text: "用户在资源管理器的 testcase 文件夹里。先列出文件，确认哪些是 PNG，再决定用 ffmpeg 还是 Pillow。带透明通道的图要用白底压平。" };
    const intro: AgentStep = { type: "text", text: "我先看看这个文件夹里有哪些图片。" };
    const mid: AgentStep = { type: "text", text: "找到 3 张 PNG。其中 `blender53_optical_concepts.png` 带透明通道，转换时会用**白色背景**压平。" };
    const plan = (n: number) => ["列出图片", "转换为 JPG", "检查结果", "删除原 PNG"].map((content, i) => ({ content, status: i < n ? "completed" : i === n ? "in_progress" : "pending" }));
    const summary = [
      "已完成，3 张图片都已转成 JPG，原来的 PNG 已删除：",
      "",
      "| 文件 | 原大小 | JPG 大小 | 尺寸 |",
      "|---|---:|---:|---|",
      "| blender53_optical_concepts.jpg | 263 KB | 76 KB | 1320×740 |",
      "| icon_showcase.jpg | 741 KB | 124 KB | 1560×1080 |",
      "| icon_showcase_v2.jpg | 734 KB | 134 KB | 1560×1080 |",
      "",
      "处理细节：",
      "- 质量参数 `-q:v 2`，像素格式 `yuvj420p`（避免转成 JPG 后颜色发灰）",
      "- 打开 [blender53_optical_concepts.jpg](file:///C:/Users/me/Downloads/testcase/blender53_optical_concepts.jpg) 确认过，没有出现黑底",
      "",
      "> 没有做备份，原 PNG 已直接删除，无法回滚。",
    ].join("\n");
    const done: AgentStep = { type: "text", text: summary };
    const permission = { request_id: 1, title: `rm -f "${dir}\\*.png"`, options: [
      { id: "once", label: "允许", kind: "allow_once" }, { id: "always", label: "总是允许", kind: "allow_always" }, { id: "no", label: "拒绝", kind: "reject_once" }] };
    const again = "这张图片也一起转一下";
    const firstTurn = { instruction: view({}).instruction, entries: [intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), done].map((e) => e.type === "tool" ? { ...e, tool: { ...e.tool, output: null, content: [] } } : e), phase: "done" as const, error: null, attention_thumb: null };
    const againReply: AgentStep = { type: "text", text: "好的，你指的是左上角那张 `cover.webp`，我把它也转成 JPG。" };
    const againDone: AgentStep = { type: "text", text: "已转好：`cover.jpg`，118 KB。" };
    // The press starts as dictation; right Shift flips it to the agent card, back, and again.
    const asDictation = { ...base, caption: true, agent_window: true, style: "natural" as const, style_label: "自然书面", style_source: "app" as const, app_name: "微信", app_icon: DEV_WECHAT_ICON };
    const toAgent = { ...asDictation, agent_target: "Claude Code" };
    const agentSteps: [OverlayPayload, number][] = [
      [{ ...base, state: "hidden" }, 900],
      [{ ...asDictation, state: "listening" }, 900],
      [{ ...toAgent, state: "listening" }, 1000],
      [{ ...asDictation, state: "listening" }, 700],
      [{ ...toAgent, state: "listening" }, 1400],
      [{ ...toAgent, state: "polishing" }, 1200],
      agentAt({ phase: "starting" }, 900),
      agentAt({ phase: "thinking", entries: [thought] }, 1400),
      agentAt({ entries: [thought, intro, ls("in_progress")], text: intro.text }, 1100),
      agentAt({ entries: [thought, intro, ls("completed"), read, mid], plan: plan(1), text: mid.text }, 1300),
      agentAt({ entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("in_progress")], plan: plan(1) }, 1600),
      agentAt({ phase: "waiting", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("pending")], plan: plan(3), permission }, 3000),
      agentAt({ entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("in_progress")], plan: plan(3) }, 900),
      agentAt({ entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), { type: "text", text: summary.slice(0, Math.floor(summary.length / 3)) }], plan: plan(4) }, 450),
      agentAt({ phase: "done", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), done], plan: plan(4), text: summary }, 4200),
      // An interjection in the same session: the first turn stays above.
      [{ ...toAgent, state: "listening", agent_continuing: true, agent_earlier: "把这里的 PNG 图片都转成 JPG 格式" }, 2600],
      [{ ...toAgent, state: "polishing", agent_continuing: true, agent_earlier: "把这里的 PNG 图片都转成 JPG 格式" }, 1000],
      agentAt({ instruction: again, attention_thumb: devThumb(), earlier: [firstTurn], phase: "working", entries: [againReply], text: againReply.text }, 1400),
      agentAt({ instruction: again, attention_thumb: devThumb(), earlier: [firstTurn], phase: "done", entries: [againReply, againDone], text: againDone.text }, 3600),
      [{ ...base, state: "hidden" }, 900],
      // No agent ready: the flip is refused and the capsule shakes, still dictating.
      [{ ...asDictation, state: "listening", flip_refused: 0 }, 1200],
      [{ ...asDictation, state: "listening", flip_refused: 1 }, 1600],
      [{ ...base, state: "hidden" }, 900],
      // The card closes with no panel after it (the onboarding playground): it leaves as one piece.
      [{ ...toAgent, state: "listening" }, 1600],
      [{ ...toAgent, state: "polishing" }, 900],
      [{ ...base, state: "hidden" }, 900],
      agentAt({ phase: "failed", error: "Claude Code 未登录，请先在终端运行 claude 登录" }, 3000),
    ];
    const steps = agentMode ? agentSteps : rewrite ? rewriteSteps : dictationSteps;
    // A rewrite instruction is short: recognised words, then a settle.
    const instruction: [number, string, number][] = [
      [600, "改得", 0], [1000, "改得正式", 0], [1400, "改得正式一点", 0], [1900, "改得正式一点，", 99],
      [2500, "改得正式一点，适合", 7], [2900, "改得正式一点，适合发到群里", 7], [3600, "改得正式一点，适合发到群里。", 99],
    ];
    // The spoken task, as recognised while the agent capsule listens.
    const task: [number, string, number][] = [
      [500, "把这里的", 0], [900, "把这里的 PNG 图片", 0], [1400, "把这里的 PNG 图片都转成", 0],
      [1900, "把这里的 PNG 图片都转成 JPG 格式", 0], [2400, "把这里的 PNG 图片都转成 JPG 格式。", 99],
    ];
    const live = agentMode ? task : rewrite ? instruction : stream;
    let i = 0;
    let timer = 0;
    let listenStart = 0;
    let prevState = "hidden";
    let liveTimers: number[] = [];
    const hold = agentMode ? Number(new URLSearchParams(window.location.search).get("agent") || NaN) : NaN;
    const next = () => {
      if (!Number.isNaN(hold)) {
        commitPayload(steps[hold % steps.length][0]);
        return;
      }
      const [p, ms] = steps[i++ % steps.length];
      // A flip keeps listening: the words and the timer carry on.
      const fresh = p.state === "listening" && prevState !== "listening";
      prevState = p.state;
      if (fresh) listenStart = performance.now();
      commitPayload(p);
      if (p.caption && fresh && applyLive) {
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
