/** The listening capsule of an agent press: an Aluminium card, the seed of the agent panel. */

/** Aluminium, the light app theme; the agent panel's `.ns-alu` tokens match. */
export const ALU_CARD = {
  bg: "#FFFFFF",
  ring: "0 0 0 1px rgba(15,17,20,.08), 0 18px 40px -16px rgba(0,0,0,.32)",
  line: "rgba(20,21,23,.07)",
  text: "#141517",
  muted: "#6E737D",
  faint: "#A1A6B0",
  wave: "#141517",
  accent: "#FF5A1F",
} as const;

/** The card's title beside the agent's name. */
export function cardTitle(continuing: boolean): "新对话" | "继续对话" {
  return continuing ? "继续对话" : "新对话";
}

/**
 * Whether a payload's refusal counter means a new refused flip (the capsule shakes).
 * Only listening payloads carry the real counter: the others are built with defaults (0).
 */
export function refusalStep(
  seen: number | undefined,
  state: string,
  n: number | undefined,
): { seen: number | undefined; shake: boolean } {
  if (state !== "listening" || n === undefined) return { seen, shake: false };
  return { seen: n, shake: seen !== undefined && n > seen };
}
