/**
 * Geometry for a mechanical counter. Each wheel is described by its total
 * turns (place p of 54,596 has turns floor(54596 / 10^p): 54596, 5459, 545, 54, 5).
 * Rolling from one value to another tweens every wheel's turns, so each digit
 * visibly spins from its old figure to its new one — the units many times,
 * the high places a step or two — and all land together.
 */

export type RollColumn =
  | { kind: "digit"; place: number; pos: number; on: number }
  | { kind: "sep"; key: string; ch: string; on: number };

/** Integer digits needed to show `n` (at least 1). */
export function intDigits(n: number): number {
  const i = Math.floor(Math.abs(n) + 1e-9);
  return i < 10 ? 1 : String(i).length;
}

/** Wheel turns for `value` shown with `decimals` fraction digits; index = place (0 = last digit). */
export function wheelTurns(value: number, decimals: number): number[] {
  const x = Math.round(Math.max(0, value) * 10 ** decimals);
  const places = decimals + intDigits(value);
  return Array.from({ length: places }, (_, p) => Math.floor(x / 10 ** p));
}

/**
 * Columns to draw for wheels at `turns`. `pos` is 0–10 on the strip 0…9,0;
 * integer places above the units grow in (`on` 0→1) as their wheel leaves 0.
 */
export function rollColumns(turns: number[], decimals: number): RollColumn[] {
  const places = Math.max(turns.length, decimals + 1);
  const out: RollColumn[] = [];
  for (let p = places - 1; p >= 0; p--) {
    const t = Math.max(0, turns[p] ?? 0);
    const pos = t % 10;
    const intPlace = p - decimals;
    const on = intPlace <= 0 ? 1 : Math.min(1, t);
    out.push({ kind: "digit", place: p, pos, on });
    if (intPlace > 0 && intPlace % 3 === 0) out.push({ kind: "sep", key: `s${p}`, ch: ",", on });
    if (decimals > 0 && p === decimals) out.push({ kind: "sep", key: "dot", ch: ".", on: 1 });
  }
  return out;
}
