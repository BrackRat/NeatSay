import { intDigits, rollColumns } from "./rollingDigits.ts";

/** The digit column at place `p` (0 = units). */
function col(value: number, decimals: number, width: number, p: number) {
  const c = rollColumns(value, decimals, width).find((c) => c.key === `d${p}`);
  if (!c || c.kind !== "digit") throw new Error(`no column d${p}`);
  return c;
}

function check(cond: boolean, msg: string): void {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

/** What the counter reads when every column is at rest. */
function read(value: number, decimals: number, width: number): string {
  return rollColumns(value, decimals, width)
    .filter((c) => c.on > 0)
    .map((c) => (c.kind === "sep" ? c.ch : String(Math.round(c.pos) % 10)))
    .join("");
}

check(intDigits(0) === 1 && intDigits(9) === 1 && intDigits(10) === 2 && intDigits(1000) === 4, "intDigits");

check(read(306, 0, 4) === "306", "306 in a 4-wide counter hides the leading column");
check(read(1000, 0, 4) === "1,000", "1000 with grouping");
check(read(2051, 0, 4) === "2,051", "2051 with grouping");
check(read(1.6, 1, 1) === "1.6", "one decimal");
check(read(12.3, 1, 2) === "12.3", "two int digits and a decimal");

// Units wheel is continuous; tens wheel only moves during the last unit before a carry.
const units = col(306.5, 0, 3, 0);
const tens = col(306.5, 0, 3, 1);
check(Math.abs(units.pos - 6.5) < 1e-9, "units halfway between 6 and 7");
check(tens.pos === 0, "tens still at rest");
const carrying = col(309.5, 0, 3, 1);
check(Math.abs(carrying.pos - 0.5) < 1e-9, "tens halfway into its carry");
const hundreds = col(399.5, 0, 3, 2);
check(Math.abs(hundreds.pos - 3.5) < 1e-9, "hundreds carries with the units");

// A new leading column grows in during the carry that reaches it.
const lead = col(999.5, 0, 4, 3);
check(Math.abs(lead.on - 0.5) < 1e-9 && Math.abs(lead.pos - 0.5) < 1e-9, "thousands rolls and grows in");

console.log("rollingDigits ok");
