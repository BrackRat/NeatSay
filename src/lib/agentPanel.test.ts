import { fileUrl, formatElapsed, isFinished, phaseLabel, tailLines, toolGlyph } from "./agentPanel.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

assertEq(phaseLabel("starting"), "准备中", "starting");
assertEq(phaseLabel("thinking"), "思考中", "thinking");
assertEq(phaseLabel("working"), "执行中", "working");
assertEq(phaseLabel("waiting"), "等待你确认", "waiting");
assertEq(phaseLabel("done"), "完成", "done");
assertEq(phaseLabel("failed"), "失败", "failed");
assertEq(phaseLabel("cancelled"), "已取消", "cancelled");

assertEq(toolGlyph("pending"), "○", "pending glyph");
assertEq(toolGlyph("in_progress"), "◐", "running glyph");
assertEq(toolGlyph("completed"), "✓", "done glyph");
assertEq(toolGlyph("failed"), "✕", "failed glyph");

assertEq(isFinished("done") && isFinished("failed") && isFinished("cancelled"), true, "finished phases");
assertEq(isFinished("working") || isFinished("waiting") || isFinished("starting"), false, "running phases");

assertEq(tailLines("a\nb\nc\nd", 2), "c\nd", "keeps the last lines");
assertEq(tailLines("a\nb", 5), "a\nb", "short text unchanged");
assertEq(tailLines("\n\na\n\n", 3), "a", "blank edges trimmed");
assertEq(tailLines("", 3), "", "empty");

console.log("agentPanel ok");

// Elapsed time in the header.
assertEq(formatElapsed(0), "0 秒", "zero");
assertEq(formatElapsed(12_400), "12 秒", "seconds");
assertEq(formatElapsed(65_000), "1 分 5 秒", "minutes");
assertEq(formatElapsed(3_600_000), "60 分 0 秒", "an hour");
// A file path as a file URL the backend can reveal.
assertEq(fileUrl("C:\\Users\\me\\a b.png:12"), "file:///C:/Users/me/a%20b.png", "file url");
