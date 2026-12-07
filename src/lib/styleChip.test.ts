import { offerText, REMEMBERED_TEXT, shouldShowDigitHint, shouldShowWheelHint, WHEEL_HINT_LIMIT } from "./styleChip.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

// With an icon the app name is left out; the icon goes between the two parts.
const withIcon = offerText("精炼要点", "微信", true);
assertEq(withIcon.before, "以后在", "offer starts with 以后在");
assertEq(withIcon.appName, null, "icon shown: no app name");
assertEq(withIcon.after, "中都用「精炼要点」", "offer names the style");

// No icon: fall back to the name so the sentence still says which app.
const noIcon = offerText("自然书面", "微信", false);
assertEq(noIcon.appName, "微信", "no icon: app name shown");
assertEq(noIcon.after, "中都用「自然书面」", "offer names the style");

assertEq(REMEMBERED_TEXT, "记住了", "confirmation wording");

assertEq(shouldShowDigitHint(2, true), true, "hint shown for first 3 sessions");
assertEq(shouldShowDigitHint(3, true), false, "hint hidden after 3 sessions");
assertEq(shouldShowDigitHint(0, false), false, "hint hidden when keys disabled");

assertEq(shouldShowWheelHint(0, 3), true, "wheel hint shown before first use");
assertEq(shouldShowWheelHint(2, 2), true, "wheel hint shown up to 3 hover-picks");
assertEq(shouldShowWheelHint(WHEEL_HINT_LIMIT, 3), false, "wheel hint retires after limit or wheel use");
assertEq(shouldShowWheelHint(0, 1), false, "wheel hint hidden when fewer than 2 quick styles");

console.log("styleChip.test.ts: all checks passed");
