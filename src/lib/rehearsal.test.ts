import { afterHeard, frames, matchExample, pickPlant, scriptFor, type Beat } from "./rehearsal.ts";
import type { RehearsalHeard } from "./types.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

// Which beat-1 example a transcript asks for.
assertEq(matchExample("把桌面截图收一下"), 0, "screenshots → folder example");
assertEq(matchExample("周报说了啥"), 1, "weekly report example");
assertEq(matchExample("帮我写封邮件"), 2, "email example");
assertEq(matchExample("今天天气"), -1, "no example");

// The plant pointed at longest; ties go to the first.
assertEq(pickPlant([0, 0, 0]), 0, "nothing pointed at");
assertEq(pickPlant([10, 40, 40]), 1, "tie goes to the first");
assertEq(pickPlant([5, 2, 9]), 2, "longest dwell");

// Frames of the folder example.
const fr = frames(scriptFor(1, { example: 0 }), "x", "Agent");
const last = fr[fr.length - 1];
assertEq(last.view.phase, "done", "ends done");
const lastEntry = last.view.entries[last.view.entries.length - 1];
assertEq(lastEntry.type, "text", "ends with the answer");
assertEq(lastEntry.type === "text" && lastEntry.text, "整理好了：5 张截图放进了桌面上的「截图」文件夹。", "folder answer");
const first = fr[0].view.entries;
assertEq(first.length, 1, "first frame has one step");
assertEq(first[0].type === "tool" && first[0].tool.status, "in_progress", "first step running");
assertEq(fr.every((f, i) => i === 0 || f.at > fr[i - 1].at), true, "frames in time order");
assertEq(fr[0].stageStep, -1, "no step done at first");
assertEq(last.stageStep, 2, "all three steps done at the end");
assertEq(last.view.instruction, "x", "instruction is what was heard");
assertEq(last.view.agent_name, "Agent", "agent name shown");

// An unmatched beat-1 request answers in-world with no steps.
const fallback = scriptFor(1, { example: -1 });
assertEq(fallback.steps.length, 0, "fallback has no steps");
assertEq(fallback.answer, "在这里我能整理截图、读周报，或者写一封邮件。", "fallback answer");
assertEq(frames(fallback, "x", "Agent").length, 1, "fallback is one frame");

// Beat flow.
const heard = (beat: number, agent: boolean): RehearsalHeard => ({ beat, text: "t", agent, agent_name: "Agent" });
const b1: Beat = { beat: 1, phase: 0, done: [] };
let r = afterHeard(b1, heard(1, true), 0);
assertEq(r.run && !r.advance && r.next.done.length === 1, true, "first example runs, beat stays");
r = afterHeard({ beat: 1, phase: 0, done: [0, 1] }, heard(1, true), 2);
assertEq(r.run && r.advance, true, "third example ends the beat");
r = afterHeard({ beat: 1, phase: 0, done: [0] }, heard(1, true), 0);
assertEq(r.run && !r.advance && r.next.done.length === 1, true, "a repeat runs again without a new tick");
r = afterHeard(b1, heard(1, true), -1);
assertEq(r.run && !r.advance && r.next.done.length === 0, true, "no match: fallback runs, nothing ticked");
r = afterHeard({ beat: 2, phase: 0, done: [] }, heard(2, true), -1);
assertEq(r.run && r.advance, true, "beat 2 runs and ends");
r = afterHeard({ beat: 3, phase: 0, done: [] }, heard(3, false), -1);
assertEq(!r.run && !r.advance && r.next.phase === 1, true, "3a dictation moves to 3b");
r = afterHeard({ beat: 3, phase: 1, done: [] }, heard(3, false), -1);
assertEq(!r.run && !r.advance && r.next.phase === 1, true, "3b dictation keeps the phase");
r = afterHeard({ beat: 3, phase: 1, done: [] }, heard(3, true), -1);
assertEq(r.run && r.advance, true, "3b flip runs and ends");
r = afterHeard({ beat: 2, phase: 0, done: [] }, heard(1, true), 0);
assertEq(!r.run && !r.advance, true, "a heard press for another beat is ignored");

console.log("rehearsal ok");
