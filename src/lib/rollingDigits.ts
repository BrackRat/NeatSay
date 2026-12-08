/**
 * Geometry for a mechanical counter: every digit column has a continuous
 * position (0–10, where 10 is the 0 after 9), so a number counting through
 * its values rolls the low digits continuously and carries into the higher
 * ones exactly like an odometer wheel.
 */

export type RollColumn =
  | { kind: "digit"; key: string; pos: number; on: number }
  | { kind: "sep"; key: string; ch: string; on: number };

/** Integer digits needed to show `n` (at least 1). */
export function intDigits(n: number): number {
  const i = Math.floor(Math.abs(n) + 1e-9);
  return i < 10 ? 1 : String(i).length;
}

/**
 * Columns for `value` shown with `decimals` fraction digits and room for
 * `width` integer digits (columns above the value's magnitude collapse, `on` = 0,
 * and grow in during the carry that brings them to 1).
 */
export function rollColumns(value: number, decimals: number, width: number): RollColumn[] {
  const scale = 10 ** decimals;
  let x = Math.max(0, value) * scale;
  if (Math.abs(x - Math.round(x)) < 1e-6) x = Math.round(x);
  const places = decimals + Math.max(1, width);
  const out: RollColumn[] = [];
  for (let p = places - 1; p >= 0; p--) {
    const unit = 10 ** p;
    let pos: number;
    if (p === 0) {
      pos = x % 10;
    } else {
      const base = Math.floor(x / unit) % 10;
      const carry = Math.min(1, Math.max(0, (x % unit) - (unit - 1)));
      pos = base + carry;
    }
    const intPlace = p - decimals;
    // Units digit and fraction digits are always shown; higher ones only once reached.
    const on = intPlace <= 0 ? 1 : Math.min(1, Math.max(0, x / scale - (10 ** intPlace - 1)));
    out.push({ kind: "digit", key: `d${p}`, pos, on });
    if (intPlace > 0 && intPlace % 3 === 0) out.push({ kind: "sep", key: `s${p}`, ch: ",", on });
    if (decimals > 0 && p === decimals) out.push({ kind: "sep", key: "dot", ch: ".", on: 1 });
  }
  return out;
}
