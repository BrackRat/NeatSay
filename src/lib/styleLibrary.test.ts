import {
  addStyle,
  affectedApps,
  deleteStyle,
  duplicateStyle,
  isBuiltin,
  moveStyle,
  quickStyles,
  reorderStyle,
  stepStyle,
  styleName,
  updateStyle,
} from "./styleLibrary.ts";
import type { AppConfig, StyleDef } from "./types.ts";

function eq<T>(actual: T, expected: T, msg: string): void {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) throw new Error(`Assertion failed: ${msg} (got ${a}, want ${e})`);
}

const builtins: StyleDef[] = [
  { id: "light", name: "轻度清理", prompt: "" },
  { id: "natural", name: "自然书面", prompt: "" },
  { id: "concise", name: "精炼要点", prompt: "" },
];
const mail: StyleDef = { id: "u-1", name: "邮件", prompt: "整理成邮件" };
const code: StyleDef = { id: "u-2", name: "代码", prompt: "" };
const lib = [...builtins, mail, code];
const ids = (s: StyleDef[]) => s.map((x) => x.id);

// Names: built-ins fixed, user names as typed, blank falls back.
eq(styleName(lib, "concise"), "精炼要点", "built-in name");
eq(styleName(lib, "u-1"), "邮件", "user name");
eq(styleName([{ id: "u-3", name: "  ", prompt: "" }], "u-3"), "自定义", "blank name");
eq(isBuiltin("natural"), true, "natural is built-in");
eq(isBuiltin("custom"), false, "the old custom style is a user style");

// Quick switch is the first four by default, or fewer when quickCount is reduced.
eq(quickStyles(lib), ["light", "natural", "concise", "u-1"], "first four");
eq(quickStyles(lib, 3), ["light", "natural", "concise"], "first three");
eq(quickStyles(lib, 0), [], "empty quick switch");
eq(quickStyles(lib, 9), ["light", "natural", "concise", "u-1"], "capped at four");

// Wheel/step cycling across quick styles wraps around in both directions.
const q3 = quickStyles(lib, 3);
eq(stepStyle(q3, "light", 1), "natural", "step forward");
eq(stepStyle(q3, "concise", 1), "light", "step forward wraps");
eq(stepStyle(q3, "light", -1), "concise", "step backward wraps");
eq(stepStyle(q3, "u-2", 1), "light", "outside quick forward lands on first");
eq(stepStyle(q3, "u-2", -1), "concise", "outside quick backward lands on last");
eq(stepStyle(["light"], "light", 1), null, "single quick style cannot cycle");

// Moving.
eq(ids(moveStyle(lib, "u-2", 0)), ["u-2", "light", "natural", "concise", "u-1"], "move to front");
eq(ids(moveStyle(lib, "light", 4)), ["natural", "concise", "u-1", "u-2", "light"], "move to end");
eq(moveStyle(lib, "nope", 0), lib, "unknown id leaves the list alone");

// Cross-container reordering updates quick_count.
const fourOnly = [...builtins, mail];
const draggedOut = reorderStyle(fourOnly, 4, "u-1", { container: "rest" });
eq(ids(draggedOut.styles), ["light", "natural", "concise", "u-1"], "dragged 4th out stays at end");
eq(draggedOut.quick_count, 3, "quick_count shrinks from 4 to 3");

const draggedBack = reorderStyle(draggedOut.styles, draggedOut.quick_count, "u-1", {
  container: "quick",
  overId: "natural",
});
eq(ids(draggedBack.styles), ["light", "u-1", "natural", "concise"], "dragged into slot 2");
eq(draggedBack.quick_count, 4, "quick_count expands from 3 to 4");

const swapFullQuick = reorderStyle(lib, 4, "u-2", { container: "quick", overId: "natural" });
eq(ids(swapFullQuick.styles), ["light", "u-2", "natural", "concise", "u-1"], "displaces 4th into rest");
eq(swapFullQuick.quick_count, 4, "full quick stays capped at 4");

const dropBeforeRestCard = reorderStyle(lib, 4, "u-1", { container: "rest", overId: "u-2" });
eq(ids(dropBeforeRestCard.styles), ["light", "natural", "concise", "u-1", "u-2"], "drops before rest card");
eq(dropBeforeRestCard.quick_count, 3, "quick_count shrinks to 3");

const dropAllOut = reorderStyle(builtins, 4, "concise", { container: "rest" });
eq(dropAllOut.quick_count, 2, "3 builtins dragging 1 out gives quick_count=2");
const emptyQuick = reorderStyle(dropAllOut.styles, 1, "light", { container: "rest" });
eq(emptyQuick.quick_count, 0, "can drag last quick style out");
const backIntoEmpty = reorderStyle(emptyQuick.styles, 0, "concise", { container: "quick" });
eq(ids(backIntoEmpty.styles), ["concise", "natural", "light"], "dragged into empty quick");
eq(backIntoEmpty.quick_count, 1, "quick_count becomes 1");

// Adding: unique id, empty prompt, placed last.
const added = addStyle(lib, 1_700_000_000_000);
eq(added.styles.length, 6, "one more style");
eq(added.styles[5].id, added.id, "added at the end");
eq(added.styles[5].name, "新风格", "default name");
eq(added.styles[5].prompt, "", "empty prompt");
const again = addStyle(added.styles, 1_700_000_000_000);
eq(again.id === added.id, false, "same clock still gives a new id");

// Duplicating copies the prompt in effect, names it 副本, places it last.
const dup = duplicateStyle(lib, "concise", "默认精炼提示词", 1_700_000_000_001);
eq(dup.styles[dup.styles.length - 1].name, "精炼要点 副本", "copy name");
eq(dup.styles[dup.styles.length - 1].prompt, "默认精炼提示词", "copy prompt");

// Editing.
eq(updateStyle(lib, "u-1", { name: "正式邮件" })[3].name, "正式邮件", "rename");

// Deleting a user style: default and rules that used it are reset.
const config = {
  styles: lib,
  polish_style: "u-1",
  app_style_rules: [
    { exe: "outlook.exe", display_name: "Outlook", style: "u-1" },
    { exe: "wechat.exe", display_name: "微信", style: "concise" },
  ],
} as unknown as AppConfig;
eq(affectedApps(config, "u-1"), ["Outlook"], "apps that use the style");
const after = deleteStyle(config, "u-1");
eq(ids(after.styles), ["light", "natural", "concise", "u-2"], "style removed");
eq(after.polish_style, "natural", "default falls back to 自然书面");
eq(after.app_style_rules.map((r) => r.exe), ["wechat.exe"], "its app rules removed");
eq(deleteStyle(config, "natural"), config, "built-ins cannot be deleted");

console.log("styleLibrary.test.ts: all checks passed");
