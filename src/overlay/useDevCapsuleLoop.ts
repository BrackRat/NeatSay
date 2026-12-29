import * as React from "react";
import { createCapsuleMotion, fakeSpeech, type AsrMotionVariant } from "@/lib/capsuleMotion";
import { isTauriRuntime, DEV_WECHAT_ICON } from "@/lib/tauri";
import type { AgentStep, AgentToolView, AgentView, OverlayPayload } from "@/lib/types";

/**
 * Dev only, outside Tauri: loops through dictations (and exposes a small
 * state-machine switcher) so the capsule can be inspected in a browser.
 * Does nothing in the app.
 */
export type DevScenarioId = "dictation" | "single" | "offline" | "rewrite" | "agent";
export type DevBackdrop = "dark" | "light" | "checker";

export interface DevStep {
  label: string;
  payload: OverlayPayload;
  durationMs: number;
  /** Optional caption text to show immediately when jumping straight into this step. */
  settledCaption?: string;
}

export interface DevScenario {
  id: DevScenarioId;
  label: string;
  steps: DevStep[];
}

export interface DevLoopController {
  scenarios: Array<{ id: DevScenarioId; label: string }>;
  scenarioId: DevScenarioId;
  stepIndex: number;
  steps: DevStep[];
  playing: boolean;
  backdrop: DevBackdrop;
  asrVariant: AsrMotionVariant;
  setScenario: (id: DevScenarioId) => void;
  jumpTo: (index: number) => void;
  stepBy: (delta: number) => void;
  togglePlay: () => void;
  setBackdrop: (b: DevBackdrop) => void;
  setAsrVariant: (v: AsrMotionVariant) => void;
}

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
  for (let t = 0; t <= 1.6 * Math.PI * 2; t += 0.15) {
    g.lineTo(75 + Math.cos(t) * (24 - t), 31 + Math.sin(t) * (20 - t));
  }
  g.stroke();
  thumbCache = c.toDataURL("image/png").split(",")[1];
  return thumbCache;
}

const S = "明天下午三点和产品组开个会，讨论一下 NeatSay 的豆包接入方案，顺便把词典的红点提示也过一遍。";
const STREAM: [number, string, number][] = [
  [700, "明天", 0], [1100, "明天下午", 0], [1500, "明天下午三点", 0], [1950, "明天下午三点和产品主", 0],
  [2400, "明天下午三点和产品组开个会", 0], [2850, "明天下午三点和产品组开个会，", 99],
  [3800, S.slice(0, 18), 14], [4300, S.slice(0, 26), 14], [4800, S.slice(0, 29), 14], [5350, S.slice(0, 33), 14],
  [6200, S.slice(0, 34), 99], [7150, S.slice(0, 37), 34], [7650, S.slice(0, 42), 34], [8250, S.slice(0, 47), 34], [9250, S, 99],
];
const INSTRUCTION_TEXT = "改得正式一点，适合发到群里。";
const INSTRUCTION: [number, string, number][] = [
  [600, "改得", 0], [1000, "改得正式", 0], [1400, "改得正式一点", 0], [1900, "改得正式一点，", 99],
  [2500, "改得正式一点，适合", 7], [2900, "改得正式一点，适合发到群里", 7], [3600, INSTRUCTION_TEXT, 99],
];
const TASK_TEXT = "把这里的 PNG 图片都转成 JPG 格式。";
const TASK: [number, string, number][] = [
  [500, "把这里的", 0], [900, "把这里的 PNG 图片", 0], [1400, "把这里的 PNG 图片都转成", 0],
  [1900, "把这里的 PNG 图片都转成 JPG 格式", 0], [2400, TASK_TEXT, 99],
];
const FOLLOWUP_TASK: [number, string, number][] = [
  [400, "这张", 0], [800, "这张图片", 0], [1250, "这张图片也一起", 0],
  [1750, "这张图片也一起转一下", 99],
];

