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

/** Ids of the quick-switch styles, in order. */
export function quickStyles(styles: StyleDef[]): PolishStyle[] {
  return styles.slice(0, QUICK_COUNT).map((s) => s.id);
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
  return {
    ...config,
    styles: config.styles.filter((s) => s.id !== id),
    polish_style: config.polish_style === id ? FALLBACK : config.polish_style,
    app_style_rules: config.app_style_rules.filter((r) => r.style !== id),
  };
}
