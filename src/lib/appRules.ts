import type { AppIdentity, AppStyleRule, PolishStyle } from "./types.ts";

/** Set an app's style, or remove its rule with `null` (跟随默认). Returns a new array. */
export function setAppRule(
  rules: AppStyleRule[],
  app: AppIdentity,
  style: PolishStyle | null
): AppStyleRule[] {
  const rest = rules.filter((r) => r.exe !== app.exe);
  if (style === null) return rest;
  const existing = rules.findIndex((r) => r.exe === app.exe);
  const rule: AppStyleRule = { exe: app.exe, display_name: app.display_name, style };
  if (existing === -1) return [...rules, rule];
  return rules.map((r, i) => (i === existing ? rule : r));
}
