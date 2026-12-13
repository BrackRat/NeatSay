import { afterHeard, beatId, frames, matchExample, pickPlant, rewriteReady, scriptFor, type Beat } from "./rehearsal.ts";
import type { AppConfig, RehearsalHeard } from "./types.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

// Which file-scene example a transcript asks for.
assertEq(matchExample("把这几张截图转成 jpg"), 0, "convert example");
assertEq(matchExample("截图换个格式"), 0, "convert, said differently");
assertEq(matchExample("把它们拼成一张长图"), 1, "stitch example");
assertEq(matchExample("把截图收进一个文件夹"), 2, "folder example");
assertEq(matchExample("截图整理一下放到文件夹里"), 2, "folder, said differently");
assertEq(matchExample("今天天气"), -1, "no example");

// The plant pointed at longest; ties go to the first.
assertEq(pickPlant([0, 0, 0]), 0, "nothing pointed at");
assertEq(pickPlant([10, 40, 40]), 1, "tie goes to the first");
assertEq(pickPlant([5, 2, 9]), 2, "longest dwell");

// Each stage and phase is one backend beat.
const at = (stage: Beat["stage"], phase: Beat["phase"] = 0, done: number[] = []): Beat => ({ stage, phase, done });
assertEq(beatId(at("chat", 0)), 1, "chat dictation is beat 1");
assertEq(beatId(at("chat", 1)), 2, "chat rewrite is beat 2");
assertEq(beatId(at("chat", 2)), 3, "chat flip is beat 3");
assertEq(beatId(at("plant")), 4, "plant is beat 4");
assertEq(beatId(at("files")), 5, "files is beat 5");

// Frames of the folder example.
const fr = frames(scriptFor("files", { example: 2 }), "x", "Agent");
const last = fr[fr.length - 1];
assertEq(last.view.phase, "done", "ends done");
const lastEntry = last.view.entries[last.view.entries.length - 1];
assertEq(lastEntry.type, "text", "ends with the answer");
assertEq(lastEntry.type === "text" && lastEntry.text, "整理好了：5 张截图放进了新建的「截图」文件夹。", "folder answer");
assertEq(scriptFor("files", { example: 0 }).answer, "转好了：5 张截图都是 JPG 了，一共小了 3.2 MB。", "convert answer");
assertEq(scriptFor("files", { example: 1 }).answer, "拼好了：5 张截图按时间顺序拼成了「截图长图.png」。", "stitch answer");
const first = fr[0].view.entries;
assertEq(first.length, 1, "first frame has one step");
assertEq(first[0].type === "tool" && first[0].tool.status, "in_progress", "first step running");
assertEq(fr.every((f, i) => i === 0 || f.at > fr[i - 1].at), true, "frames in time order");
assertEq(fr[0].stageStep, -1, "no step done at first");
assertEq(last.stageStep, 2, "all three steps done at the end");
assertEq(last.view.instruction, "x", "instruction is what was heard");
assertEq(last.view.agent_name, "Agent", "agent name shown");

// An unmatched file request answers in-world with no steps.
const fallback = scriptFor("files", { example: -1 });
assertEq(fallback.steps.length, 0, "fallback has no steps");
assertEq(fallback.answer, "这些截图我能转格式、拼成长图，或者收进一个文件夹。", "fallback answer");
assertEq(frames(fallback, "x", "Agent").length, 1, "fallback is one frame");

// Flow.
const heard = (beat: number, agent: boolean): RehearsalHeard => ({ beat, text: "t", agent, agent_name: "Agent" });
const plain = { example: -1, rewrote: false };
let r = afterHeard(at("chat", 0), heard(1, false), plain);
assertEq(!r.run && !r.advance && r.next.phase === 1, true, "a dictated reply moves on to the rewrite");
r = afterHeard(at("chat", 0), heard(1, false), { ...plain, canRewrite: false });
assertEq(r.next.phase, 2, "without a text model the rewrite is skipped");

// A rewrite needs the text model's key, as the backend's is_provider_ready(llm) says.
const cfg = (c: Partial<AppConfig>) => ({ active_provider: "openai", split_providers: false, llm_provider: null, credentials: {}, ...c }) as unknown as AppConfig;
assertEq(rewriteReady(cfg({})), false, "no key, no rewrite");
assertEq(rewriteReady(cfg({ credentials: { openai: { api_key: "k" } } })), true, "the active provider's key");
assertEq(rewriteReady(cfg({ credentials: { openai: { api_key: "  " } } })), false, "a blank key");
assertEq(rewriteReady(cfg({ active_provider: "doubao", credentials: { doubao: { api_key: "k" } } })), false, "doubao has no text model");
assertEq(
  rewriteReady(cfg({ split_providers: true, llm_provider: "deepseek", credentials: { openai: { api_key: "k" } } })),
  false,
  "split: the text provider's key counts"
);
assertEq(rewriteReady(cfg({ split_providers: true, llm_provider: "deepseek", credentials: { deepseek: { api_key: "k" } } })), true, "split, ready");
assertEq(rewriteReady(cfg({ active_provider: "custom", credentials: { custom: { api_key: "k", custom_base_url: "u" } } })), false, "custom needs a model");
assertEq(
  rewriteReady(cfg({ active_provider: "custom", credentials: { custom: { api_key: "k", custom_base_url: "u", custom_llm_model: "m" } } })),
  true,
  "custom, complete"
);
r = afterHeard(at("chat", 1), heard(2, false), plain);
assertEq(!r.run && r.next.phase === 1, true, "dictation with nothing selected keeps the rewrite phase");
r = afterHeard(at("chat", 1), heard(2, false), { example: -1, rewrote: true });
assertEq(!r.run && !r.advance && r.next.phase === 2, true, "a rewrite moves on to the agent question");
r = afterHeard(at("chat", 2), heard(3, false), plain);
assertEq(!r.run && r.next.phase === 2, true, "dictating the weather keeps the phase");
r = afterHeard(at("chat", 2), heard(3, true), plain);
assertEq(r.run && r.advance, true, "flipping to the agent runs and ends the chat");
r = afterHeard(at("plant"), heard(4, true), plain);
assertEq(r.run && r.advance, true, "the plant runs and ends");
r = afterHeard(at("files"), heard(5, true), { example: 0, rewrote: false });
assertEq(r.run && !r.advance && r.next.done.length === 1, true, "first file example runs, scene stays");
r = afterHeard(at("files", 0, [0, 1]), heard(5, true), { example: 2, rewrote: false });
assertEq(r.run && r.advance, true, "third file example ends the scene");
r = afterHeard(at("files", 0, [0]), heard(5, true), { example: 0, rewrote: false });
assertEq(r.run && !r.advance && r.next.done.length === 1, true, "a repeat runs again without a new tick");
r = afterHeard(at("files"), heard(5, true), plain);
assertEq(r.run && !r.advance && r.next.done.length === 0, true, "no match: fallback runs, nothing ticked");
r = afterHeard(at("plant"), heard(5, true), plain);
assertEq(!r.run && !r.advance, true, "a heard press for another beat is ignored");

console.log("rehearsal ok");
