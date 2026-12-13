/**
 * The onboarding playground's scripted agent: what each beat's agent does and says,
 * and how a heard press moves the playground along. Pure, so it is tested with node.
 */
import type { AgentStep, AgentView, AppConfig, RehearsalHeard } from "./types.ts";

/** The file scene's examples: three things worth doing to the same five screenshots. */
export const EXAMPLES: { say: string; keywords: string[] }[] = [
  { say: "把截图都转成 JPG", keywords: ["转成", "转换", "格式", "JPG", "jpg"] },
  { say: "把截图拼成一张长图", keywords: ["拼", "长图"] },
  { say: "把截图收进一个文件夹", keywords: ["文件夹", "收进", "收到", "放到"] },
];

/** The first example any of whose keywords the transcript contains, or -1. */
export function matchExample(text: string): number {
  return EXAMPLES.findIndex((e) => e.keywords.some((k) => text.includes(k)));
}

/** The plant pointed at longest while speaking; ties go to the first. */
export function pickPlant(dwellMs: number[]): number {
  let best = 0;
  dwellMs.forEach((d, i) => {
    if (d > dwellMs[best]) best = i;
  });
  return best;
}

export const PLANTS: { name: string; answer: string }[] = [
  { name: "龟背竹", answer: "这是龟背竹。叶子上的裂口是它的标志，喜欢散射光，土干一半再浇水。" },
  { name: "吊兰", answer: "这是吊兰，带金边的品种。很好养，放在明亮的散射光下，土表干了再浇水，会长出垂下来的小苗。" },
  { name: "虎尾兰", answer: "这是虎尾兰。很耐旱，一个月浇一次水就够。" },
];

export type Script = { steps: { title: string; kind: string }[]; answer: string };

const EXAMPLE_SCRIPTS: Script[] = [
  {
    steps: [
      { title: "找到 5 张截图", kind: "search" },
      { title: "转换为 JPG", kind: "execute" },
      { title: "替换原文件", kind: "edit" },
    ],
    answer: "转好了：5 张截图都是 JPG 了，一共小了 3.2 MB。",
  },
  {
    steps: [
      { title: "读取 5 张截图", kind: "read" },
      { title: "按时间顺序拼接", kind: "execute" },
      { title: "保存「截图长图.png」", kind: "edit" },
    ],
    answer: "拼好了：5 张截图按时间顺序拼成了「截图长图.png」。",
  },
  {
    steps: [
      { title: "找到 5 张截图", kind: "search" },
      { title: "新建文件夹「截图」", kind: "edit" },
      { title: "移动 5 个文件", kind: "move" },
    ],
    answer: "整理好了：5 张截图放进了新建的「截图」文件夹。",
  },
];

const FALLBACK: Script = { steps: [], answer: "这些截图我能转格式、拼成长图，或者收进一个文件夹。" };

/** What the agent does. The file scene needs `example` (-1: none matched), the plant `plant`. */
export function scriptFor(stage: Stage, opts: { example?: number; plant?: number }): Script {
  if (stage === "files") return EXAMPLE_SCRIPTS[opts.example ?? -1] ?? FALLBACK;
  if (stage === "plant") {
    return {
      steps: [
        { title: "看你指的位置", kind: "think" },
        { title: "识别植物", kind: "think" },
      ],
      answer: (PLANTS[opts.plant ?? 0] ?? PLANTS[0]).answer,
    };
  }
  return {
    steps: [
      { title: "查询周六天气", kind: "fetch" },
      { title: "起草回复", kind: "edit" },
    ],
    answer: "周六晴，6–14°，不会下雨。早晚凉，回复里让他带件薄外套，已放进输入框。",
  };
}

/** The chat: the friend's messages, and the reply the agent writes into the box (on its step 1). */
export const FRIEND_FIRST = "周六爬山还去吗？几点出发？";
/** Sent while the dictated reply still sits in the box: a reason to rewrite it. */
export const FRIEND_TOM = "对了，Tom 也一起去，他看不懂中文";
export const FRIEND_ASK = "太好了！那天会下雨吗？要带外套吗？";
/** What each task tells the user to say. */
export const SAY = {
  reply: "去，我开车，八点去接你们",
  rewrite: "翻译成英文",
  agent: "查一下周六天气，帮我回他",
  plant: "这是什么",
} as const;
export const AGENT_REPLY = "周六晴，6–14°，不会下雨。早晚凉，带件薄外套就行。";

