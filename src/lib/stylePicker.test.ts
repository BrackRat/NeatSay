import { CLOSED_PICKER, pickerReducer } from "./stylePicker.ts";

function assert(cond: unknown, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

let s = pickerReducer(CLOSED_PICKER, "enter");
assert(s.open, "hover opens the picker");

s = pickerReducer(s, "pick");
assert(!s.open, "picking closes it");

s = pickerReducer(s, "enter");
assert(!s.open, "pointer still on the collapsed chip does not reopen it");

s = pickerReducer(s, "leave");
assert(!s.open && !s.suppressed, "leaving clears the suppression");

s = pickerReducer(s, "enter");
assert(s.open, "coming back later opens it again");

s = pickerReducer(s, "leave");
assert(!s.open, "leaving closes it");

console.log("stylePicker.test.ts: all checks passed");