function buildScenarios(rewriteMode: string | null): DevScenario[] {
  const base = { level: 0, duration_ms: 0, preview: null, raw_text: null, error: null };
  const rewriteText = rewriteMode === "long"
    ? "各位同事：\n\n明天下午三点和产品组开个会，主要讨论豆包接入方案，包括流式识别的延迟、断句策略和费用估算。请大家提前看一下上周的测试记录。\n\n另外顺便把词典的红点提示也过一遍，确认新用户第一次打开时不会被打扰。会议预计一个小时，地点在三楼小会议室。"
    : "明天下午三点和产品组开个会，讨论一下豆包接入方案，顺便把词典的红点提示也过一遍。";
  const rewrite = { chars: Array.from(rewriteText).length, excerpt: rewriteText };

  const view = (v: Partial<AgentView>): AgentView => ({
    agent_id: "claude", agent_name: "Claude Code", instruction: "把这里的 PNG 图片都转成 JPG 格式",
    phase: "working", text: "", entries: [], dropped: 0, plan: [], permission: null, error: null,
    earlier: [], attention_thumb: null, ...v,
  });
  const agentAt = (label: string, v: Partial<AgentView>, durationMs: number): DevStep => ({
    label, payload: { ...base, state: "agent", agent: view(v) }, durationMs,
  });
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
  const asDictation = { ...base, caption: true, agent_window: true, style: "natural" as const, style_label: "自然书面", style_source: "app" as const, app_name: "微信", app_icon: DEV_WECHAT_ICON };
  const toAgent = { ...asDictation, agent_target: "Claude Code" };

  return [
    {
      id: "dictation",
      label: "双阶段听写",
      steps: [
        { label: "隐藏", payload: { ...base, state: "hidden" }, durationMs: 900 },
        { label: "聆听中", payload: { ...base, state: "listening", caption: true, style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON }, durationMs: 10000 },
        { label: "转录中", settledCaption: S, payload: { ...base, state: "polishing", live_stage: "asr", caption: true, style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, durationMs: 2400 },
        { label: "润色中", settledCaption: S, payload: { ...base, state: "polishing", live_stage: "llm", caption: true, style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, durationMs: 2600 },
        { label: "已输入", payload: { ...base, state: "done", preview: "下午三点半先过一下界面细节，重点看胶囊动效。", style: "concise", app_name: "微信", app_icon: DEV_WECHAT_ICON, offer_rule: true }, durationMs: 2600 },
        { label: "没听到", payload: { ...base, state: "silent" }, durationMs: 1800 },
        { label: "错误", payload: { ...base, state: "error", error: "网络超时", raw_text: "那个，下午三点半咱们先过一下" }, durationMs: 3000 },
      ],
    },
    {
      id: "single",
      label: "单步 Gemini",
      steps: [
        { label: "隐藏", payload: { ...base, state: "hidden" }, durationMs: 900 },
        { label: "聆听中", payload: { ...base, state: "listening", style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON }, durationMs: 2400 },
        { label: "整理中", payload: { ...base, state: "polishing", live_stage: null, style: "natural", style_label: "自然书面", style_source: "app", app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, durationMs: 2200 },
        { label: "已输入", payload: { ...base, state: "done", preview: "单步模式直接整理完成。", style: "natural", app_name: "微信", app_icon: DEV_WECHAT_ICON }, durationMs: 2200 },
      ],
    },
    {
      id: "offline",
      label: "离线 ASR",
      steps: [
        { label: "隐藏", payload: { ...base, state: "hidden" }, durationMs: 900 },
        { label: "聆听中", payload: { ...base, state: "listening" }, durationMs: 2600 },
        { label: "转录中", payload: { ...base, state: "polishing", live_stage: "asr" }, durationMs: 2000 },
        { label: "润色中", payload: { ...base, state: "polishing", live_stage: "llm" }, durationMs: 2000 },
        { label: "已输入", payload: { ...base, state: "done", preview: "离线转录再润色，全程无实时字幕。" }, durationMs: 2000 },
        { label: "错误", payload: { ...base, state: "error", error: "网络超时", raw_text: "那个，下午三点半咱们先过一下" }, durationMs: 3000 },
      ],
    },
    {
      id: "rewrite",
      label: "选区改写",
      steps: [
        { label: "隐藏", payload: { ...base, state: "hidden" }, durationMs: 900 },
        { label: "聆听中", payload: { ...base, state: "listening", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON }, durationMs: 5200 },
        { label: "转录中", settledCaption: INSTRUCTION_TEXT, payload: { ...base, state: "polishing", live_stage: "asr", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, durationMs: 1400 },
        { label: "修改中", settledCaption: INSTRUCTION_TEXT, payload: { ...base, state: "polishing", live_stage: "llm", caption: true, rewrite, app_name: "微信", app_icon: DEV_WECHAT_ICON, style_locked: true }, durationMs: 2000 },
        { label: "已修改", payload: { ...base, state: "done", rewrite, preview: "各位好，明天下午 3 点将与产品组开会，讨论豆包接入方案，并一同评审词典的红点提示。", app_name: "微信", app_icon: DEV_WECHAT_ICON }, durationMs: 2600 },
        { label: "不支持", payload: { ...base, state: "silent", error: "选中内容含图片，暂不支持修改" }, durationMs: 2200 },
        { label: "选区变化", payload: { ...base, state: "error", rewrite, error: "选区已变化，没有替换", raw_text: "各位好，明天下午 3 点将与产品组开会。" }, durationMs: 3000 },
      ],
    },
    {
      id: "agent",
      label: "Agent",
      steps: [
        { label: "隐藏", payload: { ...base, state: "hidden" }, durationMs: 900 },
        { label: "听写态", payload: { ...asDictation, state: "listening" }, durationMs: 900 },
        { label: "切到Agent", payload: { ...toAgent, state: "listening" }, durationMs: 1000 },
        { label: "切回听写", payload: { ...asDictation, state: "listening" }, durationMs: 700 },
        { label: "再切Agent", payload: { ...toAgent, state: "listening" }, durationMs: 1400 },
        { label: "转录中", settledCaption: TASK_TEXT, payload: { ...toAgent, state: "polishing", live_stage: "asr" }, durationMs: 900 },
        { label: "润色中", settledCaption: TASK_TEXT, payload: { ...toAgent, state: "polishing", live_stage: "llm" }, durationMs: 1000 },
        agentAt("启动中", { phase: "starting" }, 900),
        agentAt("思考中", { phase: "thinking", entries: [thought] }, 1400),
        agentAt("列文件", { entries: [thought, intro, ls("in_progress")], text: intro.text }, 1100),
        agentAt("读取中", { entries: [thought, intro, ls("completed"), read, mid], plan: plan(1), text: mid.text }, 1300),
        agentAt("执行中", { entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("in_progress")], plan: plan(1) }, 1600),
        agentAt("待授权", { phase: "waiting", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("pending")], plan: plan(3), permission }, 3000),
        agentAt("删除中", { entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("in_progress")], plan: plan(3) }, 900),
        agentAt("流式回复", { entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), { type: "text", text: summary.slice(0, Math.floor(summary.length / 3)) }], plan: plan(4) }, 450),
        agentAt("已完成", { phase: "done", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), done], plan: plan(4), text: summary }, 4200),
        { label: "续聊聆听", payload: { ...toAgent, state: "listening", agent_continuing: true, agent_earlier: "把这里的 PNG 图片都转成 JPG 格式", agent: view({ phase: "done", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), done], plan: plan(4), text: summary }) }, durationMs: 2600 },
        { label: "续聊转录", settledCaption: again, payload: { ...toAgent, state: "polishing", live_stage: "asr", agent_continuing: true, agent_earlier: "把这里的 PNG 图片都转成 JPG 格式", agent: view({ phase: "done", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), done], plan: plan(4), text: summary }) }, durationMs: 700 },
        { label: "续聊润色", settledCaption: again, payload: { ...toAgent, state: "polishing", live_stage: "llm", agent_continuing: true, agent_earlier: "把这里的 PNG 图片都转成 JPG 格式", agent: view({ phase: "done", entries: [thought, intro, ls("completed"), read, mid, edit, ffmpeg("completed"), rm("completed"), done], plan: plan(4), text: summary }) }, durationMs: 900 },
        agentAt("续聊回复", { instruction: again, attention_thumb: devThumb(), earlier: [firstTurn], phase: "working", entries: [againReply], text: againReply.text }, 1400),
        agentAt("续聊完成", { instruction: again, attention_thumb: devThumb(), earlier: [firstTurn], phase: "done", entries: [againReply, againDone], text: againDone.text }, 3600),
        { label: "拒绝翻转", payload: { ...asDictation, state: "listening", flip_refused: 1 }, durationMs: 1600 },
        agentAt("失败", { phase: "failed", error: "Claude Code 未登录，请先在终端运行 claude 登录" }, 3000),
      ],
    },
  ];
}