/** When each step starts and ends, and when the answer lands (ms after the first frame). */
const stepStart = (i: number) => 300 + i * 900;
const stepEnd = (i: number) => 1000 + i * 900;

/**
 * The panel frames of a run: each step goes in_progress then completed, then the answer
 * lands and the phase is done. `stageStep` is the step just completed (-1 before any).
 */
export function frames(script: Script, instruction: string, agentName: string): { at: number; view: AgentView; stageStep: number }[] {
  const n = script.steps.length;
  const tool = (i: number, status: string): AgentStep => ({
    type: "tool",
    tool: { id: `rehearsal-${i}`, title: script.steps[i].title, kind: script.steps[i].kind, status, locations: [], command: null, content: [], output: null },
  });
  const view = (entries: AgentStep[], done: boolean): AgentView => ({
    agent_id: "rehearsal",
    agent_name: agentName,
    instruction,
    phase: done ? "done" : "working",
    text: done ? script.answer : "",
    entries,
    dropped: 0,
    plan: [],
    permission: null,
    error: null,
    earlier: [],
    attention_thumb: null,
  });
  const out: { at: number; view: AgentView; stageStep: number }[] = [];
  for (let i = 0; i < n; i++) {
    const before = Array.from({ length: i }, (_, k) => tool(k, "completed"));
    out.push({ at: stepStart(i), view: view([...before, tool(i, "in_progress")], false), stageStep: i - 1 });
    out.push({ at: stepEnd(i), view: view([...before, tool(i, "completed")], false), stageStep: i });
  }
  const all = Array.from({ length: n }, (_, k) => tool(k, "completed"));
  out.push({ at: n === 0 ? 300 : stepEnd(n), view: view([...all, { type: "text", text: script.answer }], true), stageStep: n - 1 });
  return out;
}

/**
 * The chat teaches dictation (phase 0), rewriting a selection (1) and handing a question
 * to the agent (2); then pointing at a plant, then real work in a file window.
 */
export type Stage = "chat" | "plant" | "files";
export const STAGES: Stage[] = ["chat", "plant", "files"];

/** Where the playground is: the stage, the chat's phase, the file examples done. */
export type Beat = { stage: Stage; phase: 0 | 1 | 2; done: number[] };

/** The backend beat for where the playground is (see `dictation/rehearsal.rs`). */
export function beatId(b: Beat): number {
  if (b.stage === "chat") return 1 + b.phase;
  return b.stage === "plant" ? 4 : 5;
}

/**
 * What a heard press does. `run`: play the script; `advance`: move on once it ends.
 * `example` is `matchExample(heard.text)` (file scene only); `rewrote`: the press
 * went out with a selection to rewrite (chat phase 1 only).
 */
/**
 * A rewrite can run: the text model has what it needs. Mirrors the backend's
 * `is_provider_ready(effective_llm_provider, false)`, which a rewrite checks.
 */
export function rewriteReady(config: AppConfig): boolean {
  const p = config.split_providers ? (config.llm_provider ?? config.active_provider) : config.active_provider;
  if (p === "doubao" || p === "deepgram" || p === "xfyun") return false;
  const c = config.credentials[p];
  const filled = (v?: string | null) => !!v && v.trim() !== "";
  if (!c || !filled(c.api_key)) return false;
  return p !== "custom" || (filled(c.custom_base_url) && filled(c.custom_llm_model));
}

export function afterHeard(
  b: Beat,
  heard: RehearsalHeard,
  opts: { example: number; rewrote: boolean; canRewrite?: boolean }
): { next: Beat; run: boolean; advance: boolean } {
  const stay = { next: b, run: false, advance: false };
  if (heard.beat !== beatId(b)) return stay;
  if (b.stage === "chat") {
    // With no text model to rewrite, the reply goes straight out and the flip comes next.
    if (b.phase === 0) return { next: { ...b, phase: opts.canRewrite === false ? 2 : 1 }, run: false, advance: false };
    if (b.phase === 1) return opts.rewrote ? { next: { ...b, phase: 2 }, run: false, advance: false } : stay;
    return heard.agent ? { next: b, run: true, advance: true } : stay;
  }
  if (b.stage === "plant") return { next: b, run: true, advance: true };
  const ex = opts.example;
  const done = ex >= 0 && !b.done.includes(ex) ? [...b.done, ex] : b.done;
  return { next: { ...b, done }, run: true, advance: done.length === EXAMPLES.length };
}

/** After the answer lands: the panel folds away, then the next beat starts. */
export const PANEL_CLOSE_MS = 3200;
export const NEXT_BEAT_MS = 3800;
