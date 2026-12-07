import type { AppConfig, PolishStyle, StyleDef } from "./types.ts";

/** How many styles the quick switch (capsule picker, keys 1–4, tray) shows. */
export const QUICK_COUNT = 4;

export const BUILTIN_NAMES: Record<string, string> = {
  light: "轻度清理",
  natural: "自然书面",
  concise: "精炼要点",
};

const UNNAMED = "自定义";
const NEW_NAME = "新风格";
const FALLBACK: PolishStyle = "natural";

export function isBuiltin(id: PolishStyle): boolean {
  return id in BUILTIN_NAMES;
}

/** The name a style is shown by; matches styles::display_name on the Rust side. */
export function styleName(styles: StyleDef[], id: PolishStyle): string {
  if (isBuiltin(id)) return BUILTIN_NAMES[id];
  return styles.find((s) => s.id === id)?.name.trim() || UNNAMED;
}

/** Effective number of quick-switch styles (0..=min(QUICK_COUNT, styles.length)). */
export function effectiveQuickCount(styles: StyleDef[], quickCount = QUICK_COUNT): number {
  return Math.max(0, Math.min(quickCount, QUICK_COUNT, styles.length));
}

/** Ids of the quick-switch styles, in order. */
export function quickStyles(styles: StyleDef[], quickCount = QUICK_COUNT): PolishStyle[] {
  return styles.slice(0, effectiveQuickCount(styles, quickCount)).map((s) => s.id);
}

/** Steps one slot forward (+1) or backward (-1) across `quick` with wrap-around. */
export function stepStyle(
  quick: PolishStyle[],
  current: PolishStyle | null | undefined,
  dir: 1 | -1
): PolishStyle | null {
  if (quick.length < 2) return null;
  const idx = current ? quick.indexOf(current) : -1;
  if (idx < 0) return dir > 0 ? quick[0] : quick[quick.length - 1];
  return quick[(idx + dir + quick.length) % quick.length];
}

/** Moves a style to `toIndex` (its index in the result). */
export function moveStyle(styles: StyleDef[], id: PolishStyle, toIndex: number): StyleDef[] {
  const from = styles.findIndex((s) => s.id === id);
  if (from < 0) return styles;
  const next = styles.slice();
  const [item] = next.splice(from, 1);
  next.splice(Math.max(0, Math.min(toIndex, next.length)), 0, item);
  return next;
}

/**
 * Reorders `activeId` within or between the "quick" and "rest" sections,
 * updating `quick_count` when a style crosses the boundary.
 */
export function reorderStyle(
  styles: StyleDef[],
  quickCount: number,
  activeId: PolishStyle,
  target: { container: "quick" | "rest"; overId?: PolishStyle }
): { styles: StyleDef[]; quick_count: number } {
  const from = styles.findIndex((s) => s.id === activeId);
  const qCount = effectiveQuickCount(styles, quickCount);
  if (from < 0) return { styles, quick_count: quickCount };

  const fromInQuick = from < qCount;
  const overIndex = target.overId ? styles.findIndex((s) => s.id === target.overId) : -1;

  if (fromInQuick && target.container === "quick") {
    const to = overIndex >= 0 && overIndex < qCount ? overIndex : Math.max(0, qCount - 1);
    return { styles: moveStyle(styles, activeId, to), quick_count: quickCount };
  }

  if (!fromInQuick && target.container === "rest") {
    const to = overIndex >= qCount ? overIndex : Math.max(0, styles.length - 1);
    return { styles: moveStyle(styles, activeId, to), quick_count: quickCount };
  }

  if (fromInQuick && target.container === "rest") {
    // Removing from quick into rest shrinks quick_count by 1; dropping on a
    // rest card places the moved card before it (overIndex - 1 after removal).
    const to = overIndex >= qCount ? overIndex - 1 : Math.max(0, styles.length - 1);
    return { styles: moveStyle(styles, activeId, to), quick_count: Math.max(0, qCount - 1) };
  }

  // Moving from rest into quick expands quick_count up to QUICK_COUNT.
  const nextCount = Math.min(QUICK_COUNT, qCount + 1);
  const to =
    overIndex >= 0 && overIndex < qCount
      ? overIndex
      : Math.min(qCount, QUICK_COUNT - 1);
  return { styles: moveStyle(styles, activeId, to), quick_count: nextCount };
}

function newId(styles: StyleDef[], now: number): PolishStyle {
  let n = now;
  let id = `u-${n.toString(36)}`;
  while (styles.some((s) => s.id === id)) id = `u-${(++n).toString(36)}`;
  return id;
}

/** Adds an empty user style at the end. */
export function addStyle(styles: StyleDef[], now: number): { styles: StyleDef[]; id: PolishStyle } {
  const id = newId(styles, now);
  return { styles: [...styles, { id, name: NEW_NAME, prompt: "" }], id };
}

/** Copies a style as a new user style at the end; `prompt` is the one in effect. */
export function duplicateStyle(
  styles: StyleDef[],
  sourceId: PolishStyle,
  prompt: string,
  now: number
): { styles: StyleDef[]; id: PolishStyle } {
  const id = newId(styles, now);
  const name = `${styleName(styles, sourceId)} 副本`;
  return { styles: [...styles, { id, name, prompt }], id };
}

export function updateStyle(
  styles: StyleDef[],
  id: PolishStyle,
  patch: Partial<Pick<StyleDef, "name" | "prompt">>
): StyleDef[] {
  return styles.map((s) => (s.id === id ? { ...s, ...patch } : s));
}

/** Names of the apps whose rule uses this style. */
export function affectedApps(config: AppConfig, id: PolishStyle): string[] {
  return config.app_style_rules.filter((r) => r.style === id).map((r) => r.display_name);
}

/**
 * Removes a user style. A default that used it goes back to 自然书面 and app
 * rules that used it are removed. Built-ins are never removed.
 */
export function deleteStyle(config: AppConfig, id: PolishStyle): AppConfig {
  if (isBuiltin(id)) return config;
  const idx = config.styles.findIndex((s) => s.id === id);
  const qCount = effectiveQuickCount(config.styles, config.quick_count);
  const nextQuickCount =
    idx >= 0 && idx < qCount ? Math.max(0, qCount - 1) : (config.quick_count ?? QUICK_COUNT);
  return {
    ...config,
    styles: config.styles.filter((s) => s.id !== id),
    quick_count: nextQuickCount,
    polish_style: config.polish_style === id ? FALLBACK : config.polish_style,
    app_style_rules: config.app_style_rules.filter((r) => r.style !== id),
  };
}
