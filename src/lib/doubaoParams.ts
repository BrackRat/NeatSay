/**
 * Doubao advanced parameters: JSON text with optional `realtime` and `offline`
 * objects. Returns a canonical string (keys sorted) for comparison, or null if
 * the text is not such an object.
 */
export function parseAdvancedParams(text: string): string | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isObject(value)) return null;
  for (const [key, part] of Object.entries(value)) {
    if ((key === "realtime" || key === "offline") && !isObject(part)) return null;
  }
  return canonical(value);
}

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (isObject(v)) {
    const keys = Object.keys(v).sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(",")}}`;
  }
  return JSON.stringify(v);
}
