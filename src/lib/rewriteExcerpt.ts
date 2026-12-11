/**
 * What the capsule shows of a selection being rewritten.
 *
 * The capsule only has room for a glance, and the glance should confirm the
 * range: so a long selection shows its start and its end, joined by an
 * ellipsis. Paragraph breaks are kept as breaks (drawn as a wider gap), not
 * run together. Characters with no text of their own (embedded objects,
 * zero-width marks) are left out.
 */

export const PARAGRAPH = "\n";
export const ELLIPSIS = "…";

/** Up to this many characters show whole; more show HEAD + … + TAIL. */
export const EXCERPT_MAX = 40;
export const EXCERPT_HEAD = 18;
export const EXCERPT_TAIL = 12;

/** Tokens to draw: single characters, PARAGRAPH for a break, ELLIPSIS for the cut. */
export function rewriteExcerpt(text: string): string[] {
  const tokens: string[] = [];
  const paras = text
    .replace(/\r\n?/g, "\n")
    .replace(/[￼​-‍⁠﻿]/g, "")
    .split(/\n+/)
    .map((p) => p.replace(/\s+/g, " ").trim())
    .filter(Boolean);
  paras.forEach((p, i) => {
    if (i > 0) tokens.push(PARAGRAPH);
    tokens.push(...Array.from(p));
  });
  const count = tokens.filter((t) => t !== PARAGRAPH).length;
  if (count <= EXCERPT_MAX) return tokens;

  const take = (from: string[], n: number) => {
    const out: string[] = [];
    for (const t of from) {
      if (n === 0) break;
      out.push(t);
      if (t !== PARAGRAPH) n--;
    }
    return out;
  };
  const trimBreaks = (a: string[]) => {
    while (a[0] === PARAGRAPH) a.shift();
    while (a[a.length - 1] === PARAGRAPH) a.pop();
    return a;
  };
  const head = trimBreaks(take(tokens, EXCERPT_HEAD));
  const tail = trimBreaks(take([...tokens].reverse(), EXCERPT_TAIL).reverse());
  return [...head, ELLIPSIS, ...tail];
}
