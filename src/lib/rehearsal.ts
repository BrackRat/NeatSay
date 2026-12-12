/**
 * The onboarding playground's scripted agent: what each beat's agent does and says,
 * and how a heard press moves the playground along. Pure, so it is tested with node.
 */
import type { AgentStep, AgentView, RehearsalHeard } from "./types.ts";

/** Beat 1's examples: three different kinds of work (organise, read, write). */
export const EXAMPLES: { say: string; keywords: string[] }[] = [
  { say: "把截图收进一个文件夹", keywords: ["截图", "文件夹"] },
  { say: "周报里写了什么", keywords: ["周报"] },
  { say: "写一封明天请假的邮件", keywords: ["请假", "邮件"] },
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
  { name: "琴叶榕", answer: "这是琴叶榕。叶子像小提琴，怕挪动，放在固定的亮处就好。" },
  { name: "虎尾兰", answer: "这是虎尾兰。很耐旱，一个月浇一次水就够。" },
];

export type Script = { steps: { title: string; kind: string }[]; answer: string };

const EXAMPLE_SCRIPTS: Script[] = [
  {
    steps: [
      { title: "找到 5 张截图", kind: "search" },
      { title: "新建文件夹「截图」", kind: "edit" },
      { title: "移动 5 个文件", kind: "move" },
    ],
    answer: "整理好了：5 张截图放进了桌面上的「截图」文件夹。",
  },
  {
    steps: [
      { title: "打开「周报.docx」", kind: "read" },
      { title: "读完 3 页", kind: "read" },
    ],
    answer: "周报讲了三件事：新版本定在 12 月 20 日发布；登录页改版已完成；下周开始做安装包。",
  },
  {
    steps: [
      { title: "起草邮件", kind: "edit" },
      { title: "保存到桌面", kind: "edit" },
    ],
    answer: "写好了，在桌面上的「请假邮件.txt」，你看一下再发。",
  },
];

const FALLBACK: Script = { steps: [], answer: "在这里我能整理截图、读周报，或者写一封邮件。" };

/** What the agent does in a beat. Beat 1 needs `example` (-1: none matched), beat 2 `plant`. */
export function scriptFor(beat: 1 | 2 | 3, opts: { example?: number; plant?: number }): Script {
  if (beat === 1) return EXAMPLE_SCRIPTS[opts.example ?? -1] ?? FALLBACK;
  if (beat === 2) {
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

/** The reply that beat 3's agent writes into the chat box (on its step 1). */
export const BEAT3_REPLY = "周六晴，6–14°，不会下雨。早晚凉，带件薄外套就行。";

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

/** Where the playground is: the beat, beat 3's phase (0: 3a, 1: 3b), beat 1's done examples. */
export type Beat = { beat: 1 | 2 | 3; phase: 0 | 1; done: number[] };

/**
 * What a heard press does. `run`: play the script; `advance`: move on once it ends.
 * `example` is `matchExample(heard.text)` (used in beat 1 only).
 */
export function afterHeard(b: Beat, heard: RehearsalHeard, example: number): { next: Beat; run: boolean; advance: boolean } {
  const stay = { next: b, run: false, advance: false };
  if (heard.beat !== b.beat) return stay;
  if (b.beat === 1) {
    const done = example >= 0 && !b.done.includes(example) ? [...b.done, example] : b.done;
    return { next: { ...b, done }, run: true, advance: done.length === EXAMPLES.length };
  }
  if (b.beat === 2) return { next: b, run: true, advance: true };
  if (b.phase === 0) return { next: { ...b, phase: 1 }, run: false, advance: false };
  return heard.agent ? { next: b, run: true, advance: true } : stay;
}

/** After the answer lands: the panel folds away, then the next beat starts. */
export const PANEL_CLOSE_MS = 3200;
export const NEXT_BEAT_MS = 3800;