function applyBackdrop(b: DevBackdrop) {
  const root = document.documentElement;
  const body = document.body;
  if (b === "dark") {
    root.style.setProperty("background", "#2A2A2E", "important");
    body.style.setProperty("background", "transparent", "important");
  } else if (b === "light") {
    root.style.setProperty("background", "#F3F3F5", "important");
    body.style.setProperty("background", "transparent", "important");
  } else {
    root.style.setProperty(
      "background",
      "repeating-conic-gradient(#D8D8DD 0% 25%, #ECECEF 0% 50%) 50% / 20px 20px",
      "important",
    );
    body.style.setProperty("background", "transparent", "important");
  }
}

export function useDevCapsuleLoop(
  commitPayload: (p: OverlayPayload) => void,
  engineRef: React.RefObject<ReturnType<typeof createCapsuleMotion> | null>,
  setLiveMs: (ms: number) => void,
  applyLive?: (text: string, definite: number) => void
): DevLoopController | null {
  const enabled = import.meta.env.DEV && !isTauriRuntime();
  const params = React.useMemo(() => new URLSearchParams(window.location.search), []);
  const scenarios = React.useMemo(() => (enabled ? buildScenarios(params.get("rewrite")) : []), [enabled, params]);
  const initialScenario: DevScenarioId = params.has("agent")
    ? "agent"
    : params.has("rewrite")
      ? "rewrite"
      : "dictation";
  const agentHold = params.has("agent") ? Number(params.get("agent") || NaN) : NaN;

  const [scenarioId, setScenarioId] = React.useState<DevScenarioId>(initialScenario);
  const [stepIndex, setStepIndex] = React.useState(() =>
    !Number.isNaN(agentHold) && initialScenario === "agent"
      ? ((agentHold % scenarios[4].steps.length) + scenarios[4].steps.length) % scenarios[4].steps.length
      : 0,
  );
  const [playing, setPlaying] = React.useState(() => Number.isNaN(agentHold));
  const [backdrop, setBackdrop] = React.useState<DevBackdrop>("dark");
  const [asrVariant, setAsrVariantState] = React.useState<AsrMotionVariant>("transcribe");

  const applyLiveRef = React.useRef(applyLive);
  applyLiveRef.current = applyLive;
  const commitRef = React.useRef(commitPayload);
  commitRef.current = commitPayload;
  const setLiveMsRef = React.useRef(setLiveMs);
  setLiveMsRef.current = setLiveMs;

  const listenStartRef = React.useRef(0);
  const prevStateRef = React.useRef("hidden");

  const scenario = React.useMemo(
    () => scenarios.find((s) => s.id === scenarioId) ?? scenarios[0],
    [scenarios, scenarioId],
  );

  // Backdrop styling (overrides html.overlay-root !important in dev preview only).
  React.useEffect(() => {
    if (!enabled) return;
    applyBackdrop(backdrop);
  }, [enabled, backdrop]);

  // Apply the current step payload + optional caption updates whenever scenario/step changes.
  React.useEffect(() => {
    if (!enabled || !scenario) return;
    const step = scenario.steps[stepIndex % scenario.steps.length];
    const p = step.payload;
    const fresh = p.state === "listening" && prevStateRef.current !== "listening";
    prevStateRef.current = p.state;
    if (fresh) listenStartRef.current = performance.now();
    commitRef.current(p);

    const liveTimers: number[] = [];
    if (p.caption && step.settledCaption && applyLiveRef.current) {
      // Jumping directly to transcribing/polishing: show the full transcript right away.
      liveTimers.push(window.setTimeout(() => applyLiveRef.current?.(step.settledCaption!, 99), 0));
    } else if (p.caption && fresh && applyLiveRef.current) {
      const live = scenario.id === "agent" ? (p.agent_continuing ? FOLLOWUP_TASK : TASK) : scenario.id === "rewrite" ? INSTRUCTION : STREAM;
      for (const [at, text, definite] of live) {
        liveTimers.push(window.setTimeout(() => applyLiveRef.current?.(text, definite), at));
      }
    }

    const advance = playing ? window.setTimeout(() => {
      setStepIndex((cur) => (cur + 1) % scenario.steps.length);
    }, step.durationMs) : 0;

    return () => {
      if (advance) clearTimeout(advance);
      liveTimers.forEach(clearTimeout);
    };
  }, [enabled, scenario, stepIndex, playing]);

  // Drive fake microphone envelope + elapsed timer continuously while previewing.
  React.useEffect(() => {
    if (!enabled) return;
    const id = window.setInterval(() => {
      const t = (performance.now() - listenStartRef.current) / 1000;
      engineRef.current?.setLevel(engineRef.current.state === "listening" ? fakeSpeech(t) : 0);
      setLiveMsRef.current(performance.now() - listenStartRef.current);
    }, 30);
    return () => clearInterval(id);
  }, [enabled, engineRef]);

  // Keyboard shortcuts: Left/Right step, Space toggle play/pause.
  React.useEffect(() => {
    if (!enabled || !scenario) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
      if (e.key === "ArrowRight") {
        e.preventDefault();
        setPlaying(false);
        setStepIndex((cur) => (cur + 1) % scenario.steps.length);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        setPlaying(false);
        setStepIndex((cur) => (cur - 1 + scenario.steps.length) % scenario.steps.length);
      } else if (e.key === " ") {
        e.preventDefault();
        setPlaying((p) => !p);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [enabled, scenario]);

  React.useEffect(() => {
    if (!enabled) return;
    engineRef.current?.setAsrVariant(asrVariant);
  }, [enabled, engineRef, asrVariant]);

  if (!enabled || !scenario) return null;

  return {
    scenarios: scenarios.map((s) => ({ id: s.id, label: s.label })),
    scenarioId: scenario.id,
    stepIndex: stepIndex % scenario.steps.length,
    steps: scenario.steps,
    playing,
    backdrop,
    asrVariant,
    setScenario: (id) => {
      prevStateRef.current = "hidden";
      setScenarioId(id);
      setStepIndex(0);
    },
    jumpTo: (index) => {
      setPlaying(false);
      setStepIndex(index);
    },
    stepBy: (delta) => {
      setPlaying(false);
      setStepIndex((cur) => (cur + delta + scenario.steps.length) % scenario.steps.length);
    },
    togglePlay: () => setPlaying((p) => !p),
    setBackdrop,
    setAsrVariant: (v) => {
      setAsrVariantState(v);
      engineRef.current?.setAsrVariant(v);
      // Jump straight to "转录中" so comparing A/B/C is one click (keep timer running if already there).
      const asrIdx = scenario.steps.findIndex((s) => s.payload.live_stage === "asr");
      if (asrIdx >= 0) {
        setPlaying(false);
        setStepIndex(asrIdx);
      }
    },
  };
}
